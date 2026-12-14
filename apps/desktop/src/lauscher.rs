//! Die Rückkehr aus dem Browser (RFC 8252 §7.3): ein Lauscher auf dem eigenen
//! Rechner, der genau eine Antwort annimmt und dann verschwindet.
//!
//! Nur der Desktop braucht ihn. iOS und Android bekommen dieselbe Adresse über
//! ein eigenes Schema oder einen App-Link und reichen sie gleich an
//! `Kern::anmeldung_abschliessen` weiter.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use mail_core::Browseranmeldung;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// So lange darf eine Verbindung schweigen. Browser öffnen gern eine auf
/// Vorrat, über die nie etwas kommt.
const VERBINDUNG_FRIST: Duration = Duration::from_secs(10);

/// Längere Anfragen liest der Lauscher nicht. Ein Code samt `state` hat
/// höchstens ein paar Kilobyte.
const ANFRAGE_HOECHSTENS: usize = 32 * 1024;

const SEITE: &str = "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\">\
<title>RustyMail</title><style>body{font:16px system-ui,sans-serif;display:grid;\
place-content:center;min-height:90vh;text-align:center;color-scheme:light dark}</style>\
<h1>Zurück zu RustyMail</h1><p>Dort geht es weiter. Dieses Fenster kannst du schließen.</p>";

pub struct Lauscher {
    v4: TcpListener,
    /// Browser lösen `localhost` (Microsoft) oft zuerst zu `::1` auf. Fehlt,
    /// wenn der Rechner kein IPv6 hat — dann gibt es dort auch nichts zu hören.
    v6: Option<TcpListener>,
    port: u16,
}

impl Lauscher {
    /// Auf einem freien Port, nur vom eigenen Rechner erreichbar.
    pub async fn neu() -> std::io::Result<Self> {
        let mut versuche = 0;
        loop {
            let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
            let port = v4.local_addr()?.port();
            let v6 = match TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
                Ok(v6) => Some(v6),
                // Der Port gehört auf der anderen Seite jemand anderem. Ihm
                // den Code zu überlassen wäre falsch — also ein neuer Port.
                Err(fehler) if fehler.kind() == std::io::ErrorKind::AddrInUse && versuche < 20 => {
                    versuche += 1;
                    continue;
                }
                Err(fehler) if fehler.kind() == std::io::ErrorKind::AddrInUse => {
                    return Err(fehler);
                }
                Err(fehler) => {
                    tracing::debug!(%fehler, "kein IPv6 — der Lauscher hört nur auf 127.0.0.1");
                    None
                }
            };
            return Ok(Self { v4, v6, port });
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Wartet auf die Rückkehr zu `anmeldung` und gibt ihre Adresse zurück.
    /// Alles andere — ein falsches `state`, die Frage nach einem Symbol —
    /// bekommt eine Absage, und das Warten geht weiter.
    pub async fn warten(self, anmeldung: Browseranmeldung) -> std::io::Result<String> {
        let anmeldung = Arc::new(anmeldung);
        let (fertig, mut rueckkehr) = tokio::sync::mpsc::channel(1);
        loop {
            let (strom, _) = tokio::select! {
                adresse = rueckkehr.recv() => {
                    // Der Sender lebt in dieser Funktion, `None` gibt es nicht.
                    if let Some(adresse) = adresse {
                        return Ok(adresse);
                    }
                    continue;
                }
                verbindung = self.v4.accept() => verbindung?,
                verbindung = async {
                    match &self.v6 {
                        Some(v6) => v6.accept().await,
                        None => std::future::pending().await,
                    }
                } => verbindung?,
            };
            let (fertig, anmeldung, port) = (fertig.clone(), anmeldung.clone(), self.port);
            tokio::spawn(async move {
                let bedient =
                    tokio::time::timeout(VERBINDUNG_FRIST, bedienen(strom, port, &anmeldung)).await;
                if let Ok(Some(adresse)) = bedient {
                    let _ = fertig.send(adresse).await;
                }
            });
        }
    }
}

/// Liest eine Anfrage und beantwortet sie. Die Adresse kommt erst NACH der
/// Antwort zurück, damit der Browser seine Seite noch bekommt.
async fn bedienen(mut strom: TcpStream, port: u16, anmeldung: &Browseranmeldung) -> Option<String> {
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

    let (status, seite) = match adresse {
        Some(_) => ("200 OK", SEITE),
        None => ("404 Not Found", ""),
    };
    let antwort = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\n\
         content-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\n\
         connection: close\r\n\r\n{seite}",
        seite.len()
    );
    let _ = strom.write_all(antwort.as_bytes()).await;
    let _ = strom.shutdown().await;
    adresse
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

    #[tokio::test]
    async fn nimmt_die_rueckkehr_und_lehnt_einen_falschen_state_ab() {
        let lauscher = Lauscher::neu().await.expect("Lauscher");
        let ziel = (Ipv4Addr::LOCALHOST.into(), lauscher.port());
        let warten = tokio::spawn(lauscher.warten(anmeldung()));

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
        let adresse = warten.await.expect("Aufgabe").expect("Rückkehr");
        assert!(adresse.ends_with("/?code=c&state=richtig"), "{adresse}");
    }

    #[tokio::test]
    async fn localhost_darf_auch_ipv6_heissen() {
        let lauscher = Lauscher::neu().await.expect("Lauscher");
        if lauscher.v6.is_none() {
            eprintln!("kein IPv6 auf diesem Rechner — nichts zu prüfen");
            return;
        }
        let ziel = (Ipv6Addr::LOCALHOST.into(), lauscher.port());
        let warten = tokio::spawn(lauscher.warten(anmeldung()));
        let antwort = rufe(ziel, "/?error=access_denied&state=richtig").await;
        assert!(antwort.starts_with("HTTP/1.1 200"));
        assert!(warten.await.expect("Aufgabe").is_ok());
    }
}
