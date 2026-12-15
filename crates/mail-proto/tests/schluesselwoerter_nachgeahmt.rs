//! Behält ein Ordner eigene Schlüsselwörter? Gegen einen nachgeahmten
//! IMAP-Server — ohne Netz.
//!
//! GreenMail meldet `\*` in PERMANENTFLAGS. Wie es bei einem Server ohne
//! aussieht (Exchange meist), zeigt nur eine Nachahmung: Dort darf das
//! Schlummern sich nicht auf `$schlummer-…` verlassen.
#![cfg(feature = "test-support")]

use std::sync::Arc;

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

/// Ein Server, der auf EXAMINE die gegebenen PERMANENTFLAGS meldet.
async fn imap(permanente: &'static str) -> u16 {
    let lauscher = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = lauscher.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = lauscher.accept().await.expect("Verbindung");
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
                    let befehl = zeile.trim_end().to_owned();
                    let Some((marke, rest)) = befehl.split_once(' ') else {
                        return;
                    };
                    let gross = rest.to_ascii_uppercase();
                    let antwort = if gross.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1 MOVE\r\n{marke} OK\r\n")
                    } else if gross.starts_with("SELECT") || gross.starts_with("EXAMINE") {
                        format!(
                            "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                             * OK [PERMANENTFLAGS ({permanente})] erlaubt\r\n\
                             * 0 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             {marke} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if gross.starts_with("LOGOUT") {
                        format!("* BYE\r\n{marke} OK\r\n")
                    } else {
                        format!("{marke} OK\r\n")
                    };
                    let _ = strom.write_all(antwort.as_bytes()).await;
                    let _ = strom.flush().await;
                }
            });
        }
    });
    port
}

fn backend(port: u16) -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".to_owned(),
        port,
        benutzer: "ich".to_owned(),
        geheimnis: "egal".to_owned(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

#[tokio::test]
async fn ohne_stern_keine_eigenen_schluesselwoerter() {
    let port = imap("\\Answered \\Flagged \\Deleted \\Seen \\Draft").await;
    assert!(
        !backend(port)
            .eigene_schluesselwoerter("Schlummern")
            .await
            .expect("fragen")
    );
}

#[tokio::test]
async fn mit_stern_eigene_schluesselwoerter() {
    let port = imap("\\Answered \\Flagged \\Deleted \\Seen \\Draft \\*").await;
    assert!(
        backend(port)
            .eigene_schluesselwoerter("Schlummern")
            .await
            .expect("fragen")
    );
}

#[tokio::test]
async fn leere_permanentflags_auch_nicht() {
    // „PERMANENTFLAGS ()" heißt: Nichts bleibt über die Sitzung hinaus —
    // ein eigenes Wort erst recht nicht.
    let port = imap("").await;
    assert!(
        !backend(port)
            .eigene_schluesselwoerter("Schlummern")
            .await
            .expect("fragen")
    );
}
