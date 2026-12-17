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

use crate::anmeldung::Browseranmeldung;
use crate::fehler::{Ergebnis, Fehler};
use crate::registrierung::{ANMELDUNG_FRIST, Anbieter};

/// So lange darf eine Verbindung schweigen. Browser öffnen gern eine auf
/// Vorrat, über die nie etwas kommt.
const VERBINDUNG_FRIST: Duration = Duration::from_secs(10);

/// Längere Anfragen liest der Lauscher nicht. Ein Code samt `state` hat
/// höchstens ein paar Kilobyte.
const ANFRAGE_HOECHSTENS: usize = 32 * 1024;

/// Wie oft ein verlorener Lauscher neu gebunden wird, bevor das Warten
/// aufgibt. iOS darf die Sockets einer App einsammeln, die im Hintergrund
/// ruht; kommt sie zurück, wird auf DEMSELBEN Port neu gelauscht — die
/// Umleitung beim Anbieter trägt ihn.
const NEU_BINDEN_HOECHSTENS: u32 = 30;

const SEITE_KOPF: &str = "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width\">\
<title>RustyMail</title><style>body{font:16px system-ui,sans-serif;display:grid;\
place-content:center;min-height:90vh;text-align:center;color-scheme:light dark}</style>";

/// Der Lauscher für eine Anmeldung.
#[derive(Debug)]
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Rueckweg {
    lauscher: Mutex<Lauscher>,
    port: u16,
    /// Wohin der Browser nach der Rückkehr weitergeleitet wird; `None` zeigt
    /// stattdessen die Seite.
    zurueck: Option<String>,
    abbruch: watch::Sender<bool>,
}

#[derive(Debug)]
struct Lauscher {
    v4: StdListener,
    /// Browser lösen `localhost` (Microsoft) oft zuerst zu `::1` auf. Fehlt,
    /// wenn das Gerät kein IPv6 hat — dann gibt es dort auch nichts zu hören.
    v6: Option<StdListener>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Rueckweg {
    /// Lauscht auf einem freien Port, nur vom eigenen Gerät erreichbar.
    ///
    /// `zurueck`: die Adresse der App, auf die der Browser danach weiter
    /// soll (Handy). Ohne bekommt er eine Seite, die zurück zur App bittet
    /// (Desktop).
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn oeffnen(zurueck: Option<String>) -> Ergebnis<Arc<Self>> {
        let kein_port = |fehler: std::io::Error| Fehler::Eingabe {
            grund: format!("Kein freier Port für die Rückkehr aus dem Browser: {fehler}"),
        };
        let mut versuche = 0;
        let (lauscher, port) = loop {
            let v4 = StdListener::bind((Ipv4Addr::LOCALHOST, 0))
                .and_then(nicht_blockierend)
                .map_err(kein_port)?;
            let port = v4.local_addr().map_err(kein_port)?.port();
            match v6_binden(port) {
                Ok(v6) => break (Lauscher { v4, v6 }, port),
                // Der Port gehört auf der anderen Seite jemand anderem. Ihm
                // den Code zu überlassen wäre falsch — also ein neuer Port.
                Err(fehler) if versuche < 20 => {
                    tracing::debug!(%fehler, port, "::1 belegt — neuer Port");
                    versuche += 1;
                }
                Err(fehler) => return Err(kein_port(fehler)),
            }
        };
        Ok(Arc::new(Self {
            lauscher: Mutex::new(lauscher),
            port,
            zurueck,
            abbruch: watch::channel(false).0,
        }))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Die Umleitung, die `Kern::anmeldung_beginnen` für `anbieter` braucht.
    pub fn umleitung(&self, anbieter: Anbieter) -> String {
        anbieter.umleitung(self.port)
    }

    /// Wartet auf die Rückkehr zu `anmeldung` und gibt ihre Adresse zurück —
    /// für `Kern::anmeldung_abschliessen`. Alles andere, ein falsches
    /// `state`, die Frage nach einem Symbol, bekommt eine Absage, und das
    /// Warten geht weiter.
    ///
    /// Endet nach einer Viertelstunde (so lange gilt die Anmeldung auch im
    /// Kern) oder mit `abbrechen` als `Fehler::Eingabe`.
    pub async fn warten(&self, anmeldung: Browseranmeldung) -> Ergebnis<String> {
        let mut abbruch = self.abbruch.subscribe();
        let abgebrochen = async move {
            // Der Sender lebt so lange wie `self`; ein Fehler hiesse, es gibt
            // niemanden mehr, der abbrechen könnte.
            let _ = abbruch.wait_for(|ja| *ja).await;
        };
        tokio::select! {
            ergebnis = tokio::time::timeout(ANMELDUNG_FRIST, self.horchen(anmeldung)) => {
                ergebnis.unwrap_or_else(|_| Err(Fehler::NichtErreichbar {
                    grund: "Aus dem Browser kam keine Antwort. Bitte noch einmal versuchen.".into(),
                }))
            }
            () = abgebrochen => Err(Fehler::Eingabe {
                grund: "Die Anmeldung wurde abgebrochen.".into(),
            }),
        }
    }

    /// Beendet ein laufendes `warten` (und jedes spätere).
    pub fn abbrechen(&self) {
        self.abbruch.send_replace(true);
    }
}

impl Rueckweg {
    async fn horchen(&self, anmeldung: Browseranmeldung) -> Ergebnis<String> {
        let anmeldung = Arc::new(anmeldung);
        let (fertig, mut rueckkehr) = tokio::sync::mpsc::channel(1);
        let mut neu_gebunden = 0;
        loop {
            let (v4, v6) = self.tokio_lauscher()?;
            let fehler = loop {
                let (strom, _) = tokio::select! {
                    adresse = rueckkehr.recv() => {
                        // Der Sender lebt in dieser Funktion, `None` gibt es nicht.
                        if let Some(adresse) = adresse {
                            return Ok(adresse);
                        }
                        continue;
                    }
                    verbindung = v4.accept() => match verbindung {
                        Ok(verbindung) => verbindung,
                        Err(fehler) => break fehler,
                    },
                    verbindung = async {
                        match &v6 {
                            Some(v6) => v6.accept().await,
                            None => std::future::pending().await,
                        }
                    } => match verbindung {
                        Ok(verbindung) => verbindung,
                        Err(fehler) => break fehler,
                    },
                };
                let (fertig, anmeldung) = (fertig.clone(), anmeldung.clone());
                let (port, zurueck) = (self.port, self.zurueck.clone());
                tokio::spawn(async move {
                    let bedient = tokio::time::timeout(
                        VERBINDUNG_FRIST,
                        bedienen(strom, port, &anmeldung, zurueck.as_deref()),
                    )
                    .await;
                    if let Ok(Some(adresse)) = bedient {
                        let _ = fertig.send(adresse).await;
                    }
                });
            };
            neu_gebunden += 1;
            if neu_gebunden > NEU_BINDEN_HOECHSTENS {
                return Err(Fehler::NichtErreichbar {
                    grund: format!("Die Rückkehr aus dem Browser ist nicht zu hören: {fehler}"),
                });
            }
            tracing::warn!(%fehler, port = self.port, "Lauscher verloren — neu binden");
            tokio::time::sleep(Duration::from_millis(500)).await;
            if let Err(fehler) = self.neu_binden() {
                tracing::warn!(%fehler, port = self.port, "Neu binden gescheitert");
            }
        }
    }

    /// Die Lauscher für tokio. Kopien der Sockets: Ein zweites `warten` und
    /// ein `neu_binden` brauchen die Originale noch.
    fn tokio_lauscher(&self) -> Ergebnis<(TcpListener, Option<TcpListener>)> {
        let lauscher = self.lauscher.lock().map_err(|_| Fehler::Speicher {
            grund: "Sperre des Rückwegs vergiftet".into(),
        })?;
        let umwandeln = |std: &StdListener| -> std::io::Result<TcpListener> {
            TcpListener::from_std(std.try_clone()?)
        };
        let nicht_hoerbar = |fehler: std::io::Error| Fehler::NichtErreichbar {
            grund: format!("Die Rückkehr aus dem Browser ist nicht zu hören: {fehler}"),
        };
        let v4 = umwandeln(&lauscher.v4).map_err(nicht_hoerbar)?;
        let v6 = match &lauscher.v6 {
            Some(v6) => Some(umwandeln(v6).map_err(nicht_hoerbar)?),
            None => None,
        };
        Ok((v4, v6))
    }

    /// Bindet beide Lauscher auf demselben Port neu.
    fn neu_binden(&self) -> std::io::Result<()> {
        let v4 = nicht_blockierend(StdListener::bind((Ipv4Addr::LOCALHOST, self.port))?)?;
        let v6 = v6_binden(self.port)?;
        if let Ok(mut lauscher) = self.lauscher.lock() {
            *lauscher = Lauscher { v4, v6 };
        }
        Ok(())
    }
}

fn nicht_blockierend(lauscher: StdListener) -> std::io::Result<StdListener> {
    lauscher.set_nonblocking(true)?;
    Ok(lauscher)
}

/// `::1` auf `port`. Ohne IPv6 auf dem Gerät `Ok(None)`; belegt ist ein
/// Fehler.
fn v6_binden(port: u16) -> std::io::Result<Option<StdListener>> {
    match StdListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
        Ok(v6) => Ok(Some(nicht_blockierend(v6)?)),
        Err(fehler) if fehler.kind() == std::io::ErrorKind::AddrInUse => Err(fehler),
        Err(fehler) => {
            tracing::debug!(%fehler, "kein IPv6 — der Lauscher hört nur auf 127.0.0.1");
            Ok(None)
        }
    }
}

/// Liest eine Anfrage und beantwortet sie. Die Adresse kommt erst NACH der
/// Antwort zurück, damit der Browser seine Seite noch bekommt.
async fn bedienen(
    mut strom: TcpStream,
    port: u16,
    anmeldung: &Browseranmeldung,
    zurueck: Option<&str>,
) -> Option<String> {
    let mut anfrage = Vec::new();
    let mut puffer = [0u8; 4096];
    while !anfrage.windows(4).any(|stueck| stueck == b"\r\n\r\n") {
        let gelesen = strom.read(&mut puffer).await.ok()?;
        if gelesen == 0 || anfrage.len() > ANFRAGE_HOECHSTENS {
            return None;
        }
        anfrage.extend_from_slice(&puffer[..gelesen]);
    }
    let text = String::from_utf8_lossy(&anfrage);
    let adresse = text
        .strip_prefix("GET /")
        .and_then(|rest| rest.split(' ').next())
        .map(|pfad| format!("http://127.0.0.1:{port}/{pfad}"))
        .filter(|adresse| anmeldung.gemeint(adresse));

    let (status, weiter, seite) = match (&adresse, zurueck) {
        (None, _) => ("404 Not Found", String::new(), String::new()),
        (Some(_), None) => (
            "200 OK",
            String::new(),
            format!(
                "{SEITE_KOPF}<h1>Zurück zu RustyMail</h1>\
                 <p>Dort geht es weiter. Dieses Fenster kannst du schließen.</p>"
            ),
        ),
        (Some(_), Some(zurueck)) => {
            let ziel = html_sicher(zurueck);
            (
                "302 Found",
                format!("location: {}\r\n", zurueck.replace(['\r', '\n'], "")),
                format!(
                    "{SEITE_KOPF}<h1>Angemeldet</h1>\
                     <p><a href=\"{ziel}\">Zurück zu RustyMail</a></p>"
                ),
            )
        }
    };
    let antwort = format!(
        "HTTP/1.1 {status}\r\n{weiter}content-type: text/html; charset=utf-8\r\n\
         content-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\n\
         connection: close\r\n\r\n{seite}",
        seite.len()
    );
    let _ = strom.write_all(antwort.as_bytes()).await;
    let _ = strom.shutdown().await;
    adresse
}

fn html_sicher(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anmeldung() -> Browseranmeldung {
        Browseranmeldung {
            adresse: String::new(),
            kennung: "richtig".into(),
        }
    }

    async fn rufe(ziel: (std::net::IpAddr, u16), pfad: &str) -> String {
        let mut strom = TcpStream::connect(ziel).await.expect("Verbindung");
        strom
            .write_all(format!("GET {pfad} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes())
            .await
            .expect("Anfrage");
        let mut antwort = String::new();
        strom.read_to_string(&mut antwort).await.expect("Antwort");
        antwort
    }

    fn ziel(rueckweg: &Rueckweg) -> (std::net::IpAddr, u16) {
        (Ipv4Addr::LOCALHOST.into(), rueckweg.port())
    }

    #[tokio::test]
    async fn nimmt_die_rueckkehr_und_lehnt_einen_falschen_state_ab() {
        let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
        let ziel = ziel(&rueckweg);
        let warten = tokio::spawn({
            let rueckweg = rueckweg.clone();
            async move { rueckweg.warten(anmeldung()).await }
        });

        // Eine Verbindung auf Vorrat, über die nie etwas kommt.
        let _stumm = TcpStream::connect(ziel).await.expect("Verbindung");
        assert!(rufe(ziel, "/favicon.ico").await.starts_with("HTTP/1.1 404"));
        assert!(
            rufe(ziel, "/?code=fremd&state=falsch")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(!warten.is_finished(), "ein falscher state beendet nichts");

        let antwort = rufe(ziel, "/?code=c&state=richtig").await;
        assert!(antwort.starts_with("HTTP/1.1 200"), "{antwort}");
        assert!(antwort.contains("Zurück zu RustyMail"));
        assert!(!antwort.contains("location:"), "{antwort}");
        let adresse = warten.await.expect("Aufgabe").expect("Rückkehr");
        assert!(adresse.ends_with("/?code=c&state=richtig"), "{adresse}");
    }

    #[tokio::test]
    async fn localhost_darf_auch_ipv6_heissen() {
        let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
        if rueckweg.lauscher.lock().expect("Sperre").v6.is_none() {
            eprintln!("kein IPv6 auf diesem Rechner — nichts zu prüfen");
            return;
        }
        let ziel = (Ipv6Addr::LOCALHOST.into(), rueckweg.port());
        let warten = tokio::spawn({
            let rueckweg = rueckweg.clone();
            async move { rueckweg.warten(anmeldung()).await }
        });
        let antwort = rufe(ziel, "/?error=access_denied&state=richtig").await;
        assert!(antwort.starts_with("HTTP/1.1 200"));
        assert!(warten.await.expect("Aufgabe").is_ok());
    }

    #[tokio::test]
    async fn auf_dem_handy_geht_es_zurueck_in_die_app_ohne_den_code() {
        let rueckweg =
            Rueckweg::oeffnen(Some("de.rustymail.app://anmeldung".into())).expect("Rückweg");
        let ziel = ziel(&rueckweg);
        let warten = tokio::spawn({
            let rueckweg = rueckweg.clone();
            async move { rueckweg.warten(anmeldung()).await }
        });

        // Wer nur anklopft, wird nicht in die App geschickt.
        let fremd = rufe(ziel, "/?code=x&state=falsch").await;
        assert!(!fremd.contains("location:"), "{fremd}");

        let antwort = rufe(ziel, "/?code=geheim&state=richtig").await;
        assert!(antwort.starts_with("HTTP/1.1 302"), "{antwort}");
        assert!(
            antwort.contains("location: de.rustymail.app://anmeldung\r\n"),
            "{antwort}"
        );
        // Falls der Browser nicht weiterleitet: ein Link zum Tippen.
        assert!(antwort.contains("href=\"de.rustymail.app://anmeldung\""));
        assert!(!antwort.contains("geheim"), "der Code bleibt beim Lauscher");
        let adresse = warten.await.expect("Aufgabe").expect("Rückkehr");
        assert!(adresse.contains("code=geheim"), "{adresse}");
    }

    #[tokio::test]
    async fn die_umleitung_traegt_den_port_des_lauschers() {
        let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
        let port = rueckweg.port();
        assert_eq!(
            rueckweg.umleitung(Anbieter::Microsoft),
            format!("http://localhost:{port}")
        );
        assert_eq!(
            rueckweg.umleitung(Anbieter::Google),
            format!("http://127.0.0.1:{port}")
        );
    }

    #[tokio::test]
    async fn abbrechen_beendet_das_warten() {
        let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
        let warten = tokio::spawn({
            let rueckweg = rueckweg.clone();
            async move { rueckweg.warten(anmeldung()).await }
        });
        tokio::task::yield_now().await;
        rueckweg.abbrechen();
        let fehler = tokio::time::timeout(Duration::from_secs(5), warten)
            .await
            .expect("endet")
            .expect("Aufgabe")
            .expect_err("abgebrochen");
        assert!(matches!(fehler, Fehler::Eingabe { .. }), "{fehler:?}");
        // Auch ein späteres Warten endet sofort.
        assert!(rueckweg.warten(anmeldung()).await.is_err());
    }

    #[tokio::test]
    async fn ein_verlorener_lauscher_kommt_auf_demselben_port_wieder() {
        let rueckweg = Rueckweg::oeffnen(None).expect("Rückweg");
        let port = rueckweg.port();
        // Wie iOS es mit einer ruhenden App tun darf: die Sockets weg.
        {
            let mut lauscher = rueckweg.lauscher.lock().expect("Sperre");
            let ersatz = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("Ersatz");
            drop(std::mem::replace(&mut lauscher.v4, ersatz));
            lauscher.v6 = None;
        }
        rueckweg.neu_binden().expect("neu gebunden");
        assert_eq!(rueckweg.port(), port);
        let warten = tokio::spawn({
            let rueckweg = rueckweg.clone();
            async move { rueckweg.warten(anmeldung()).await }
        });
        let antwort = rufe(ziel(&rueckweg), "/?code=c&state=richtig").await;
        assert!(antwort.starts_with("HTTP/1.1 200"), "{antwort}");
        assert!(warten.await.expect("Aufgabe").is_ok());
    }
}
