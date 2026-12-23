//! Storing a mail (IMAP APPEND) on a held connection, against GreenMail,
//! Dovecot and Stalwart (bug #1963).
//!
//! async-imap 0.12 reads exactly one response after `APPEND` and expects the
//! `+`. If something else comes first, it fails with "could not append mail
//! to mailbox". Measured on 21.12.2026:
//!
//! - New mail from outside in the selected folder: none of the three servers
//!   sends the `* n EXISTS` before the `+`. It only comes afterwards, before the
//!   tagged OK, and there async-imap reads it correctly. The test pins this down.
//! - An aborted command on the same connection (dropped future, timeout at the
//!   caller): the rest of its response stayed in the buffer, and the next APPEND
//!   read it as its first response. Red on all three servers, the mail was
//!   missing. Since then `with_session!` takes the session out of the store for
//!   the duration of the command.
//!
//! A script starts the servers, each in its own container:
//!
//! ```sh
//! crates/mail-proto/scripts/append-against-server.sh
//! ```
//!
//! By hand: `RUSTYMAIL_IMAPS=<port> RUSTYMAIL_BENUTZER=<name>
//! RUSTYMAIL_GEHEIMNIS=<password> cargo test -p mail-proto --features
//! test-support --test append_against_server -- --ignored --test-threads=1`

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, ServerAccess, TlsMode};

fn env_var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}, see the header of this file"))
}

/// Every call is its own connection, like a second device.
fn backend() -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port: env_var("RUSTYMAIL_IMAPS").parse().expect("Port"),
        username: env_var("RUSTYMAIL_BENUTZER"),
        secret: env_var("RUSTYMAIL_GEHEIMNIS"),
        tls_mode: TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

fn unique_tag() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
}

/// A mail with `lines` lines of text of 75 bytes each.
fn mail(message_id: &str, lines: usize) -> Vec<u8> {
    let mut raw = format!(
        "From: a@beispiel.example\r\nTo: b@beispiel.example\r\nSubject: {message_id}\r\n\
         Message-ID: <{message_id}>\r\nDate: Mon, 21 Dec 2026 10:00:00 +0000\r\n\r\nHallo\r\n"
    )
    .into_bytes();
    for _ in 0..lines {
        raw.extend_from_slice(
            b"Eine Zeile, damit die Antwort auf das Holen mehr als ein Paket braucht.\r\n",
        );
    }
    raw
}

async fn drafts(backend: &ImapBackend) -> String {
    let folders = backend.folders().await.expect("folder list");
    match folders.iter().find(|o| o.role.as_deref() == Some("drafts")) {
        Some(folders) => folders.path.clone(),
        None => backend.create_drafts_folder().await.expect("create drafts"),
    }
}

/// Counted via the UIDs, not by searching for the Message-ID: Stalwart does
/// not find `HEADER Message-ID` (measured on 21.12.2026).
async fn count(backend: &ImapBackend, path: &str) -> usize {
    backend.ids(path).await.expect("ids").ids.len()
}

#[tokio::test]
#[ignore = "needs a server, see scripts/append-against-server.sh"]
async fn new_mail_in_the_selected_folder_does_not_disturb_the_append() {
    let device = backend();
    let other_device = backend();
    let target = drafts(&device).await;
    let ch = unique_tag();

    for (number, path) in ["INBOX", target.as_str()].into_iter().enumerate() {
        // INBOX stays selected on the connection.
        device.headers("INBOX", None, 5).await.expect("open INBOX");
        other_device
            .append(
                "INBOX",
                &mail(&format!("aussen-{ch}-{number}@beispiel.example"), 0),
                0,
                &[],
            )
            .await
            .expect("mail from outside");
        // Time for the server to announce the new mail to the first connection.
        tokio::time::sleep(Duration::from_secs(1)).await;

        let before = count(&other_device, path).await;
        let own = mail(&format!("eigen-{ch}-{number}@beispiel.example"), 0);
        device
            .append(path, &own, 0, &[])
            .await
            .unwrap_or_else(|error| panic!("append to {path} after new mail: {error}"));
        assert_eq!(
            count(&other_device, path).await,
            before + 1,
            "{path}: exactly one more mail"
        );
    }
}

#[tokio::test]
#[ignore = "needs a server, see scripts/append-against-server.sh"]
async fn an_aborted_command_does_not_spoil_the_next_append() {
    let device = backend();
    let other_device = backend();
    let target = drafts(&device).await;
    let ch = unique_tag();

    // About 4 MB: fetching takes a few milliseconds even on the local machine,
    // and an abort lands in the middle of the response.
    other_device
        .append(
            "INBOX",
            &mail(&format!("gross-{ch}@beispiel.example"), 55_000),
            0,
            &[],
        )
        .await
        .expect("large mail");
    let upper = other_device
        .ids("INBOX")
        .await
        .expect("ids")
        .ids
        .last()
        .cloned()
        .expect("the large mail");

    let mut aborted = 0;
    for timeout in [1, 2, 4, 8, 16, 32, 64] {
        // An established session, so that the abort hits the command and not
        // the login.
        device.folders().await.expect("folder list");
        let fetch = device.raw_message("INBOX", &upper);
        if tokio::time::timeout(Duration::from_millis(timeout), fetch)
            .await
            .is_ok()
        {
            continue;
        }
        aborted += 1;

        let before = count(&other_device, &target).await;
        let own = mail(&format!("nach-abbruch-{ch}-{timeout}@beispiel.example"), 0);
        let result = device.append(&target, &own, 0, &[]).await;
        let after = count(&other_device, &target).await;
        assert!(
            result.is_ok(),
            "abort after {timeout} ms, then append: {result:?}"
        );
        assert_eq!(
            after,
            before + 1,
            "abort after {timeout} ms: exactly one more mail"
        );
    }
    assert!(
        aborted >= 2,
        "only {aborted} aborts, the test checks nothing"
    );
}
