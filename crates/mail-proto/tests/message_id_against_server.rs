//! `find_by_message_id` against a real IMAP server in its own container:
//! Stalwart, GreenMail, Dovecot.
//!
//! A hit must be exactly the wanted message: `HEADER` matches a substring,
//! so otherwise it would also hit one whose ID merely contains the wanted
//! one. Cleaning up a draft would then delete someone else's message.
//!
//! Stalwart does not search the Message-ID header (#1964): `UID SEARCH
//! HEADER Message-ID …` is always empty there, in any spelling and even
//! minutes after appending. Without our own comparison this test is red
//! against Stalwart, green against GreenMail and Dovecot.
//!
//! It appends messages to the inbox and deletes them afterwards. So only
//! run it against a mailbox nobody else uses.
//!
//! ```sh
//! # Stalwart: set up as in nanohive-mail/scripts/against-stalwart.sh
//! RUSTYMAIL_SUCHE_HOST=127.0.0.1 RUSTYMAIL_SUCHE_PORT=<the container's 993> \
//! RUSTYMAIL_SUCHE_BENUTZER=probe RUSTYMAIL_SUCHE_GEHEIMNIS=… \
//!   cargo test -p mail-proto --features test-support --test message_id_against_server \
//!   -- --ignored --nocapture
//! ```
#![cfg(feature = "test-support")]

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, Lookup, ServerAccess, TlsMode};

fn env_var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name} — see the head of this file"))
}

fn backend() -> ImapBackend {
    let host = env_var("RUSTYMAIL_SUCHE_HOST");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&host);
    // Unverified certificate: every container issues its own.
    ImapBackend::new_unverified(ServerAccess {
        host,
        port: env_var("RUSTYMAIL_SUCHE_PORT").parse().expect("Port"),
        username: env_var("RUSTYMAIL_SUCHE_BENUTZER"),
        secret: env_var("RUSTYMAIL_SUCHE_GEHEIMNIS"),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

fn message(message_id: &str, subject: &str) -> Vec<u8> {
    format!(
        "From: probe@example.org\r\n\
         To: probe@example.org\r\n\
         Subject: {subject}\r\n\
         Message-ID: <{message_id}>\r\n\
         Date: Mon, 21 Dec 2026 22:00:00 +0000\r\n\
         \r\n\
         Wiederfinden.\r\n"
    )
    .into_bytes()
}

#[tokio::test]
#[ignore = "needs an IMAP server in its own container"]
async fn a_just_appended_message_is_found_by_its_message_id() {
    let backend = backend();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let wanted = format!("nanohive-suche-{unique}@rustymail");
    // A neighbour whose ID contains the wanted one. `HEADER` matches a
    // substring and finds both; still only the one is a hit.
    let neighbour = format!("x{wanted}");
    for (message_id, subject) in [(&wanted, "Gesucht"), (&neighbour, "Nachbarin")] {
        backend
            .append(
                "INBOX",
                &message(message_id, subject),
                1_797_890_400_000,
                &[],
            )
            .await
            .expect("append");
    }

    let hits = backend
        .find_by_message_id("INBOX", &wanted)
        .await
        .expect("search")
        .locations();
    let never_there = backend
        .find_by_message_id("INBOX", &format!("nie-abgelegt-{unique}@rustymail"))
        .await
        .expect("search");
    let neighbour_hits = backend
        .find_by_message_id("INBOX", &neighbour)
        .await
        .expect("search")
        .locations();

    // Clean up first, then judge: a red run should leave nothing behind.
    for location in hits.iter().chain(&neighbour_hits) {
        backend
            .delete_permanently("INBOX", location)
            .await
            .expect("clean up");
    }

    println!("wanted: {hits:?}, neighbour: {neighbour_hits:?}, never there: {never_there:?}");
    assert_eq!(hits.len(), 1, "the message just appended: {hits:?}");
    assert_eq!(neighbour_hits.len(), 1, "the neighbour: {neighbour_hits:?}");
    assert_ne!(hits[0].id, neighbour_hits[0].id);
    // A small folder is scanned completely: the no is certain.
    assert_eq!(never_there, Lookup::Absent);
}

/// What our own scan costs. On Stalwart every new draft takes this path.
/// The folders in `RUSTYMAIL_SUCHE_ORDNER` (comma-separated) must already be
/// filled, each message with
/// `Message-ID: <fuellung-{folder}-{number}@rustymail>`, numbers from 0.
#[tokio::test]
#[ignore = "needs a filled IMAP server in its own container"]
async fn measure_scan() {
    let backend = backend();
    // The login should not be part of the measurement.
    backend.folders().await.expect("log in");
    for folders in env_var("RUSTYMAIL_SUCHE_ORDNER").split(',') {
        let count = backend
            .headers(folders, None, 1)
            .await
            .expect("folder")
            .headers
            .len();
        assert_eq!(count, 1, "{folders} is empty");
        for (what, message_id) in [
            ("missing", "gibt-es-nicht@rustymail".to_owned()),
            ("newest", newest(&backend, folders).await),
        ] {
            let mut times = Vec::new();
            let mut lookup = None;
            for _ in 0..3 {
                let start = std::time::Instant::now();
                lookup = Some(
                    backend
                        .find_by_message_id(folders, &message_id)
                        .await
                        .expect("search"),
                );
                times.push(start.elapsed().as_millis());
            }
            println!("{folders}, {what}: {times:?} ms, {lookup:?}");
        }
    }
}

async fn newest(backend: &ImapBackend, folders: &str) -> String {
    backend
        .headers(folders, None, 1)
        .await
        .expect("folder")
        .headers
        .into_iter()
        .next()
        .and_then(|header| header.message_id)
        .expect("Message-ID of the newest")
}
