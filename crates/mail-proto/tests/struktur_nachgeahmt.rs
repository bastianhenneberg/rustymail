//! `BODYSTRUCTURE` über IMAP, gegen einen nachgeahmten Server — ohne Netz
//! (#11665).
//!
//! Was GreenMail nicht von selbst zeigt: eine Antwort, die imap-proto nicht
//! versteht. Sie bricht den ganzen Strom ab, und die übrigen Mails müssen
//! ihren Befund trotzdem bekommen.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Kontobackend, Verschluesselung, Zugang};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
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

const TEXT: &str = r#"("text" "plain" NIL NIL NIL "7bit" 5 1 NIL NIL NIL NIL)"#;
const MIT_PDF: &str = r#"(("text" "plain" NIL NIL NIL "7bit" 5 1 NIL NIL NIL NIL)("application" "pdf" NIL NIL NIL "base64" 9 NIL ("attachment" ("filename" "a.pdf")) NIL NIL) "mixed" ("boundary" "g") NIL NIL NIL)"#;
/// Die Grösse fehlt. Flach, also überliest imap-proto die Antwort.
const OHNE_GROESSE: &str = r#"("text" "plain" NIL NIL NIL "7bit" NIL NIL)"#;
/// `\x` gibt es nicht. Verschachtelt, also bricht der Strom ab.
const KRUMM: &str = r#"("application" "pdf" ("name" "a\x.pdf") NIL NIL "base64" 9)"#;

/// Welche UIDs je FETCH gefragt wurden.
type Fragen = Arc<Mutex<Vec<String>>>;

/// Ein Ordner mit den UIDs 1 bis 5. `aufbau` sagt, was der Server je UID
/// antwortet.
async fn imap(aufbau: fn(u32) -> &'static str, fragen: Fragen) -> ImapBackend {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
            let fragen = fragen.clone();
            tokio::spawn(async move {
                let Ok(strom) = tls().accept(tcp).await else {
                    return;
                };
                let mut strom = BufReader::new(strom);
                let _ = strom.write_all(b"* OK bereit\r\n").await;
                loop {
                    let mut zeile = String::new();
                    if strom.read_line(&mut zeile).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let (marke, befehl) = zeile.trim_end().split_once(' ').expect("Befehl");
                    let mut antwort = String::new();
                    if befehl.starts_with("EXAMINE") {
                        antwort.push_str("* 5 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n");
                    } else if let Some(rest) = befehl.strip_prefix("UID FETCH ") {
                        let (menge, _) = rest.split_once(' ').expect("Menge");
                        fragen.lock().unwrap().push(menge.to_owned());
                        for uid in uids(menge) {
                            antwort.push_str(&format!(
                                "* {uid} FETCH (UID {uid} BODYSTRUCTURE {})\r\n",
                                aufbau(uid)
                            ));
                        }
                    }
                    antwort.push_str(&format!("{marke} OK fertig\r\n"));
                    let _ = strom.write_all(antwort.as_bytes()).await;
                    let _ = strom.flush().await;
                }
            });
        }
    });
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".into(),
        port,
        benutzer: "test".into(),
        geheimnis: "geheim".into(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

fn uids(menge: &str) -> Vec<u32> {
    menge
        .split(',')
        .flat_map(|teil| {
            let (von, bis) = teil.split_once(':').unwrap_or((teil, teil));
            von.parse().expect("UID")..=bis.parse().expect("UID")
        })
        .collect()
}

async fn gefragt(backend: &ImapBackend) -> Vec<(String, bool)> {
    let kennungen: Vec<String> = (1..=5).map(|uid: u32| uid.to_string()).collect();
    let mut befunde = backend
        .mit_anhang("INBOX", &kennungen)
        .await
        .expect("Befunde");
    befunde.sort();
    befunde
}

fn soll(befunde: [bool; 5]) -> Vec<(String, bool)> {
    (1..=5)
        .map(|uid: u32| uid.to_string())
        .zip(befunde)
        .collect()
}

#[tokio::test]
async fn ein_befehl_fuer_alle() {
    let fragen = Fragen::default();
    let aufbau = |uid| if uid % 2 == 0 { MIT_PDF } else { TEXT };
    let backend = imap(aufbau, fragen.clone()).await;
    assert_eq!(
        gefragt(&backend).await,
        soll([false, true, false, true, false])
    );
    assert_eq!(*fragen.lock().unwrap(), ["1:5"]);
}

/// Mail 3 ist unlesbar: Sie allein bleibt ohne Büroklammer.
#[tokio::test]
async fn eine_unlesbare_antwort_kostet_nur_ihre_mail() {
    let fragen = Fragen::default();
    let aufbau = |uid| if uid == 3 { KRUMM } else { MIT_PDF };
    let backend = imap(aufbau, fragen.clone()).await;
    let befunde = gefragt(&backend).await;
    assert_eq!(befunde, soll([true, true, false, true, true]));
    assert_eq!(*fragen.lock().unwrap(), ["1:5", "3", "4:5"]);
}

/// Sie gilt als beantwortet und wird nicht bei jedem Abgleich neu gefragt.
#[tokio::test]
async fn eine_ueberlesene_antwort_gilt_als_ohne_anhang() {
    let fragen = Fragen::default();
    let aufbau = |uid| if uid == 3 { OHNE_GROESSE } else { MIT_PDF };
    let backend = imap(aufbau, fragen.clone()).await;
    assert_eq!(
        gefragt(&backend).await,
        soll([true, true, false, true, true])
    );
    assert_eq!(*fragen.lock().unwrap(), ["1:5"]);
}

/// Versteht imap-proto diesen Server gar nicht, meldet sich der Client nicht
/// für jede Mail neu an.
#[tokio::test]
async fn lauter_unlesbare_antworten_enden() {
    let fragen = Fragen::default();
    let backend = imap(|_| KRUMM, fragen.clone()).await;
    let befunde = gefragt(&backend).await;
    assert!(!befunde.is_empty() && befunde.iter().all(|(_, hat)| !hat));
    assert!(fragen.lock().unwrap().len() <= 10);
}
