//! The list down to the oldest mail over JMAP, against a Stalwart of its own.
//!
//! ```sh
//! # Setup as in crates/mail-proto/scripts/append-against-server.sh, with
//! # STALWART_PUBLIC_URL set to the address below, and an inbox of more than
//! # 200 mails, each a conversation of its own.
//! RUSTYMAIL_BACKFILL_JMAP=http://127.0.0.1:18390 RUSTYMAIL_BACKFILL_USER=handy@example.org \
//! RUSTYMAIL_BACKFILL_SECRET=… RUSTYMAIL_BACKFILL_COUNT=600 \
//!   cargo test -p mail-core --test backfill_against_stalwart -- --ignored --nocapture
//! ```

mod support;

use std::sync::Arc;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, FolderRole, ListFilter, MailProtocol,
    NewAccount, SortOrder, TlsMode,
};
use support::{PocketKeyring, Recorder};

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

struct Device {
    core: Arc<Core>,
    inbox: String,
    dir: tempfile::TempDir,
}

impl Device {
    /// A new device: account created, inbox synced once.
    async fn new() -> Self {
        let dir = tempfile::tempdir().expect("directory");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            Arc::new(Recorder::default()),
        )
        .expect("core");
        let user = setting("RUSTYMAIL_BACKFILL_USER");
        let session = setting("RUSTYMAIL_BACKFILL_JMAP");
        // Whoever sets the variable means this server.
        mail_proto::test_net::allow_host(&session);
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Nachladen".into(),
                address: user.clone(),
                protocol: MailProtocol::Jmap,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port: 443,
                    username: user,
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: Some(session),
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: setting("RUSTYMAIL_BACKFILL_SECRET"),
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
        Self { core, inbox, dir }
    }

    /// Backfills as long as the list says there is more; returns its rows.
    async fn to_the_end(&self) -> usize {
        for _ in 0..100 {
            let page = self
                .core
                .thread_list(self.inbox.clone(), ListFilter::All, None, 100_000, None)
                .await
                .expect("list");
            let rows = page.rows.len();
            println!("{rows} rows, older at the server: {}", page.older_at_server);
            if !page.older_at_server {
                return rows;
            }
            let batch = self.core.backfill_older(self.inbox.clone()).await;
            println!("{:?}", batch.expect("backfill"));
        }
        panic!("does not stop");
    }
}

fn expected() -> usize {
    setting("RUSTYMAIL_BACKFILL_COUNT").parse().expect("count")
}

#[tokio::test]
#[ignore = "needs a Stalwart with a filled inbox"]
async fn over_jmap_every_sort_order_reaches_the_oldest_mail() {
    for sort_order in [
        SortOrder::NewestFirst,
        SortOrder::OldestFirst,
        SortOrder::Sender,
    ] {
        let device = Device::new().await;
        device
            .core
            .set_sort_order(device.inbox.clone(), sort_order)
            .await
            .expect("sort order");
        assert_eq!(device.to_the_end().await, expected(), "{sort_order:?}");
    }
}

/// A database from before version 14 never recorded whether the folder is
/// complete, and JMAP names no count. Once a mail of the first 200 has gone,
/// the list claimed to be at its end.
#[tokio::test]
#[ignore = "needs a Stalwart with a filled inbox"]
async fn over_jmap_an_old_database_reaches_the_oldest_mail_too() {
    let device = Device::new().await;
    let store = mail_store::Store::open(&device.dir.path().join("postfach.sqlite3"));
    store
        .expect("database")
        .connection()
        .execute_batch(
            "UPDATE folders SET complete = NULL;
             UPDATE messages SET references_known = 0;
             DELETE FROM messages WHERE id = (SELECT id FROM messages ORDER BY sent_at LIMIT 1);",
        )
        .expect("as version 13 left it");
    assert_eq!(device.to_the_end().await, expected());
}
