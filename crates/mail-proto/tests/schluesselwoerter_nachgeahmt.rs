//! Behält ein Ordner eigene Schlüsselwörter? Gegen einen nachgeahmten
//! IMAP-Server — ohne Netz.
//!
//! GreenMail meldet `\*` in PERMANENTFLAGS. Wie es bei einem Server ohne
//! aussieht (Exchange meist), zeigt nur eine Nachahmung: Dort darf das
//! Schlummern sich nicht auf `$schlummer-…` verlassen.
#![cfg(feature = "test-support")]

use std::sync::Arc;

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

fn tls() -> TlsAcceptor {
    mail_proto::tls::ensure_crypto_provider();
    let certificate = include_bytes!("zertifikat/zertifikat.der").to_vec();
    let key = include_bytes!("zertifikat/schluessel.der").to_vec();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()),
        )
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(config))
}

/// Ein Server, der auf EXAMINE die gegebenen PERMANENTFLAGS meldet.
async fn imap(permanent: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("Adresse").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("Verbindung");
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                let _ = stream.write_all(b"* OK bereit\r\n").await;
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let command = line.trim_end().to_owned();
                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    let upper = rest.to_ascii_uppercase();
                    let response = if upper.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1 MOVE\r\n{cursor} OK\r\n")
                    } else if upper.starts_with("SELECT") || upper.starts_with("EXAMINE") {
                        format!(
                            "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                             * OK [PERMANENTFLAGS ({permanent})] erlaubt\r\n\
                             * 0 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             {cursor} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if upper.starts_with("LOGOUT") {
                        format!("* BYE\r\n{cursor} OK\r\n")
                    } else {
                        format!("{cursor} OK\r\n")
                    };
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    port
}

fn backend(port: u16) -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: "ich".to_owned(),
        secret: "egal".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

#[tokio::test]
async fn without_star_no_own_keywords() {
    let port = imap("\\Answered \\Flagged \\Deleted \\Seen \\Draft").await;
    assert!(
        !backend(port)
            .supports_own_keywords("Schlummern")
            .await
            .expect("fragen")
    );
}

#[tokio::test]
async fn with_star_own_keywords() {
    let port = imap("\\Answered \\Flagged \\Deleted \\Seen \\Draft \\*").await;
    assert!(
        backend(port)
            .supports_own_keywords("Schlummern")
            .await
            .expect("fragen")
    );
}

#[tokio::test]
async fn empty_permanentflags_neither() {
    // „PERMANENTFLAGS ()" heißt: Nichts bleibt über die Sitzung hinaus —
    // ein eigenes Wort erst recht nicht.
    let port = imap("").await;
    assert!(
        !backend(port)
            .supports_own_keywords("Schlummern")
            .await
            .expect("fragen")
    );
}
