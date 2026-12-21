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

use crate::anhang;
use crate::sasl::XOauth2;
use crate::tls::{self, Vertrauen};
use crate::{
    Aenderungen, Anmeldeart, Anschrift, Ergebnis, Flagge, Fundlage, Fundort, Kennungsliste, Klingel, Kontobackend,
    Kontonotiz, Kopfzeilen, Meldung, Nachschub, Ordner, Protokollfehler, Rohfund, Seite, Serverfund, Serversuche,
    Stand, Tokenquelle, Verschluesselung,
    Zugang, was_fehlt,
};

mod metadaten;

type Strom = Wache<Compat<tokio_rustls::client::TlsStream<TcpStream>>>;
type Sitzung = Session<Strom>;
type Postausgang = mail_send::SmtpClient<tokio_rustls::client::TlsStream<TcpStream>>;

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
struct Wache<S> {
    innen: S,
    zu: bool,
    /// Nur für Tests: tut so, als hätte der Server aufgelegt — Lesen liefert
    /// das Ende, Schreiben verschwindet. Genau das stille Ende von oben.
    #[cfg(feature = "test-support")]
    gekappt: bool,
}

impl<S> Wache<S> {
    fn neu(innen: S) -> Self {
        Self {
            innen,
            zu: false,
            #[cfg(feature = "test-support")]
            gekappt: false,
        }
    }

    #[cfg(feature = "test-support")]
    fn ist_gekappt(&self) -> bool {
        self.gekappt
    }

    #[cfg(not(feature = "test-support"))]
    fn ist_gekappt(&self) -> bool {
        false
    }
}

impl<S: futures::io::AsyncRead + Unpin> futures::io::AsyncRead for Wache<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        puffer: &mut [u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let wache = self.get_mut();
        if wache.ist_gekappt() {
            wache.zu = true;
            return std::task::Poll::Ready(Ok(0));
        }
        let ergebnis =
            std::task::ready!(std::pin::Pin::new(&mut wache.innen).poll_read(cx, puffer));
        match &ergebnis {
            Ok(0) if !puffer.is_empty() => wache.zu = true,
            Err(_) => wache.zu = true,
            _ => {}
        }
        std::task::Poll::Ready(ergebnis)
    }
}

impl<S: futures::io::AsyncWrite + Unpin> futures::io::AsyncWrite for Wache<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        daten: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let wache = self.get_mut();
        if wache.ist_gekappt() {
            return std::task::Poll::Ready(Ok(daten.len()));
        }
        let ergebnis =
            std::task::ready!(std::pin::Pin::new(&mut wache.innen).poll_write(cx, daten));
        if ergebnis.is_err() {
            wache.zu = true;
        }
        std::task::Poll::Ready(ergebnis)
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let wache = self.get_mut();
        if wache.ist_gekappt() {
            return std::task::Poll::Ready(Ok(()));
        }
        std::pin::Pin::new(&mut wache.innen).poll_flush(cx)
    }

    fn poll_close(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().innen).poll_close(cx)
    }
}

/// Ob ein Befehl nach einem Verbindungsfehler noch einmal geschickt werden
/// darf. Lesen ja — doppelt gelesen schadet nicht. Einlegen und Verschieben
/// nein: Ob der Server sie vor dem Abbruch ausgeführt hat, weiss niemand,
/// und doppelt ausgeführt liegt die Mail zweimal da oder im falschen Ordner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wiederholen {
    Ja,
    Nein,
}

enum Weiter<T> {
    Fertig(Ergebnis<T>),
    Nochmal,
}

/// Führt einen Block auf der gemerkten Sitzung aus; Regeln in
/// `ImapBackend::nach_befehl`.
///
/// Ein Makro und keine Funktion mit Closure: Eine async-Closure, die eine
/// `&mut Sitzung` leiht, ist für `async_trait` nicht nachweislich `Send`
/// („higher-ranked lifetime error"). Als Block im aufrufenden `async fn`
/// gibt es diese Frage nicht. `return` im Block verlässt nur den Block.
macro_rules! mit_sitzung {
    ($backend:expr, $wiederholen:expr, |$sitzung:ident| $arbeit:block) => {{
        let backend = $backend;
        let mut sperre = backend.sitzung().await?;
        let mut erster_versuch = true;
        loop {
            if sperre.is_none() {
                *sperre = Some(backend.anmelden().await?);
            }
            // Für die Dauer des Befehls herausgenommen. Lässt der Aufrufer
            // den Future fallen (Frist, Abbruch), geht die Sitzung mit ihrer
            // halb gelesenen Antwort verloren, statt gemerkt zu bleiben. Sonst
            // liest der nächste Befehl den Rest des abgebrochenen als seine
            // Antwort: APPEND scheiterte daran mit „could not append mail to
            // mailbox“, auf GreenMail, Dovecot und Stalwart (Bug #1963).
            let mut gehalten = sperre.take().expect("eben gesetzt");
            let ergebnis = {
                let $sitzung: &mut Sitzung = &mut gehalten;
                async $arbeit.await
            };
            *sperre = Some(gehalten);
            match backend.nach_befehl(&mut sperre, ergebnis, $wiederholen, erster_versuch) {
                Weiter::Fertig(ergebnis) => break ergebnis,
                Weiter::Nochmal => erster_versuch = false,
            }
        }
    }};
}

/// Die Kopfzeilen, die für eine Gesprächsliste gebraucht werden — und nur
/// die. Eine Liste, die `BODY[]` holt, zieht für 50 Zeilen ein paar Megabyte
/// über eine Mobilverbindung.
const KOPFFELDER: &str =
    "BODY.PEEK[HEADER.FIELDS (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES)]";

pub struct ImapBackend {
    zugang: Zugang,
    /// Bei XOAUTH2: woher das Token kommt. Ohne Quelle gilt das feste
    /// Geheimnis aus dem `Zugang`.
    quelle: Option<std::sync::Arc<dyn Tokenquelle>>,
    vertrauen: Vertrauen,
    /// Eine Verbindung, wiederverwendet. IMAP-Anmeldungen sind teuer, und
    /// manche Anbieter zählen gleichzeitige Verbindungen scharf mit
    /// (Gmail: 15, dann „Too many simultaneous connections").
    sitzung: Mutex<Option<Sitzung>>,
    /// Wann die Verbindung zuletzt benutzt wurde. Server schliessen stille
    /// Verbindungen (RFC 9051 erlaubt das nach 30 Minuten, manche früher),
    /// und das merkt man erst am nächsten Befehl — als Fehler.
    zuletzt: std::sync::Mutex<std::time::Instant>,
    nachholfrist: std::time::Duration,
}

/// So lange darf ein Versuch dauern, Älteres nachzuholen. Davor sitzt jemand
/// und sieht die Ladezeile; verstummt der Server mitten in der Antwort,
/// drehte sie sich sonst für immer. 200 Kopfzeilen sind rund 90 KB.
const NACHHOLFRIST: std::time::Duration = std::time::Duration::from_secs(30);

/// So oft meldet sich `mit_anhang` nach einer unlesbaren Antwort neu an. Der
/// Rest bleibt offen bis zum nächsten Abgleich.
const ABBRUECHE_HOECHSTENS: usize = 5;

/// Nach so langer Stille wird die Verbindung vor dem nächsten Befehl mit
/// NOOP geprüft. Kürzer kostet bei jedem Klick eine Rundreise, länger lässt
/// mehr Verbindungen unbemerkt sterben.
const STILLE_PRUEFEN_NACH: std::time::Duration = std::time::Duration::from_secs(60);

impl ImapBackend {
    pub fn neu(zugang: Zugang) -> Self {
        Self {
            zugang,
            quelle: None,
            vertrauen: Vertrauen::Plattform,
            sitzung: Mutex::new(None),
            zuletzt: std::sync::Mutex::new(std::time::Instant::now()),
            nachholfrist: NACHHOLFRIST,
        }
    }

    /// Nur für Tests gegen einen lokalen Testserver mit selbst ausgestelltem
    /// Zertifikat.
    #[cfg(feature = "test-support")]
    pub fn neu_ungeprueft(zugang: Zugang) -> Self {
        Self {
            zugang,
            quelle: None,
            vertrauen: Vertrauen::Ungeprueft,
            sitzung: Mutex::new(None),
            zuletzt: std::sync::Mutex::new(std::time::Instant::now()),
            nachholfrist: NACHHOLFRIST,
        }
    }

    /// Nur für Tests: als wäre die Verbindung lange nicht benutzt worden.
    #[cfg(feature = "test-support")]
    pub fn war_lange_still(&self) {
        let jetzt = std::time::Instant::now();
        *self.zuletzt.lock().expect("Sperre") = jetzt - 2 * STILLE_PRUEFEN_NACH;
    }

    #[cfg(feature = "test-support")]
    pub fn mit_nachholfrist(mut self, frist: std::time::Duration) -> Self {
        self.nachholfrist = frist;
        self
    }

    /// Holt das Zugriffstoken vor jeder Anmeldung hier, statt das feste
    /// Geheimnis aus dem `Zugang` zu nehmen.
    pub fn mit_tokenquelle(mut self, quelle: std::sync::Arc<dyn Tokenquelle>) -> Self {
        self.quelle = Some(quelle);
        self
    }

    /// Passwort oder Token für die nächste Anmeldung.
    async fn geheimnis(&self) -> Ergebnis<String> {
        match &self.quelle {
            Some(quelle) => quelle.token().await,
            None => Ok(self.zugang.geheimnis.clone()),
        }
    }

    /// Nach einer gescheiterten Anmeldung: ein Geheimnis, mit dem EIN
    /// weiterer Versuch lohnt — oder der Fehler, wenn keiner lohnt. Ein
    /// Anbieter darf ein Token vor seinem Ablauf ungültig machen; ein
    /// Passwort wird dagegen beim zweiten Mal nicht richtiger.
    async fn zweites_geheimnis(&self, erstes: &str, fehler: Protokollfehler) -> Ergebnis<String> {
        match (&self.quelle, &fehler) {
            (Some(quelle), Protokollfehler::AnmeldungAbgelehnt(_)) => {
                quelle.nach_ablehnung(erstes).await?.ok_or(fehler)
            }
            _ => Err(fehler),
        }
    }

    async fn anmelden(&self) -> Ergebnis<Sitzung> {
        let geheimnis = self.geheimnis().await?;
        match self.anmelden_mit(&geheimnis).await {
            Ok(sitzung) => Ok(sitzung),
            Err(fehler) => {
                let geheimnis = self.zweites_geheimnis(&geheimnis, fehler).await?;
                self.anmelden_mit(&geheimnis).await
            }
        }
    }

    async fn anmelden_mit(&self, geheimnis: &str) -> Ergebnis<Sitzung> {
        let mut tcp = TcpStream::connect((self.zugang.host.as_str(), self.zugang.port))
            .await
            .map_err(|fehler| {
                Protokollfehler::NichtErreichbar(format!(
                    "{}:{} — {fehler}",
                    self.zugang.host, self.zugang.port
                ))
            })?;
        // Ohne NODELAY hält der Kernel kleine Schreibvorgänge zurück, bis
        // das ACK der vorigen kommt — und der Server verzögert sein ACK um
        // bis zu 40 ms. IMAP ist Frage-Antwort mit kleinen Paketen; gemessen
        // gegen GreenMail (14.12.2026) kostete das ~40 ms je Befehl, ein
        // Abgleich mit Flaggenabruf fiel von 170 auf 88 ms. Scheitert das
        // Setzen, geht es langsamer, aber richtig weiter.
        if let Err(fehler) = tcp.set_nodelay(true) {
            tracing::debug!(%fehler, "TCP_NODELAY nicht gesetzt");
        }

        let name = ServerName::try_from(self.zugang.host.clone()).map_err(|_| {
            Protokollfehler::NichtErreichbar(format!("„{}“ ist kein Hostname", self.zugang.host))
        })?;

        // Bei STARTTLS spricht die Leitung erst Klartext: Begrüssung,
        // CAPABILITY, STARTTLS — sonst nichts. Die Begrüssung ist danach
        // gelesen; über TLS kommt keine zweite.
        let starttls = self.zugang.verschluesselung == Verschluesselung::Starttls;
        if starttls {
            starttls_aushandeln(&mut tcp, &self.zugang.host, self.zugang.port).await?;
        }

        let einrichtung = tls::einrichtung(self.vertrauen).map_err(|fehler| {
            Protokollfehler::NichtErreichbar(format!("TLS nicht einrichtbar: {fehler}"))
        })?;

        let tls = TlsConnector::from(einrichtung)
            .connect(name, tcp)
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(format!("TLS: {fehler}")))?;

        let mut klient = async_imap::Client::new(Wache::neu(tls.compat()));

        // Die Begrüssung gehört VOR die Anmeldung gelesen. Sonst hält
        // `authenticate` sie für den Anfang der Antwort und überliest danach
        // jede Aufforderung des Servers — und weil Gmail ein abgelaufenes
        // Token mit einer Aufforderung ablehnt, warteten beide Seiten ewig
        // aufeinander (gefunden am 14.12.2026).
        if !starttls
            && klient
                .read_response()
                .await
                .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
                .is_none()
        {
            return Err(verbindung_weg());
        }

        // Der Fehler kommt jeweils als Tupel zurück, mit dem Klienten darin,
        // damit man es erneut versuchen könnte. Den brauchen wir nicht: Ein
        // abgelehntes Passwort wird beim zweiten Versuch nicht richtig, und
        // ein abgelaufenes Token muss erneuert und nicht wiederholt werden.
        let sitzung = match self.zugang.anmeldeart {
            Anmeldeart::Passwort => klient
                .login(&self.zugang.benutzer, geheimnis)
                .await
                .map_err(|(fehler, _klient)| {
                    Protokollfehler::AnmeldungAbgelehnt(fehler.to_string())
                })?,
            Anmeldeart::XOauth2 => {
                let anmeldung = XOauth2::neu(&self.zugang.benutzer, geheimnis);
                let verfahren = anmeldung.verfahren();
                match klient.authenticate(verfahren, anmeldung).await {
                    Ok(sitzung) => sitzung,
                    Err((fehler, _klient)) => {
                        // Eine abgerissene Leitung ist keine Ablehnung — sonst
                        // hiesse ein Netzaussetzer „neu anmelden".
                        let uebersetzt = uebersetze(fehler);
                        if matches!(uebersetzt, Protokollfehler::NichtErreichbar(_)) {
                            return Err(uebersetzt);
                        }
                        // Gmail und Outlook antworten bei abgelaufenem Token
                        // mit derselben Ablehnung wie bei falschem.
                        let grund = match uebersetzt {
                            Protokollfehler::Unerwartet(grund) => grund,
                            sonstige => sonstige.to_string(),
                        };
                        return Err(Protokollfehler::AnmeldungAbgelehnt(
                            XOauth2::neu(&self.zugang.benutzer, geheimnis).bereinigt(&grund),
                        ));
                    }
                }
            }
        };

        tracing::debug!(host = %self.zugang.host, "IMAP angemeldet");
        Ok(sitzung)
    }

    async fn sitzung(&self) -> Ergebnis<MutexGuard<'_, Option<Sitzung>>> {
        let mut sperre = self.sitzung.lock().await;

        // Lange still gewesen? Dann erst fragen, ob die Verbindung noch
        // steht. Antwortet sie nicht, neu anmelden statt mit einem Fehler
        // zurückzukommen, den der Benutzer nicht verursacht hat.
        let still = self
            .zuletzt
            .lock()
            .map(|zuletzt| zuletzt.elapsed() > STILLE_PRUEFEN_NACH)
            .unwrap_or(true);
        if still {
            // Herausgenommen: Bricht jemand das Warten ab, ist die Sitzung mit
            // der offenen Antwort weg statt für den nächsten Befehl da.
            if let Some(mut sitzung) = sperre.take() {
                // Auf eine halb offene Verbindung (Netzwechsel, abgelaufenes
                // NAT) kommt nie eine Antwort, auch kein Fehler.
                let antwort = tokio::time::timeout(self.nachholfrist / 3, sitzung.noop()).await;
                // `noop()` meldet Ok, auch wenn der Server längst aufgelegt
                // hat (siehe `Wache`). Erst die Wache weiss es.
                if matches!(antwort, Ok(Ok(_))) && !sitzung.get_ref().zu {
                    *sperre = Some(sitzung);
                } else {
                    tracing::debug!(host = %self.zugang.host, "IMAP-Verbindung war weg, neu anmelden");
                }
            }
        }

        if sperre.is_none() {
            *sperre = Some(self.anmelden().await?);
        }
        if let Ok(mut zuletzt) = self.zuletzt.lock() {
            *zuletzt = std::time::Instant::now();
        }
        Ok(sperre)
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
    fn nach_befehl<T>(
        &self,
        sperre: &mut Option<Sitzung>,
        ergebnis: Ergebnis<T>,
        wiederholen: Wiederholen,
        erster_versuch: bool,
    ) -> Weiter<T> {
        let geschlossen = sperre.as_ref().is_some_and(|sitzung| sitzung.get_ref().zu);
        let ergebnis = if geschlossen {
            Err(Protokollfehler::NichtErreichbar(
                "der Server hat die Verbindung geschlossen".to_owned(),
            ))
        } else {
            ergebnis
        };
        match ergebnis {
            Ok(wert) => Weiter::Fertig(Ok(wert)),
            Err(fehler) => {
                // Verwerfen, egal welcher Fehler: Auch nach einem NO kann
                // ein halb gelesener Strom im Puffer stehen. Eine Anmeldung
                // mehr ist billiger als ein Befehl, der die Antwort des
                // vorigen liest.
                *sperre = None;
                let verbindung = matches!(fehler, Protokollfehler::NichtErreichbar(_));
                if verbindung && erster_versuch && wiederholen == Wiederholen::Ja {
                    tracing::debug!(host = %self.zugang.host, %fehler, "IMAP neu anmelden und wiederholen");
                    Weiter::Nochmal
                } else {
                    Weiter::Fertig(Err(fehler))
                }
            }
        }
    }

    /// Nur für Tests: lässt die gemerkte Sitzung so sterben, wie GreenMail
    /// sie nach Leerlauf sterben lässt — still.
    #[cfg(feature = "test-support")]
    pub async fn sitzung_kappen(&self) {
        if let Some(sitzung) = self.sitzung.lock().await.as_mut() {
            sitzung.get_mut().gekappt = true;
        }
    }

    /// Eine angemeldete SMTP-Verbindung zum Postausgang.
    async fn postausgang(&self) -> Ergebnis<Postausgang> {
        let geheimnis = self.geheimnis().await?;
        match self.postausgang_mit(&geheimnis).await {
            Ok(klient) => Ok(klient),
            Err(fehler) => {
                let geheimnis = self.zweites_geheimnis(&geheimnis, fehler).await?;
                self.postausgang_mit(&geheimnis).await
            }
        }
    }

    async fn postausgang_mit(&self, geheimnis: &str) -> Ergebnis<Postausgang> {
        let Some(ziel) = &self.zugang.senden else {
            return Err(Protokollfehler::Unerwartet(
                "für dieses Konto ist kein Postausgang eingerichtet".to_owned(),
            ));
        };

        // `new` prüft den Hostnamen und gibt deshalb ein Result zurück —
        // der Fehler ist eine Zeichenkette, keine Fehlerart.
        let anmeldung = match self.zugang.anmeldeart {
            Anmeldeart::Passwort => mail_send::Credentials::Plain {
                username: self.zugang.benutzer.clone(),
                secret: geheimnis.to_owned(),
            },
            Anmeldeart::XOauth2 => mail_send::Credentials::XOauth2 {
                username: self.zugang.benutzer.clone(),
                secret: geheimnis.to_owned(),
            },
        };

        let bauer = mail_send::SmtpClientBuilder::new(ziel.host.clone(), ziel.port)
            .map_err(|grund| Protokollfehler::NichtErreichbar(format!("Postausgang: {grund}")))?
            .implicit_tls(ziel.verschluesselung == Verschluesselung::Tls)
            .credentials(anmeldung);

        #[cfg(feature = "test-support")]
        let bauer = if self.vertrauen == Vertrauen::Ungeprueft {
            bauer.allow_invalid_certs()
        } else {
            bauer
        };

        bauer.connect().await.map_err(uebersetze_smtp)
    }

    /// Alle UIDs eines Ordners, absteigend.
    ///
    /// Ja, das holt bei 40.000 Nachrichten 40.000 Zahlen. IMAP kann kein
    /// „die neuesten 50" — es gibt kein LIMIT, und Sequenznummern verschieben
    /// sich, sobald jemand etwas löscht. Sobald der Abgleich (#9864) die UIDs
    /// lokal führt, fragt diese Stelle den Server gar nicht mehr; bis dahin
    /// ist eine Zahlenliste das kleinere Übel gegenüber geratenen Fenstern.
    async fn uids_absteigend(sitzung: &mut Sitzung, pfad: &str) -> Ergebnis<(Vec<u32>, Stand)> {
        let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
        let stand = stand_aus(&postfach);
        let mut uids = uids_finden(sitzung, "ALL").await?;
        uids.sort_unstable_by(|links, rechts| rechts.cmp(links));
        Ok((uids, stand))
    }

    #[cfg(feature = "test-support")]
    /// Entfernt endgültig, was im Ordner als `\Deleted` markiert ist
    /// (EXPUNGE). Nur für Tests, die „auf einem anderen Gerät gelöscht"
    /// nachstellen — die App selbst verschiebt in den Papierkorb.
    pub async fn ausfegen(&self, pfad: &str) -> Ergebnis<()> {
        mit_sitzung!(self, Wiederholen::Nein, |sitzung| {
            sitzung.select(pfad).await.map_err(uebersetze)?;
            let strom = sitzung.expunge().await.map_err(uebersetze)?;
            let mut strom = std::pin::pin!(strom);
            while let Some(antwort) = strom.next().await {
                antwort.map_err(uebersetze)?;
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
    pub async fn ordner_anlegen(&self, pfad: &str) -> Ergebnis<()> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            match sitzung.create(pfad).await {
                Ok(()) | Err(async_imap::error::Error::No(_)) => Ok(()),
                Err(fehler) => Err(uebersetze(fehler)),
            }
        })
    }
}

impl ImapBackend {
    /// Wie `Kontobackend::klingel`, aber mit dem eigenen Typ — für Tests,
    /// die die Verbindung der Klingel kappen wollen.
    pub async fn klingel_imap(&self, pfad: &str) -> Ergebnis<Option<ImapKlingel>> {
        // Eigene Anmeldung, NICHT die gemerkte Sitzung: Während des IDLE
        // nimmt die Verbindung keinen anderen Befehl an.
        let mut sitzung = self.anmelden().await?;
        let faehigkeiten = sitzung.capabilities().await.map_err(uebersetze)?;
        if sitzung.get_ref().zu {
            return Err(verbindung_weg());
        }
        if !faehigkeiten.has_str("IDLE") {
            tracing::info!(host = %self.zugang.host, "Server kann kein IDLE — es bleibt der Takt");
            let _ = sitzung.logout().await;
            return Ok(None);
        }
        // EXAMINE und nicht SELECT: Die Klingel liest nie, und ein
        // schreibgeschützt geöffneter Ordner kann auch kein `\Recent`
        // verbrauchen, das ein anderes Gerät noch sehen will.
        sitzung.examine(pfad).await.map_err(uebersetze)?;
        if sitzung.get_ref().zu {
            return Err(verbindung_weg());
        }
        tracing::debug!(host = %self.zugang.host, %pfad, "IMAP-Klingel steht");
        Ok(Some(ImapKlingel {
            sitzung: Some(sitzung),
        }))
    }
}

/// So lange darf das Beenden eines IDLE (DONE und die getaggte Antwort)
/// höchstens dauern. Eine Verbindung, die im Schlaf des Rechners gestorben
/// ist, nimmt DONE klaglos in den Sendepuffer — und die Antwort käme erst,
/// wenn TCP nach einer Viertelstunde aufgibt.
const IDLE_BEENDEN_FRIST: std::time::Duration = std::time::Duration::from_secs(10);

/// Die längste Klartextzeile, die vor dem Aufstieg angenommen wird. Die
/// Begrüssung und CAPABILITY passen weit hinein; was länger ist, ist kein
/// IMAP-Server, mit dem es sich zu reden lohnt.
const KLARTEXT_ZEILE_HOECHSTENS: usize = 8 * 1024;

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
async fn starttls_aushandeln(tcp: &mut TcpStream, host: &str, port: u16) -> Ergebnis<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn zeile(tcp: &mut TcpStream) -> Ergebnis<String> {
        let mut zeile = Vec::new();
        loop {
            let byte = tcp.read_u8().await.map_err(|_| verbindung_weg())?;
            zeile.push(byte);
            if zeile.ends_with(b"\r\n") {
                zeile.truncate(zeile.len() - 2);
                return Ok(String::from_utf8_lossy(&zeile).into_owned());
            }
            if zeile.len() > KLARTEXT_ZEILE_HOECHSTENS {
                return Err(Protokollfehler::Unerwartet(
                    "überlange Zeile vor STARTTLS".to_owned(),
                ));
            }
        }
    }

    /// Schickt einen Befehl und liest bis zu seiner getaggten Antwort.
    /// Gibt die ungetaggten Zeilen und die Schlusszeile zurück.
    async fn befehl(
        tcp: &mut TcpStream,
        marke: &str,
        befehl: &str,
    ) -> Ergebnis<(Vec<String>, String)> {
        tcp.write_all(format!("{marke} {befehl}\r\n").as_bytes())
            .await
            .map_err(|_| verbindung_weg())?;
        let mut ungetaggt = Vec::new();
        loop {
            let zeile = zeile(tcp).await?;
            match zeile
                .strip_prefix(marke)
                .and_then(|rest| rest.strip_prefix(' '))
            {
                Some(schluss) => return Ok((ungetaggt, schluss.to_owned())),
                None => ungetaggt.push(zeile),
            }
        }
    }

    let begruessung = zeile(tcp).await?;
    if !begruessung.starts_with("* OK") {
        return Err(Protokollfehler::Unerwartet(format!(
            "Begrüssung vor STARTTLS: {begruessung}"
        )));
    }

    let (faehigkeiten, schluss) = befehl(tcp, "s0", "CAPABILITY").await?;
    let bietet_an = faehigkeiten.iter().any(|zeile| {
        zeile
            .split_ascii_whitespace()
            .any(|wort| wort.eq_ignore_ascii_case("STARTTLS"))
    });
    if !schluss.starts_with("OK") || !bietet_an {
        return Err(Protokollfehler::Unerwartet(format!(
            "{host}:{port} bietet kein STARTTLS an. Ohne Verschlüsselung meldet sich \
             RustyMail nicht an — vielleicht geht Port 993 (TLS)."
        )));
    }

    let (_, schluss) = befehl(tcp, "s1", "STARTTLS").await?;
    if !schluss.starts_with("OK") {
        return Err(Protokollfehler::Unerwartet(format!(
            "{host}:{port} lehnt STARTTLS ab: {schluss}"
        )));
    }
    Ok(())
}

fn verbindung_weg() -> Protokollfehler {
    Protokollfehler::NichtErreichbar("der Server hat die Verbindung geschlossen".to_owned())
}

/// IMAP IDLE auf einer eigenen Verbindung.
pub struct ImapKlingel {
    /// `None`, nachdem ein `warten` abgebrochen wurde oder gescheitert ist:
    /// Die Sitzung steckte da im IDLE-Griff und ist mit ihm gegangen.
    sitzung: Option<Sitzung>,
}

impl ImapKlingel {
    /// Nur für Tests: lässt die Verbindung so sterben, wie ein Server sie
    /// still schliesst.
    #[cfg(feature = "test-support")]
    pub fn kappen(&mut self) {
        if let Some(sitzung) = self.sitzung.as_mut() {
            sitzung.get_mut().gekappt = true;
        }
    }
}

#[async_trait]
impl Klingel for ImapKlingel {
    async fn warten(&mut self, hoechstens: std::time::Duration) -> Ergebnis<Meldung> {
        let sitzung = self.sitzung.take().ok_or_else(|| {
            Protokollfehler::NichtErreichbar("die Klingel wurde unterbrochen".to_owned())
        })?;
        // Was der Server zwischen zwei IDLE meldet — während DONE oder bevor
        // das nächste IDLE sein „+" bekommt —, legt async-imap nicht als
        // Antwort ab, sondern in `unsolicited_responses`. Wer dort nicht
        // nachsieht, verliert die zweite von zwei kurz hintereinander
        // eingelieferten Mails (gefunden am 14.12.2026).
        let unaufgefordert = sitzung.unsolicited_responses.clone();
        if verpasst(|| unaufgefordert.try_recv().is_ok()) {
            self.sitzung = Some(sitzung);
            return Ok(Meldung::Geaendert);
        }
        let mut griff = sitzung.idle();
        griff.init().await.map_err(uebersetze)?;
        if griff.as_mut().zu {
            return Err(verbindung_weg());
        }
        if verpasst(|| unaufgefordert.try_recv().is_ok()) {
            let sitzung = idle_beenden(griff).await?;
            self.sitzung = Some(sitzung);
            return Ok(Meldung::Geaendert);
        }
        let antwort = {
            // Den Stopp-Knopf festhalten: Fällt er, endet das Warten sofort
            // mit „unterbrochen".
            let (warten, _stopp) = griff.wait_with_timeout(hoechstens);
            warten.await
        };
        // async-imap meldet das Ende des Stroms als „von Hand unterbrochen" —
        // dieselbe Stille wie bei jedem anderen Befehl. Die Wache weiss es.
        if griff.as_mut().zu {
            return Err(verbindung_weg());
        }
        let meldung = match antwort.map_err(uebersetze)? {
            async_imap::extensions::idle::IdleResponse::NewData(_) => Meldung::Geaendert,
            async_imap::extensions::idle::IdleResponse::Timeout => Meldung::Still,
            async_imap::extensions::idle::IdleResponse::ManualInterrupt => {
                return Err(verbindung_weg());
            }
        };
        let sitzung = idle_beenden(griff).await?;
        // Was bis zum Ende des DONE kam, gehört zu diesem Läuten: Der
        // Abgleich danach sieht es ohnehin. So läutet das „RECENT“, das
        // GreenMail dem „EXISTS“ nachschickt, nicht ein zweites Mal.
        let nachgereicht = verpasst(|| unaufgefordert.try_recv().is_ok());
        self.sitzung = Some(sitzung);
        Ok(if nachgereicht {
            Meldung::Geaendert
        } else {
            meldung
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
fn verpasst(mut abholen: impl FnMut() -> bool) -> bool {
    let mut etwas = false;
    while abholen() {
        etwas = true;
    }
    etwas
}

/// DONE senden und auf die getaggte Antwort warten — mit Frist.
async fn idle_beenden(griff: async_imap::extensions::idle::Handle<Strom>) -> Ergebnis<Sitzung> {
    let sitzung = tokio::time::timeout(IDLE_BEENDEN_FRIST, griff.done())
        .await
        .map_err(|_| {
            Protokollfehler::NichtErreichbar("IDLE endet nicht — Verbindung tot".to_owned())
        })?
        .map_err(uebersetze)?;
    if sitzung.get_ref().zu {
        return Err(verbindung_weg());
    }
    Ok(sitzung)
}

/// Mehr Neues als das holt der Änderungsweg nicht einzeln nach — dann ist
/// der volle Abgleich (die neuesten 200) ohnehin das Richtige.
const NEU_HOECHSTENS: u32 = 200;

/// Der Stand aus der Antwort auf EXAMINE/SELECT.
fn stand_aus(postfach: &async_imap::types::Mailbox) -> Stand {
    Stand {
        uidvalidity: postfach.uid_validity,
        uidnext: postfach.uid_next,
        anzahl: Some(postfach.exists),
        highestmodseq: postfach.highest_modseq,
        zustand: None,
    }
}

/// Eine UID-Menge in der knappen IMAP-Schreibweise: `3:7,9,12:14`.
///
/// Die bekannten UIDs eines Ordners liegen fast immer am Stück, und 200
/// einzelne Zahlen wären eine Befehlszeile von über einem Kilobyte.
/// Erwartet aufsteigend sortierte UIDs ohne Doppelte.
fn uid_menge(uids: &[u32]) -> String {
    let mut teile: Vec<String> = Vec::new();
    let mut lauf: Option<(u32, u32)> = None;
    for &uid in uids {
        lauf = match lauf {
            Some((anfang, ende)) if uid == ende + 1 => Some((anfang, uid)),
            Some(fertig) => {
                teile.push(menge_teil(fertig));
                Some((uid, uid))
            }
            None => Some((uid, uid)),
        };
    }
    if let Some(fertig) = lauf {
        teile.push(menge_teil(fertig));
    }
    teile.join(",")
}

/// Wie `uid_menge`, auf mehrere Befehle verteilt. Ein Ordner, in dem viel
/// gelöscht wurde, hat kaum zusammenhängende UIDs; mit einigen Tausend
/// nachgeholten Mails wird die Zeile sonst länger, als ein Server annimmt —
/// und dann scheitert jeder Abgleich. 8000 Zeichen müssen Server vertragen
/// (RFC 7162, Abschnitt 4).
fn uid_mengen(uids: &[u32]) -> Vec<String> {
    const ZEICHEN_HOECHSTENS: usize = 7_500;
    let mut mengen: Vec<String> = Vec::new();
    for teil in uid_menge(uids).split(',').filter(|teil| !teil.is_empty()) {
        match mengen.last_mut() {
            Some(menge) if menge.len() + teil.len() < ZEICHEN_HOECHSTENS => {
                menge.push(',');
                menge.push_str(teil);
            }
            _ => mengen.push(teil.to_owned()),
        }
    }
    mengen
}

fn menge_teil((anfang, ende): (u32, u32)) -> String {
    if anfang == ende {
        anfang.to_string()
    } else {
        format!("{anfang}:{ende}")
    }
}

#[async_trait]
impl Kontobackend for ImapBackend {
    async fn ordner(&self) -> Ergebnis<Vec<Ordner>> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let mut strom = sitzung
                .list(Some(""), Some("*"))
                .await
                .map_err(uebersetze)?;
            let mut ordner = Vec::new();
            while let Some(eintrag) = strom.next().await {
                let eintrag = eintrag.map_err(uebersetze)?;

                // Ein Ordner, in dem nichts liegen kann, ist für eine
                // Ordnerliste trotzdem interessant — er trägt Kinder. Einer, den
                // man nicht auswählen kann, darf aber nicht anklickbar sein.
                let auswaehlbar = !eintrag
                    .attributes()
                    .iter()
                    .any(|merkmal| matches!(merkmal, NameAttribute::NoSelect));
                if !auswaehlbar {
                    continue;
                }

                let voller_pfad = eintrag.name().to_owned();
                let trenner = eintrag
                    .delimiter()
                    .and_then(|d| d.chars().next())
                    .unwrap_or('/');
                ordner.push(Ordner {
                    name: voller_pfad
                        .rsplit(trenner)
                        .next()
                        .unwrap_or(&voller_pfad)
                        .to_owned(),
                    pfad: voller_pfad,
                    trenner,
                    gesamt: 0,
                    ungelesen: 0,
                    rolle: rolle_aus_merkmalen(eintrag.attributes()),
                    uidvalidity: None,
                    highestmodseq: None,
                });
            }

            Ok(ordner)
        })
    }

    async fn kopfzeilen(&self, pfad: &str, marke: Option<&str>, anzahl: u32) -> Ergebnis<Seite> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let (uids, stand) = Self::uids_absteigend(sitzung, pfad).await?;
            let uidvalidity = stand.uidvalidity;
            // Der Stand gilt nur für die erste Seite: Nur von dort aus beginnt
            // der nächste Abgleich.
            let stand = marke.is_none().then_some(stand);
            // Die Marke ist bei IMAP die zuletzt gelieferte UID.
            let beginn = match marke.and_then(|wert| wert.parse::<u32>().ok()) {
                Some(grenze) => uids
                    .iter()
                    .position(|&uid| uid < grenze)
                    .unwrap_or(uids.len()),
                None => 0,
            };
            let fenster: Vec<u32> = uids
                .iter()
                .skip(beginn)
                .take(anzahl as usize)
                .copied()
                .collect();

            if fenster.is_empty() {
                return Ok(Seite {
                    kopfzeilen: Vec::new(),
                    weiter_ab: None,
                    uidvalidity,
                    stand,
                });
            }

            let menge = fenster
                .iter()
                .map(|uid| uid.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let abfrage = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {KOPFFELDER})");

            let mut strom = sitzung
                .uid_fetch(menge, abfrage)
                .await
                .map_err(uebersetze)?;
            let mut kopfzeilen = Vec::new();
            while let Some(antwort) = strom.next().await {
                let antwort = antwort.map_err(uebersetze)?;
                if let Some(zeile) = aus_antwort(&antwort) {
                    kopfzeilen.push(zeile);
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
            let reihenfolge: std::collections::HashMap<String, usize> = fenster
                .iter()
                .enumerate()
                .map(|(stelle, uid)| (uid.to_string(), stelle))
                .collect();
            kopfzeilen.sort_by_key(|zeile| {
                reihenfolge
                    .get(&zeile.kennung)
                    .copied()
                    .unwrap_or(usize::MAX)
            });

            let weiter_ab = uids.get(beginn + fenster.len()).map(|_| {
                fenster
                    .last()
                    .copied()
                    .expect("Fenster ist nicht leer")
                    .to_string()
            });

            Ok(Seite {
                kopfzeilen,
                weiter_ab,
                uidvalidity,
                stand,
            })
        })
    }

    /// Gesucht wird von der neuesten bekannten UID abwärts, in Fenstern, die
    /// sich verdoppeln, bis genug fehlt. `UID SEARCH ALL` nennt bei 100.000
    /// Mails rund 700 KB Zahlen — je Nachholen, auch auf dem Telefon.
    async fn fehlende(
        &self,
        pfad: &str,
        bekannte: &HashSet<String>,
        nochmal: &HashSet<String>,
        anzahl: u32,
    ) -> Ergebnis<Nachschub> {
        let keine_antwort =
            || Protokollfehler::NichtErreichbar("Der Server antwortet nicht".to_owned());
        // Auch das Warten auf die Sitzung zählt: Vielleicht hängt ein anderer
        // Befehl an ihr.
        drop(
            tokio::time::timeout(self.nachholfrist, self.sitzung())
                .await
                .map_err(|_| keine_antwort())??,
        );
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let holen = fehlende_holen(sitzung, pfad, bekannte, nochmal, anzahl);
            tokio::time::timeout(self.nachholfrist, holen)
                .await
                .unwrap_or_else(|_| Err(keine_antwort()))
        })
    }

    async fn kennungen(&self, pfad: &str) -> Ergebnis<Kennungsliste> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let (mut uids, stand) = Self::uids_absteigend(sitzung, pfad).await?;
            uids.reverse();
            Ok(kennungsliste(&uids, stand.uidvalidity, 1))
        })
    }

    /// Ohne neue Post ist das ein einziges EXAMINE, gleich wie voll der Ordner
    /// ist. Verschieben vergibt eine neue, höhere UID, also reicht die Suche
    /// ab der Marke auch dafür.
    async fn neue_kennungen(
        &self,
        pfad: &str,
        uidvalidity: Option<u32>,
        marke: &str,
    ) -> Ergebnis<Option<Kennungsliste>> {
        let Ok(ab) = marke.parse::<u32>() else {
            return Ok(None);
        };
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
            if postfach.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut uids = Vec::new();
            if postfach.uid_next.is_none_or(|naechste| naechste > ab) {
                uids = uids_finden(sitzung, &format!("UID {ab}:*")).await?;
                // `n:*` nennt die höchste UID auch dann, wenn sie unter n liegt.
                uids.retain(|uid| *uid >= ab);
                uids.sort_unstable();
            }
            Ok(Some(kennungsliste(&uids, uidvalidity, ab)))
        })
    }

    async fn kopfzeilen_von(
        &self,
        pfad: &str,
        uidvalidity: Option<u32>,
        kennungen: &[String],
    ) -> Ergebnis<Option<Vec<Kopfzeilen>>> {
        let mut uids = kennungen
            .iter()
            .map(|kennung| als_uid(kennung))
            .collect::<Ergebnis<Vec<u32>>>()?;
        uids.sort_unstable();
        uids.dedup();
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
            if postfach.uid_validity != uidvalidity {
                return Ok(None);
            }
            let mut kopfzeilen = Vec::new();
            if !uids.is_empty() {
                kopfzeilen = kopfzeilen_holen(sitzung, &uids).await?;
            }
            if kopfzeilen.is_empty() && !uids.is_empty() {
                nicht_abgelehnt(sitzung, &uids).await?;
            }
            Ok(Some(kopfzeilen))
        })
    }

    async fn rohfassung_von(&self, pfad: &str, fundort: &Fundort) -> Ergebnis<Rohfund> {
        let uid = als_uid(&fundort.kennung)?;
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
            if postfach.uid_validity != fundort.uidvalidity {
                return Ok(Rohfund::AndererBestand);
            }
            let mut strom = sitzung
                .uid_fetch(uid.to_string(), "BODY.PEEK[]")
                .await
                .map_err(uebersetze)?;
            let mut roh = None;
            // Bis zum Ende lesen: Danach ist die Verbindung frei für die Frage
            // unten.
            while let Some(antwort) = strom.next().await {
                let antwort = antwort.map_err(uebersetze)?;
                if let Some(rohdaten) = antwort.body() {
                    roh = Some(rohdaten.to_vec());
                }
            }
            drop(strom);
            match roh {
                Some(roh) => Ok(Rohfund::Da(roh)),
                None => {
                    nicht_abgelehnt(sitzung, &[uid]).await?;
                    Ok(Rohfund::Weg)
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
    async fn mit_anhang(&self, pfad: &str, kennungen: &[String]) -> Ergebnis<Vec<(String, bool)>> {
        let mut alle: Vec<u32> = kennungen
            .iter()
            .filter_map(|uid| uid.parse().ok())
            .collect();
        alle.sort_unstable();
        let mut befunde: Vec<(String, bool)> = Vec::new();
        let mut abbrueche = 0;
        let mut stapel = vec![alle];
        while let Some(uids) = stapel.pop() {
            if uids.is_empty() {
                continue;
            }
            let mut gelesen: HashMap<u32, Option<bool>> = HashMap::new();
            let mut unlesbar = false;
            let ergebnis = mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
                gelesen.clear();
                let lesen = strukturen_lesen(sitzung, pfad, &uids, &mut gelesen, &mut unlesbar);
                tokio::time::timeout(self.nachholfrist, lesen)
                    .await
                    .unwrap_or_else(|_| {
                        Err(Protokollfehler::Unerwartet(
                            "Der Server antwortet nicht auf BODYSTRUCTURE".to_owned(),
                        ))
                    })
            });
            if ergebnis.is_ok() {
                // Geantwortet, aber ohne lesbaren Aufbau.
                for befund in gelesen.values_mut() {
                    befund.get_or_insert(false);
                }
            }
            gelesen.retain(|_, befund| befund.is_some());
            befunde.extend(
                gelesen
                    .iter()
                    .map(|(uid, befund)| (uid.to_string(), *befund == Some(true))),
            );
            match ergebnis {
                Ok(()) => continue,
                Err(fehler) if !unlesbar => return Err(fehler),
                Err(_) => {}
            }
            let mut rest = uids;
            rest.retain(|uid| !gelesen.contains_key(uid));
            if let [uid] = rest[..] {
                tracing::warn!(%pfad, uid, "Aufbau der Mail nicht lesbar");
                befunde.push((uid.to_string(), false));
                continue;
            }
            abbrueche += 1;
            if abbrueche == ABBRUECHE_HOECHSTENS {
                break;
            }
            let dahinter = rest.split_off(1.min(rest.len()));
            stapel.extend([dahinter, rest]);
        }
        Ok(befunde)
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
    async fn aenderungen(
        &self,
        pfad: &str,
        stand: &Stand,
        bekannte: &[String],
    ) -> Ergebnis<Option<Aenderungen>> {
        let (Some(alt_uidnext), Some(alt_anzahl), Some(alt_validity)) =
            (stand.uidnext, stand.anzahl, stand.uidvalidity)
        else {
            return Ok(None);
        };
        let mut bekannt: Vec<u32> = bekannte
            .iter()
            .filter_map(|kennung| kennung.parse().ok())
            .collect();
        bekannt.sort_unstable();
        bekannt.dedup();
        if bekannt.is_empty() {
            return Ok(None);
        }

        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
            let jetzt = stand_aus(&postfach);
            // Ein anderer Ordner unter demselben Namen: Jede bekannte UID kann
            // auf eine fremde Nachricht zeigen. Das entscheidet der volle Weg,
            // der auch aufräumt.
            if jetzt.uidvalidity != Some(alt_validity) {
                return Ok(None);
            }
            let Some(uidnext) = jetzt.uidnext else {
                return Ok(None);
            };

            let mut kopfzeilen = Vec::new();
            if uidnext > alt_uidnext {
                if uidnext - alt_uidnext > NEU_HOECHSTENS {
                    return Ok(None);
                }
                let abfrage = format!("(UID FLAGS INTERNALDATE RFC822.SIZE {KOPFFELDER})");
                let mut strom = sitzung
                    .uid_fetch(format!("{alt_uidnext}:*"), abfrage)
                    .await
                    .map_err(uebersetze)?;
                while let Some(antwort) = strom.next().await {
                    let antwort = antwort.map_err(uebersetze)?;
                    // `n:*` liefert die höchste Nachricht auch dann, wenn sie
                    // UNTER n liegt — so will es RFC 9051 (`*` ist die höchste
                    // UID, und `n:*` ist dasselbe wie `*:n`).
                    if antwort.uid.is_some_and(|uid| uid >= alt_uidnext)
                        && let Some(zeile) = aus_antwort(&antwort)
                    {
                        kopfzeilen.push(zeile);
                    }
                }
                drop(strom);
                kopfzeilen.sort_by_key(|zeile| {
                    std::cmp::Reverse(zeile.kennung.parse::<u32>().unwrap_or(0))
                });
            }

            let mengen = uid_mengen(&bekannt);
            let ruhig = matches!(
                (stand.highestmodseq, jetzt.highestmodseq),
                (Some(alt), Some(neu)) if alt == neu
            );
            let mut flaggen = Vec::new();
            let mut vorhanden: HashSet<u32> = HashSet::new();
            if !ruhig {
                for menge in &mengen {
                    let mut strom = sitzung
                        .uid_fetch(menge, "(UID FLAGS)")
                        .await
                        .map_err(uebersetze)?;
                    while let Some(antwort) = strom.next().await {
                        let antwort = antwort.map_err(uebersetze)?;
                        if let Some(uid) = antwort.uid {
                            vorhanden.insert(uid);
                            flaggen.push((
                                uid.to_string(),
                                antwort.flags().map(|flagge| aus_flagge(&flagge)).collect(),
                            ));
                        }
                    }
                }
            } else if jetzt.anzahl == Some(alt_anzahl + kopfzeilen.len() as u32) {
                vorhanden.extend(&bekannt);
            }
            // Weg ist nur, was die Suche nicht findet. Lehnt der Server das
            // FETCH oben ab, kommt schlicht nichts — und ohne diese Frage
            // wäre damit der ganze Ordner „gelöscht".
            if bekannt.iter().any(|uid| !vorhanden.contains(uid)) {
                vorhanden.clear();
                for menge in &mengen {
                    vorhanden.extend(uids_finden(sitzung, &format!("UID {menge}")).await?);
                }
            }

            let entfernt = bekannt
                .iter()
                .filter(|uid| !vorhanden.contains(uid))
                .map(u32::to_string)
                .collect();

            Ok(Some(Aenderungen {
                kopfzeilen,
                flaggen,
                entfernt,
                stand: jetzt,
            }))
        })
    }

    async fn rohfassung(&self, pfad: &str, kennung: &str) -> Ergebnis<Vec<u8>> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            sitzung.examine(pfad).await.map_err(uebersetze)?;
            let mut strom = sitzung
                .uid_fetch(kennung.to_owned(), "BODY.PEEK[]")
                .await
                .map_err(uebersetze)?;

            while let Some(antwort) = strom.next().await {
                let antwort = antwort.map_err(uebersetze)?;
                if let Some(rohdaten) = antwort.body() {
                    return Ok(rohdaten.to_vec());
                }
            }

            Err(Protokollfehler::Unerwartet(format!(
                "Nachricht {kennung} in {pfad} liefert keinen Inhalt"
            )))
        })
    }

    async fn flaggen_setzen(
        &self,
        pfad: &str,
        kennung: &str,
        setzen: &[Flagge],
        loeschen: &[Flagge],
    ) -> Ergebnis<()> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            // SELECT, nicht EXAMINE: Schreiben braucht einen beschreibbaren
            // Ordner.
            sitzung.select(pfad).await.map_err(uebersetze)?;

            for (zeichen, flaggen) in [('+', setzen), ('-', loeschen)] {
                if flaggen.is_empty() {
                    continue;
                }
                let liste = flaggen
                    .iter()
                    .map(als_imap_flagge)
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut strom = sitzung
                    .uid_store(
                        kennung.to_owned(),
                        format!("{zeichen}FLAGS.SILENT ({liste})"),
                    )
                    .await
                    .map_err(uebersetze)?;
                // Der Strom MUSS geleert werden, sonst bleibt die Antwort des
                // Servers im Puffer und landet als Müll vor der nächsten Antwort.
                while let Some(antwort) = strom.next().await {
                    antwort.map_err(uebersetze)?;
                }
            }

            Ok(())
        })
    }

    async fn verschieben(&self, von: &str, kennung: &str, nach: &str) -> Ergebnis<()> {
        mit_sitzung!(self, Wiederholen::Nein, |sitzung| {
            sitzung.select(von).await.map_err(uebersetze)?;
            sitzung
                .uid_mv(kennung.to_owned(), nach)
                .await
                .map_err(uebersetze)
        })
    }

    async fn anhaengen(
        &self,
        pfad: &str,
        roh: &[u8],
        empfangen_am: i64,
        flaggen: &[Flagge],
    ) -> Ergebnis<()> {
        mit_sitzung!(self, Wiederholen::Nein, |sitzung| {
            let flaggenliste = (!flaggen.is_empty()).then(|| {
                format!(
                    "({})",
                    flaggen
                        .iter()
                        .map(als_imap_flagge)
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            });

            // Das Datum MUSS mit. Ohne es setzt der Server den Zeitpunkt des
            // Einlegens, und eine kopierte Nachricht trägt das Datum des
            // Umzugstags — in einer nach Datum sortierten Liste rutscht sie
            // damit nach oben und wirkt wie neu.
            let datum = crate::zeitpunkt::als_imap_datum(empfangen_am);

            sitzung
                .append(pfad, flaggenliste.as_deref(), Some(&datum), roh)
                .await
                .map_err(uebersetze)
        })
    }

    /// Je Ordner `EXAMINE` und `UID SEARCH`, dann die Kopfzeilen der
    /// neuesten `anzahl` Treffer. Ohne ESEARCH/MULTISEARCH geht es nicht
    /// anders als Ordner für Ordner; alles auf EINER Verbindung.
    async fn suchen(&self, pfade: &[String], abfrage: &str, anzahl: u32) -> Ergebnis<Serversuche> {
        let teile = suchteile(abfrage);
        if teile.is_empty() || pfade.is_empty() {
            return Ok(Serversuche::default());
        }
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let mut ergebnis = Serversuche::default();
            for pfad in pfade {
                // Ein NO/BAD liest async-imap bis zur getaggten Schlusszeile:
                // Die Verbindung ist danach sauber, der nächste Ordner kann
                // auf ihr weitermachen.
                let postfach = match sitzung.examine(pfad).await {
                    Ok(postfach) => postfach,
                    Err(
                        async_imap::error::Error::No(grund) | async_imap::error::Error::Bad(grund),
                    ) => {
                        tracing::info!(%pfad, %grund, "Ordner lässt sich zum Suchen nicht öffnen");
                        ergebnis.abgelehnt.push(pfad.clone());
                        continue;
                    }
                    Err(fehler) => return Err(uebersetze(fehler)),
                };
                if sitzung.get_ref().zu {
                    return Err(verbindung_weg());
                }
                let mut uids = match uid_suchen(sitzung, &teile).await? {
                    Ok(uids) => uids,
                    Err(grund) => {
                        tracing::info!(%pfad, %grund, "Ordner lehnt die Suche ab");
                        ergebnis.abgelehnt.push(pfad.clone());
                        continue;
                    }
                };
                uids.sort_unstable_by(|links, rechts| rechts.cmp(links));
                uids.truncate(anzahl.max(1) as usize);
                if uids.is_empty() {
                    continue;
                }
                for kopfzeilen in kopfzeilen_holen(sitzung, &uids).await? {
                    ergebnis.funde.push(Serverfund {
                        pfad: pfad.clone(),
                        kopfzeilen,
                        uidvalidity: postfach.uid_validity,
                    });
                }
            }
            Ok(ergebnis)
        })
    }

    async fn nach_message_id(&self, pfad: &str, message_id: &str) -> Ergebnis<Fundlage> {
        // Steht in Anführungszeichen im Befehl; was sie verlassen könnte,
        // kommt gar nicht erst hinein. Gefragt ist dann niemand.
        if message_id.is_empty()
            || !message_id
                .chars()
                .all(|zeichen| zeichen.is_ascii_graphic() && !matches!(zeichen, '"' | '\\'))
        {
            return Ok(Fundlage::Unklar);
        }
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
            let gefunden: Vec<u32> = sitzung
                .uid_search(format!("HEADER Message-ID \"{message_id}\""))
                .await
                .map_err(uebersetze)?
                .into_iter()
                .collect();
            // HEADER sucht einen Teil: „xa1@rustymail" träfe auch, wer
            // „a1@rustymail" sucht. Was danach gelöscht oder verschoben
            // wird, muss genau diese sein.
            let mut treffer = if gefunden.is_empty() {
                Vec::new()
            } else {
                genau_diese(sitzung, uid_menge(&gefunden), message_id).await?
            };
            // Stalwart durchsucht die Kopfzeile Message-ID nicht, solange
            // dort niemand das Indizieren der Kopfzeilen einschaltet: Die
            // Suche ist immer leer (#1964, gemessen am 21.12.2026, auch
            // gegen mail.peppermint-digital.com). Ein Nein der Suche heisst
            // also nichts; dann vergleichen wir selbst. Ein leeres Ergebnis
            // ist danach nur sicher, wenn der ganze Ordner durchgesehen ist.
            let mut ganz = true;
            if treffer.is_empty() {
                (treffer, ganz) = selbst_vergleichen(sitzung, postfach.exists, message_id).await?;
            }
            treffer.sort_unstable();
            let fundorte = treffer
                .into_iter()
                .map(|uid| Fundort {
                    kennung: uid.to_string(),
                    uidvalidity: postfach.uid_validity,
                })
                .collect::<Vec<_>>();
            Ok(if fundorte.is_empty() && !ganz {
                Fundlage::Unklar
            } else {
                Fundlage::aus(fundorte)
            })
        })
    }

    async fn endgueltig_loeschen(&self, pfad: &str, fundort: &Fundort) -> Ergebnis<bool> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.select(pfad).await.map_err(uebersetze)?;
            if postfach.uid_validity != fundort.uidvalidity {
                return Ok(false);
            }
            let uid = &fundort.kennung;
            let faehigkeiten = sitzung.capabilities().await.map_err(uebersetze)?;
            // Bei Gmail ist ein Ordner ein Label: EXPUNGE in „Entwürfe"
            // nimmt nur das Label weg, und die Fassung bleibt (bei der
            // Vorgabe „archivieren") in „Alle Nachrichten" liegen. Endgültig
            // löscht Gmail nur, was im Papierkorb gelöscht wird.
            if faehigkeiten.has_str("X-GM-EXT-1")
                && let Some(papierkorb) = papierkorb_finden(sitzung).await?
                && papierkorb != pfad
            {
                let verschieben = faehigkeiten.has_str("MOVE");
                gmail_ueber_papierkorb_loeschen(sitzung, uid, &papierkorb, verschieben).await?;
                return Ok(true);
            }
            {
                let mut strom = sitzung
                    .uid_store(uid, "+FLAGS.SILENT (\\Deleted)")
                    .await
                    .map_err(uebersetze)?;
                while let Some(antwort) = strom.next().await {
                    antwort.map_err(uebersetze)?;
                }
            }
            if faehigkeiten.has_str("UIDPLUS") {
                let strom = sitzung.uid_expunge(uid).await.map_err(uebersetze)?;
                let mut strom = std::pin::pin!(strom);
                while let Some(antwort) = strom.next().await {
                    antwort.map_err(uebersetze)?;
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

    async fn entwuerfe_ordner_anlegen(&self) -> Ergebnis<String> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            // „Drafts", nicht „Entwürfe": Den Namen erkennt jedes Programm
            // auch ohne SPECIAL-USE, und er braucht kein modifiziertes UTF-7.
            match sitzung.create("Drafts").await {
                Ok(()) => Ok("Drafts".to_owned()),
                // Manche Server (Courier, ältere Cyrus) erlauben Ordner nur
                // unterhalb des Eingangs.
                Err(async_imap::error::Error::No(_)) => {
                    sitzung.create("INBOX.Drafts").await.map_err(uebersetze)?;
                    Ok("INBOX.Drafts".to_owned())
                }
                Err(fehler) => Err(uebersetze(fehler)),
            }
        })
    }

    async fn gesendet_ordner_anlegen(&self) -> Ergebnis<String> {
        // „Sent" aus demselben Grund wie „Drafts" oben.
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            match sitzung.create("Sent").await {
                Ok(()) => Ok("Sent".to_owned()),
                Err(async_imap::error::Error::No(_)) => {
                    sitzung.create("INBOX.Sent").await.map_err(uebersetze)?;
                    Ok("INBOX.Sent".to_owned())
                }
                Err(fehler) => Err(uebersetze(fehler)),
            }
        })
    }

    async fn eigene_schluesselwoerter(&self, pfad: &str) -> Ergebnis<bool> {
        let pfad = pfad.to_owned();
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            let postfach = sitzung.examine(&pfad).await.map_err(uebersetze)?;
            Ok(postfach
                .permanent_flags
                .iter()
                .any(|flagge| matches!(flagge, async_imap::types::Flag::MayCreate)))
        })
    }

    async fn ordner_sicherstellen(&self, name: &str) -> Ergebnis<String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Protokollfehler::Unerwartet(format!(
                "Ordnername „{name}“ nicht erlaubt"
            )));
        }
        let name = name.to_owned();
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            // Gibt es ihn schon, ist er da — egal unter welchem der beiden
            // Pfade. Erst nachsehen, dann anlegen: Ein NO auf CREATE sagt
            // nicht, ob der Ordner schon existiert oder verboten ist.
            let mut vorhanden = Vec::new();
            {
                let mut strom = sitzung
                    .list(Some(""), Some("*"))
                    .await
                    .map_err(uebersetze)?;
                while let Some(eintrag) = strom.next().await {
                    vorhanden.push(eintrag.map_err(uebersetze)?.name().to_owned());
                }
            }
            let unter_eingang = format!("INBOX.{name}");
            if vorhanden.contains(&name) {
                return Ok(name.clone());
            }
            if vorhanden.contains(&unter_eingang) {
                return Ok(unter_eingang);
            }
            match sitzung.create(&name).await {
                Ok(()) => Ok(name.clone()),
                // Wie beim Entwürfe-Ordner: manche Server erlauben Ordner nur
                // unterhalb des Eingangs.
                Err(async_imap::error::Error::No(_)) => {
                    sitzung.create(&unter_eingang).await.map_err(uebersetze)?;
                    Ok(unter_eingang)
                }
                Err(fehler) => Err(uebersetze(fehler)),
            }
        })
    }

    async fn kontonotiz(&self, schluessel: &str) -> Ergebnis<Kontonotiz> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            metadaten::lesen(sitzung, schluessel).await
        })
    }

    async fn kontonotiz_setzen(&self, schluessel: &str, wert: Option<&str>) -> Ergebnis<bool> {
        mit_sitzung!(self, Wiederholen::Ja, |sitzung| {
            metadaten::schreiben(sitzung, schluessel, wert).await
        })
    }

    async fn senden(&self, roh: &[u8], absender: &str, empfaenger: &[String]) -> Ergebnis<()> {
        let mut klient = self.postausgang().await?;

        klient
            .send(mail_send::smtp::message::Message::new(
                absender.to_owned(),
                empfaenger.to_vec(),
                roh.to_vec(),
            ))
            .await
            .map_err(uebersetze_smtp)?;

        Ok(())
    }

    async fn klingel(&self, pfad: &str) -> Ergebnis<Option<Box<dyn Klingel>>> {
        Ok(self
            .klingel_imap(pfad)
            .await?
            .map(|klingel| Box::new(klingel) as Box<dyn Klingel>))
    }

    async fn pruefen(&self) -> Ergebnis<()> {
        self.ordner().await?;
        // `connect` meldet sich an (EHLO, AUTH) — gesendet wird nichts.
        let klient = self.postausgang().await?;
        if let Err(fehler) = klient.quit().await {
            tracing::debug!(%fehler, "QUIT nach der Prüfung abgelehnt");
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
async fn papierkorb_finden(sitzung: &mut Sitzung) -> Ergebnis<Option<String>> {
    let mut strom = sitzung
        .list(Some(""), Some("*"))
        .await
        .map_err(uebersetze)?;
    let mut gefunden = None;
    while let Some(eintrag) = strom.next().await {
        let eintrag = eintrag.map_err(uebersetze)?;
        if gefunden.is_none()
            && eintrag
                .attributes()
                .iter()
                .any(|merkmal| matches!(merkmal, NameAttribute::Trash))
        {
            gefunden = Some(eintrag.name().to_owned());
        }
    }
    Ok(gefunden)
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
async fn gmail_ueber_papierkorb_loeschen(
    sitzung: &mut Sitzung,
    uid: &str,
    papierkorb: &str,
    verschieben: bool,
) -> Ergebnis<()> {
    let mut kennung = None;
    {
        let strom = sitzung
            .uid_fetch(uid, "(UID X-GM-MSGID)")
            .await
            .map_err(uebersetze)?;
        let mut strom = std::pin::pin!(strom);
        while let Some(antwort) = strom.next().await {
            let antwort = antwort.map_err(uebersetze)?;
            if let Some(id) = antwort.gmail_msg_id() {
                kennung = Some(*id);
            }
        }
    }
    // Liegt nicht mehr da: schon gelöscht, auf welchem Weg auch immer.
    let Some(kennung) = kennung else {
        return Ok(());
    };

    if verschieben {
        sitzung.uid_mv(uid, papierkorb).await.map_err(uebersetze)?;
    } else {
        // Ohne MOVE: kopieren und hier wegnehmen. Bei Gmail entfernt das
        // nur das Label „Entwürfe" — die Kopie im Papierkorb trägt sie.
        sitzung
            .uid_copy(uid, papierkorb)
            .await
            .map_err(uebersetze)?;
        markieren_und_entfernen(sitzung, uid).await?;
    }

    sitzung.select(papierkorb).await.map_err(uebersetze)?;
    let treffer = sitzung
        .uid_search(format!("X-GM-MSGID {kennung}"))
        .await
        .map_err(uebersetze)?;
    let mut treffer: Vec<u32> = treffer.into_iter().collect();
    treffer.sort_unstable();
    if treffer.is_empty() {
        return Ok(());
    }
    let menge = treffer
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    markieren_und_entfernen(sitzung, &menge).await
}

/// `\Deleted` setzen und genau diese UIDs entfernen (UID EXPUNGE, UIDPLUS —
/// Gmail kann das).
async fn markieren_und_entfernen(sitzung: &mut Sitzung, menge: &str) -> Ergebnis<()> {
    {
        let mut strom = sitzung
            .uid_store(menge, "+FLAGS.SILENT (\\Deleted)")
            .await
            .map_err(uebersetze)?;
        while let Some(antwort) = strom.next().await {
            antwort.map_err(uebersetze)?;
        }
    }
    let strom = sitzung.uid_expunge(menge).await.map_err(uebersetze)?;
    let mut strom = std::pin::pin!(strom);
    while let Some(antwort) = strom.next().await {
        antwort.map_err(uebersetze)?;
    }
    Ok(())
}

fn rolle_aus_merkmalen(merkmale: &[NameAttribute<'_>]) -> Option<String> {
    merkmale.iter().find_map(|merkmal| {
        let rolle = match merkmal {
            NameAttribute::Sent => "sent",
            NameAttribute::Drafts => "drafts",
            NameAttribute::Trash => "trash",
            NameAttribute::Junk => "junk",
            NameAttribute::Archive => "archive",
            NameAttribute::All => "all",
            NameAttribute::Flagged => "flagged",
            // Für Server, die eigene Merkmale schicken. Hier steht der
            // Gegenschrägstrich noch davor.
            NameAttribute::Extension(wert) => {
                let wert = wert.trim_start_matches('\\').to_ascii_lowercase();
                return matches!(
                    wert.as_str(),
                    "sent" | "drafts" | "trash" | "junk" | "archive" | "all" | "flagged"
                )
                .then_some(wert);
            }
            _ => return None,
        };
        Some(rolle.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_absender_hat_name_und_adresse() {
        let lies = |von: &str| {
            let roh = format!("From: {von}\r\nSubject: x\r\n\r\n");
            absender(&MessageParser::default().parse_headers(roh.as_bytes()).expect("Kopf"))
        };
        let soll = |name: Option<&str>| (name.map(str::to_owned), "a@b.de".to_owned());
        assert_eq!(lies("\"Sommer, Lena\" <a@b.de>"), soll(Some("Sommer, Lena")));
        assert_eq!(lies("=?utf-8?q?=C3=96zlem_=C3=9Cnal?= <a@b.de>"), soll(Some("Özlem Ünal")));
        assert_eq!(lies("a@b.de"), soll(None));
        assert_eq!(lies("\" \" <a@b.de>"), soll(None));
    }

    #[test]
    fn empfaenger_kommen_mit_namen_auch_aus_gruppen() {
        let roh = "To: =?utf-8?q?=C3=96zlem_=C3=9Cnal?= <o@b.de>, a@b.de\r\n\
                   Cc: Team: \"Muster, Max\" <m@b.de>, e@b.de;\r\n\r\n";
        let kopf = MessageParser::default().parse_headers(roh.as_bytes()).expect("Kopf");
        let soll = |name: Option<&str>, adresse: &str| Anschrift {
            name: name.map(str::to_owned),
            adresse: adresse.to_owned(),
        };
        assert_eq!(anschriften(kopf.to()), [soll(Some("Özlem Ünal"), "o@b.de"), soll(None, "a@b.de")]);
        assert_eq!(anschriften(kopf.cc()), [soll(Some("Muster, Max"), "m@b.de"), soll(None, "e@b.de")]);
        assert_eq!(anschriften(None), []);
    }

    #[test]
    fn uid_mengen_werden_zu_bereichen() {
        assert_eq!(uid_menge(&[1, 2, 3, 5, 7, 8]), "1:3,5,7:8");
        assert_eq!(uid_menge(&[42]), "42");
        assert_eq!(uid_menge(&[]), "");
    }

    #[test]
    fn lange_uid_mengen_werden_auf_mehrere_befehle_verteilt() {
        assert_eq!(uid_mengen(&[]), Vec::<String>::new());
        assert_eq!(uid_mengen(&[3, 4, 5, 9]), ["3:5,9"]);
        // Jede zweite UID fehlt: nichts lässt sich zusammenfassen.
        let uids: Vec<u32> = (0..10_000).map(|n| 100_000 + 2 * n).collect();
        let mengen = uid_mengen(&uids);
        assert!(mengen.len() > 1);
        assert!(mengen.iter().all(|menge| menge.len() <= 7_500));
        let wieder: Vec<u32> = mengen
            .iter()
            .flat_map(|menge| menge.split(','))
            .map(|uid| uid.parse().unwrap())
            .collect();
        assert_eq!(wieder, uids);
    }

    #[test]
    fn die_typisierten_merkmale_werden_erkannt() {
        // Genau der Fall, der still ausfiel: imap-proto liefert `\Sent` als
        // eigene Variante, nicht als Extension.
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::Sent]).as_deref(),
            Some("sent")
        );
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::Trash]).as_deref(),
            Some("trash")
        );
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::Drafts]).as_deref(),
            Some("drafts")
        );
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::Junk]).as_deref(),
            Some("junk")
        );
    }

    #[test]
    fn unbekannte_merkmale_ueber_die_erweiterung() {
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::Extension("\\Archive".into())]).as_deref(),
            Some("archive")
        );
    }

    #[test]
    fn gewoehnliche_merkmale_ergeben_keine_rolle() {
        assert_eq!(
            rolle_aus_merkmalen(&[NameAttribute::NoInferiors, NameAttribute::Unmarked]),
            None
        );
        assert_eq!(rolle_aus_merkmalen(&[]), None);
    }
}

fn als_imap_flagge(flagge: &Flagge) -> String {
    match flagge {
        Flagge::Gelesen => "\\Seen".to_owned(),
        Flagge::Markiert => "\\Flagged".to_owned(),
        Flagge::Beantwortet => "\\Answered".to_owned(),
        Flagge::Entwurf => "\\Draft".to_owned(),
        Flagge::Geloescht => "\\Deleted".to_owned(),
        // $Forwarded ist ein Schlüsselwort, kein Systemflag — ohne
        // Gegenschrägstrich.
        Flagge::Weitergeleitet => "$Forwarded".to_owned(),
        Flagge::Eigen(name) => name.clone(),
    }
}

fn aus_flagge(flagge: &async_imap::types::Flag<'_>) -> Flagge {
    use async_imap::types::Flag;
    match flagge {
        Flag::Seen => Flagge::Gelesen,
        Flag::Flagged => Flagge::Markiert,
        Flag::Answered => Flagge::Beantwortet,
        Flag::Draft => Flagge::Entwurf,
        Flag::Deleted => Flagge::Geloescht,
        Flag::Custom(name) if name.eq_ignore_ascii_case("$forwarded") => Flagge::Weitergeleitet,
        Flag::Custom(name) => Flagge::Eigen(name.to_string()),
        sonstige => Flagge::Eigen(format!("{sonstige:?}")),
    }
}

/// Anzeigename und Adresse des ersten Absenders.
fn absender(kopf: &mail_parser::Message<'_>) -> (Option<String>, String) {
    let erster = kopf.from().and_then(|liste| liste.first());
    let name = erster
        .and_then(|person| person.name())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let adresse = erster.and_then(|person| person.address()).unwrap_or_default();
    (name, adresse.to_owned())
}

/// Alle mit Adresse. `mailboxes()` löst Gruppen auf („Team: a@x, b@x;“).
fn anschriften(liste: Option<mail_parser::AddressList<'_>>) -> Vec<Anschrift> {
    let Some(liste) = liste else {
        return Vec::new();
    };
    liste
        .mailboxes()
        .filter_map(|person| {
            Some(Anschrift {
                name: person
                    .name()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                adresse: person.address()?.to_owned(),
            })
        })
        .collect()
}

fn aus_antwort(antwort: &async_imap::types::Fetch) -> Option<Kopfzeilen> {
    let uid = antwort.uid?;
    let kennung = uid.to_string();
    let rohkopf = antwort.header().unwrap_or_default();

    // Geparst wird mit `mail-parser`, nicht mit ENVELOPE: Betreffzeilen
    // kommen als `=?UTF-8?B?…?=` und in Zeichensätzen, die vor 1998 Mode
    // waren. Das einmal richtig zu machen ist eine Bibliothek wert.
    let geparst = MessageParser::default().parse_headers(rohkopf);

    let (betreff, (von_name, von), gesendet_am, message_id, in_reply_to, references) = match &geparst {
        Some(kopf) => (
            kopf.subject().unwrap_or_default().to_owned(),
            absender(kopf),
            kopf.date().map(|datum| datum.to_timestamp() * 1000),
            kopf.message_id().map(str::to_owned),
            kopf.in_reply_to()
                .and_then(|liste| liste.first().map(|wert| wert.to_string())),
            kopf.references()
                .map(|liste| liste.iter().map(|wert| wert.to_string()).collect())
                .unwrap_or_default(),
        ),
        None => (String::new(), (None, String::new()), None, None, None, Vec::new()),
    };

    Some(Kopfzeilen {
        kennung,
        message_id,
        in_reply_to,
        references,
        betreff,
        von_name,
        von,
        an: anschriften(geparst.as_ref().and_then(|kopf| kopf.to())),
        kopie: anschriften(geparst.as_ref().and_then(|kopf| kopf.cc())),
        // Ohne Date-Kopfzeile das Empfangsdatum des Servers nehmen. Eine
        // Nachricht ohne beides gibt es nicht; eine ohne Date schon.
        gesendet_am: gesendet_am
            .or_else(|| {
                antwort
                    .internal_date()
                    .map(|datum| datum.timestamp_millis())
            })
            .unwrap_or(0),
        groesse: antwort.size.unwrap_or(0),
        flaggen: antwort.flags().map(|flagge| aus_flagge(&flagge)).collect(),
    })
}

fn uebersetze_smtp(fehler: mail_send::Error) -> Protokollfehler {
    use mail_send::Error;
    match fehler {
        Error::Io(innen) => Protokollfehler::NichtErreichbar(innen.to_string()),
        Error::AuthenticationFailed(innen) => {
            Protokollfehler::AnmeldungAbgelehnt(innen.to_string())
        }
        Error::UnexpectedReply(antwort) => Protokollfehler::Unerwartet(format!("{antwort:?}")),
        sonstige => Protokollfehler::NichtErreichbar(sonstige.to_string()),
    }
}

/// Ein Stück eines Suchbefehls: Text, der so in der Zeile steht, oder ein
/// Literal (RFC 3501 §4.3), dessen Bytes erst nach der Aufforderung des
/// Servers folgen dürfen.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Suchteil {
    Text(String),
    Literal(String),
}

/// Höchstens so viele Wörter gehen zum Server — wie bei der lokalen Suche.
const SUCHWOERTER_MAX: usize = 8;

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
fn suchteile(abfrage: &str) -> Vec<Suchteil> {
    let mut woerter: Vec<String> = Vec::new();
    for wort in abfrage.split_whitespace() {
        let wort: String = wort
            .chars()
            .filter(|zeichen| !zeichen.is_control())
            .collect();
        if wort.is_empty() || woerter.contains(&wort) {
            continue;
        }
        woerter.push(wort);
        if woerter.len() == SUCHWOERTER_MAX {
            break;
        }
    }
    if woerter.is_empty() {
        return Vec::new();
    }

    let mut teile = Vec::new();
    let mut zeile = String::new();
    if woerter.iter().any(|wort| !wort.is_ascii()) {
        zeile.push_str("CHARSET UTF-8 ");
    }
    for (stelle, wort) in woerter.iter().enumerate() {
        if stelle > 0 {
            zeile.push(' ');
        }
        zeile.push_str("TEXT ");
        if wort.is_ascii() {
            zeile.push('"');
            for zeichen in wort.chars() {
                if matches!(zeichen, '"' | '\\') {
                    zeile.push('\\');
                }
                zeile.push(zeichen);
            }
            zeile.push('"');
        } else {
            teile.push(Suchteil::Text(std::mem::take(&mut zeile)));
            teile.push(Suchteil::Literal(wort.clone()));
        }
    }
    if !zeile.is_empty() {
        teile.push(Suchteil::Text(zeile));
    }
    teile
}

/// Die Zeilen, wie sie über die Leitung gehen: Jede Zeile ausser der
/// letzten endet mit der Längenangabe `{n}` des Literals, das die nächste
/// Zeile anfängt.
fn suchzeilen(teile: &[Suchteil]) -> Vec<String> {
    let mut zeilen = Vec::new();
    let mut zeile = String::from("UID SEARCH ");
    for teil in teile {
        match teil {
            Suchteil::Text(text) => zeile.push_str(text),
            Suchteil::Literal(wort) => {
                zeile.push_str(&format!("{{{}}}", wort.len()));
                zeilen.push(std::mem::take(&mut zeile));
                zeile.push_str(wort);
            }
        }
    }
    zeilen.push(zeile);
    zeilen
}

/// `UID SEARCH` mit Literalen, von Hand geführt: async-imap schickt einen
/// Befehl als eine Zeile und kennt keine Literale darin. Nach jeder Zeile,
/// die mit `{n}` endet, wartet der Client auf die Aufforderung `+` — ohne
/// die Erweiterung LITERAL+ darf er die Bytes vorher nicht schicken.
///
/// Aussen ein Verbindungsfehler; innen `Err(grund)`, wenn der Server den
/// Befehl abgelehnt hat (`NO`/`BAD`, etwa `BADCHARSET`). Danach ist die
/// Verbindung sauber: Gelesen wird bis zur eigenen Schlusszeile.
async fn uid_suchen(
    sitzung: &mut Sitzung,
    teile: &[Suchteil],
) -> Ergebnis<Result<Vec<u32>, String>> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};

    let zeilen = suchzeilen(teile);
    let mut zeilen = zeilen.iter();
    let erste = zeilen.next().expect("mindestens eine Zeile");
    let marke = sitzung.run_command(erste).await.map_err(uebersetze)?;
    let mut uids = Vec::new();

    for zeile in zeilen {
        // Auf die Aufforderung warten. Statt ihrer kann schon die
        // Schlusszeile kommen: Dann hat der Server abgelehnt, bevor er das
        // Literal sehen wollte.
        loop {
            let antwort = sitzung
                .read_response()
                .await
                .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
                .ok_or_else(verbindung_weg)?;
            match antwort.parsed() {
                Response::Continue(_) => break,
                Response::Done {
                    tag,
                    status,
                    outcome,
                } if *tag == marke => {
                    let grund = outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned();
                    return Ok(Err(match status {
                        Status::Ok => "Literal nicht angenommen".to_owned(),
                        _ => grund,
                    }));
                }
                _ => {}
            }
        }
        sitzung
            .run_command_untagged(zeile)
            .await
            .map_err(uebersetze)?;
    }

    loop {
        let antwort = sitzung
            .read_response()
            .await
            .map_err(|fehler| Protokollfehler::NichtErreichbar(fehler.to_string()))?
            .ok_or_else(verbindung_weg)?;
        match antwort.parsed() {
            Response::MailboxData(MailboxDatum::Search(gefunden)) => uids.extend(gefunden),
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == marke => {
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
async fn fehlende_holen(
    sitzung: &mut Sitzung,
    pfad: &str,
    bekannte: &HashSet<String>,
    nochmal: &HashSet<String>,
    anzahl: u32,
) -> Ergebnis<Nachschub> {
    let neueste = bekannte
        .iter()
        .filter_map(|kennung| kennung.parse::<u32>().ok())
        .max();
    let postfach = sitzung.examine(pfad).await.map_err(uebersetze)?;
    let uidvalidity = postfach.uid_validity;
    let mut uids: Vec<u32> = Vec::new();
    let mut bis = neueste.unwrap_or(0);
    let mut breite = bekannte.len() as u32 + 2 * anzahl;
    let (mut fehlt, mut vollstaendig) = (Vec::new(), true);
    while bis > 0 {
        let ab = bis.saturating_sub(breite).max(1);
        let mut fenster = uids_finden(sitzung, &format!("UID {ab}:{bis}")).await?;
        fenster.sort_unstable_by(|links, rechts| rechts.cmp(links));
        uids.extend(fenster);
        (fehlt, vollstaendig) =
            was_fehlt(uids.iter().map(u32::to_string), bekannte, nochmal, anzahl);
        if !vollstaendig {
            break;
        }
        bis = ab - 1;
        breite = breite.saturating_mul(2);
    }

    let mut holen: Vec<u32> = fehlt.iter().filter_map(|uid| uid.parse().ok()).collect();
    holen.sort_unstable();
    let mut kopfzeilen = match holen.as_slice() {
        [] => Vec::new(),
        uids => kopfzeilen_holen(sitzung, uids).await?,
    };
    // Ein abgelehntes FETCH sieht aus wie ein leeres.
    if kopfzeilen.is_empty() && !holen.is_empty() {
        return Err(Protokollfehler::Unerwartet(
            "Der Server gibt die Kopfzeilen nicht heraus".to_owned(),
        ));
    }
    vollstaendig &= kopfzeilen.len() == holen.len();
    kopfzeilen.sort_by_key(|zeile| {
        std::cmp::Reverse(zeile.kennung.parse::<u32>().unwrap_or(0))
    });
    Ok(Nachschub {
        kopfzeilen,
        vollstaendig,
        uidvalidity,
    })
}

/// `uids` aufsteigend; `ab`: die bisherige Marke, sie geht nie zurück.
fn kennungsliste(uids: &[u32], uidvalidity: Option<u32>, ab: u32) -> Kennungsliste {
    let danach = uids.last().map_or(ab, |uid| uid.saturating_add(1));
    Kennungsliste {
        kennungen: uids.iter().map(u32::to_string).collect(),
        uidvalidity,
        marke: Some(danach.max(ab).to_string()),
    }
}

fn als_uid(kennung: &str) -> Ergebnis<u32> {
    kennung
        .parse()
        .map_err(|_| Protokollfehler::Unerwartet(format!("{kennung} ist keine UID")))
}

/// Ein FETCH brachte nichts. Ein abgelehntes sieht bei async-imap genauso aus
/// wie eines auf Gelöschtes; die Suche kennt den Unterschied.
async fn nicht_abgelehnt(sitzung: &mut Sitzung, uids: &[u32]) -> Ergebnis<()> {
    for menge in uid_mengen(uids) {
        if !uids_finden(sitzung, &format!("UID {menge}")).await?.is_empty() {
            return Err(Protokollfehler::Unerwartet(
                "Der Server gibt vorhandene Nachrichten nicht heraus".to_owned(),
            ));
        }
    }
    Ok(())
}

/// `UID SEARCH` mit festen Schlüsseln. `uid_search` aus async-imap gibt für
/// ein `NO` eine leere Menge zurück — „der Ordner ist leer" statt „der
/// Server mag gerade nicht".
async fn uids_finden(sitzung: &mut Sitzung, schluessel: &str) -> Ergebnis<Vec<u32>> {
    uid_suchen(sitzung, &[Suchteil::Text(schluessel.to_owned())])
        .await?
        .map_err(|grund| Protokollfehler::Unerwartet(format!("Suche abgelehnt: {grund}")))
}

/// So viele der neuesten Nachrichten sieht `selbst_vergleichen` an, je
/// Abruf `SEITE`. Mehr kostet je Fund ein paar hundert Kilobyte und Sekunden.
/// Was wir suchen, ist fast immer eben erst abgelegt worden: ein Entwurf,
/// eine Kopie in „Gesendet".
const SELBST_VERGLEICHEN_HOECHSTENS: u32 = 5_000;
const SELBST_VERGLEICHEN_SEITE: u32 = 500;

/// Die UIDs der Nachrichten im geöffneten Ordner, deren Message-ID genau
/// `message_id` ist, gesucht unter den neuesten `SELBST_VERGLEICHEN_HOECHSTENS`.
/// Geholt wird nur die eine Kopfzeile, von der neuesten Seite an abwärts.
///
/// Genau heisst: dieselbe Kennung, nicht ein Teil davon. Der zweite Wert
/// sagt, ob der ganze Ordner durchgesehen ist. Liegt die Nachricht weiter
/// hinten, ist die Liste leer und er `false`: unklar, nie „eine andere".
async fn selbst_vergleichen(
    sitzung: &mut Sitzung,
    anzahl: u32,
    message_id: &str,
) -> Ergebnis<(Vec<u32>, bool)> {
    let untergrenze = anzahl
        .saturating_sub(SELBST_VERGLEICHEN_HOECHSTENS)
        .saturating_add(1);
    let mut treffer = Vec::new();
    let mut ende = anzahl;
    while ende >= untergrenze && ende > 0 {
        let anfang = ende
            .saturating_sub(SELBST_VERGLEICHEN_SEITE - 1)
            .max(untergrenze);
        let strom = sitzung
            .fetch(format!("{anfang}:{ende}"), MESSAGE_ID_ABRUF)
            .await
            .map_err(uebersetze)?;
        treffer.extend(mit_message_id(strom, message_id).await?);
        ende = anfang - 1;
    }
    Ok((treffer, untergrenze <= 1))
}

const MESSAGE_ID_ABRUF: &str = "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])";

/// Von den UIDs `menge` die, deren Message-ID genau `message_id` ist.
async fn genau_diese(sitzung: &mut Sitzung, menge: String, message_id: &str) -> Ergebnis<Vec<u32>> {
    let strom = sitzung
        .uid_fetch(menge, MESSAGE_ID_ABRUF)
        .await
        .map_err(uebersetze)?;
    mit_message_id(strom, message_id).await
}

/// Die UIDs der Antworten auf `MESSAGE_ID_ABRUF`, deren Message-ID genau
/// `message_id` ist (mit oder ohne spitze Klammern gesucht).
async fn mit_message_id(
    strom: impl futures::Stream<Item = async_imap::error::Result<async_imap::types::Fetch>>,
    message_id: &str,
) -> Ergebnis<Vec<u32>> {
    let gesucht = message_id.trim_start_matches('<').trim_end_matches('>');
    let mut strom = std::pin::pin!(strom);
    let mut treffer = Vec::new();
    while let Some(antwort) = strom.next().await {
        let antwort = antwort.map_err(uebersetze)?;
        let Some(uid) = antwort.uid else { continue };
        let gleich = MessageParser::default()
            .parse_headers(antwort.header().unwrap_or_default())
            .is_some_and(|kopf| kopf.message_id() == Some(gesucht));
        if gleich {
            treffer.push(uid);
        }
    }
    Ok(treffer)
}

/// Die Kopfzeilen bestimmter UIDs des geöffneten Ordners.
async fn kopfzeilen_holen(sitzung: &mut Sitzung, uids: &[u32]) -> Ergebnis<Vec<Kopfzeilen>> {
    let menge = uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut strom = sitzung
        .uid_fetch(
            menge,
            format!("(UID FLAGS INTERNALDATE RFC822.SIZE {KOPFFELDER})"),
        )
        .await
        .map_err(uebersetze)?;
    let mut kopfzeilen = Vec::new();
    while let Some(antwort) = strom.next().await {
        let antwort = antwort.map_err(uebersetze)?;
        if let Some(zeile) = aus_antwort(&antwort) {
            kopfzeilen.push(zeile);
        }
    }
    Ok(kopfzeilen)
}

/// Siehe `mit_anhang`, auf einer offenen Sitzung. `unlesbar`: Der Fehler ist
/// eine Antwort, die imap-proto nicht versteht.
async fn strukturen_lesen(
    sitzung: &mut Sitzung,
    pfad: &str,
    uids: &[u32],
    gelesen: &mut HashMap<u32, Option<bool>>,
    unlesbar: &mut bool,
) -> Ergebnis<()> {
    sitzung.examine(pfad).await.map_err(uebersetze)?;
    for menge in uid_mengen(uids) {
        let mut strom = sitzung
            .uid_fetch(menge, "(UID BODYSTRUCTURE)")
            .await
            .map_err(uebersetze)?;
        while let Some(antwort) = strom.next().await {
            let antwort = match antwort {
                Ok(antwort) => antwort,
                Err(async_imap::error::Error::Io(innen))
                    if innen.to_string().contains("during parsing of") =>
                {
                    *unlesbar = true;
                    // Ohne den Wortlaut: Darin steht die Antwort, also Post.
                    return Err(Protokollfehler::Unerwartet(
                        "BODYSTRUCTURE nicht lesbar".to_owned(),
                    ));
                }
                Err(fehler) => return Err(uebersetze(fehler)),
            };
            let Some(uid) = antwort.uid else { continue };
            // Zwischendurch kann der Server geänderte Flaggen melden, ohne
            // den Aufbau: Das ist noch kein Befund.
            let befund = gelesen.entry(uid).or_default();
            if let Some(struktur) = antwort.bodystructure() {
                *befund = Some(anhang::in_bodystructure(struktur));
            }
        }
    }
    Ok(())
}

fn uebersetze(fehler: async_imap::error::Error) -> Protokollfehler {
    use async_imap::error::Error;
    match fehler {
        Error::Io(innen) => Protokollfehler::NichtErreichbar(innen.to_string()),
        Error::ConnectionLost => {
            Protokollfehler::NichtErreichbar("Verbindung abgebrochen".to_owned())
        }
        Error::No(text) | Error::Bad(text) => Protokollfehler::Unerwartet(format!("{text:?}")),
        sonstige => Protokollfehler::Unerwartet(sonstige.to_string()),
    }
}
