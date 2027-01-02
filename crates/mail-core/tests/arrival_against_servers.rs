//! #12120: when a mail arrived and whether a program sent it, as the server
//! says it — for new mail and for mail a device had before version 20.
//!
//! IMAP against GreenMail, Dovecot or Stalwart, JMAP against Stalwart. Setup as
//! in crates/mail-proto/scripts/append-against-server.sh, for JMAP with
//! STALWART_PUBLIC_URL set to the address below.
//!
//! ```sh
//! RUSTYMAIL_ARRIVAL_PORT=3993 RUSTYMAIL_ARRIVAL_USER=… RUSTYMAIL_ARRIVAL_SECRET=… \
//!   cargo test -p mail-core --test arrival_against_servers -- --ignored --nocapture over_imap
//! RUSTYMAIL_ARRIVAL_JMAP=http://127.0.0.1:18480 RUSTYMAIL_ARRIVAL_USER=… \
//! RUSTYMAIL_ARRIVAL_SECRET=… \
//!   cargo test -p mail-core --test arrival_against_servers -- --ignored --nocapture over_jmap
//! ```

mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, FolderRole, MailProtocol, NewAccount, TlsMode,
};
use mail_proto::{AccountBackend, imap::ImapBackend, jmap::JmapBackend};
use support::{PocketKeyring, Recorder};

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

/// (name in the subject, header field, what has to be stored)
const MAILS: [(&str, &str, &str); 4] = [
    ("away", "Auto-Submitted: auto-replied\r\n", "auto-replied"),
    ("person", "", "no"),
    (
        "system",
        "AUTO-SUBMITTED: Auto-Generated (cron);\r\n owner-email=\"a@b.example\"\r\n",
        "auto-generated",
    ),
    ("says no", "Auto-Submitted: no\r\n", "no"),
];

fn core_at(dir: &Path, keyring: &Arc<PocketKeyring>) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.to_string_lossy().into_owned(),
        },
        keyring.clone(),
        Arc::new(Recorder::default()),
    )
    .expect("core")
}

/// (subject, sent_at, received_at, auto_submitted) of the mails of this run.
type Stored = Vec<(String, i64, Option<i64>, Option<String>)>;

fn stored(dir: &Path, run: &str) -> Stored {
    let store = mail_store::Store::open(&dir.join("postfach.sqlite3")).expect("database");
    let mut query = store
        .connection()
        .prepare(
            "SELECT subject, sent_at, received_at, auto_submitted FROM messages
             WHERE subject LIKE '%' || ?1 ORDER BY received_at, subject",
        )
        .expect("query");
    query
        .query_map([run], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("rows")
}

async fn check(
    protocol: MailProtocol,
    port: u16,
    session: Option<String>,
    other: &dyn AccountBackend,
) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock");
    let run = now.as_nanos().to_string();
    // IMAP knows whole seconds.
    let first = (now.as_secs() as i64 - 86_400) * 1_000;
    // Years before the mail arrived: the two times must not be mixed up.
    const SENT: i64 = 1_609_495_200_000;
    let inbox_path = other
        .folders()
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| {
            folder.role.as_deref() == Some("inbox") || folder.path.eq_ignore_ascii_case("INBOX")
        })
        .expect("inbox")
        .path;
    let mut expected: Stored = Vec::new();
    for (number, (name, field, word)) in MAILS.iter().enumerate() {
        let subject = format!("{name} {run}");
        let received_at = first + number as i64 * 60_000;
        let raw = format!(
            "From: Kunde <kunde@beispiel.example>\r\nTo: ich@beispiel.example\r\n\
             Subject: {subject}\r\nDate: Fri, 01 Jan 2021 10:00:00 +0000\r\n\
             Message-ID: <{number}.{run}@beispiel.example>\r\n{field}\r\nText\r\n"
        );
        other
            .append(&inbox_path, raw.as_bytes(), received_at, &[])
            .await
            .expect("append");
        expected.push((subject, SENT, Some(received_at), Some((*word).to_owned())));
    }

    let dir = tempfile::tempdir().expect("directory");
    let keyring = Arc::new(PocketKeyring::default());
    let core = core_at(dir.path(), &keyring);
    let user = setting("RUSTYMAIL_ARRIVAL_USER");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Ankunft".into(),
            address: "ich@beispiel.example".into(),
            protocol,
            connection: ConnectionSettings {
                host: "localhost".into(),
                port,
                username: user,
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: session,
                smtp_host: None,
                smtp_port: None,
            },
            secret: setting("RUSTYMAIL_ARRIVAL_SECRET"),
        })
        .await
        .expect("create");
    let inbox = core
        .folders(account)
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox")
        .id;
    core.sync(inbox.clone()).await.expect("sync");
    let fresh = stored(dir.path(), &run);
    println!("new mail: {fresh:#?}");
    assert_eq!(fresh, expected);
    drop(core);

    // Back to version 19, as a device has it before the update.
    mail_store::Store::open(&dir.path().join("postfach.sqlite3"))
        .expect("database")
        .connection()
        .execute_batch(
            "DROP INDEX messages_auto_submitted_open;
             ALTER TABLE messages DROP COLUMN auto_submitted;
             UPDATE messages SET received_at = NULL;
             DELETE FROM migrations WHERE name = '020_auto_submitted';",
        )
        .expect("version 19");
    let core = core_at(dir.path(), &keyring);
    let updated = stored(dir.path(), &run);
    assert_eq!(updated.len(), MAILS.len());
    for (subject, _, received_at, auto_submitted) in updated {
        assert_eq!((received_at, auto_submitted), (None, None), "{subject}");
    }
    core.sync(inbox).await.expect("sync");
    assert_eq!(stored(dir.path(), &run), expected, "filled in");
}

#[tokio::test]
#[ignore = "needs an IMAP server"]
async fn over_imap_both_are_stored_as_the_server_says() {
    let port = setting("RUSTYMAIL_ARRIVAL_PORT").parse().expect("port");
    let other = ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port,
        username: setting("RUSTYMAIL_ARRIVAL_USER"),
        secret: setting("RUSTYMAIL_ARRIVAL_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    });
    check(MailProtocol::Imap, port, None, &other).await;
}

#[tokio::test]
#[ignore = "needs a Stalwart container"]
async fn over_jmap_both_are_stored_as_the_server_says() {
    let session = setting("RUSTYMAIL_ARRIVAL_JMAP");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&session);
    let other = JmapBackend::new(
        session.clone(),
        setting("RUSTYMAIL_ARRIVAL_USER"),
        setting("RUSTYMAIL_ARRIVAL_SECRET"),
    );
    check(MailProtocol::Jmap, 443, Some(session), &other).await;
}
