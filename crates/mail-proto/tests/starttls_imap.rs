//! STARTTLS beim Lesen (IMAP, Port 143).
//!
//! Gegen einen nachgeahmten Server: der Aufstieg gelingt, und die Anmeldung
//! geht erst danach über die Leitung. Bietet der Server den Aufstieg nicht
//! an, lehnt er ihn ab oder hängt er Klartext hinter sein `OK`, endet es mit
//! einem Fehler — und Benutzername und Passwort bleiben auf dem Gerät.
//!
//! Gegen GreenMail (`#[ignore]`, braucht den Container): Dessen Port 3143
//! bietet kein STARTTLS an (gemessen am 15.12.2026: CAPABILITY ohne
//! STARTTLS, der Befehl selbst → `BAD`). Genau damit prüft der Test den
//! Ablehnungsweg an einem fremden Server, mit einem Mithörer dazwischen.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test starttls_imap -- --include-ignored
//! ```
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Protokollfehler, Verschluesselung, Zugang};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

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

type Protokoll = Arc<Mutex<Vec<String>>>;

async fn zeile<S: AsyncRead + Unpin>(strom: &mut BufReader<S>, gesehen: &Protokoll) -> String {
    let mut zeile = String::new();
    let _ = strom.read_line(&mut zeile).await;
    let zeile = zeile.trim_end().to_owned();
    gesehen.lock().expect("Protokoll").push(zeile.clone());
    zeile
}

async fn sende<S: AsyncWrite + Unpin>(strom: &mut S, text: &str) {
    let _ = strom.write_all(text.as_bytes()).await;
    let _ = strom.flush().await;
}

/// Wie sich der nachgeahmte Server beim Aufstieg verhält.
#[derive(Clone, Copy, PartialEq)]
enum Art {
    /// Wie es sein soll.
    Richtig,
    /// CAPABILITY ohne STARTTLS.
    OhneStarttls,
    /// Nennt STARTTLS, antwortet darauf aber `NO`.
    Ablehnend,
    /// Hängt hinter das `OK` noch Klartext — was ein Angreifer in der
    /// Leitung täte, damit es nach dem Aufstieg als Serverantwort gilt.
    Einschleusend,
}

/// Klartext bis STARTTLS, danach TLS; LOGIN nimmt er nur verschlüsselt.
/// Im Protokoll markiert `--TLS--` den Aufstieg.
async fn server(art: Art, gesehen: Protokoll) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let gesehen = gesehen.clone();
            tokio::spawn(async move {
                let mut klar = BufReader::new(tcp);
                sende(&mut klar, "* OK [CAPABILITY IMAP4rev1] bereit\r\n").await;
                loop {
                    let befehl = zeile(&mut klar, &gesehen).await;
                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    match rest {
                        "CAPABILITY" => {
                            let liste = if art == Art::OhneStarttls {
                                "IMAP4rev1 IDLE"
                            } else {
                                "IMAP4rev1 STARTTLS LOGINDISABLED"
                            };
                            sende(
                                &mut klar,
                                &format!("* CAPABILITY {liste}\r\n{marke} OK fertig\r\n"),
                            )
                            .await;
                        }
                        "STARTTLS" if art == Art::Ablehnend => {
                            sende(&mut klar, &format!("{marke} NO heute nicht\r\n")).await;
                        }
                        "STARTTLS" => {
                            let mut antwort = format!("{marke} OK los\r\n");
                            if art == Art::Einschleusend {
                                // Mit der Marke, die async-imap dem LOGIN gibt: Würde
                                // sie nach dem Aufstieg gelesen, gälte sie als Erfolg.
                                antwort.push_str("A0001 OK LOGIN angeblich gelungen\r\n");
                            }
                            sende(&mut klar, &antwort).await;
                            break;
                        }
                        _ => sende(&mut klar, &format!("{marke} BAD erst STARTTLS\r\n")).await,
                    }
                }

                let Ok(strom) = tls().accept(klar.into_inner()).await else {
                    gesehen
                        .lock()
                        .expect("Protokoll")
                        .push("--TLS gescheitert--".into());
                    return;
                };
                gesehen.lock().expect("Protokoll").push("--TLS--".into());
                // Keine zweite Begrüssung: Die kam schon im Klartext.
                let mut strom = BufReader::new(strom);
                loop {
                    let befehl = zeile(&mut strom, &gesehen).await;
                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    if rest.starts_with("LOGIN") {
                        sende(&mut strom, &format!("{marke} OK angemeldet\r\n")).await;
                    } else if rest.starts_with("LIST") {
                        sende(
                            &mut strom,
                            &format!(
                                "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n{marke} OK fertig\r\n"
                            ),
                        )
                        .await;
                    } else {
                        sende(&mut strom, &format!("{marke} OK\r\n")).await;
                    }
                }
            });
        }
    });
    port
}

fn backend(port: u16) -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port,
        benutzer: "ich@example.de".into(),
        geheimnis: "geheim".into(),
        verschluesselung: Verschluesselung::Starttls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

/// Ob irgendeine Anmeldung vor dem Aufstieg über die Leitung ging.
fn anmeldung_im_klartext(gesehen: &[String]) -> bool {
    gesehen
        .iter()
        .take_while(|zeile| zeile.as_str() != "--TLS--")
        .any(|zeile| zeile.contains("LOGIN") || zeile.contains("AUTHENTICATE"))
}

#[tokio::test]
async fn steigt_auf_und_meldet_sich_erst_verschluesselt_an() {
    let gesehen = Protokoll::default();
    let backend = backend(server(Art::Richtig, gesehen.clone()).await);

    let ordner = backend.ordner().await.expect("über STARTTLS angemeldet");

    assert_eq!(ordner.len(), 1);
    let gesehen = gesehen.lock().expect("Protokoll");
    assert!(
        gesehen.iter().any(|zeile| zeile == "--TLS--"),
        "{gesehen:?}"
    );
    assert!(!anmeldung_im_klartext(&gesehen), "{gesehen:?}");
    assert!(
        gesehen.iter().any(|zeile| zeile.contains("LOGIN")),
        "{gesehen:?}"
    );
}

#[tokio::test]
async fn ohne_starttls_kein_rueckfall_und_kein_passwort() {
    let gesehen = Protokoll::default();
    let backend = backend(server(Art::OhneStarttls, gesehen.clone()).await);

    let fehler = backend
        .ordner()
        .await
        .expect_err("kein Rückfall auf Klartext");

    assert!(
        matches!(&fehler, Protokollfehler::Unerwartet(grund) if grund.contains("kein STARTTLS")),
        "{fehler:?}"
    );
    let gesehen = gesehen.lock().expect("Protokoll");
    assert!(!anmeldung_im_klartext(&gesehen), "{gesehen:?}");
    assert!(!gesehen.iter().any(|zeile| zeile.contains("geheim")));
}

#[tokio::test]
async fn abgelehntes_starttls_ist_ein_fehler() {
    let gesehen = Protokoll::default();
    let backend = backend(server(Art::Ablehnend, gesehen.clone()).await);

    let fehler = backend.ordner().await.expect_err("abgelehnt");

    assert!(
        matches!(&fehler, Protokollfehler::Unerwartet(grund) if grund.contains("lehnt STARTTLS ab")),
        "{fehler:?}"
    );
    assert!(!anmeldung_im_klartext(&gesehen.lock().expect("Protokoll")));
}

#[tokio::test]
async fn eingeschleuster_klartext_gilt_nicht_als_antwort() {
    let gesehen = Protokoll::default();
    let backend = backend(server(Art::Einschleusend, gesehen.clone()).await);

    // Die eingeschleuste Zeile liegt unverschlüsselt auf der Leitung, wo
    // TLS seinen Handschlag erwartet: Der Aufstieg muss daran scheitern,
    // statt die Zeile als Antwort zu lesen.
    backend.ordner().await.expect_err("eingeschleust");

    let gesehen = gesehen.lock().expect("Protokoll");
    assert!(
        !gesehen.iter().any(|zeile| zeile == "--TLS--"),
        "{gesehen:?}"
    );
    assert!(!anmeldung_im_klartext(&gesehen), "{gesehen:?}");
}

/// Ein Mithörer zwischen uns und GreenMail: reicht alles durch und schreibt
/// mit, was von uns kommt.
async fn mithoerer(ziel: u16, mit: Arc<Mutex<Vec<u8>>>) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        while let Ok((klient, _)) = lauscher.accept().await {
            let mit = mit.clone();
            tokio::spawn(async move {
                let server = TcpStream::connect(("127.0.0.1", ziel))
                    .await
                    .expect("GreenMail");
                let (mut klient_lesen, mut klient_schreiben) = klient.into_split();
                let (mut server_lesen, mut server_schreiben) = server.into_split();
                let hin = async {
                    let mut puffer = [0u8; 4096];
                    while let Ok(n) = klient_lesen.read(&mut puffer).await {
                        if n == 0 {
                            break;
                        }
                        mit.lock()
                            .expect("Mitschrift")
                            .extend_from_slice(&puffer[..n]);
                        if server_schreiben.write_all(&puffer[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                let zurueck = tokio::io::copy(&mut server_lesen, &mut klient_schreiben);
                let _ = tokio::join!(hin, zurueck);
            });
        }
    });
    port
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn greenmail_ohne_starttls_bekommt_kein_passwort() {
    let mitschrift = Arc::new(Mutex::new(Vec::new()));
    let port = mithoerer(3143, mitschrift.clone()).await;
    let backend = ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port,
        benutzer: "feinschliff@localhost".into(),
        geheimnis: "geheim".into(),
        verschluesselung: Verschluesselung::Starttls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    });

    let fehler = backend
        .ordner()
        .await
        .expect_err("GreenMail kann kein STARTTLS");

    assert!(
        matches!(&fehler, Protokollfehler::Unerwartet(grund) if grund.contains("kein STARTTLS")),
        "{fehler:?}"
    );
    let gesendet = String::from_utf8_lossy(&mitschrift.lock().expect("Mitschrift")).into_owned();
    assert_eq!(
        gesendet, "s0 CAPABILITY\r\n",
        "mehr ging nicht über die Leitung"
    );
}
