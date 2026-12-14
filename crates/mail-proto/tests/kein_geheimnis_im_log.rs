//! Kein Passwort und kein Token im Protokoll — auf keiner Stufe.
//!
//! `async-imap` schreibt auf `trace` jede gesendete Zeile mit, auch die
//! Anmeldung. Wer ein Log zur Fehlersuche weitergibt, gäbe sein Passwort
//! mit. Dieser Test hört auf der feinsten Stufe alles ab, was irgendeine
//! Kiste meldet, geht jeden Anmeldeweg einmal und sucht das Geheimnis.
//!
//! Eine eigene Datei mit EINEM Test: Der Abnehmer gilt für den ganzen
//! Prozess, und ein zweiter Test schriebe dazwischen.
#![cfg(feature = "test-support")]

use std::io::Write;
use std::sync::{Arc, Mutex};

use base64::Engine;
use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Sendeziel, Verschluesselung, Zugang};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const BENUTZER: &str = "ich@example.de";
const GEHEIMNIS: &str = "Streng-geheim-4711";

type Mitschrift = Arc<Mutex<Vec<u8>>>;

#[derive(Clone, Default)]
struct Log(Mitschrift);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("Log").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn tls() -> TlsAcceptor {
    mail_proto::tls::anbieter_sicherstellen();
    let zertifikat = include_bytes!("zertifikat/zertifikat.der").to_vec();
    let schluessel = include_bytes!("zertifikat/schluessel.der").to_vec();
    let einrichtung = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![zertifikat.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(schluessel.into()),
        )
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(einrichtung))
}

#[derive(Clone, Copy)]
enum Art {
    Imap,
    Smtp,
    Http,
}

fn antwort(art: Art, zeile: &str) -> Option<String> {
    match art {
        Art::Imap => {
            let (marke, rest) = zeile.split_once(' ')?;
            let liste = if rest.starts_with("LIST") {
                "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n"
            } else {
                ""
            };
            Some(format!("{liste}{marke} OK\r\n"))
        }
        Art::Smtp if zeile.starts_with("EHLO") => {
            Some("250-localhost\r\n250 AUTH PLAIN XOAUTH2\r\n".into())
        }
        Art::Smtp if zeile.starts_with("AUTH") => Some("235 angemeldet\r\n".into()),
        Art::Smtp => Some("221 bis dann\r\n".into()),
        // Erst am Ende der Kopfzeilen antworten.
        Art::Http if zeile.is_empty() => {
            Some("HTTP/1.1 401 x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into())
        }
        Art::Http => Some(String::new()),
    }
}

async fn bedienen<S: AsyncRead + AsyncWrite + Unpin>(strom: S, art: Art, gesehen: Mitschrift) {
    let mut strom = BufReader::new(strom);
    let gruss = match art {
        Art::Imap => "* OK bereit\r\n",
        Art::Smtp => "220 bereit\r\n",
        Art::Http => "",
    };
    let _ = strom.write_all(gruss.as_bytes()).await;
    let _ = strom.flush().await;
    loop {
        let mut zeile = String::new();
        if strom.read_line(&mut zeile).await.unwrap_or(0) == 0 {
            return;
        }
        gesehen
            .lock()
            .expect("Mitschrift")
            .extend_from_slice(zeile.as_bytes());
        let Some(text) = antwort(art, zeile.trim_end()) else {
            return;
        };
        let _ = strom.write_all(text.as_bytes()).await;
        let _ = strom.flush().await;
    }
}

/// Ein nachgeahmter Server, der jede Anmeldung nimmt und mitschreibt.
async fn server(art: Art, gesehen: Mitschrift) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = lauscher.accept().await {
            let gesehen = gesehen.clone();
            tokio::spawn(async move {
                if matches!(art, Art::Http) {
                    bedienen(tcp, art, gesehen).await;
                } else if let Ok(strom) = tls().accept(tcp).await {
                    bedienen(strom, art, gesehen).await;
                }
            });
        }
    });
    port
}

/// Alle Gestalten, in denen das Geheimnis über die Leitung geht.
fn gestalten() -> Vec<(&'static str, String)> {
    let kodiert = |text: String| base64::engine::general_purpose::STANDARD.encode(text);
    let als_bytes = format!("{:?}", GEHEIMNIS.as_bytes());
    vec![
        ("Klartext", GEHEIMNIS.to_owned()),
        ("base64", kodiert(GEHEIMNIS.to_owned())),
        ("SASL PLAIN", kodiert(format!("\0{BENUTZER}\0{GEHEIMNIS}"))),
        (
            "XOAUTH2",
            kodiert(format!(
                "user={BENUTZER}\x01auth=Bearer {GEHEIMNIS}\x01\x01"
            )),
        ),
        ("HTTP Basic", kodiert(format!("{BENUTZER}:{GEHEIMNIS}"))),
        // `{:?}` auf einem Byte-Feld: 83, 116, 114, …
        ("Bytes", als_bytes.trim_matches(['[', ']']).to_owned()),
    ]
}

#[tokio::test]
async fn auf_keiner_stufe_steht_ein_geheimnis_im_log() {
    let log = Log::default();
    let abnehmer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || abnehmer.clone())
        .init();

    let gesehen = Mitschrift::default();
    let imap = server(Art::Imap, gesehen.clone()).await;
    let smtp = server(Art::Smtp, gesehen.clone()).await;
    let http = server(Art::Http, gesehen.clone()).await;

    for anmeldeart in [Anmeldeart::Passwort, Anmeldeart::XOauth2] {
        ImapBackend::neu_ungeprueft(Zugang {
            host: "localhost".into(),
            port: imap,
            benutzer: BENUTZER.into(),
            geheimnis: GEHEIMNIS.into(),
            verschluesselung: Verschluesselung::Tls,
            anmeldeart,
            senden: Some(Sendeziel {
                host: "localhost".into(),
                port: smtp,
                verschluesselung: Verschluesselung::Tls,
            }),
        })
        .pruefen()
        .await
        .expect("beide Richtungen angemeldet");
    }
    JmapBackend::neu(
        format!("http://127.0.0.1:{http}"),
        BENUTZER.into(),
        GEHEIMNIS.into(),
    )
    .pruefen()
    .await
    .expect_err("der nachgeahmte Server lehnt ab");

    // Gegenprobe: Das Geheimnis ging wirklich auf jedem Weg hinaus …
    let gesehen = String::from_utf8_lossy(&gesehen.lock().expect("Mitschrift")).into_owned();
    for (name, gestalt) in gestalten() {
        if matches!(name, "Klartext" | "SASL PLAIN" | "XOAUTH2" | "HTTP Basic") {
            assert!(gesehen.contains(&gestalt), "{name} nie gesendet: {gesehen}");
        }
    }
    // … und der Abnehmer hört beide Wege: `log` und `tracing`.
    log::debug!("Hörprobe über log");
    tracing::trace!("Hörprobe über tracing");
    let log = String::from_utf8_lossy(&log.0.lock().expect("Log")).into_owned();
    assert!(log.contains("Hörprobe über log"), "{log}");
    assert!(log.contains("Hörprobe über tracing"), "{log}");

    for (name, gestalt) in gestalten() {
        let zeilen: Vec<&str> = log
            .lines()
            .filter(|zeile| zeile.contains(&gestalt))
            .collect();
        assert!(
            zeilen.is_empty(),
            "{name} steht im Log:\n{}",
            zeilen.join("\n")
        );
    }
}
