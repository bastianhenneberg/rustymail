//! `BODYSTRUCTURE` over IMAP, against a fake server — without network
//! (#11665).
//!
//! What GreenMail does not show on its own: a response that imap-proto does
//! not understand. It aborts the whole stream, and the remaining mails must
//! still get their finding.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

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
        .expect("test certificate");
    TlsAcceptor::from(Arc::new(config))
}

const TEXT: &str = r#"("text" "plain" NIL NIL NIL "7bit" 5 1 NIL NIL NIL NIL)"#;
const WITH_PDF: &str = r#"(("text" "plain" NIL NIL NIL "7bit" 5 1 NIL NIL NIL NIL)("application" "pdf" NIL NIL NIL "base64" 9 NIL ("attachment" ("filename" "a.pdf")) NIL NIL) "mixed" ("boundary" "g") NIL NIL NIL)"#;
/// The size is missing. Flat, so imap-proto skips the response.
const WITHOUT_SIZE: &str = r#"("text" "plain" NIL NIL NIL "7bit" NIL NIL)"#;
/// `\x` does not exist. Nested, so the stream aborts.
const MALFORMED: &str = r#"("application" "pdf" ("name" "a\x.pdf") NIL NIL "base64" 9)"#;

/// Which UIDs were asked for per FETCH.
type Queries = Arc<Mutex<Vec<String>>>;

/// A folder with the UIDs 1 to 5. `layout` says what the server answers per
/// UID.
async fn imap(layout: fn(u32) -> &'static str, queries: Queries) -> ImapBackend {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let queries = queries.clone();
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
                    let (cursor, command) = line.trim_end().split_once(' ').expect("command");
                    let mut response = String::new();
                    if command.starts_with("EXAMINE") {
                        response.push_str("* 5 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n");
                    } else if let Some(rest) = command.strip_prefix("UID FETCH ") {
                        let (set, _) = rest.split_once(' ').expect("set");
                        queries.lock().unwrap().push(set.to_owned());
                        for uid in uids(set) {
                            response.push_str(&format!(
                                "* {uid} FETCH (UID {uid} BODYSTRUCTURE {})\r\n",
                                layout(uid)
                            ));
                        }
                    }
                    response.push_str(&format!("{cursor} OK fertig\r\n"));
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port,
        username: "test".into(),
        secret: "geheim".into(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

fn uids(set: &str) -> Vec<u32> {
    set.split(',')
        .flat_map(|part| {
            let (from, until) = part.split_once(':').unwrap_or((part, part));
            from.parse().expect("UID")..=until.parse().expect("UID")
        })
        .collect()
}

async fn asked(backend: &ImapBackend) -> Vec<(String, bool)> {
    let ids: Vec<String> = (1..=5).map(|uid: u32| uid.to_string()).collect();
    let mut findings = backend
        .has_attachments("INBOX", &ids)
        .await
        .expect("findings");
    findings.sort();
    findings
}

fn want(findings: [bool; 5]) -> Vec<(String, bool)> {
    (1..=5)
        .map(|uid: u32| uid.to_string())
        .zip(findings)
        .collect()
}

#[tokio::test]
async fn one_command_for_all() {
    let queries = Queries::default();
    let layout = |uid| if uid % 2 == 0 { WITH_PDF } else { TEXT };
    let backend = imap(layout, queries.clone()).await;
    assert_eq!(
        asked(&backend).await,
        want([false, true, false, true, false])
    );
    assert_eq!(*queries.lock().unwrap(), ["1:5"]);
}

/// Mail 3 is unreadable: it alone stays without a paperclip.
#[tokio::test]
async fn an_unreadable_response_costs_only_its_mail() {
    let queries = Queries::default();
    let layout = |uid| if uid == 3 { MALFORMED } else { WITH_PDF };
    let backend = imap(layout, queries.clone()).await;
    let findings = asked(&backend).await;
    assert_eq!(findings, want([true, true, false, true, true]));
    assert_eq!(*queries.lock().unwrap(), ["1:5", "3", "4:5"]);
}

/// It counts as answered and is not asked again on every sync.
#[tokio::test]
async fn a_skipped_response_counts_as_without_attachment() {
    let queries = Queries::default();
    let layout = |uid| if uid == 3 { WITHOUT_SIZE } else { WITH_PDF };
    let backend = imap(layout, queries.clone()).await;
    assert_eq!(asked(&backend).await, want([true, true, false, true, true]));
    assert_eq!(*queries.lock().unwrap(), ["1:5"]);
}

/// If imap-proto does not understand this server at all, the client does not
/// log in again for every mail.
#[tokio::test]
async fn only_unreadable_responses_end() {
    let queries = Queries::default();
    let backend = imap(|_| MALFORMED, queries.clone()).await;
    let findings = asked(&backend).await;
    assert!(!findings.is_empty() && findings.iter().all(|(_, has)| !has));
    assert!(queries.lock().unwrap().len() <= 10);
}
