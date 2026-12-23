//! Permanently deleting a superseded draft version, against a fake IMAP
//! server — without network.
//!
//! GreenMail supports UIDPLUS. What a server without UIDPLUS receives can only
//! be shown by a fake: a bare EXPUNGE must never arrive there, because it
//! would delete everything in the folder marked `\Deleted`, including other
//! clients' messages.
//!
//! Gmail is also only faked here (no test account): the responses follow what
//! Google documents (developers.google.com/workspace/gmail/imap/imap-extensions)
//! — the path is unverified live against Gmail.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, Location, ServerAccess, TlsMode};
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

type CommandLog = Arc<Mutex<Vec<String>>>;

/// A folder with UIDVALIDITY 7. `uidplus` says whether the server can delete
/// selectively.
async fn imap(seen: CommandLog, uidplus: bool) -> u16 {
    let capabilities = if uidplus { " UIDPLUS" } else { "" };
    fake_imap(seen, capabilities, false).await
}

/// Like Gmail: folders in German, SPECIAL-USE in LIST, X-GM-MSGID. The draft
/// version UID 5 has X-GM-MSGID 1278455344230334865 and, after the move, sits
/// in the trash under UID 42.
async fn gmail(seen: CommandLog, capabilities: &'static str, trash: bool) -> u16 {
    let capabilities = if trash {
        capabilities
    } else {
        // A Gmail without \Trash in LIST — does not happen, but must not move
        // into nowhere.
        Box::leak(format!("{capabilities} OHNE-PAPIERKORB").into_boxed_str())
    };
    fake_imap(seen, capabilities, true).await
}

async fn fake_imap(seen: CommandLog, capabilities: &'static str, like_gmail: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let seen = seen.clone();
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
                    seen.lock().expect("log").push(rest.to_owned());
                    let upper = rest.to_ascii_uppercase();
                    let without_trash = capabilities.contains("OHNE-PAPIERKORB");
                    let response = if upper.starts_with("CAPABILITY") {
                        let extra = capabilities.replace(" OHNE-PAPIERKORB", "");
                        format!("* CAPABILITY IMAP4rev1{extra}\r\n{cursor} OK\r\n")
                    } else if like_gmail && upper.starts_with("LIST") {
                        let trash = if without_trash {
                            String::new()
                        } else {
                            "* LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Papierkorb\"\r\n"
                                .to_owned()
                        };
                        format!(
                            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n\
                             * LIST (\\HasChildren \\Noselect) \"/\" \"[Gmail]\"\r\n\
                             * LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Alle Nachrichten\"\r\n\
                             * LIST (\\Drafts \\HasNoChildren) \"/\" \"[Gmail]/Entw&APw-rfe\"\r\n\
                             {trash}{cursor} OK Success\r\n"
                        )
                    } else if like_gmail && upper.starts_with("UID FETCH 5 ") {
                        format!(
                            "* 1 FETCH (X-GM-MSGID 1278455344230334865 UID 5)\r\n{cursor} OK Success\r\n"
                        )
                    } else if like_gmail && upper.starts_with("UID MOVE ") {
                        format!(
                            "* OK [COPYUID 7 5 42]\r\n* 1 EXPUNGE\r\n* 1 EXISTS\r\n{cursor} OK Success\r\n"
                        )
                    } else if like_gmail && upper.starts_with("UID COPY ") {
                        format!("{cursor} OK [COPYUID 7 5 42] Success\r\n")
                    } else if like_gmail
                        && upper.starts_with("UID SEARCH X-GM-MSGID 1278455344230334865")
                    {
                        format!("* SEARCH 42\r\n{cursor} OK Success\r\n")
                    } else if upper.starts_with("SELECT") || upper.starts_with("EXAMINE") {
                        format!(
                            "* 2 EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             * OK [UIDNEXT 9] als nächstes\r\n{cursor} OK [READ-WRITE] gewählt\r\n"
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

fn location(uidvalidity: u32) -> Location {
    Location {
        id: "5".to_owned(),
        uidvalidity: Some(uidvalidity),
    }
}

fn commands(seen: &CommandLog) -> Vec<String> {
    seen.lock()
        .expect("log")
        .iter()
        .map(|command| command.to_ascii_uppercase())
        .collect()
}

#[tokio::test]
async fn without_uidplus_only_marked_and_never_expunged() {
    let seen = CommandLog::default();
    let port = imap(seen.clone(), false).await;
    let deleted = backend(port)
        .delete_permanently("Drafts", &location(7))
        .await
        .expect("delete");
    assert!(deleted, "done from the core's point of view");
    let commands = commands(&seen);
    assert!(
        commands
            .iter()
            .any(|b| b.starts_with("UID STORE 5 +FLAGS.SILENT (\\DELETED)")),
        "{commands:?}"
    );
    assert!(
        !commands.iter().any(|b| b.contains("EXPUNGE")),
        "no EXPUNGE without UIDPLUS: {commands:?}"
    );
}

#[tokio::test]
async fn with_uidplus_exactly_this_uid_is_removed() {
    let seen = CommandLog::default();
    let port = imap(seen.clone(), true).await;
    backend(port)
        .delete_permanently("Drafts", &location(7))
        .await
        .expect("delete");
    let commands = commands(&seen);
    assert!(
        commands.iter().any(|b| b == "UID EXPUNGE 5"),
        "{commands:?}"
    );
    assert!(!commands.iter().any(|b| b == "EXPUNGE"), "{commands:?}");
}

#[tokio::test]
async fn nothing_is_touched_on_a_different_uidvalidity() {
    let seen = CommandLog::default();
    let port = imap(seen.clone(), true).await;
    let deleted = backend(port)
        .delete_permanently("Drafts", &location(8))
        .await
        .expect("check");
    assert!(!deleted);
    let commands = commands(&seen);
    assert!(
        !commands
            .iter()
            .any(|b| b.contains("STORE") || b.contains("EXPUNGE")),
        "{commands:?}"
    );
}

/// The commands from the first SELECT on — before it there is only the login.
fn from_select(seen: &CommandLog) -> Vec<String> {
    let commands = commands(seen);
    let start = commands
        .iter()
        .position(|b| b.starts_with("SELECT"))
        .expect("no SELECT");
    commands[start..].to_vec()
}

/// Without Gmail the same commands as before. Only CAPABILITY now comes before
/// the STORE instead of after it: whether it is Gmail must be known before the
/// first `\Deleted`.
#[tokio::test]
async fn without_gmail_no_detour_via_the_trash() {
    let seen = CommandLog::default();
    let port = imap(seen.clone(), true).await;
    backend(port)
        .delete_permanently("Drafts", &location(7))
        .await
        .expect("delete");
    assert_eq!(
        from_select(&seen),
        [
            "SELECT \"DRAFTS\"",
            "CAPABILITY",
            "UID STORE 5 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 5",
        ]
    );
}

const GMAIL_DRAFTS: &str = "[Gmail]/Entw&APw-rfe";

#[tokio::test]
async fn gmail_deletes_the_old_version_via_the_trash() {
    let seen = CommandLog::default();
    let port = gmail(seen.clone(), " UIDPLUS MOVE X-GM-EXT-1", true).await;
    let deleted = backend(port)
        .delete_permanently(GMAIL_DRAFTS, &location(7))
        .await
        .expect("delete");
    assert!(deleted);
    // No \Deleted in the drafts folder before the move: otherwise Gmail's
    // auto-expunge would only archive it, and it would stay in "All Mail"
    // ("Alle Nachrichten").
    assert_eq!(
        from_select(&seen),
        [
            "SELECT \"[GMAIL]/ENTW&APW-RFE\"",
            "CAPABILITY",
            "LIST \"\" *",
            "UID FETCH 5 (UID X-GM-MSGID)",
            "UID MOVE 5 \"[GMAIL]/PAPIERKORB\"",
            "SELECT \"[GMAIL]/PAPIERKORB\"",
            "UID SEARCH X-GM-MSGID 1278455344230334865",
            "UID STORE 42 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 42",
        ]
    );
}

#[tokio::test]
async fn gmail_without_move_copies_to_the_trash() {
    let seen = CommandLog::default();
    let port = gmail(seen.clone(), " UIDPLUS X-GM-EXT-1", true).await;
    backend(port)
        .delete_permanently(GMAIL_DRAFTS, &location(7))
        .await
        .expect("delete");
    assert_eq!(
        from_select(&seen),
        [
            "SELECT \"[GMAIL]/ENTW&APW-RFE\"",
            "CAPABILITY",
            "LIST \"\" *",
            "UID FETCH 5 (UID X-GM-MSGID)",
            "UID COPY 5 \"[GMAIL]/PAPIERKORB\"",
            "UID STORE 5 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 5",
            "SELECT \"[GMAIL]/PAPIERKORB\"",
            "UID SEARCH X-GM-MSGID 1278455344230334865",
            "UID STORE 42 +FLAGS.SILENT (\\DELETED)",
            "UID EXPUNGE 42",
        ]
    );
}

#[tokio::test]
async fn gmail_without_trash_deletes_as_before() {
    let seen = CommandLog::default();
    let port = gmail(seen.clone(), " UIDPLUS MOVE X-GM-EXT-1", false).await;
    backend(port)
        .delete_permanently(GMAIL_DRAFTS, &location(7))
        .await
        .expect("delete");
    let commands = from_select(&seen);
    assert!(
        !commands
            .iter()
            .any(|b| b.contains("MOVE") || b.contains("COPY")),
        "{commands:?}"
    );
    assert_eq!(
        commands[commands.len() - 2..],
        ["UID STORE 5 +FLAGS.SILENT (\\DELETED)", "UID EXPUNGE 5"]
    );
}

#[tokio::test]
async fn gmail_an_already_vanished_version_is_not_searched() {
    let seen = CommandLog::default();
    let port = gmail(seen.clone(), " UIDPLUS MOVE X-GM-EXT-1", true).await;
    let vanished = Location {
        id: "6".to_owned(),
        uidvalidity: Some(7),
    };
    let deleted = backend(port)
        .delete_permanently(GMAIL_DRAFTS, &vanished)
        .await
        .expect("delete");
    assert!(deleted, "gone is gone");
    let commands = from_select(&seen);
    assert_eq!(
        commands.last().map(String::as_str),
        Some("UID FETCH 6 (UID X-GM-MSGID)"),
        "{commands:?}"
    );
}
