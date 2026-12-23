//! Die Rückkehr aus dem Browser (RFC 8252 §7.3): ein Lauscher auf dem eigenen
//! Gerät, der genau eine Antwort annimmt.
//!
//! **Für alle drei Hüllen derselbe.** Desktop, Android und iOS schicken den
//! Anbieter auf `http://localhost:<port>` (Microsoft) bzw.
//! `http://127.0.0.1:<port>` (Google) — damit reicht bei beiden EINE
//! Registrierung, und bei Microsoft muss niemand eine Umleitung für jede
//! Plattform eintragen. Ein eigenes Adress-Schema für die Handys ginge bei
//! Google ohnehin nicht mehr: Für Android-Clients hat Google es abgeschaltet.
//!
//! Der Unterschied liegt nur in der Antwort an den Browser. Der Desktop zeigt
//! eine Seite „Zurück zu RustyMail". Auf dem Handy leitet der Lauscher weiter
//! auf eine Adresse der App (`zurueck`): Das holt sie nach vorn bzw. beendet
//! die `ASWebAuthenticationSession`. In dieser Adresse steht nichts von der
//! Anmeldung — den Code hat zu dem Zeitpunkt schon der Lauscher, und eine
//! fremde App mit demselben Schema bekäme nichts.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener as StdListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::error::{CoreError, Result};
use crate::login::BrowserLogin;
use crate::registration::{LOGIN_TIMEOUT, Provider};

/// So lange darf eine Verbindung schweigen. Browser öffnen gern eine auf
/// Vorrat, über die nie etwas kommt.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);

/// Längere Anfragen liest der Lauscher nicht. Ein Code samt `state` hat
/// höchstens ein paar Kilobyte.
const MAX_REQUEST: usize = 32 * 1024;

/// Wie oft ein verlorener Lauscher neu gebunden wird, bevor das Warten
/// aufgibt. iOS darf die Sockets einer App einsammeln, die im Hintergrund
/// ruht; kommt sie zurück, wird auf DEMSELBEN Port neu gelauscht — die
/// Umleitung beim Anbieter trägt ihn.
const MAX_REBINDS: u32 = 30;

const PAGE_HEADER: &str = "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\">\
<title>RustyMail</title><style>body{font:16px system-ui,sans-serif;display:grid;\
place-content:center;min-height:90vh;text-align:center;color-scheme:light dark}</style>";

/// Der Lauscher für eine Anmeldung.
#[derive(Debug)]
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct LoopbackListener {
    listener: Mutex<Listener>,
    port: u16,
    /// Wohin der Browser nach der Rückkehr weitergeleitet wird; `None` zeigt
    /// stattdessen die Seite.
    back: Option<String>,
    cancellation: watch::Sender<bool>,
}

#[derive(Debug)]
struct Listener {
    v4: StdListener,
    /// Browser lösen `localhost` (Microsoft) oft zuerst zu `::1` auf. Fehlt,
    /// wenn das Gerät kein IPv6 hat — dann gibt es dort auch nichts zu hören.
    v6: Option<StdListener>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl LoopbackListener {
    /// Lauscht auf einem freien Port, nur vom eigenen Gerät erreichbar.
    ///
    /// `zurueck`: die Adresse der App, auf die der Browser danach weiter
    /// soll (Handy). Ohne bekommt er eine Seite, die zurück zur App bittet
    /// (Desktop).
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open(back: Option<String>) -> Result<Arc<Self>> {
        let no_port = |error: std::io::Error| CoreError::InvalidInput {
            reason: format!("Kein freier Port für die Rückkehr aus dem Browser: {error}"),
        };
        let mut attempts = 0;
        let (listener, port) = loop {
            let v4 = StdListener::bind((Ipv4Addr::LOCALHOST, 0))
                .and_then(non_blocking)
                .map_err(no_port)?;
            let port = v4.local_addr().map_err(no_port)?.port();
            match bind_v6(port) {
                Ok(v6) => break (Listener { v4, v6 }, port),
                // Der Port gehört auf der anderen Seite jemand anderem. Ihm
                // den Code zu überlassen wäre falsch — also ein neuer Port.
                Err(error) if attempts < 20 => {
                    tracing::debug!(%error, port, "::1 belegt — neuer Port");
                    attempts += 1;
                }
                Err(error) => return Err(no_port(error)),
            }
        };
        Ok(Arc::new(Self {
            listener: Mutex::new(listener),
            port,
            back,
            cancellation: watch::channel(false).0,
        }))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Die Umleitung, die `Kern::anmeldung_beginnen` für `anbieter` braucht.
    pub fn redirect(&self, provider: Provider) -> String {
        provider.redirect(self.port)
    }

    /// Wartet auf die Rückkehr zu `anmeldung` und gibt ihre Adresse zurück —
    /// für `Kern::anmeldung_abschliessen`. Alles andere, ein falsches
    /// `state`, die Frage nach einem Symbol, bekommt eine Absage, und das
    /// Warten geht weiter.
    ///
    /// Endet nach einer Viertelstunde (so lange gilt die Anmeldung auch im
    /// Kern) oder mit `abbrechen` als `Fehler::Eingabe`.
    pub async fn wait(&self, login: BrowserLogin) -> Result<String> {
        let mut cancellation = self.cancellation.subscribe();
        let cancelled = async move {
            // Der Sender lebt so lange wie `self`; ein Fehler hiesse, es gibt
            // niemanden mehr, der abbrechen könnte.
            let _ = cancellation.wait_for(|granted| *granted).await;
        };
        tokio::select! {
            result = tokio::time::timeout(LOGIN_TIMEOUT, self.listen(login)) => {
                result.unwrap_or_else(|_| Err(CoreError::Unreachable {
                    reason: "Aus dem Browser kam keine Antwort. Bitte noch einmal versuchen.".into(),
                }))
            }
            () = cancelled => Err(CoreError::InvalidInput {
                reason: "Die Anmeldung wurde abgebrochen.".into(),
            }),
        }
    }

    /// Beendet ein laufendes `warten` (und jedes spätere).
    pub fn cancel(&self) {
        self.cancellation.send_replace(true);
    }
}

impl LoopbackListener {
    async fn listen(&self, login: BrowserLogin) -> Result<String> {
        let login = Arc::new(login);
        let (done, mut callback) = tokio::sync::mpsc::channel(1);
        let mut rebound = 0;
        loop {
            let (v4, v6) = self.tokio_listener()?;
            let error = loop {
                let (stream, _) = tokio::select! {
                    address = callback.recv() => {
                        // Der Sender lebt in dieser Funktion, `None` gibt es nicht.
                        if let Some(address) = address {
                            return Ok(address);
                        }
                        continue;
                    }
                    connection = v4.accept() => match connection {
                        Ok(connection) => connection,
                        Err(error) => break error,
                    },
                    connection = async {
                        match &v6 {
                            Some(v6) => v6.accept().await,
                            None => std::future::pending().await,
                        }
                    } => match connection {
                        Ok(connection) => connection,
                        Err(error) => break error,
                    },
                };
                let (done, login) = (done.clone(), login.clone());
                let (port, back) = (self.port, self.back.clone());
                tokio::spawn(async move {
                    let served = tokio::time::timeout(
                        CONNECTION_TIMEOUT,
                        serve(stream, port, &login, back.as_deref()),
                    )
                    .await;
                    if let Ok(Some(address)) = served {
                        let _ = done.send(address).await;
                    }
                });
            };
            rebound += 1;
            if rebound > MAX_REBINDS {
                return Err(CoreError::Unreachable {
                    reason: format!("Die Rückkehr aus dem Browser ist nicht zu hören: {error}"),
                });
            }
            tracing::warn!(%error, port = self.port, "Lauscher verloren — neu binden");
            tokio::time::sleep(Duration::from_millis(500)).await;
            if let Err(error) = self.rebind() {
                tracing::warn!(%error, port = self.port, "Neu binden gescheitert");
            }
        }
    }

    /// Die Lauscher für tokio. Kopien der Sockets: Ein zweites `warten` und
    /// ein `neu_binden` brauchen die Originale noch.
    fn tokio_listener(&self) -> Result<(TcpListener, Option<TcpListener>)> {
        let listener = self.listener.lock().map_err(|_| CoreError::Store {
            reason: "Sperre des Rückwegs vergiftet".into(),
        })?;
        let convert = |std: &StdListener| -> std::io::Result<TcpListener> {
            TcpListener::from_std(std.try_clone()?)
        };
        let not_listening = |error: std::io::Error| CoreError::Unreachable {
            reason: format!("Die Rückkehr aus dem Browser ist nicht zu hören: {error}"),
        };
        let v4 = convert(&listener.v4).map_err(not_listening)?;
        let v6 = match &listener.v6 {
            Some(v6) => Some(convert(v6).map_err(not_listening)?),
            None => None,
        };
        Ok((v4, v6))
    }

    /// Bindet beide Lauscher auf demselben Port neu.
    fn rebind(&self) -> std::io::Result<()> {
        let v4 = non_blocking(StdListener::bind((Ipv4Addr::LOCALHOST, self.port))?)?;
        let v6 = bind_v6(self.port)?;
        if let Ok(mut listener) = self.listener.lock() {
            *listener = Listener { v4, v6 };
        }
        Ok(())
    }
}

fn non_blocking(listener: StdListener) -> std::io::Result<StdListener> {
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// `::1` auf `port`. Ohne IPv6 auf dem Gerät `Ok(None)`; belegt ist ein
/// Fehler.
fn bind_v6(port: u16) -> std::io::Result<Option<StdListener>> {
    match StdListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
        Ok(v6) => Ok(Some(non_blocking(v6)?)),
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => Err(error),
        Err(error) => {
            tracing::debug!(%error, "kein IPv6 — der Lauscher hört nur auf 127.0.0.1");
            Ok(None)
        }
    }
}

/// Liest eine Anfrage und beantwortet sie. Die Adresse kommt erst NACH der
/// Antwort zurück, damit der Browser seine Seite noch bekommt.
async fn serve(
    mut stream: TcpStream,
    port: u16,
    login: &BrowserLogin,
    back: Option<&str>,
) -> Option<String> {
    let mut request = Vec::new();
    let mut buffer = [0u8; 4096];
    while !request.windows(4).any(|piece| piece == b"\r\n\r\n") {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 || request.len() > MAX_REQUEST {
            return None;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let text = String::from_utf8_lossy(&request);
    let address = text
        .strip_prefix("GET /")
        .and_then(|rest| rest.split(' ').next())
        .map(|path| format!("http://127.0.0.1:{port}/{path}"))
        .filter(|address| login.is_meant(address));

    let (status, next, page) = match (&address, back) {
        (None, _) => ("404 Not Found", String::new(), String::new()),
        (Some(_), None) => (
            "200 OK",
            String::new(),
            format!(
                "{PAGE_HEADER}<h1>Zurück zu RustyMail</h1>\
                 <p>Dort geht es weiter. Dieses Fenster kannst du schließen.</p>"
            ),
        ),
        (Some(_), Some(back)) => {
            let target = html_escape(back);
            (
                "302 Found",
                format!("location: {}\r\n", back.replace(['\r', '\n'], "")),
                format!(
                    "{PAGE_HEADER}<h1>Angemeldet</h1>\
                     <p><a href=\"{target}\">Zurück zu RustyMail</a></p>"
                ),
            )
        }
    };
    let response = format!(
        "HTTP/1.1 {status}\r\n{next}content-type: text/html; charset=utf-8\r\n\
         content-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\n\
         connection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    address
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login() -> BrowserLogin {
        BrowserLogin {
            address: String::new(),
            id: "richtig".into(),
        }
    }

    async fn call(target: (std::net::IpAddr, u16), path: &str) -> String {
        let mut stream = TcpStream::connect(target).await.expect("Verbindung");
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes())
            .await
            .expect("Anfrage");
        let mut response = String::new();
        stream.read_to_string(&mut response).await.expect("Antwort");
        response
    }

    fn target(loopback: &LoopbackListener) -> (std::net::IpAddr, u16) {
        (Ipv4Addr::LOCALHOST.into(), loopback.port())
    }

    #[tokio::test]
    async fn takes_the_callback_and_rejects_a_wrong_state() {
        let loopback = LoopbackListener::open(None).expect("Rückweg");
        let target = target(&loopback);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });

        // Eine Verbindung auf Vorrat, über die nie etwas kommt.
        let _silent = TcpStream::connect(target).await.expect("Verbindung");
        assert!(
            call(target, "/favicon.ico")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(
            call(target, "/?code=fremd&state=falsch")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(!wait.is_finished(), "ein falscher state beendet nichts");

        let response = call(target, "/?code=c&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("Zurück zu RustyMail"));
        assert!(!response.contains("location:"), "{response}");
        let address = wait.await.expect("Aufgabe").expect("Rückkehr");
        assert!(address.ends_with("/?code=c&state=richtig"), "{address}");
    }

    #[tokio::test]
    async fn localhost_may_also_be_ipv6() {
        let loopback = LoopbackListener::open(None).expect("Rückweg");
        if loopback.listener.lock().expect("Sperre").v6.is_none() {
            eprintln!("kein IPv6 auf diesem Rechner — nichts zu prüfen");
            return;
        }
        let target = (Ipv6Addr::LOCALHOST.into(), loopback.port());
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        let response = call(target, "/?error=access_denied&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(wait.await.expect("Aufgabe").is_ok());
    }

    #[tokio::test]
    async fn on_mobile_it_returns_to_the_app_without_the_code() {
        let loopback =
            LoopbackListener::open(Some("de.rustymail.app://anmeldung".into())).expect("Rückweg");
        let target = target(&loopback);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });

        // Wer nur anklopft, wird nicht in die App geschickt.
        let foreign = call(target, "/?code=x&state=falsch").await;
        assert!(!foreign.contains("location:"), "{foreign}");

        let response = call(target, "/?code=geheim&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 302"), "{response}");
        assert!(
            response.contains("location: de.rustymail.app://anmeldung\r\n"),
            "{response}"
        );
        // Falls der Browser nicht weiterleitet: ein Link zum Tippen.
        assert!(response.contains("href=\"de.rustymail.app://anmeldung\""));
        assert!(
            !response.contains("geheim"),
            "der Code bleibt beim Lauscher"
        );
        let address = wait.await.expect("Aufgabe").expect("Rückkehr");
        assert!(address.contains("code=geheim"), "{address}");
    }

    #[tokio::test]
    async fn the_redirect_carries_the_listener_port() {
        let loopback = LoopbackListener::open(None).expect("Rückweg");
        let port = loopback.port();
        assert_eq!(
            loopback.redirect(Provider::Microsoft),
            format!("http://localhost:{port}")
        );
        assert_eq!(
            loopback.redirect(Provider::Google),
            format!("http://127.0.0.1:{port}")
        );
    }

    #[tokio::test]
    async fn cancel_ends_the_wait() {
        let loopback = LoopbackListener::open(None).expect("Rückweg");
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        tokio::task::yield_now().await;
        loopback.cancel();
        let error = tokio::time::timeout(Duration::from_secs(5), wait)
            .await
            .expect("endet")
            .expect("Aufgabe")
            .expect_err("abgebrochen");
        assert!(matches!(error, CoreError::InvalidInput { .. }), "{error:?}");
        // Auch ein späteres Warten endet sofort.
        assert!(loopback.wait(login()).await.is_err());
    }

    #[tokio::test]
    async fn a_lost_listener_comes_back_on_the_same_port() {
        let loopback = LoopbackListener::open(None).expect("Rückweg");
        let port = loopback.port();
        // Wie iOS es mit einer ruhenden App tun darf: die Sockets weg.
        {
            let mut listener = loopback.listener.lock().expect("Sperre");
            let fallback = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Ersatz");
            drop(std::mem::replace(&mut listener.v4, fallback));
            listener.v6 = None;
        }
        loopback.rebind().expect("neu gebunden");
        assert_eq!(loopback.port(), port);
        let wait = tokio::spawn({
            let loopback = loopback.clone();
            async move { loopback.wait(login()).await }
        });
        let response = call(target(&loopback), "/?code=c&state=richtig").await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(wait.await.expect("Aufgabe").is_ok());
    }
}
