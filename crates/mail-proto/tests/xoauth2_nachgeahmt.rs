//! XOAUTH2 mit einer Tokenquelle, gegen nachgeahmte Server — ohne Netz.
//!
//! Die gelungene Anmeldung prüft `oauth_gegen_greenmail` in mail-core gegen
//! einen fremden Server. Hier geht es um das, was GreenMail nicht zeigt: die
//! Ablehnung in der Form von Gmail (erst ein JSON-Block als Aufforderung,
//! dann eine leere Antwort, dann NO), das eine Erneuern danach, und STARTTLS
//! auf dem Sendeweg wie bei Microsoft.
//!
//! Das Zertifikat unter `zertifikat/` ist selbst ausgestellt, gilt für
//! `localhost` und schützt nichts; der Schlüssel darf offen liegen.
#![cfg(feature = "test-support")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use mail_proto::imap::ImapBackend;
use mail_proto::{
    Anmeldeart, Ergebnis, Kontobackend, Protokollfehler, Sendeziel, Tokenquelle, Verschluesselung,
    Zugang,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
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

fn kodiert(token: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!(
        "user=ich@example.de\x01auth=Bearer {token}\x01\x01"
    ))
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

/// Ein IMAP-Server, der nur das Token „gut" nimmt und wie Gmail ablehnt.
async fn imap(gesehen: Protokoll) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let gesehen = gesehen.clone();
            tokio::spawn(async move {
                let Ok(strom) = tls().accept(tcp).await else {
                    return;
                };
                let mut strom = BufReader::new(strom);
                sende(&mut strom, "* OK bereit\r\n").await;
                loop {
                    let befehl = zeile(&mut strom, &gesehen).await;
                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    if rest == format!("AUTHENTICATE XOAUTH2 {}", kodiert("gut")) {
                        sende(&mut strom, &format!("{marke} OK angemeldet\r\n")).await;
                    } else if rest.starts_with("AUTHENTICATE") {
                        let grund = base64::engine::general_purpose::STANDARD
                            .encode(r#"{"status":"400","schemes":"Bearer"}"#);
                        sende(&mut strom, &format!("+ {grund}\r\n")).await;
                        let antwort = zeile(&mut strom, &gesehen).await;
                        assert_eq!(antwort, "", "auf die Ablehnung gehört eine leere Antwort");
                        sende(&mut strom, &format!("{marke} NO Invalid credentials\r\n")).await;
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

/// Ein Postausgang wie bei Microsoft: Klartext nur bis STARTTLS, AUTH erst
/// danach. Mit `starttls: false` bietet er den Aufstieg nicht an.
async fn smtp(gesehen: Protokoll, starttls: bool) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let gesehen = gesehen.clone();
            tokio::spawn(async move {
                let mut klar = BufReader::new(tcp);
                sende(&mut klar, "220 bereit\r\n").await;
                loop {
                    let befehl = zeile(&mut klar, &gesehen).await;
                    if befehl.starts_with("EHLO") && starttls {
                        sende(&mut klar, "250-localhost\r\n250 STARTTLS\r\n").await;
                    } else if befehl.starts_with("EHLO") {
                        sende(&mut klar, "250-localhost\r\n250 AUTH XOAUTH2\r\n").await;
                    } else if befehl == "STARTTLS" {
                        sende(&mut klar, "220 los\r\n").await;
                        break;
                    } else {
                        return;
                    }
                }
                gesehen.lock().expect("Protokoll").push("--TLS--".into());
                let Ok(strom) = tls().accept(klar.into_inner()).await else {
                    return;
                };
                let mut strom = BufReader::new(strom);
                loop {
                    let befehl = zeile(&mut strom, &gesehen).await;
                    let antwort = if befehl.starts_with("EHLO") {
                        "250-localhost\r\n250 AUTH LOGIN XOAUTH2\r\n"
                    } else if befehl == format!("AUTH XOAUTH2 {}", kodiert("gut")) {
                        "235 2.7.0 angemeldet\r\n"
                    } else if befehl.starts_with("AUTH") {
                        "535 5.7.3 Authentication unsuccessful\r\n"
                    } else if befehl.starts_with("QUIT") {
                        "221 bis dann\r\n"
                    } else {
                        return;
                    };
                    sende(&mut strom, antwort).await;
                }
            });
        }
    });
    port
}

/// Liefert `erstes`, und nach einer Ablehnung `zweites`.
struct Quelle {
    erstes: &'static str,
    zweites: Option<&'static str>,
    ablehnungen: AtomicUsize,
}

impl Quelle {
    fn neu(erstes: &'static str, zweites: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            erstes,
            zweites,
            ablehnungen: AtomicUsize::new(0),
        })
    }
}

#[async_trait::async_trait]
impl Tokenquelle for Quelle {
    async fn token(&self) -> Ergebnis<String> {
        Ok(self.erstes.to_owned())
    }

    async fn nach_ablehnung(&self, abgelehnt: &str) -> Ergebnis<Option<String>> {
        assert_eq!(abgelehnt, self.erstes);
        self.ablehnungen.fetch_add(1, Ordering::SeqCst);
        Ok(self.zweites.map(str::to_owned))
    }
}

fn backend(imap: u16, smtp: u16, quelle: Arc<Quelle>) -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port: imap,
        benutzer: "ich@example.de".into(),
        geheimnis: String::new(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::XOauth2,
        senden: Some(Sendeziel {
            host: "localhost".into(),
            port: smtp,
            verschluesselung: Verschluesselung::Starttls,
        }),
    })
    .mit_tokenquelle(quelle)
}

#[tokio::test]
async fn ein_abgelehntes_token_wird_einmal_erneuert() {
    let gesehen = Protokoll::default();
    let quelle = Quelle::neu("alt", Some("gut"));
    let backend = backend(imap(gesehen.clone()).await, 1, quelle.clone());

    let ordner = backend
        .ordner()
        .await
        .expect("nach dem Erneuern angemeldet");

    assert_eq!(ordner.len(), 1);
    assert_eq!(quelle.ablehnungen.load(Ordering::SeqCst), 1);
    let anmeldungen = gesehen
        .lock()
        .expect("Protokoll")
        .iter()
        .filter(|zeile| zeile.contains("AUTHENTICATE"))
        .count();
    assert_eq!(anmeldungen, 2);
}

#[tokio::test]
async fn bleibt_es_bei_der_ablehnung_endet_es_nach_dem_zweiten_versuch() {
    let gesehen = Protokoll::default();
    let quelle = Quelle::neu("alt", Some("auch-schlecht"));
    let backend = backend(imap(gesehen.clone()).await, 1, quelle.clone());

    let fehler = backend.ordner().await.expect_err("abgelehnt");

    assert!(
        matches!(fehler, Protokollfehler::AnmeldungAbgelehnt(_)),
        "{fehler:?}"
    );
    assert_eq!(quelle.ablehnungen.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn senden_steigt_auf_tls_und_meldet_sich_erst_dann_an() {
    let gesehen = Protokoll::default();
    let quelle = Quelle::neu("alt", Some("gut"));
    let backend = backend(
        imap(Protokoll::default()).await,
        smtp(gesehen.clone(), true).await,
        quelle.clone(),
    );

    backend.pruefen().await.expect("beide Richtungen");

    // Einmal für IMAP, einmal für SMTP: Beide haben „alt" abgelehnt.
    assert_eq!(quelle.ablehnungen.load(Ordering::SeqCst), 2);
    let gesehen = gesehen.lock().expect("Protokoll");
    let mut verschluesselt = false;
    for zeile in gesehen.iter() {
        match zeile.as_str() {
            "--TLS--" => verschluesselt = true,
            // Jede neue Verbindung beginnt im Klartext.
            "STARTTLS" => verschluesselt = false,
            zeile if zeile.starts_with("AUTH") => {
                assert!(verschluesselt, "Token im Klartext: {gesehen:?}");
            }
            _ => {}
        }
    }
    assert!(gesehen.iter().any(|zeile| zeile.starts_with("AUTH")));
}

#[tokio::test]
async fn ohne_starttls_geht_kein_token_ueber_die_leitung() {
    let gesehen = Protokoll::default();
    let backend = backend(
        imap(Protokoll::default()).await,
        smtp(gesehen.clone(), false).await,
        Quelle::neu("gut", None),
    );

    backend
        .pruefen()
        .await
        .expect_err("kein Rückfall auf Klartext");

    let gesehen = gesehen.lock().expect("Protokoll");
    assert!(
        !gesehen.iter().any(|zeile| zeile.starts_with("AUTH")),
        "{gesehen:?}"
    );
}
