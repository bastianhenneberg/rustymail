//! A folder on the device has no gap (#2006): 300 mails arrive while the core
//! watches the inbox, and afterwards every one of them is here.
//!
//! ```sh
//! # RUSTYMAIL_GAP_IMAPS: the IMAPS port. The inbox is emptied first.
//! RUSTYMAIL_GAP_IMAPS=18501 RUSTYMAIL_GAP_USER=spam RUSTYMAIL_GAP_SECRET=geheim \
//!   cargo test -p mail-core --test no_gap_against_servers -- --ignored --nocapture
//! ```

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, MailProtocol, NewAccount, TlsMode,
};
use mail_proto::AccountBackend;
use mail_proto::imap::ImapBackend;
use support::{PocketKeyring, Recorder};

const MAILS: u32 = 300;

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn server() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_GAP_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_GAP_USER"),
        secret: setting("RUSTYMAIL_GAP_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

async fn append(server: &ImapBackend, number: u32) {
    let raw = format!(
        "From: Absender {number} <a{number}@nummer.example>\r\nTo: spam@beispiel.example\r\n\
         Subject: Nummer {number}\r\nDate: Mon, 1 Dec 2025 10:00:00 +0100\r\n\
         Message-ID: <{number}-{}@nummer.example>\r\n\r\nErfunden.\r\n",
        std::process::id()
    );
    // Stalwart: "[LIMIT] Too many requests, retry in 16 seconds", later it
    // hangs up. The core runs into it at the same time, and that is wanted.
    for _ in 0..60 {
        let received_at = 1_764_579_600_000 + i64::from(number) * 60_000;
        match server
            .append("INBOX", raw.as_bytes(), received_at, &[])
            .await
        {
            Ok(()) => return,
            Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
    panic!("append: the limit never ends");
}

/// Once, however often the server's limit gets in the way.
async fn sync_through(core: &Core, inbox: &str) {
    for _ in 0..60 {
        match core.sync(inbox.to_owned()).await {
            Ok(()) => return,
            Err(error) => println!("sync: {error}"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!("no sync gets through");
}

async fn missing(core: &Core, inbox: &str) -> Vec<u32> {
    let rows = core
        .threads(inbox.to_owned(), None, 1000)
        .await
        .expect("list")
        .rows;
    let here: BTreeSet<u32> = rows
        .iter()
        .filter_map(|row| row.subject.strip_prefix("Nummer ")?.parse().ok())
        .collect();
    (0..MAILS).filter(|number| !here.contains(number)).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a mail server"]
async fn mails_arriving_while_watching_leave_no_gap() {
    let server = server();
    let left = server
        .headers("INBOX", None, 5000)
        .await
        .expect("left over");
    for mail in left.headers {
        let location = mail_proto::Location {
            id: mail.id,
            uidvalidity: left.uidvalidity,
        };
        // Stalwart limits the requests, as in `append`.
        while !matches!(
            server.delete_permanently("INBOX", &location).await,
            Ok(true)
        ) {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    // Mails are told apart by their number: one of an earlier run would hide
    // a gap.
    let left = server.headers("INBOX", None, 1).await.expect("empty");
    assert!(left.headers.is_empty(), "the inbox is not empty");
    // The change path needs at least one known mail.
    append(&server, 0).await;

    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Recorder::default()),
    )
    .expect("core");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Gap".into(),
            address: "spam@beispiel.example".into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "localhost".into(),
                port: setting("RUSTYMAIL_GAP_IMAPS").parse().expect("port"),
                username: setting("RUSTYMAIL_GAP_USER"),
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: None,
                smtp_port: None,
            },
            secret: setting("RUSTYMAIL_GAP_SECRET"),
        })
        .await
        .expect("create");
    core.folders(account.clone()).await.expect("folders");
    let inbox = format!("{account}/INBOX");
    core.sync(inbox.clone()).await.expect("first sync");

    let _watch = core.clone().watch(account).await.expect("watch");
    // The app also syncs on its own, e.g. when the window gets the focus.
    let syncing = tokio::spawn({
        let (core, inbox) = (core.clone(), inbox.clone());
        async move {
            loop {
                let _ = core.sync(inbox.clone()).await;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    });
    // Several senders at once, each on its own connection.
    let senders: u32 =
        std::env::var("RUSTYMAIL_GAP_SENDERS").map_or(1, |count| count.parse().expect("a number"));
    let sending: Vec<_> = (0..senders)
        .map(|sender| {
            tokio::spawn(async move {
                let server = self::server();
                for number in (1..MAILS).filter(|number| number % senders == sender) {
                    append(&server, number).await;
                }
            })
        })
        .collect();
    for one in sending {
        one.await.expect("sender");
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    syncing.abort();
    sync_through(&core, &inbox).await;
    let after_arrival = missing(&core, &inbox).await;
    for _ in 0..12 {
        sync_through(&core, &inbox).await;
    }
    let for_good = missing(&core, &inbox).await;
    println!("missing after arrival {after_arrival:?}, after 12 more syncs {for_good:?}");
    assert!(for_good.is_empty(), "never fetched: {for_good:?}");
}
