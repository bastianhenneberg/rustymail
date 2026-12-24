//! A server that rejects a question says nothing about its contents by that
//! (#11666). async-imap turns a `NO` to SEARCH or FETCH into an empty
//! response; that must become neither "nothing older there" nor "everything
//! deleted". Against a fake IMAP server, without network.
#![cfg(feature = "test-support")]

use std::collections::HashSet;
use std::sync::Arc;

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ProtocolError, ServerAccess, SyncState, TlsMode};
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

/// A server with UIDs 1 to 9 that rejects commands starting with these.
async fn imap(rejected: &'static [&'static str]) -> u16 {
    imap_with(rejected, &[]).await
}

/// And does not answer at all to those starting with these.
async fn imap_with(rejected: &'static [&'static str], silent: &'static [&'static str]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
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
                    if silent.iter().any(|start| upper.starts_with(start)) {
                        continue;
                    }
                    let response = if rejected.iter().any(|start| upper.starts_with(start)) {
                        format!("{cursor} NO [SERVERBUG] gerade nicht\r\n")
                    } else if upper.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1\r\n{cursor} OK\r\n")
                    } else if upper.starts_with("EXAMINE") {
                        format!(
                            "* 9 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             * OK [UIDNEXT 10] nächste\r\n{cursor} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if upper.starts_with("UID SEARCH") {
                        format!("* SEARCH 1 2 3 4 5 6 7 8 9\r\n{cursor} OK\r\n")
                    } else if let Some(folder) = rest.strip_prefix("STATUS ") {
                        let folder = folder.trim_end_matches(" (UNSEEN)");
                        format!("* STATUS {folder} (UNSEEN 4)\r\n{cursor} OK\r\n")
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

fn uids(scope: std::ops::RangeInclusive<u32>) -> HashSet<String> {
    scope.map(|uid| uid.to_string()).collect()
}

#[tokio::test]
async fn a_rejected_search_is_not_the_end() {
    for rejected in [&["UID SEARCH"], &["UID FETCH"]] {
        let port = imap(rejected).await;
        let response = backend(port)
            .backfill("INBOX", &uids(5..=9), &HashSet::new(), 200)
            .await;
        assert!(
            matches!(response, Err(ProtocolError::Unexpected(_))),
            "{rejected:?}: {response:?}"
        );
    }
}

/// The state at which UIDs 1 to 9 are known.
fn sync_state() -> SyncState {
    SyncState {
        uidvalidity: Some(7),
        uidnext: Some(10),
        highestmodseq: None,
        count: Some(9),
        state: None,
    }
}

#[tokio::test]
async fn rejected_flags_delete_nothing() {
    let known: Vec<String> = uids(1..=9).into_iter().collect();
    let port = imap(&["UID FETCH"]).await;
    let changed = backend(port)
        .changes("INBOX", &sync_state(), &known)
        .await
        .expect("sync")
        .expect("changes");
    assert_eq!(changed.removed, Vec::<String>::new());

    let port = imap(&["UID FETCH", "UID SEARCH"]).await;
    let response = backend(port).changes("INBOX", &sync_state(), &known).await;
    assert!(matches!(response, Err(ProtocolError::Unexpected(_))));
}

#[tokio::test]
async fn if_the_server_goes_silent_backfill_still_ends() {
    let port = imap_with(&[], &["UID SEARCH"]).await;
    let backend = backend(port).with_backfill_timeout(std::time::Duration::from_millis(200));
    let response = backend
        .backfill("INBOX", &uids(5..=9), &HashSet::new(), 200)
        .await;
    assert!(matches!(response, Err(ProtocolError::Unreachable(_))));
    // The half-read session is gone; the next question gets its own
    // answer.
    assert!(backend.supports_own_keywords("INBOX").await.is_ok());
}

/// After a network change the old connection only exists on this side: NOOP
/// gets nothing, no error. A new login works.
#[tokio::test]
async fn a_half_open_connection_is_replaced() {
    let port = imap_with(&[], &["NOOP"]).await;
    let backend = backend(port).with_backfill_timeout(std::time::Duration::from_millis(600));
    backend
        .supports_own_keywords("INBOX")
        .await
        .expect("first connection");
    backend.pretend_long_idle();
    let question = backend.supports_own_keywords("INBOX");
    tokio::time::timeout(std::time::Duration::from_secs(5), question)
        .await
        .expect("does not hang")
        .expect("logged in again");
}

/// One folder is gone or closed to us: it has no number, the others do.
#[tokio::test]
async fn a_rejected_folder_does_not_cost_the_other_numbers() {
    let port = imap(&["STATUS \"GONE\""]).await;
    let paths = ["INBOX", "Gone", "Kunden/Meier & Co"].map(String::from);
    let unread = backend(port).unread(&paths).await.expect("numbers");
    let mut unread: Vec<_> = unread.into_iter().collect();
    unread.sort();
    let expected = [("INBOX".to_owned(), 4), ("Kunden/Meier & Co".to_owned(), 4)];
    assert_eq!(unread, expected);
}
