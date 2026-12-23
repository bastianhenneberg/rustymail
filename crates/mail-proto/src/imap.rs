//! IMAP über `async-imap`.
//!
//! Was hier bewusst NICHT passiert:
//!
//! - **Kein Klartext.** STARTTLS (143 beim Lesen, 587 beim Senden) gibt es,
//!   aber ohne Rückfall: Bietet der Server den Aufstieg nicht an, ist das ein
//!   Fehler, und es geht weder Benutzername noch Passwort über die Leitung.
//!   Ein Klartext-Modus existiert gar nicht — auch nicht für „nur lokal",
//!   weil genau der Schalter später in der Oberfläche landet und dann jemand
//!   anhakt.
//! - **Kein `\Seen` durch Lesen.** Geholt wird mit `EXAMINE` und
//!   `BODY.PEEK[…]`. Ein Client, der beim Vorschauen ungelesen auf gelesen
//!   dreht, verliert Post im Alltag — und das merkt niemand sofort.

use std::collections::{HashMap, HashSet};

use async_imap::Session;
use async_imap::types::NameAttribute;
use async_trait::async_trait;
use futures::StreamExt;
use mail_parser::MessageParser;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::sync::{Mutex, MutexGuard};
use tokio_rustls::TlsConnector;
use tokio_util::compat::{Compat, TokioAsyncReadCompatExt};

use crate::attachment;
use crate::sasl::XOauth2;
use crate::tls::{self, Trust};
use crate::{
    AccountBackend, AccountMetadata, Address, AuthMethod, Backfill, Changes, Flag, Folder, Headers,
    IdList, Location, Lookup, Notice, Notifier, Page, ProtocolError, RawLookup, Result,
    ServerAccess, ServerHit, ServerSearch, SyncState, TlsMode, TokenSource, missing_ids,
};

mod metadata;

type GuardedStream = LivenessGuard<Compat<tokio_rustls::client::TlsStream<TcpStream>>>;
type ServerSession = Session<GuardedStream>;
type Outbox = mail_send::SmtpClient<tokio_rustls::client::TlsStream<TcpStream>>;

/// Der Strom unter der IMAP-Sitzung — mit einem Auge darauf, ob er noch lebt.
///
/// async-imap liest jede Antwort bis zur getaggten Schlusszeile. Legt der
/// Server vorher auf, endet der Strom **still**: LIST liefert eine leere
/// Liste, EXAMINE einen Ordner ohne UIDVALIDITY, NOOP ein Ok. Nichts davon
/// ist ein Fehler, und doch ist alles falsch — „keine Ordner", „Gesendet
/// nicht gefunden", und für den Abgleich „alle bekannten Mails gelöscht".
/// Gefunden am 14.12.2026: GreenMail schliesst eine wiederverwendete
/// Sitzung nach ein, zwei Minuten Leerlauf.
///
/// Die Wache merkt sich, wenn ein Lesen das Ende (0 Byte) oder einen Fehler
/// liefert. `mit_sitzung` macht daraus einen Verbindungsfehler, auch wenn
/// async-imap ein Ok meldet.
#[derive(Debug)]
struct LivenessGuard<S> {
    inner: S,
    closed: bool,
    /// Nur für Tests: tut so, als hätte der Server aufgelegt — Lesen liefert
    /// das Ende, Schreiben verschwindet. Genau das stille Ende von oben.
    #[cfg(feature = "test-support")]
    dropped: bool,
}

impl<S> LivenessGuard<S> {
    fn new(inner: S) -> Self {
        Self {
            inner,
            closed: false,
            #[cfg(feature = "test-support")]
            dropped: false,
        }
    }

    #[cfg(feature = "test-support")]
    fn is_dropped(&self) -> bool {
        self.dropped
    }

    #[cfg(not(feature = "test-support"))]
    fn is_dropped(&self) -> bool {
        false
    }
}

impl<S: futures::io::AsyncRead + Unpin> futures::io::AsyncRead for LivenessGuard<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buffer: &mut [u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            guard.closed = true;
            return std::task::Poll::Ready(Ok(0));
        }
        let result = std::task::ready!(std::pin::Pin::new(&mut guard.inner).poll_read(cx, buffer));
        match &result {
            Ok(0) if !buffer.is_empty() => guard.closed = true,
            Err(_) => guard.closed = true,
            _ => {}
        }
        std::task::Poll::Ready(result)
    }
}

impl<S: futures::io::AsyncWrite + Unpin> futures::io::AsyncWrite for LivenessGuard<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            return std::task::Poll::Ready(Ok(data.len()));
        }
        let result = std::task::ready!(std::pin::Pin::new(&mut guard.inner).poll_write(cx, data));
        if result.is_err() {
            guard.closed = true;
        }
        std::task::Poll::Ready(result)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let guard = self.get_mut();
        if guard.is_dropped() {
            return std::task::Poll::Ready(Ok(()));
        }
        std::pin::Pin::new(&mut guard.inner).poll_flush(cx)
    }

    fn poll_close(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_close(cx)
    }
}

/// Ob ein Befehl nach einem Verbindungsfehler noch einmal geschickt werden
/// darf. Lesen ja — doppelt gelesen schadet nicht. Einlegen und Verschieben
/// nein: Ob der Server sie vor dem Abbruch ausgeführt hat, weiss niemand,
/// und doppelt ausgeführt liegt die Mail zweimal da oder im falschen Ordner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryPolicy {
    Retry,
    NoRetry,
}

enum Step<T> {
    Finished(Result<T>),
    Again,
}

/// Führt einen Block auf der gemerkten Sitzung aus; Regeln in
/// `ImapBackend::nach_befehl`.
///
/// Ein Makro und keine Funktion mit Closure: Eine async-Closure, die eine
/// `&mut Sitzung` leiht, ist für `async_trait` nicht nachweislich `Send`
/// („higher-ranked lifetime error"). Als Block im aufrufenden `async fn`
/// gibt es diese Frage nicht. `return` im Block verlässt nur den Block.
macro_rules! with_session {
    ($backend:expr, $retry_policy:expr, |$session:ident| $work:block) => {{
        let backend = $backend;
        let mut locked = backend.session().await?;
        let mut first_attempt = true;
        loop {
            if locked.is_none() {
                *locked = Some(backend.log_in().await?);
            }
            // Für die Dauer des Befehls herausgenommen. Lässt der Aufrufer
            // den Future fallen (Frist, Abbruch), geht die Sitzung mit ihrer
            // halb gelesenen Antwort verloren, statt gemerkt zu bleiben. Sonst
            // liest der nächste Befehl den Rest des abgebrochenen als seine
            // Antwort: APPEND scheiterte daran mit „could not append mail to
            // mailbox“, auf GreenMail, Dovecot und Stalwart (Bug #1963).
            let mut held = locked.take().expect("eben gesetzt");
            let result = {
                let $session: &mut ServerSession = &mut held;
                async $work.await
            };
            *locked = Some(held);
            match backend.after_command(&mut locked, result, $retry_policy, first_attempt) {
                Step::Finished(result) => break result,
                Step::Again => first_attempt = false,
            }
        }
    }};
}

/// Die Kopfzeilen, die für eine Gesprächsliste gebraucht werden — und nur
/// die. Eine Liste, die `BODY[]` holt, zieht für 50 Zeilen ein paar Megabyte
/// über eine Mobilverbindung.
const HEADER_FIELDS: &str =
    "BODY.PEEK[HEADER.FIELDS (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES)]";

pub struct ImapBackend {
    access: ServerAccess,
    /// Bei XOAUTH2: woher das Token kommt. Ohne Quelle gilt das feste
    /// Geheimnis aus dem `Zugang`.
    token_source: Option<std::sync::Arc<dyn TokenSource>>,
    trust: Trust,
    /// Eine Verbindung, wiederverwendet. IMAP-Anmeldungen sind teuer, und
    /// manche Anbieter zählen gleichzeitige Verbindungen scharf mit
    /// (Gmail: 15, dann „Too many simultaneous connections").
    session: Mutex<Option<ServerSession>>,
    /// Wann die Verbindung zuletzt benutzt wurde. Server schliessen stille
    /// Verbindungen (RFC 9051 erlaubt das nach 30 Minuten, manche früher),
    /// und das merkt man erst am nächsten Befehl — als Fehler.
    last_used: std::sync::Mutex<std::time::Instant>,
    backfill_timeout: std::time::Duration,
}

/// So lange darf ein Versuch dauern, Älteres nachzuholen. Davor sitzt jemand
/// und sieht die Ladezeile; verstummt der Server mitten in der Antwort,
/// drehte sie sich sonst für immer. 200 Kopfzeilen sind rund 90 KB.
const BACKFILL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// So oft meldet sich `mit_anhang` nach einer unlesbaren Antwort neu an. Der
/// Rest bleibt offen bis zum nächsten Abgleich.
const MAX_ABORTS: usize = 5;

/// Nach so langer Stille wird die Verbindung vor dem nächsten Befehl mit
/// NOOP geprüft. Kürzer kostet bei jedem Klick eine Rundreise, länger lässt
/// mehr Verbindungen unbemerkt sterben.
const CHECK_AFTER_IDLE: std::time::Duration = std::time::Duration::from_secs(60);

impl ImapBackend {
    pub fn new(access: ServerAccess) -> Self {
        Self {
            access,
            token_source: None,
            trust: Trust::Platform,
            session: Mutex::new(None),
            last_used: std::sync::Mutex::new(std::time::Instant::now()),
            backfill_timeout: BACKFILL_TIMEOUT,
        }
    }

    /// Nur für Tests gegen einen lokalen Testserver mit selbst ausgestelltem
    /// Zertifikat.
    #[cfg(feature = "test-support")]
    pub fn new_unverified(access: ServerAccess) -> Self {
        Self {
            access,
            token_source: None,
            trust: Trust::Unverified,
            session: Mutex::new(None),
            last_used: std::sync::Mutex::new(std::time::Instant::now()),
            backfill_timeout: BACKFILL_TIMEOUT,
        }
    }

    /// Nur für Tests: als wäre die Verbindung lange nicht benutzt worden.
    #[cfg(feature = "test-support")]
    pub fn pretend_long_idle(&self) {
        let now = std::time::Instant::now();
        *self.last_used.lock().expect("Sperre") = now - 2 * CHECK_AFTER_IDLE;
    }

    #[cfg(feature = "test-support")]
    pub fn with_backfill_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.backfill_timeout = timeout;
        self
    }

    /// Holt das Zugriffstoken vor jeder Anmeldung hier, statt das feste
    /// Geheimnis aus dem `Zugang` zu nehmen.
    pub fn with_token_source(mut self, token_source: std::sync::Arc<dyn TokenSource>) -> Self {
        self.token_source = Some(token_source);
        self
    }

    /// Passwort oder Token für die nächste Anmeldung.
    async fn secret(&self) -> Result<String> {
        match &self.token_source {
            Some(token_source) => token_source.token().await,
            None => Ok(self.access.secret.clone()),
        }
    }

    /// Nach einer gescheiterten Anmeldung: ein Geheimnis, mit dem EIN
    /// weiterer Versuch lohnt — oder der Fehler, wenn keiner lohnt. Ein
    /// Anbieter darf ein Token vor seinem Ablauf ungültig machen; ein
    /// Passwort wird dagegen beim zweiten Mal nicht richtiger.
    async fn fetch_second_secret(
        &self,
        first_secret: &str,
        error: ProtocolError,
    ) -> Result<String> {
        match (&self.token_source, &error) {
            (Some(token_source), ProtocolError::LoginRejected(_)) => token_source
                .after_rejection(first_secret)
                .await?
                .ok_or(error),
            _ => Err(error),
        }
    }

    async fn log_in(&self) -> Result<ServerSession> {
        let secret = self.secret().await?;
        match self.log_in_with(&secret).await {
            Ok(session) => Ok(session),
            Err(error) => {
                let secret = self.fetch_second_secret(&secret, error).await?;
                self.log_in_with(&secret).await
            }
        }
    }

    async fn log_in_with(&self, secret: &str) -> Result<ServerSession> {
        let mut tcp = TcpStream::connect((self.access.host.as_str(), self.access.port))
            .await
            .map_err(|error| {
                ProtocolError::Unreachable(format!(
                    "{}:{} — {error}",
                    self.access.host, self.access.port
                ))
            })?;
        // Ohne NODELAY hält der Kernel kleine Schreibvorgänge zurück, bis
        // das ACK der vorigen kommt — und der Server verzögert sein ACK um
        // bis zu 40 ms. IMAP ist Frage-Antwort mit kleinen Paketen; gemessen
        // gegen GreenMail (14.12.2026) kostete das ~40 ms je Befehl, ein
        // Abgleich mit Flaggenabruf fiel von 170 auf 88 ms. Scheitert das
        // Setzen, geht es langsamer, aber richtig weiter.
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::debug!(%error, "TCP_NODELAY nicht gesetzt");
        }

        let name = ServerName::try_from(self.access.host.clone()).map_err(|_| {
            ProtocolError::Unreachable(format!("„{}“ ist kein Hostname", self.access.host))
        })?;

        // Bei STARTTLS spricht die Leitung erst Klartext: Begrüssung,
        // CAPABILITY, STARTTLS — sonst nichts. Die Begrüssung ist danach
        // gelesen; über TLS kommt keine zweite.
        let starttls = self.access.tls_mode == TlsMode::Starttls;
        if starttls {
            negotiate_starttls(&mut tcp, &self.access.host, self.access.port).await?;
        }

        let config = tls::config(self.trust).map_err(|error| {
            ProtocolError::Unreachable(format!("TLS nicht einrichtbar: {error}"))
        })?;

        let tls = TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|error| ProtocolError::Unreachable(format!("TLS: {error}")))?;

        let mut client = async_imap::Client::new(LivenessGuard::new(tls.compat()));

        // Die Begrüssung gehört VOR die Anmeldung gelesen. Sonst hält
        // `authenticate` sie für den Anfang der Antwort und überliest danach
        // jede Aufforderung des Servers — und weil Gmail ein abgelaufenes
        // Token mit einer Aufforderung ablehnt, warteten beide Seiten ewig
        // aufeinander (gefunden am 14.12.2026).
        if !starttls
            && client
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .is_none()
        {
            return Err(connection_lost());
        }

        // Der Fehler kommt jeweils als Tupel zurück, mit dem Klienten darin,
        // damit man es erneut versuchen könnte. Den brauchen wir nicht: Ein
        // abgelehntes Passwort wird beim zweiten Versuch nicht richtig, und
        // ein abgelaufenes Token muss erneuert und nicht wiederholt werden.
        let session = match self.access.auth_method {
            AuthMethod::Password => client
                .login(&self.access.username, secret)
                .await
                .map_err(|(error, _client)| ProtocolError::LoginRejected(error.to_string()))?,
            AuthMethod::XOauth2 => {
                let login = XOauth2::new(&self.access.username, secret);
                let mechanism = login.mechanism();
                match client.authenticate(mechanism, login).await {
                    Ok(session) => session,
                    Err((error, _client)) => {
                        // Eine abgerissene Leitung ist keine Ablehnung — sonst
                        // hiesse ein Netzaussetzer „neu anmelden".
                        let converted = convert_error(error);
                        if matches!(converted, ProtocolError::Unreachable(_)) {
                            return Err(converted);
                        }
                        // Gmail und Outlook antworten bei abgelaufenem Token
                        // mit derselben Ablehnung wie bei falschem.
                        let reason = match converted {
                            ProtocolError::Unexpected(reason) => reason,
                            other_value => other_value.to_string(),
                        };
                        return Err(ProtocolError::LoginRejected(
                            XOauth2::new(&self.access.username, secret).sanitized(&reason),
                        ));
                    }
                }
            }
        };

        tracing::debug!(host = %self.access.host, "IMAP angemeldet");
        Ok(session)
    }

    async fn session(&self) -> Result<MutexGuard<'_, Option<ServerSession>>> {
        let mut locked = self.session.lock().await;

        // Lange still gewesen? Dann erst fragen, ob die Verbindung noch
        // steht. Antwortet sie nicht, neu anmelden statt mit einem Fehler
        // zurückzukommen, den der Benutzer nicht verursacht hat.
        let idle_long = self
            .last_used
            .lock()
            .map(|last_used| last_used.elapsed() > CHECK_AFTER_IDLE)
            .unwrap_or(true);
        if idle_long {
            // Herausgenommen: Bricht jemand das Warten ab, ist die Sitzung mit
            // der offenen Antwort weg statt für den nächsten Befehl da.
            if let Some(mut session) = locked.take() {
                // Auf eine halb offene Verbindung (Netzwechsel, abgelaufenes
                // NAT) kommt nie eine Antwort, auch kein Fehler.
                let response =
                    tokio::time::timeout(self.backfill_timeout / 3, session.noop()).await;
                // `noop()` meldet Ok, auch wenn der Server längst aufgelegt
                // hat (siehe `Wache`). Erst die Wache weiss es.
                if matches!(response, Ok(Ok(_))) && !session.get_ref().closed {
                    *locked = Some(session);
                } else {
                    tracing::debug!(host = %self.access.host, "IMAP-Verbindung war weg, neu anmelden");
                }
            }
        }

        if locked.is_none() {
            *locked = Some(self.log_in().await?);
        }
        if let Ok(mut last_used) = self.last_used.lock() {
            *last_used = std::time::Instant::now();
        }
        Ok(locked)
    }

    /// Entscheidet nach einem Befehl, was mit der Sitzung geschieht — der
    /// Kern von `mit_sitzung!`.
    ///
    /// Ohne das bleibt eine tote Sitzung gemerkt, und jeder weitere Befehl
    /// scheitert an ihr („Broken pipe"), bis die App neu startet. Hat die
    /// Wache das Ende des Stroms gesehen, ist das Ergebnis ein Fehler, auch
    /// wenn async-imap Ok sagt: Die Antwort ist dann unvollständig.
    ///
    /// `Weiter::Nochmal` heisst: Verbindungsfehler bei einem wiederholbaren
    /// Befehl im ersten Versuch — einmal mit frischer Anmeldung wiederholen.
    /// Der Benutzer hat den Abbruch nicht verursacht und soll ihn nicht sehen.
    fn after_command<T>(
        &self,
        locked: &mut Option<ServerSession>,
        result: Result<T>,
        retry_policy: RetryPolicy,
        first_attempt: bool,
    ) -> Step<T> {
        let is_closed = locked
            .as_ref()
            .is_some_and(|session| session.get_ref().closed);
        let result = if is_closed {
            Err(ProtocolError::Unreachable(
                "der Server hat die Verbindung geschlossen".to_owned(),
            ))
        } else {
            result
        };
        match result {
            Ok(value) => Step::Finished(Ok(value)),
            Err(error) => {
                // Verwerfen, egal welcher Fehler: Auch nach einem NO kann
                // ein halb gelesener Strom im Puffer stehen. Eine Anmeldung
                // mehr ist billiger als ein Befehl, der die Antwort des
                // vorigen liest.
                *locked = None;
                let is_connection_error = matches!(error, ProtocolError::Unreachable(_));
                if is_connection_error && first_attempt && retry_policy == RetryPolicy::Retry {
                    tracing::debug!(host = %self.access.host, %error, "IMAP neu anmelden und wiederholen");
                    Step::Again
                } else {
                    Step::Finished(Err(error))
                }
            }
        }
    }

    /// Nur für Tests: lässt die gemerkte Sitzung so sterben, wie GreenMail
    /// sie nach Leerlauf sterben lässt — still.
    #[cfg(feature = "test-support")]
    pub async fn drop_session(&self) {
        if let Some(session) = self.session.lock().await.as_mut() {
            session.get_mut().dropped = true;
        }
    }

    /// Eine angemeldete SMTP-Verbindung zum Postausgang.
    async fn outbox(&self) -> Result<Outbox> {
        let secret = self.secret().await?;
        match self.outbox_with(&secret).await {
            Ok(client) => Ok(client),
            Err(error) => {
                let secret = self.fetch_second_secret(&secret, error).await?;
                self.outbox_with(&secret).await
            }
        }
    }

    async fn outbox_with(&self, secret: &str) -> Result<Outbox> {
        let Some(target) = &self.access.send else {
            return Err(ProtocolError::Unexpected(
                "für dieses Konto ist kein Postausgang eingerichtet".to_owned(),
            ));
        };

        // `new` prüft den Hostnamen und gibt deshalb ein Result zurück —
        // der Fehler ist eine Zeichenkette, keine Fehlerart.
        let login = match self.access.auth_method {
            AuthMethod::Password => mail_send::Credentials::Plain {
                username: self.access.username.clone(),
                secret: secret.to_owned(),
            },
            AuthMethod::XOauth2 => mail_send::Credentials::XOauth2 {
                username: self.access.username.clone(),
                secret: secret.to_owned(),
            },
        };

        let builder = mail_send::SmtpClientBuilder::new(target.host.clone(), target.port)
            .map_err(|reason| ProtocolError::Unreachable(format!("Postausgang: {reason}")))?
            .implicit_tls(target.tls_mode == TlsMode::Tls)
            .credentials(login);

        #[cfg(feature = "test-support")]
        let builder = if self.trust == Trust::Unverified {
            builder.allow_invalid_certs()
        } else {
            builder
        };

        builder.connect().await.map_err(convert_smtp_error)
    }

    /// Alle UIDs eines Ordners, absteigend.
    ///
    /// Ja, das holt bei 40.000 Nachrichten 40.000 Zahlen. IMAP kann kein
    /// „die neuesten 50" — es gibt kein LIMIT, und Sequenznummern verschieben
    /// sich, sobald jemand etwas löscht. Sobald der Abgleich (#9864) die UIDs
    /// lokal führt, fragt diese Stelle den Server gar nicht mehr; bis dahin
    /// ist eine Zahlenliste das kleinere Übel gegenüber geratenen Fenstern.
    async fn uids_descending(
        session: &mut ServerSession,
        path: &str,
    ) -> Result<(Vec<u32>, SyncState)> {
        let mailbox = session.examine(path).await.map_err(convert_error)?;
        let sync_state = sync_state_from(&mailbox);
        let mut uids = find_uids(session, "ALL").await?;
        uids.sort_unstable_by(|left, right| right.cmp(left));
        Ok((uids, sync_state))
    }

    #[cfg(feature = "test-support")]
    /// Entfernt endgültig, was im Ordner als `\Deleted` markiert ist
    /// (EXPUNGE). Nur für Tests, die „auf einem anderen Gerät gelöscht"
    /// nachstellen — die App selbst verschiebt in den Papierkorb.
    pub async fn sweep(&self, path: &str) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            session.select(path).await.map_err(convert_error)?;
            let stream = session.expunge().await.map_err(convert_error)?;
            let mut stream = std::pin::pin!(stream);
            while let Some(response) = stream.next().await {
                response.map_err(convert_error)?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "test-support")]
impl ImapBackend {
    /// Legt einen Ordner an (CREATE); gibt es ihn schon, ist das kein
    /// Fehler. Nur für Tests, die „auf einem anderen Gerät verschoben"
    /// nachstellen und dafür ein Ziel brauchen.
    pub async fn create_folder(&self, path: &str) -> Result<()> {
        with_session!(self, RetryPolicy::Retry, |session| {
            match session.create(path).await {
                Ok(()) | Err(async_imap::error::Error::No(_)) => Ok(()),
                Err(error) => Err(convert_error(error)),
            }
        })
    }
}

impl ImapBackend {
    /// Wie `Kontobackend::klingel`, aber mit dem eigenen Typ — für Tests,
    /// die die Verbindung der Klingel kappen wollen.
    pub async fn imap_notifier(&self, path: &str) -> Result<Option<ImapNotifier>> {
        // Eigene Anmeldung, NICHT die gemerkte Sitzung: Während des IDLE
        // nimmt die Verbindung keinen anderen Befehl an.
        let mut session = self.log_in().await?;
        let capabilities = session.capabilities().await.map_err(convert_error)?;
        if session.get_ref().closed {
            return Err(connection_lost());
        }
        if !capabilities.has_str("IDLE") {
            tracing::info!(host = %self.access.host, "Server kann kein IDLE — es bleibt der Takt");
            let _ = session.logout().await;
            return Ok(None);
        }
        // EXAMINE und nicht SELECT: Die Klingel liest nie, und ein
        // schreibgeschützt geöffneter Ordner kann auch kein `\Recent`
        // verbrauchen, das ein anderes Gerät noch sehen will.
        session.examine(path).await.map_err(convert_error)?;
        if session.get_ref().closed {
            return Err(connection_lost());
        }
        tracing::debug!(host = %self.access.host, %path, "IMAP-Klingel steht");
        Ok(Some(ImapNotifier {
            session: Some(session),
        }))
    }
}

/// So lange darf das Beenden eines IDLE (DONE und die getaggte Antwort)
/// höchstens dauern. Eine Verbindung, die im Schlaf des Rechners gestorben
/// ist, nimmt DONE klaglos in den Sendepuffer — und die Antwort käme erst,
/// wenn TCP nach einer Viertelstunde aufgibt.
const IDLE_DONE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Die längste Klartextzeile, die vor dem Aufstieg angenommen wird. Die
/// Begrüssung und CAPABILITY passen weit hinein; was länger ist, ist kein
/// IMAP-Server, mit dem es sich zu reden lohnt.
const MAX_PLAINTEXT_LINE: usize = 8 * 1024;

/// Der Klartextteil von STARTTLS (RFC 3501 §6.2.1): Begrüssung lesen,
/// CAPABILITY fragen, STARTTLS verlangen. Danach gehört die Leitung TLS.
///
/// Gelesen wird **Byte für Byte, ungepuffert**. Ein Puffer könnte Bytes
/// halten, die ein Angreifer im Klartext hinter das `OK` gehängt hat — und
/// die würden danach als Antwort des verschlüsselten Servers gelten (die
/// Lücke, die als „STARTTLS command injection" bekannt ist). So liegt nach
/// dem `OK` nichts mehr auf unserer Seite.
///
/// Fehlt STARTTLS in CAPABILITY oder lehnt der Server ab: Fehler. Kein
/// LOGIN, kein Rückfall.
async fn negotiate_starttls(tcp: &mut TcpStream, host: &str, port: u16) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn line(tcp: &mut TcpStream) -> Result<String> {
        let mut line = Vec::new();
        loop {
            let byte = tcp.read_u8().await.map_err(|_| connection_lost())?;
            line.push(byte);
            if line.ends_with(b"\r\n") {
                line.truncate(line.len() - 2);
                return Ok(String::from_utf8_lossy(&line).into_owned());
            }
            if line.len() > MAX_PLAINTEXT_LINE {
                return Err(ProtocolError::Unexpected(
                    "überlange Zeile vor STARTTLS".to_owned(),
                ));
            }
        }
    }

    /// Schickt einen Befehl und liest bis zu seiner getaggten Antwort.
    /// Gibt die ungetaggten Zeilen und die Schlusszeile zurück.
    async fn command(
        tcp: &mut TcpStream,
        cursor: &str,
        command: &str,
    ) -> Result<(Vec<String>, String)> {
        tcp.write_all(format!("{cursor} {command}\r\n").as_bytes())
            .await
            .map_err(|_| connection_lost())?;
        let mut untagged = Vec::new();
        loop {
            let line = line(tcp).await?;
            match line
                .strip_prefix(cursor)
                .and_then(|rest| rest.strip_prefix(' '))
            {
                Some(completion) => return Ok((untagged, completion.to_owned())),
                None => untagged.push(line),
            }
        }
    }

    let greeting = line(tcp).await?;
    if !greeting.starts_with("* OK") {
        return Err(ProtocolError::Unexpected(format!(
            "Begrüssung vor STARTTLS: {greeting}"
        )));
    }

    let (capabilities, completion) = command(tcp, "s0", "CAPABILITY").await?;
    let offered = capabilities.iter().any(|line| {
        line.split_ascii_whitespace()
            .any(|word| word.eq_ignore_ascii_case("STARTTLS"))
    });
    if !completion.starts_with("OK") || !offered {
        return Err(ProtocolError::Unexpected(format!(
            "{host}:{port} bietet kein STARTTLS an. Ohne Verschlüsselung meldet sich \
             RustyMail nicht an — vielleicht geht Port 993 (TLS)."
        )));
    }

    let (_, completion) = command(tcp, "s1", "STARTTLS").await?;
    if !completion.starts_with("OK") {
        return Err(ProtocolError::Unexpected(format!(
            "{host}:{port} lehnt STARTTLS ab: {completion}"
        )));
    }
    Ok(())
}

fn connection_lost() -> ProtocolError {
    ProtocolError::Unreachable("der Server hat die Verbindung geschlossen".to_owned())
}

/// IMAP IDLE auf einer eigenen Verbindung.
pub struct ImapNotifier {
    /// `None`, nachdem ein `warten` abgebrochen wurde oder gescheitert ist:
    /// Die Sitzung steckte da im IDLE-Griff und ist mit ihm gegangen.
    session: Option<ServerSession>,
}

impl ImapNotifier {
    /// Nur für Tests: lässt die Verbindung so sterben, wie ein Server sie
    /// still schliesst.
    #[cfg(feature = "test-support")]
    pub fn drop_connection(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.get_mut().dropped = true;
        }
    }
}

#[async_trait]
impl Notifier for ImapNotifier {
    async fn wait(&mut self, at_most: std::time::Duration) -> Result<Notice> {
        let session = self.session.take().ok_or_else(|| {
            ProtocolError::Unreachable("die Klingel wurde unterbrochen".to_owned())
        })?;
        // Was der Server zwischen zwei IDLE meldet — während DONE oder bevor
        // das nächste IDLE sein „+" bekommt —, legt async-imap nicht als
        // Antwort ab, sondern in `unsolicited_responses`. Wer dort nicht
        // nachsieht, verliert die zweite von zwei kurz hintereinander
        // eingelieferten Mails (gefunden am 14.12.2026).
        let unsolicited = session.unsolicited_responses.clone();
        if missed(|| unsolicited.try_recv().is_ok()) {
            self.session = Some(session);
            return Ok(Notice::Changed);
        }
        let mut handle = session.idle();
        handle.init().await.map_err(convert_error)?;
        if handle.as_mut().closed {
            return Err(connection_lost());
        }
        if missed(|| unsolicited.try_recv().is_ok()) {
            let session = finish_idle(handle).await?;
            self.session = Some(session);
            return Ok(Notice::Changed);
        }
        let response = {
            // Den Stopp-Knopf festhalten: Fällt er, endet das Warten sofort
            // mit „unterbrochen".
            let (wait, _stop) = handle.wait_with_timeout(at_most);
            wait.await
        };
        // async-imap meldet das Ende des Stroms als „von Hand unterbrochen" —
        // dieselbe Stille wie bei jedem anderen Befehl. Die Wache weiss es.
        if handle.as_mut().closed {
            return Err(connection_lost());
        }
        let notice = match response.map_err(convert_error)? {
            async_imap::extensions::idle::IdleResponse::NewData(_) => Notice::Changed,
            async_imap::extensions::idle::IdleResponse::Timeout => Notice::Quiet,
            async_imap::extensions::idle::IdleResponse::ManualInterrupt => {
                return Err(connection_lost());
            }
        };
        let session = finish_idle(handle).await?;
        // Was bis zum Ende des DONE kam, gehört zu diesem Läuten: Der
        // Abgleich danach sieht es ohnehin. So läutet das „RECENT“, das
        // GreenMail dem „EXISTS“ nachschickt, nicht ein zweites Mal.
        let arrived_late = missed(|| unsolicited.try_recv().is_ok());
        self.session = Some(session);
        Ok(if arrived_late {
            Notice::Changed
        } else {
            notice
        })
    }
}

/// Leert den Kanal der unaufgeforderten Antworten. `true`, wenn darin etwas
/// lag — dann hat sich im Ordner etwas getan, das kein IDLE gemeldet hat.
/// Lieber einmal zu viel abgleichen als eine Mail verlieren.
///
/// Nimmt das Abholen als Funktion: Der Kanal ist ein `async_channel`, und
/// dafür eine eigene Abhängigkeit zu ziehen, nur um den Typ zu nennen, lohnt
/// nicht.
fn missed(mut drain_one: impl FnMut() -> bool) -> bool {
    let mut got_any = false;
    while drain_one() {
        got_any = true;
    }
    got_any
}

/// DONE senden und auf die getaggte Antwort warten — mit Frist.
async fn finish_idle(
    handle: async_imap::extensions::idle::Handle<GuardedStream>,
) -> Result<ServerSession> {
    let session = tokio::time::timeout(IDLE_DONE_TIMEOUT, handle.done())
        .await
        .map_err(|_| ProtocolError::Unreachable("IDLE endet nicht — Verbindung tot".to_owned()))?
        .map_err(convert_error)?;
    if session.get_ref().closed {
        return Err(connection_lost());
    }
    Ok(session)
}

/// Mehr Neues als das holt der Änderungsweg nicht einzeln nach — dann ist
/// der volle Abgleich (die neuesten 200) ohnehin das Richtige.
const MAX_NEW: u32 = 200;

/// Der Stand aus der Antwort auf EXAMINE/SELECT.
fn sync_state_from(mailbox: &async_imap::types::Mailbox) -> SyncState {
    SyncState {
        uidvalidity: mailbox.uid_validity,
        uidnext: mailbox.uid_next,
        count: Some(mailbox.exists),
        highestmodseq: mailbox.highest_modseq,
        state: None,
    }
}

/// Eine UID-Menge in der knappen IMAP-Schreibweise: `3:7,9,12:14`.
///
/// Die bekannten UIDs eines Ordners liegen fast immer am Stück, und 200
/// einzelne Zahlen wären eine Befehlszeile von über einem Kilobyte.
/// Erwartet aufsteigend sortierte UIDs ohne Doppelte.
fn uid_set(uids: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run: Option<(u32, u32)> = None;
    for &uid in uids {
        run = match run {
            Some((start, end)) if uid == end + 1 => Some((start, uid)),
            Some(finished) => {
                parts.push(set_part(finished));
                Some((uid, uid))
            }
            None => Some((uid, uid)),
        };
    }
    if let Some(finished) = run {
        parts.push(set_part(finished));
    }
    parts.join(",")
}

/// Wie `uid_menge`, auf mehrere Befehle verteilt. Ein Ordner, in dem viel
/// gelöscht wurde, hat kaum zusammenhängende UIDs; mit einigen Tausend
/// nachgeholten Mails wird die Zeile sonst länger, als ein Server annimmt —
/// und dann scheitert jeder Abgleich. 8000 Zeichen müssen Server vertragen
/// (RFC 7162, Abschnitt 4).
fn uid_sets(uids: &[u32]) -> Vec<String> {
    const MAX_SET_CHARS: usize = 7_500;
    let mut sets: Vec<String> = Vec::new();
    for part in uid_set(uids).split(',').filter(|part| !part.is_empty()) {
        match sets.last_mut() {
            Some(set) if set.len() + part.len() < MAX_SET_CHARS => {
                set.push(',');
                set.push_str(part);
            }
            _ => sets.push(part.to_owned()),
        }
    }
    sets
}

fn set_part((start, end): (u32, u32)) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{start}:{end}")
    }
}

#[async_trait]
impl AccountBackend for ImapBackend {
    async fn folders(&self) -> Result<Vec<Folder>> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let mut stream = session
                .list(Some(""), Some("*"))
                .await
                .map_err(convert_error)?;
            let mut folders = Vec::new();
            while let Some(entry) = stream.next().await {
                let entry = entry.map_err(convert_error)?;

                // Ein Ordner, in dem nichts liegen kann, ist für eine
                // Ordnerliste trotzdem interessant — er trägt Kinder. Einer, den
                // man nicht auswählen kann, darf aber nicht anklickbar sein.
                let selectable = !entry
                    .attributes()
                    .iter()
                    .any(|attribute| matches!(attribute, NameAttribute::NoSelect));
                if !selectable {
                    continue;
                }

                let full_path = entry.name().to_owned();
                let delimiter = entry
                    .delimiter()
                    .and_then(|d| d.chars().next())
                    .unwrap_or('/');
                folders.push(Folder {
                    name: full_path
                        .rsplit(delimiter)
                        .next()
                        .unwrap_or(&full_path)
                        .to_owned(),
                    path: full_path,
                    delimiter,
                    total: 0,
                    unread: 0,
                    role: role_from_attributes(entry.attributes()),
                    uidvalidity: None,
                    highestmodseq: None,
                });
            }

            Ok(folders)
        })
    }

    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let (uids, sync_state) = Self::uids_descending(session, path).await?;
            let uidvalidity = sync_state.uidvalidity;
            // Der Stand gilt nur für die erste Seite: Nur von dort aus beginnt
            // der nächste Abgleich.
            let sync_state = cursor.is_none().then_some(sync_state);
            // Die Marke ist bei IMAP die zuletzt gelieferte UID.
            let begin = match cursor.and_then(|value| value.parse::<u32>().ok()) {
                Some(bound) => uids
                    .iter()
                    .position(|&uid| uid < bound)
                    .unwrap_or(uids.len()),
                None => 0,
            };
            let window: Vec<u32> = uids
                .iter()
                .skip(begin)
                .take(count as usize)
                .copied()
                .collect();

            if window.is_empty() {
                return Ok(Page {
                    headers: Vec::new(),
                    next_cursor: None,
                    uidvalidity,
                    sync_state,
                });
            }

            let set = window
                .iter()
                .map(|uid| uid.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let query = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})");

            let mut stream = session.uid_fetch(set, query).await.map_err(convert_error)?;
            let mut headers = Vec::new();
            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(line) = from_fetch_response(&response) {
                    headers.push(line);
                }
            }

            // Der Server liefert in beliebiger Reihenfolge; die Oberfläche will
            // neueste zuerst.
            //
            // Sortiert wird nach der REIHENFOLGE IM FENSTER, nicht nach der
            // Kennung: Die ist seit der Umstellung auf JMAP eine Zeichenkette,
            // und dort steht „10" vor „9". Das Fenster ist bereits absteigend
            // nach UID gebaut — es ist die richtige Ordnung, und es kostet
            // nichts, sie zu behalten.
            let order: std::collections::HashMap<String, usize> = window
                .iter()
                .enumerate()
                .map(|(index, uid)| (uid.to_string(), index))
                .collect();
            headers.sort_by_key(|line| order.get(&line.id).copied().unwrap_or(usize::MAX));

            let next_cursor = uids.get(begin + window.len()).map(|_| {
                window
                    .last()
                    .copied()
                    .expect("Fenster ist nicht leer")
                    .to_string()
            });

            Ok(Page {
                headers,
                next_cursor,
                uidvalidity,
                sync_state,
            })
        })
    }

    /// Gesucht wird von der neuesten bekannten UID abwärts, in Fenstern, die
    /// sich verdoppeln, bis genug fehlt. `UID SEARCH ALL` nennt bei 100.000
    /// Mails rund 700 KB Zahlen — je Nachholen, auch auf dem Telefon.
    async fn backfill(
        &self,
        path: &str,
        known: &HashSet<String>,
        refetch: &HashSet<String>,
        count: u32,
    ) -> Result<Backfill> {
        let no_response = || ProtocolError::Unreachable("Der Server antwortet nicht".to_owned());
        // Auch das Warten auf die Sitzung zählt: Vielleicht hängt ein anderer
        // Befehl an ihr.
        drop(
            tokio::time::timeout(self.backfill_timeout, self.session())
                .await
                .map_err(|_| no_response())??,
        );
        with_session!(self, RetryPolicy::Retry, |session| {
            let fetch = fetch_missing(session, path, known, refetch, count);
            tokio::time::timeout(self.backfill_timeout, fetch)
                .await
                .unwrap_or_else(|_| Err(no_response()))
        })
    }

    async fn ids(&self, path: &str) -> Result<IdList> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let (mut uids, sync_state) = Self::uids_descending(session, path).await?;
            uids.reverse();
            Ok(id_list(&uids, sync_state.uidvalidity, 1))
        })
    }

    /// Ohne neue Post ist das ein einziges EXAMINE, gleich wie voll der Ordner
    /// ist. Verschieben vergibt eine neue, höhere UID, also reicht die Suche
    /// ab der Marke auch dafür.
    async fn new_ids(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        cursor: &str,
    ) -> Result<Option<IdList>> {
        let Ok(start_at) = cursor.parse::<u32>() else {
            return Ok(None);
        };
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut uids = Vec::new();
            if mailbox.uid_next.is_none_or(|next| next > start_at) {
                uids = find_uids(session, &format!("UID {start_at}:*")).await?;
                // `n:*` nennt die höchste UID auch dann, wenn sie unter n liegt.
                uids.retain(|uid| *uid >= start_at);
                uids.sort_unstable();
            }
            Ok(Some(id_list(&uids, uidvalidity, start_at)))
        })
    }

    async fn headers_of(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        ids: &[String],
    ) -> Result<Option<Vec<Headers>>> {
        let mut uids = ids
            .iter()
            .map(|id| to_uid(id))
            .collect::<Result<Vec<u32>>>()?;
        uids.sort_unstable();
        uids.dedup();
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut headers = Vec::new();
            if !uids.is_empty() {
                headers = fetch_headers(session, &uids).await?;
            }
            if headers.is_empty() && !uids.is_empty() {
                not_rejected(session, &uids).await?;
            }
            Ok(Some(headers))
        })
    }

    async fn raw_message_at(&self, path: &str, location: &Location) -> Result<RawLookup> {
        let uid = to_uid(&location.id)?;
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != location.uidvalidity {
                return Ok(RawLookup::UidValidityChanged);
            }
            let mut stream = session
                .uid_fetch(uid.to_string(), "BODY.PEEK[]")
                .await
                .map_err(convert_error)?;
            let mut raw = None;
            // Bis zum Ende lesen: Danach ist die Verbindung frei für die Frage
            // unten.
            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(raw_data) = response.body() {
                    raw = Some(raw_data.to_vec());
                }
            }
            drop(stream);
            match raw {
                Some(raw) => Ok(RawLookup::Found(raw)),
                None => {
                    not_rejected(session, &[uid]).await?;
                    Ok(RawLookup::Gone)
                }
            }
        })
    }

    /// Fragt nach `BODYSTRUCTURE`, einige hundert Byte je Mail.
    ///
    /// Eine verschachtelte Antwort, die imap-proto nicht versteht (etwa ein
    /// Dateiname mit falschem Maskierungszeichen), bricht den Strom ab, und
    /// die Verbindung ist hin. Was davor kam, gilt; die nächste Mail ist
    /// wahrscheinlich die schuldige und wird allein gefragt. Was auch allein
    /// nicht lesbar ist, gilt als ohne Anhang, bis jemand die Mail öffnet —
    /// sonst kostete sie bei jedem Abgleich eine neue Anmeldung.
    async fn has_attachments(&self, path: &str, ids: &[String]) -> Result<Vec<(String, bool)>> {
        let mut all: Vec<u32> = ids.iter().filter_map(|uid| uid.parse().ok()).collect();
        all.sort_unstable();
        let mut findings: Vec<(String, bool)> = Vec::new();
        let mut aborts = 0;
        let mut stack = vec![all];
        while let Some(uids) = stack.pop() {
            if uids.is_empty() {
                continue;
            }
            let mut fetched: HashMap<u32, Option<bool>> = HashMap::new();
            let mut unreadable = false;
            let result = with_session!(self, RetryPolicy::Retry, |session| {
                fetched.clear();
                let read = read_structures(session, path, &uids, &mut fetched, &mut unreadable);
                tokio::time::timeout(self.backfill_timeout, read)
                    .await
                    .unwrap_or_else(|_| {
                        Err(ProtocolError::Unexpected(
                            "Der Server antwortet nicht auf BODYSTRUCTURE".to_owned(),
                        ))
                    })
            });
            if result.is_ok() {
                // Geantwortet, aber ohne lesbaren Aufbau.
                for finding in fetched.values_mut() {
                    finding.get_or_insert(false);
                }
            }
            fetched.retain(|_, finding| finding.is_some());
            findings.extend(
                fetched
                    .iter()
                    .map(|(uid, finding)| (uid.to_string(), *finding == Some(true))),
            );
            match result {
                Ok(()) => continue,
                Err(error) if !unreadable => return Err(error),
                Err(_) => {}
            }
            let mut rest = uids;
            rest.retain(|uid| !fetched.contains_key(uid));
            if let [uid] = rest[..] {
                tracing::warn!(%path, uid, "Aufbau der Mail nicht lesbar");
                findings.push((uid.to_string(), false));
                continue;
            }
            aborts += 1;
            if aborts == MAX_ABORTS {
                break;
            }
            let tail = rest.split_off(1.min(rest.len()));
            stack.extend([tail, rest]);
        }
        Ok(findings)
    }

    /// Der Änderungsweg für IMAP — ohne QRESYNC, mit CONDSTORE als Abkürzung.
    ///
    /// - **Neu** ist, was ab dem gemerkten UIDNEXT liegt: `UID FETCH n:*`.
    /// - **Flaggen und Verschwundenes** über die bekannten UIDs:
    ///   `UID FETCH <bekannte> (UID FLAGS)`. Was der Server dabei nicht
    ///   zurückgibt, gibt es nicht mehr. Das sind ein paar Byte je Nachricht
    ///   statt der Kopfzeilen.
    /// - **Mit CONDSTORE** und unverändertem HIGHESTMODSEQ hat sich an keiner
    ///   Flagge etwas getan; dann entfällt der Flaggenabruf. Nur wenn die
    ///   Anzahl nicht aufgeht, fragt `UID SEARCH`, was fehlt.
    ///
    /// Bewusst NICHT: `CHANGEDSINCE` und `VANISHED` (QRESYNC). Beides spart
    /// bei grossen Fenstern noch etwas, aber der Testserver kann keines davon,
    /// und ein Weg, der nur gegen fremde Server läuft, ist ein ungeprüfter.
    async fn changes(
        &self,
        path: &str,
        sync_state: &SyncState,
        known: &[String],
    ) -> Result<Option<Changes>> {
        let (Some(old_uidnext), Some(old_count), Some(old_validity)) =
            (sync_state.uidnext, sync_state.count, sync_state.uidvalidity)
        else {
            return Ok(None);
        };
        let mut known_uids: Vec<u32> = known.iter().filter_map(|id| id.parse().ok()).collect();
        known_uids.sort_unstable();
        known_uids.dedup();
        if known_uids.is_empty() {
            return Ok(None);
        }

        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            let now = sync_state_from(&mailbox);
            // Ein anderer Ordner unter demselben Namen: Jede bekannte UID kann
            // auf eine fremde Nachricht zeigen. Das entscheidet der volle Weg,
            // der auch aufräumt.
            if now.uidvalidity != Some(old_validity) {
                return Ok(None);
            }
            let Some(uidnext) = now.uidnext else {
                return Ok(None);
            };

            let mut headers = Vec::new();
            if uidnext > old_uidnext {
                if uidnext - old_uidnext > MAX_NEW {
                    return Ok(None);
                }
                let query = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})");
                let mut stream = session
                    .uid_fetch(format!("{old_uidnext}:*"), query)
                    .await
                    .map_err(convert_error)?;
                while let Some(response) = stream.next().await {
                    let response = response.map_err(convert_error)?;
                    // `n:*` liefert die höchste Nachricht auch dann, wenn sie
                    // UNTER n liegt — so will es RFC 9051 (`*` ist die höchste
                    // UID, und `n:*` ist dasselbe wie `*:n`).
                    if response.uid.is_some_and(|uid| uid >= old_uidnext)
                        && let Some(line) = from_fetch_response(&response)
                    {
                        headers.push(line);
                    }
                }
                drop(stream);
                headers.sort_by_key(|line| std::cmp::Reverse(line.id.parse::<u32>().unwrap_or(0)));
            }

            let sets = uid_sets(&known_uids);
            let modseq_unchanged = matches!(
                (sync_state.highestmodseq, now.highestmodseq),
                (Some(old), Some(new)) if old == new
            );
            let mut flags = Vec::new();
            let mut present: HashSet<u32> = HashSet::new();
            if !modseq_unchanged {
                for set in &sets {
                    let mut stream = session
                        .uid_fetch(set, "(UID FLAGS)")
                        .await
                        .map_err(convert_error)?;
                    while let Some(response) = stream.next().await {
                        let response = response.map_err(convert_error)?;
                        if let Some(uid) = response.uid {
                            present.insert(uid);
                            flags.push((
                                uid.to_string(),
                                response.flags().map(|flag| from_imap_flag(&flag)).collect(),
                            ));
                        }
                    }
                }
            } else if now.count == Some(old_count + headers.len() as u32) {
                present.extend(&known_uids);
            }
            // Weg ist nur, was die Suche nicht findet. Lehnt der Server das
            // FETCH oben ab, kommt schlicht nichts — und ohne diese Frage
            // wäre damit der ganze Ordner „gelöscht".
            if known_uids.iter().any(|uid| !present.contains(uid)) {
                present.clear();
                for set in &sets {
                    present.extend(find_uids(session, &format!("UID {set}")).await?);
                }
            }

            let removed = known_uids
                .iter()
                .filter(|uid| !present.contains(uid))
                .map(u32::to_string)
                .collect();

            Ok(Some(Changes {
                headers,
                flags,
                removed,
                sync_state: now,
            }))
        })
    }

    async fn raw_message(&self, path: &str, id: &str) -> Result<Vec<u8>> {
        with_session!(self, RetryPolicy::Retry, |session| {
            session.examine(path).await.map_err(convert_error)?;
            let mut stream = session
                .uid_fetch(id.to_owned(), "BODY.PEEK[]")
                .await
                .map_err(convert_error)?;

            while let Some(response) = stream.next().await {
                let response = response.map_err(convert_error)?;
                if let Some(raw_data) = response.body() {
                    return Ok(raw_data.to_vec());
                }
            }

            Err(ProtocolError::Unexpected(format!(
                "Nachricht {id} in {path} liefert keinen Inhalt"
            )))
        })
    }

    async fn set_flags(&self, path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()> {
        with_session!(self, RetryPolicy::Retry, |session| {
            // SELECT, nicht EXAMINE: Schreiben braucht einen beschreibbaren
            // Ordner.
            session.select(path).await.map_err(convert_error)?;

            for (ch, flags) in [('+', add), ('-', remove)] {
                if flags.is_empty() {
                    continue;
                }
                let list = flags.iter().map(to_imap_flag).collect::<Vec<_>>().join(" ");
                let mut stream = session
                    .uid_store(id.to_owned(), format!("{ch}FLAGS.SILENT ({list})"))
                    .await
                    .map_err(convert_error)?;
                // Der Strom MUSS geleert werden, sonst bleibt die Antwort des
                // Servers im Puffer und landet als Müll vor der nächsten Antwort.
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
            }

            Ok(())
        })
    }

    async fn move_message(&self, from: &str, id: &str, destination: &str) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            session.select(from).await.map_err(convert_error)?;
            session
                .uid_mv(id.to_owned(), destination)
                .await
                .map_err(convert_error)
        })
    }

    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()> {
        with_session!(self, RetryPolicy::NoRetry, |session| {
            let flag_list = (!flags.is_empty()).then(|| {
                format!(
                    "({})",
                    flags.iter().map(to_imap_flag).collect::<Vec<_>>().join(" ")
                )
            });

            // Das Datum MUSS mit. Ohne es setzt der Server den Zeitpunkt des
            // Einlegens, und eine kopierte Nachricht trägt das Datum des
            // Umzugstags — in einer nach Datum sortierten Liste rutscht sie
            // damit nach oben und wirkt wie neu.
            let date = crate::timestamp::to_imap_date(received_at);

            session
                .append(path, flag_list.as_deref(), Some(&date), raw)
                .await
                .map_err(convert_error)
        })
    }

    /// Je Ordner `EXAMINE` und `UID SEARCH`, dann die Kopfzeilen der
    /// neuesten `anzahl` Treffer. Ohne ESEARCH/MULTISEARCH geht es nicht
    /// anders als Ordner für Ordner; alles auf EINER Verbindung.
    async fn search(&self, paths: &[String], query: &str, count: u32) -> Result<ServerSearch> {
        let parts = search_parts(query);
        if parts.is_empty() || paths.is_empty() {
            return Ok(ServerSearch::default());
        }
        with_session!(self, RetryPolicy::Retry, |session| {
            let mut result = ServerSearch::default();
            for path in paths {
                // Ein NO/BAD liest async-imap bis zur getaggten Schlusszeile:
                // Die Verbindung ist danach sauber, der nächste Ordner kann
                // auf ihr weitermachen.
                let mailbox = match session.examine(path).await {
                    Ok(mailbox) => mailbox,
                    Err(
                        async_imap::error::Error::No(reason)
                        | async_imap::error::Error::Bad(reason),
                    ) => {
                        tracing::info!(%path, %reason, "Ordner lässt sich zum Suchen nicht öffnen");
                        result.rejected.push(path.clone());
                        continue;
                    }
                    Err(error) => return Err(convert_error(error)),
                };
                if session.get_ref().closed {
                    return Err(connection_lost());
                }
                let mut uids = match search_uids(session, &parts).await? {
                    Ok(uids) => uids,
                    Err(reason) => {
                        tracing::info!(%path, %reason, "Ordner lehnt die Suche ab");
                        result.rejected.push(path.clone());
                        continue;
                    }
                };
                uids.sort_unstable_by(|left, right| right.cmp(left));
                uids.truncate(count.max(1) as usize);
                if uids.is_empty() {
                    continue;
                }
                for headers in fetch_headers(session, &uids).await? {
                    result.hits.push(ServerHit {
                        path: path.clone(),
                        headers,
                        uidvalidity: mailbox.uid_validity,
                    });
                }
            }
            Ok(result)
        })
    }

    async fn find_by_message_id(&self, path: &str, message_id: &str) -> Result<Lookup> {
        // Steht in Anführungszeichen im Befehl; was sie verlassen könnte,
        // kommt gar nicht erst hinein. Gefragt ist dann niemand.
        if message_id.is_empty()
            || !message_id
                .chars()
                .all(|ch| ch.is_ascii_graphic() && !matches!(ch, '"' | '\\'))
        {
            return Ok(Lookup::Unclear);
        }
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(path).await.map_err(convert_error)?;
            let found: Vec<u32> = session
                .uid_search(format!("HEADER Message-ID \"{message_id}\""))
                .await
                .map_err(convert_error)?
                .into_iter()
                .collect();
            // HEADER sucht einen Teil: „xa1@rustymail" träfe auch, wer
            // „a1@rustymail" sucht. Was danach gelöscht oder verschoben
            // wird, muss genau diese sein.
            let mut matches_found = if found.is_empty() {
                Vec::new()
            } else {
                exact_matches(session, uid_set(&found), message_id).await?
            };
            // Stalwart durchsucht die Kopfzeile Message-ID nicht, solange
            // dort niemand das Indizieren der Kopfzeilen einschaltet: Die
            // Suche ist immer leer (#1964, gemessen am 21.12.2026, auch
            // gegen mail.peppermint-digital.com). Ein Nein der Suche heisst
            // also nichts; dann vergleichen wir selbst. Ein leeres Ergebnis
            // ist danach nur sicher, wenn der ganze Ordner durchgesehen ist.
            let mut whole = true;
            if matches_found.is_empty() {
                (matches_found, whole) =
                    compare_locally(session, mailbox.exists, message_id).await?;
            }
            matches_found.sort_unstable();
            let locations = matches_found
                .into_iter()
                .map(|uid| Location {
                    id: uid.to_string(),
                    uidvalidity: mailbox.uid_validity,
                })
                .collect::<Vec<_>>();
            Ok(if locations.is_empty() && !whole {
                Lookup::Unclear
            } else {
                Lookup::from_locations(locations)
            })
        })
    }

    async fn delete_permanently(&self, path: &str, location: &Location) -> Result<bool> {
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.select(path).await.map_err(convert_error)?;
            if mailbox.uid_validity != location.uidvalidity {
                return Ok(false);
            }
            let uid = &location.id;
            let capabilities = session.capabilities().await.map_err(convert_error)?;
            // Bei Gmail ist ein Ordner ein Label: EXPUNGE in „Entwürfe"
            // nimmt nur das Label weg, und die Fassung bleibt (bei der
            // Vorgabe „archivieren") in „Alle Nachrichten" liegen. Endgültig
            // löscht Gmail nur, was im Papierkorb gelöscht wird.
            if capabilities.has_str("X-GM-EXT-1")
                && let Some(trash) = find_trash(session).await?
                && trash != path
            {
                let move_message = capabilities.has_str("MOVE");
                gmail_delete_via_trash(session, uid, &trash, move_message).await?;
                return Ok(true);
            }
            {
                let mut stream = session
                    .uid_store(uid, "+FLAGS.SILENT (\\Deleted)")
                    .await
                    .map_err(convert_error)?;
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
            }
            if capabilities.has_str("UIDPLUS") {
                let stream = session.uid_expunge(uid).await.map_err(convert_error)?;
                let mut stream = std::pin::pin!(stream);
                while let Some(response) = stream.next().await {
                    response.map_err(convert_error)?;
                }
                return Ok(true);
            }
            // Ohne UIDPLUS gibt es nur das nackte EXPUNGE, und das räumt
            // ALLES weg, was im Ordner als gelöscht markiert ist — auch, was
            // ein anderes Programm gerade nur vorgemerkt hat. Also nie; die
            // Fassung bleibt markiert liegen, bis jemand den Ordner leert.
            // Die Entwurfsliste übergeht Markierte.
            Ok(true)
        })
    }

    async fn create_drafts_folder(&self) -> Result<String> {
        with_session!(self, RetryPolicy::Retry, |session| {
            // „Drafts", nicht „Entwürfe": Den Namen erkennt jedes Programm
            // auch ohne SPECIAL-USE, und er braucht kein modifiziertes UTF-7.
            match session.create("Drafts").await {
                Ok(()) => Ok("Drafts".to_owned()),
                // Manche Server (Courier, ältere Cyrus) erlauben Ordner nur
                // unterhalb des Eingangs.
                Err(async_imap::error::Error::No(_)) => {
                    session
                        .create("INBOX.Drafts")
                        .await
                        .map_err(convert_error)?;
                    Ok("INBOX.Drafts".to_owned())
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn create_sent_folder(&self) -> Result<String> {
        // „Sent" aus demselben Grund wie „Drafts" oben.
        with_session!(self, RetryPolicy::Retry, |session| {
            match session.create("Sent").await {
                Ok(()) => Ok("Sent".to_owned()),
                Err(async_imap::error::Error::No(_)) => {
                    session.create("INBOX.Sent").await.map_err(convert_error)?;
                    Ok("INBOX.Sent".to_owned())
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn supports_own_keywords(&self, path: &str) -> Result<bool> {
        let path = path.to_owned();
        with_session!(self, RetryPolicy::Retry, |session| {
            let mailbox = session.examine(&path).await.map_err(convert_error)?;
            Ok(mailbox
                .permanent_flags
                .iter()
                .any(|flag| matches!(flag, async_imap::types::Flag::MayCreate)))
        })
    }

    async fn ensure_folder(&self, name: &str) -> Result<String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(ProtocolError::Unexpected(format!(
                "Ordnername „{name}“ nicht erlaubt"
            )));
        }
        let name = name.to_owned();
        with_session!(self, RetryPolicy::Retry, |session| {
            // Gibt es ihn schon, ist er da — egal unter welchem der beiden
            // Pfade. Erst nachsehen, dann anlegen: Ein NO auf CREATE sagt
            // nicht, ob der Ordner schon existiert oder verboten ist.
            let mut present = Vec::new();
            {
                let mut stream = session
                    .list(Some(""), Some("*"))
                    .await
                    .map_err(convert_error)?;
                while let Some(entry) = stream.next().await {
                    present.push(entry.map_err(convert_error)?.name().to_owned());
                }
            }
            let under_inbox = format!("INBOX.{name}");
            if present.contains(&name) {
                return Ok(name.clone());
            }
            if present.contains(&under_inbox) {
                return Ok(under_inbox);
            }
            match session.create(&name).await {
                Ok(()) => Ok(name.clone()),
                // Wie beim Entwürfe-Ordner: manche Server erlauben Ordner nur
                // unterhalb des Eingangs.
                Err(async_imap::error::Error::No(_)) => {
                    session.create(&under_inbox).await.map_err(convert_error)?;
                    Ok(under_inbox)
                }
                Err(error) => Err(convert_error(error)),
            }
        })
    }

    async fn account_metadata(&self, key: &str) -> Result<AccountMetadata> {
        with_session!(self, RetryPolicy::Retry, |session| {
            metadata::read(session, key).await
        })
    }

    async fn set_account_metadata(&self, key: &str, value: Option<&str>) -> Result<bool> {
        with_session!(self, RetryPolicy::Retry, |session| {
            metadata::write(session, key, value).await
        })
    }

    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()> {
        let mut client = self.outbox().await?;

        client
            .send(mail_send::smtp::message::Message::new(
                sender.to_owned(),
                recipients.to_vec(),
                raw.to_vec(),
            ))
            .await
            .map_err(convert_smtp_error)?;

        Ok(())
    }

    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn Notifier>>> {
        Ok(self
            .imap_notifier(path)
            .await?
            .map(|notifier| Box::new(notifier) as Box<dyn Notifier>))
    }

    async fn check_connection(&self) -> Result<()> {
        self.folders().await?;
        // `connect` meldet sich an (EHLO, AUTH) — gesendet wird nichts.
        let client = self.outbox().await?;
        if let Err(error) = client.quit().await {
            tracing::debug!(%error, "QUIT nach der Prüfung abgelehnt");
        }
        Ok(())
    }
}

/// Die Rolle eines Ordners aus den SPECIAL-USE-Merkmalen (RFC 6154) — nicht
/// aus dem Namen. Ein Ordner „Archiv" kann ein gewöhnlicher sein, und
/// „[Gmail]/All Mail" ist keiner, obwohl er wie einer klingt.
///
/// **Die typisierten Varianten zuerst.** `imap-proto` übersetzt `\Sent`,
/// `\Drafts`, `\Trash`, `\Junk`, `\Archive`, `\All` und `\Flagged` in
/// eigene Aufzählungswerte — sie landen NICHT in `Extension`. Wer nur dort
/// nachsieht, wirft jede Rolle stillschweigend weg und merkt es nicht:
/// Ein Server ohne SPECIAL-USE (GreenMail etwa) verhält sich genauso.
/// Gefunden am 12.11.2026 gegen den echten Stalwart, der alle vier schickt.
/// Der Ordner mit SPECIAL-USE `\Trash` — bei Gmail je nach Sprache
/// „[Gmail]/Trash", „[Gmail]/Papierkorb" … Der Name verrät es nicht.
async fn find_trash(session: &mut ServerSession) -> Result<Option<String>> {
    let mut stream = session
        .list(Some(""), Some("*"))
        .await
        .map_err(convert_error)?;
    let mut found = None;
    while let Some(entry) = stream.next().await {
        let entry = entry.map_err(convert_error)?;
        if found.is_none()
            && entry
                .attributes()
                .iter()
                .any(|attribute| matches!(attribute, NameAttribute::Trash))
        {
            found = Some(entry.name().to_owned());
        }
    }
    Ok(found)
}

/// Löscht eine Nachricht bei Gmail so, dass sie auch aus „Alle
/// Nachrichten" verschwindet: in den Papierkorb verschieben, dort löschen.
/// Der gewählte Ordner ist der, in dem `uid` liegt.
///
/// Quellen (Google for Developers): Die IMAP-Einstellungen eines
/// Gmail-Kontos kennen für „als gelöscht markiert und aus dem letzten
/// sichtbaren Ordner entfernt" nur `archive`, `trash` und `deleteForever`
/// (`expungeBehavior`), dazu `autoExpunge`
/// (developers.google.com/workspace/gmail/api/reference/rest/v1/ImapSettings).
/// Wie das Konto eingestellt ist, sieht IMAP nicht — der Weg über den
/// Papierkorb gilt für jede Einstellung. Im Papierkorb wird die Nachricht
/// über X-GM-MSGID wiedergefunden, die sich beim Verschieben nicht ändert
/// (developers.google.com/workspace/gmail/imap/imap-extensions).
///
/// Wichtig ist die Reihenfolge: Erst `\Deleted` im Entwürfe-Ordner zu
/// setzen hiesse bei Gmails „Auto-Expunge" (Vorgabe), dass die Nachricht
/// sofort nur noch archiviert ist — und nicht mehr im Ordner liegt, aus dem
/// sie verschoben werden sollte.
async fn gmail_delete_via_trash(
    session: &mut ServerSession,
    uid: &str,
    trash: &str,
    move_message: bool,
) -> Result<()> {
    let mut id = None;
    {
        let stream = session
            .uid_fetch(uid, "(UID X-GM-MSGID)")
            .await
            .map_err(convert_error)?;
        let mut stream = std::pin::pin!(stream);
        while let Some(response) = stream.next().await {
            let response = response.map_err(convert_error)?;
            if let Some(gm_id) = response.gmail_msg_id() {
                id = Some(*gm_id);
            }
        }
    }
    // Liegt nicht mehr da: schon gelöscht, auf welchem Weg auch immer.
    let Some(id) = id else {
        return Ok(());
    };

    if move_message {
        session.uid_mv(uid, trash).await.map_err(convert_error)?;
    } else {
        // Ohne MOVE: kopieren und hier wegnehmen. Bei Gmail entfernt das
        // nur das Label „Entwürfe" — die Kopie im Papierkorb trägt sie.
        session.uid_copy(uid, trash).await.map_err(convert_error)?;
        mark_and_expunge(session, uid).await?;
    }

    session.select(trash).await.map_err(convert_error)?;
    let matches_found = session
        .uid_search(format!("X-GM-MSGID {id}"))
        .await
        .map_err(convert_error)?;
    let mut matches_found: Vec<u32> = matches_found.into_iter().collect();
    matches_found.sort_unstable();
    if matches_found.is_empty() {
        return Ok(());
    }
    let set = matches_found
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    mark_and_expunge(session, &set).await
}

/// `\Deleted` setzen und genau diese UIDs entfernen (UID EXPUNGE, UIDPLUS —
/// Gmail kann das).
async fn mark_and_expunge(session: &mut ServerSession, set: &str) -> Result<()> {
    {
        let mut stream = session
            .uid_store(set, "+FLAGS.SILENT (\\Deleted)")
            .await
            .map_err(convert_error)?;
        while let Some(response) = stream.next().await {
            response.map_err(convert_error)?;
        }
    }
    let stream = session.uid_expunge(set).await.map_err(convert_error)?;
    let mut stream = std::pin::pin!(stream);
    while let Some(response) = stream.next().await {
        response.map_err(convert_error)?;
    }
    Ok(())
}

fn role_from_attributes(attributes: &[NameAttribute<'_>]) -> Option<String> {
    attributes.iter().find_map(|attribute| {
        let role = match attribute {
            NameAttribute::Sent => "sent",
            NameAttribute::Drafts => "drafts",
            NameAttribute::Trash => "trash",
            NameAttribute::Junk => "junk",
            NameAttribute::Archive => "archive",
            NameAttribute::All => "all",
            NameAttribute::Flagged => "flagged",
            // Für Server, die eigene Merkmale schicken. Hier steht der
            // Gegenschrägstrich noch davor.
            NameAttribute::Extension(value) => {
                let value = value.trim_start_matches('\\').to_ascii_lowercase();
                return matches!(
                    value.as_str(),
                    "sent" | "drafts" | "trash" | "junk" | "archive" | "all" | "flagged"
                )
                .then_some(value);
            }
            _ => return None,
        };
        Some(role.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sender_has_name_and_address() {
        let read_from = |from: &str| {
            let raw = format!("From: {from}\r\nSubject: x\r\n\r\n");
            sender(
                &MessageParser::default()
                    .parse_headers(raw.as_bytes())
                    .expect("Kopf"),
            )
        };
        let want = |name: Option<&str>| (name.map(str::to_owned), "a@b.de".to_owned());
        assert_eq!(
            read_from("\"Sommer, Lena\" <a@b.de>"),
            want(Some("Sommer, Lena"))
        );
        assert_eq!(
            read_from("=?utf-8?q?=C3=96zlem_=C3=9Cnal?= <a@b.de>"),
            want(Some("Özlem Ünal"))
        );
        assert_eq!(read_from("a@b.de"), want(None));
        assert_eq!(read_from("\" \" <a@b.de>"), want(None));
    }

    #[test]
    fn recipients_come_with_names_even_from_groups() {
        let raw = "To: =?utf-8?q?=C3=96zlem_=C3=9Cnal?= <o@b.de>, a@b.de\r\n\
                   Cc: Team: \"Muster, Max\" <m@b.de>, e@b.de;\r\n\r\n";
        let header = MessageParser::default()
            .parse_headers(raw.as_bytes())
            .expect("Kopf");
        let want = |name: Option<&str>, address: &str| Address {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        };
        assert_eq!(
            addresses(header.to()),
            [want(Some("Özlem Ünal"), "o@b.de"), want(None, "a@b.de")]
        );
        assert_eq!(
            addresses(header.cc()),
            [want(Some("Muster, Max"), "m@b.de"), want(None, "e@b.de")]
        );
        assert_eq!(addresses(None), []);
    }

    #[test]
    fn uid_sets_become_ranges() {
        assert_eq!(uid_set(&[1, 2, 3, 5, 7, 8]), "1:3,5,7:8");
        assert_eq!(uid_set(&[42]), "42");
        assert_eq!(uid_set(&[]), "");
    }

    #[test]
    fn long_uid_sets_are_split_over_several_commands() {
        assert_eq!(uid_sets(&[]), Vec::<String>::new());
        assert_eq!(uid_sets(&[3, 4, 5, 9]), ["3:5,9"]);
        // Jede zweite UID fehlt: nichts lässt sich zusammenfassen.
        let uids: Vec<u32> = (0..10_000).map(|n| 100_000 + 2 * n).collect();
        let sets = uid_sets(&uids);
        assert!(sets.len() > 1);
        assert!(sets.iter().all(|set| set.len() <= 7_500));
        let roundtrip: Vec<u32> = sets
            .iter()
            .flat_map(|set| set.split(','))
            .map(|uid| uid.parse().unwrap())
            .collect();
        assert_eq!(roundtrip, uids);
    }

    #[test]
    fn the_typed_attributes_are_recognised() {
        // Genau der Fall, der still ausfiel: imap-proto liefert `\Sent` als
        // eigene Variante, nicht als Extension.
        assert_eq!(
            role_from_attributes(&[NameAttribute::Sent]).as_deref(),
            Some("sent")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Trash]).as_deref(),
            Some("trash")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Drafts]).as_deref(),
            Some("drafts")
        );
        assert_eq!(
            role_from_attributes(&[NameAttribute::Junk]).as_deref(),
            Some("junk")
        );
    }

    #[test]
    fn unknown_attributes_via_the_extension() {
        assert_eq!(
            role_from_attributes(&[NameAttribute::Extension("\\Archive".into())]).as_deref(),
            Some("archive")
        );
    }

    #[test]
    fn ordinary_attributes_give_no_role() {
        assert_eq!(
            role_from_attributes(&[NameAttribute::NoInferiors, NameAttribute::Unmarked]),
            None
        );
        assert_eq!(role_from_attributes(&[]), None);
    }
}

fn to_imap_flag(flag: &Flag) -> String {
    match flag {
        Flag::Seen => "\\Seen".to_owned(),
        Flag::Flagged => "\\Flagged".to_owned(),
        Flag::Answered => "\\Answered".to_owned(),
        Flag::Draft => "\\Draft".to_owned(),
        Flag::Deleted => "\\Deleted".to_owned(),
        // $Forwarded ist ein Schlüsselwort, kein Systemflag — ohne
        // Gegenschrägstrich.
        Flag::Forwarded => "$Forwarded".to_owned(),
        Flag::Keyword(name) => name.clone(),
    }
}

fn from_imap_flag(flag: &async_imap::types::Flag<'_>) -> Flag {
    use async_imap::types::Flag as ImapFlag;
    match flag {
        ImapFlag::Seen => Flag::Seen,
        ImapFlag::Flagged => Flag::Flagged,
        ImapFlag::Answered => Flag::Answered,
        ImapFlag::Draft => Flag::Draft,
        ImapFlag::Deleted => Flag::Deleted,
        ImapFlag::Custom(name) if name.eq_ignore_ascii_case("$forwarded") => Flag::Forwarded,
        ImapFlag::Custom(name) => Flag::Keyword(name.to_string()),
        other_value => Flag::Keyword(format!("{other_value:?}")),
    }
}

/// Anzeigename und Adresse des ersten Absenders.
fn sender(header: &mail_parser::Message<'_>) -> (Option<String>, String) {
    let first = header.from().and_then(|list| list.first());
    let name = first
        .and_then(|person| person.name())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let address = first
        .and_then(|person| person.address())
        .unwrap_or_default();
    (name, address.to_owned())
}

/// Alle mit Adresse. `mailboxes()` löst Gruppen auf („Team: a@x, b@x;“).
fn addresses(list: Option<mail_parser::AddressList<'_>>) -> Vec<Address> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|person| {
            Some(Address {
                name: person
                    .name()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                address: person.address()?.to_owned(),
            })
        })
        .collect()
}

fn from_fetch_response(response: &async_imap::types::Fetch) -> Option<Headers> {
    let uid = response.uid?;
    let id = uid.to_string();
    let raw_header = response.header().unwrap_or_default();

    // Geparst wird mit `mail-parser`, nicht mit ENVELOPE: Betreffzeilen
    // kommen als `=?UTF-8?B?…?=` und in Zeichensätzen, die vor 1998 Mode
    // waren. Das einmal richtig zu machen ist eine Bibliothek wert.
    let parsed = MessageParser::default().parse_headers(raw_header);

    let (subject, (from_name, from), sent_at, message_id, in_reply_to, references) = match &parsed {
        Some(header) => (
            header.subject().unwrap_or_default().to_owned(),
            sender(header),
            header.date().map(|date| date.to_timestamp() * 1000),
            header.message_id().map(str::to_owned),
            header
                .in_reply_to()
                .and_then(|list| list.first().map(|value| value.to_string())),
            header
                .references()
                .map(|list| list.iter().map(|value| value.to_string()).collect())
                .unwrap_or_default(),
        ),
        None => (
            String::new(),
            (None, String::new()),
            None,
            None,
            None,
            Vec::new(),
        ),
    };

    Some(Headers {
        id,
        message_id,
        in_reply_to,
        references,
        subject,
        from_name,
        from,
        to: addresses(parsed.as_ref().and_then(|header| header.to())),
        cc: addresses(parsed.as_ref().and_then(|header| header.cc())),
        // Ohne Date-Kopfzeile das Empfangsdatum des Servers nehmen. Eine
        // Nachricht ohne beides gibt es nicht; eine ohne Date schon.
        sent_at: sent_at
            .or_else(|| response.internal_date().map(|date| date.timestamp_millis()))
            .unwrap_or(0),
        size: response.size.unwrap_or(0),
        flags: response.flags().map(|flag| from_imap_flag(&flag)).collect(),
    })
}

fn convert_smtp_error(error: mail_send::Error) -> ProtocolError {
    use mail_send::Error;
    match error {
        Error::Io(inner) => ProtocolError::Unreachable(inner.to_string()),
        Error::AuthenticationFailed(inner) => ProtocolError::LoginRejected(inner.to_string()),
        Error::UnexpectedReply(response) => ProtocolError::Unexpected(format!("{response:?}")),
        other_value => ProtocolError::Unreachable(other_value.to_string()),
    }
}

/// Ein Stück eines Suchbefehls: Text, der so in der Zeile steht, oder ein
/// Literal (RFC 3501 §4.3), dessen Bytes erst nach der Aufforderung des
/// Servers folgen dürfen.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SearchPart {
    Text(String),
    Literal(String),
}

/// Höchstens so viele Wörter gehen zum Server — wie bei der lokalen Suche.
const MAX_SEARCH_TERMS: usize = 8;

/// Die Suchschlüssel für `UID SEARCH`: je Wort ein `TEXT` (Kopf und Text der
/// Nachricht, Teilzeichenkette), alle müssen passen.
///
/// Die Wörter bleiben, wie sie getippt sind — keine Faltung, keine
/// Kleinschreibung: Der Server vergleicht selbst (meist ohne Rücksicht auf
/// Gross/klein, aber nur bei ASCII). Reines ASCII geht als Zeichenkette in
/// Anführungszeichen; alles andere als Literal, denn eine Zeichenkette in
/// Anführungszeichen darf nur 7-Bit-Zeichen tragen. Dann gehört
/// `CHARSET UTF-8` davor — und nur dann, weil manche Server den Zusatz
/// ablehnen, wo er nicht nötig wäre.
fn search_parts(query: &str) -> Vec<SearchPart> {
    let mut words: Vec<String> = Vec::new();
    for word in query.split_whitespace() {
        let word: String = word.chars().filter(|ch| !ch.is_control()).collect();
        if word.is_empty() || words.contains(&word) {
            continue;
        }
        words.push(word);
        if words.len() == MAX_SEARCH_TERMS {
            break;
        }
    }
    if words.is_empty() {
        return Vec::new();
    }

    let mut parts = Vec::new();
    let mut line = String::new();
    if words.iter().any(|word| !word.is_ascii()) {
        line.push_str("CHARSET UTF-8 ");
    }
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            line.push(' ');
        }
        line.push_str("TEXT ");
        if word.is_ascii() {
            line.push('"');
            for ch in word.chars() {
                if matches!(ch, '"' | '\\') {
                    line.push('\\');
                }
                line.push(ch);
            }
            line.push('"');
        } else {
            parts.push(SearchPart::Text(std::mem::take(&mut line)));
            parts.push(SearchPart::Literal(word.clone()));
        }
    }
    if !line.is_empty() {
        parts.push(SearchPart::Text(line));
    }
    parts
}

/// Die Zeilen, wie sie über die Leitung gehen: Jede Zeile ausser der
/// letzten endet mit der Längenangabe `{n}` des Literals, das die nächste
/// Zeile anfängt.
fn search_lines(parts: &[SearchPart]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::from("UID SEARCH ");
    for part in parts {
        match part {
            SearchPart::Text(text) => line.push_str(text),
            SearchPart::Literal(word) => {
                line.push_str(&format!("{{{}}}", word.len()));
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            }
        }
    }
    lines.push(line);
    lines
}

/// `UID SEARCH` mit Literalen, von Hand geführt: async-imap schickt einen
/// Befehl als eine Zeile und kennt keine Literale darin. Nach jeder Zeile,
/// die mit `{n}` endet, wartet der Client auf die Aufforderung `+` — ohne
/// die Erweiterung LITERAL+ darf er die Bytes vorher nicht schicken.
///
/// Aussen ein Verbindungsfehler; innen `Err(grund)`, wenn der Server den
/// Befehl abgelehnt hat (`NO`/`BAD`, etwa `BADCHARSET`). Danach ist die
/// Verbindung sauber: Gelesen wird bis zur eigenen Schlusszeile.
async fn search_uids(
    session: &mut ServerSession,
    parts: &[SearchPart],
) -> Result<std::result::Result<Vec<u32>, String>> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};

    let lines = search_lines(parts);
    let mut lines = lines.iter();
    let first_entry = lines.next().expect("mindestens eine Zeile");
    let cursor = session
        .run_command(first_entry)
        .await
        .map_err(convert_error)?;
    let mut uids = Vec::new();

    for line in lines {
        // Auf die Aufforderung warten. Statt ihrer kann schon die
        // Schlusszeile kommen: Dann hat der Server abgelehnt, bevor er das
        // Literal sehen wollte.
        loop {
            let response = session
                .read_response()
                .await
                .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
                .ok_or_else(connection_lost)?;
            match response.parsed() {
                Response::Continue(_) => break,
                Response::Done {
                    tag,
                    status,
                    outcome,
                } if *tag == cursor => {
                    let reason = outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned();
                    return Ok(Err(match status {
                        Status::Ok => "Literal nicht angenommen".to_owned(),
                        _ => reason,
                    }));
                }
                _ => {}
            }
        }
        session
            .run_command_untagged(line)
            .await
            .map_err(convert_error)?;
    }

    loop {
        let response = session
            .read_response()
            .await
            .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
            .ok_or_else(connection_lost)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(found)) => uids.extend(found),
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == cursor => {
                return Ok(match status {
                    Status::Ok => Ok(uids),
                    _ => Err(outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned()),
                });
            }
            // EXISTS, FLAGS und anderes, das der Server nebenher meldet.
            _ => {}
        }
    }
}

/// Siehe `fehlende`, auf einer offenen Sitzung.
async fn fetch_missing(
    session: &mut ServerSession,
    path: &str,
    known: &HashSet<String>,
    refetch: &HashSet<String>,
    count: u32,
) -> Result<Backfill> {
    let newest = known.iter().filter_map(|id| id.parse::<u32>().ok()).max();
    let mailbox = session.examine(path).await.map_err(convert_error)?;
    let uidvalidity = mailbox.uid_validity;
    let mut uids: Vec<u32> = Vec::new();
    let mut until = newest.unwrap_or(0);
    let mut width = known.len() as u32 + 2 * count;
    let (mut missing, mut complete) = (Vec::new(), true);
    while until > 0 {
        let start_at = until.saturating_sub(width).max(1);
        let mut window = find_uids(session, &format!("UID {start_at}:{until}")).await?;
        window.sort_unstable_by(|left, right| right.cmp(left));
        uids.extend(window);
        (missing, complete) = missing_ids(uids.iter().map(u32::to_string), known, refetch, count);
        if !complete {
            break;
        }
        until = start_at - 1;
        width = width.saturating_mul(2);
    }

    let mut fetch: Vec<u32> = missing.iter().filter_map(|uid| uid.parse().ok()).collect();
    fetch.sort_unstable();
    let mut headers = match fetch.as_slice() {
        [] => Vec::new(),
        uids => fetch_headers(session, uids).await?,
    };
    // Ein abgelehntes FETCH sieht aus wie ein leeres.
    if headers.is_empty() && !fetch.is_empty() {
        return Err(ProtocolError::Unexpected(
            "Der Server gibt die Kopfzeilen nicht heraus".to_owned(),
        ));
    }
    complete &= headers.len() == fetch.len();
    headers.sort_by_key(|line| std::cmp::Reverse(line.id.parse::<u32>().unwrap_or(0)));
    Ok(Backfill {
        headers,
        complete,
        uidvalidity,
    })
}

/// `uids` aufsteigend; `ab`: die bisherige Marke, sie geht nie zurück.
fn id_list(uids: &[u32], uidvalidity: Option<u32>, start_at: u32) -> IdList {
    let after_last = uids.last().map_or(start_at, |uid| uid.saturating_add(1));
    IdList {
        ids: uids.iter().map(u32::to_string).collect(),
        uidvalidity,
        cursor: Some(after_last.max(start_at).to_string()),
    }
}

fn to_uid(id: &str) -> Result<u32> {
    id.parse()
        .map_err(|_| ProtocolError::Unexpected(format!("{id} ist keine UID")))
}

/// Ein FETCH brachte nichts. Ein abgelehntes sieht bei async-imap genauso aus
/// wie eines auf Gelöschtes; die Suche kennt den Unterschied.
async fn not_rejected(session: &mut ServerSession, uids: &[u32]) -> Result<()> {
    for set in uid_sets(uids) {
        if !find_uids(session, &format!("UID {set}")).await?.is_empty() {
            return Err(ProtocolError::Unexpected(
                "Der Server gibt vorhandene Nachrichten nicht heraus".to_owned(),
            ));
        }
    }
    Ok(())
}

/// `UID SEARCH` mit festen Schlüsseln. `uid_search` aus async-imap gibt für
/// ein `NO` eine leere Menge zurück — „der Ordner ist leer" statt „der
/// Server mag gerade nicht".
async fn find_uids(session: &mut ServerSession, key: &str) -> Result<Vec<u32>> {
    search_uids(session, &[SearchPart::Text(key.to_owned())])
        .await?
        .map_err(|reason| ProtocolError::Unexpected(format!("Suche abgelehnt: {reason}")))
}

/// So viele der neuesten Nachrichten sieht `selbst_vergleichen` an, je
/// Abruf `SEITE`. Mehr kostet je Fund ein paar hundert Kilobyte und Sekunden.
/// Was wir suchen, ist fast immer eben erst abgelegt worden: ein Entwurf,
/// eine Kopie in „Gesendet".
const MAX_LOCAL_COMPARE: u32 = 5_000;
const LOCAL_COMPARE_PAGE: u32 = 500;

/// Die UIDs der Nachrichten im geöffneten Ordner, deren Message-ID genau
/// `message_id` ist, gesucht unter den neuesten `SELBST_VERGLEICHEN_HOECHSTENS`.
/// Geholt wird nur die eine Kopfzeile, von der neuesten Seite an abwärts.
///
/// Genau heisst: dieselbe Kennung, nicht ein Teil davon. Der zweite Wert
/// sagt, ob der ganze Ordner durchgesehen ist. Liegt die Nachricht weiter
/// hinten, ist die Liste leer und er `false`: unklar, nie „eine andere".
async fn compare_locally(
    session: &mut ServerSession,
    count: u32,
    message_id: &str,
) -> Result<(Vec<u32>, bool)> {
    let lower_bound = count.saturating_sub(MAX_LOCAL_COMPARE).saturating_add(1);
    let mut matches_found = Vec::new();
    let mut end = count;
    while end >= lower_bound && end > 0 {
        let start = end.saturating_sub(LOCAL_COMPARE_PAGE - 1).max(lower_bound);
        let stream = session
            .fetch(format!("{start}:{end}"), MESSAGE_ID_FETCH)
            .await
            .map_err(convert_error)?;
        matches_found.extend(with_message_id(stream, message_id).await?);
        end = start - 1;
    }
    Ok((matches_found, lower_bound <= 1))
}

const MESSAGE_ID_FETCH: &str = "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])";

/// Von den UIDs `menge` die, deren Message-ID genau `message_id` ist.
async fn exact_matches(
    session: &mut ServerSession,
    set: String,
    message_id: &str,
) -> Result<Vec<u32>> {
    let stream = session
        .uid_fetch(set, MESSAGE_ID_FETCH)
        .await
        .map_err(convert_error)?;
    with_message_id(stream, message_id).await
}

/// Die UIDs der Antworten auf `MESSAGE_ID_ABRUF`, deren Message-ID genau
/// `message_id` ist (mit oder ohne spitze Klammern gesucht).
async fn with_message_id(
    stream: impl futures::Stream<Item = async_imap::error::Result<async_imap::types::Fetch>>,
    message_id: &str,
) -> Result<Vec<u32>> {
    let wanted = message_id.trim_start_matches('<').trim_end_matches('>');
    let mut stream = std::pin::pin!(stream);
    let mut matches_found = Vec::new();
    while let Some(response) = stream.next().await {
        let response = response.map_err(convert_error)?;
        let Some(uid) = response.uid else { continue };
        let same = MessageParser::default()
            .parse_headers(response.header().unwrap_or_default())
            .is_some_and(|header| header.message_id() == Some(wanted));
        if same {
            matches_found.push(uid);
        }
    }
    Ok(matches_found)
}

/// Die Kopfzeilen bestimmter UIDs des geöffneten Ordners.
async fn fetch_headers(session: &mut ServerSession, uids: &[u32]) -> Result<Vec<Headers>> {
    let set = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut stream = session
        .uid_fetch(
            set,
            format!("(UID FLAGS INTERNALDATE RFC822.SIZE {HEADER_FIELDS})"),
        )
        .await
        .map_err(convert_error)?;
    let mut headers = Vec::new();
    while let Some(response) = stream.next().await {
        let response = response.map_err(convert_error)?;
        if let Some(line) = from_fetch_response(&response) {
            headers.push(line);
        }
    }
    Ok(headers)
}

/// Siehe `mit_anhang`, auf einer offenen Sitzung. `unlesbar`: Der Fehler ist
/// eine Antwort, die imap-proto nicht versteht.
async fn read_structures(
    session: &mut ServerSession,
    path: &str,
    uids: &[u32],
    fetched: &mut HashMap<u32, Option<bool>>,
    unreadable: &mut bool,
) -> Result<()> {
    session.examine(path).await.map_err(convert_error)?;
    for set in uid_sets(uids) {
        let mut stream = session
            .uid_fetch(set, "(UID BODYSTRUCTURE)")
            .await
            .map_err(convert_error)?;
        while let Some(response) = stream.next().await {
            let response = match response {
                Ok(response) => response,
                Err(async_imap::error::Error::Io(inner))
                    if inner.to_string().contains("during parsing of") =>
                {
                    *unreadable = true;
                    // Ohne den Wortlaut: Darin steht die Antwort, also Post.
                    return Err(ProtocolError::Unexpected(
                        "BODYSTRUCTURE nicht lesbar".to_owned(),
                    ));
                }
                Err(error) => return Err(convert_error(error)),
            };
            let Some(uid) = response.uid else { continue };
            // Zwischendurch kann der Server geänderte Flaggen melden, ohne
            // den Aufbau: Das ist noch kein Befund.
            let finding = fetched.entry(uid).or_default();
            if let Some(structure) = response.bodystructure() {
                *finding = Some(attachment::in_bodystructure(structure));
            }
        }
    }
    Ok(())
}

fn convert_error(error: async_imap::error::Error) -> ProtocolError {
    use async_imap::error::Error;
    match error {
        Error::Io(inner) => ProtocolError::Unreachable(inner.to_string()),
        Error::ConnectionLost => ProtocolError::Unreachable("Verbindung abgebrochen".to_owned()),
        Error::No(text) | Error::Bad(text) => ProtocolError::Unexpected(format!("{text:?}")),
        other_value => ProtocolError::Unexpected(other_value.to_string()),
    }
}
