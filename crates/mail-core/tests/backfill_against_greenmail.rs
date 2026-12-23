//! Backfilling older headers (#11666), against a real IMAP server.
//! User `nachholen` (password `geheim`); every test creates its own
//! folders and therefore disturbs no other. The port is in
//! `RUSTYMAIL_GREENMAIL_PORT`, otherwise 3993.
//!
//! ```sh
//! cargo test -p mail-core --test backfill_against_greenmail -- --ignored --nocapture
//! ```

mod support;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, ListFilter, MailProtocol, NewAccount,
    SortOrder, TlsMode,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Flag};
use support::{PocketKeyring, Recorder, counting_stream, measure};

const USERNAME: &str = "nachholen";

fn port() -> u16 {
    std::env::var("RUSTYMAIL_GREENMAIL_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3993)
}

/// "The phone": changes something on the server that the core knows nothing about.
fn other_device() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: port(),
        username: USERNAME.into(),
        secret: "geheim".into(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

struct Setup {
    core: Arc<Core>,
    account: String,
    dir: tempfile::TempDir,
}

impl Setup {
    async fn new(port: u16) -> Self {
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
                label: "Nachholen".into(),
                address: format!("{USERNAME}@localhost"),
                protocol: MailProtocol::Imap,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port,
                    username: USERNAME.into(),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: None,
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: "geheim".into(),
            })
            .await
            .expect("create");
        Self { core, account, dir }
    }

    fn store(&self) -> mail_store::Store {
        mail_store::Store::open(&self.dir.path().join("postfach.sqlite3")).expect("database")
    }

    fn uids(&self, folder: &str) -> Vec<u32> {
        let mut uids: Vec<u32> = self
            .store()
            .server_ids(folder)
            .expect("ids")
            .iter()
            .map(|uid| uid.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    }

    async fn to_the_end(&self, folder: &str) -> Vec<u32> {
        let mut fetched = Vec::new();
        loop {
            let batch = self
                .core
                .backfill_older(folder.to_owned())
                .await
                .expect("backfill");
            fetched.push(batch.new_ones);
            assert!(fetched.len() < 1_000, "does not stop");
            if !batch.more_at_server {
                return fetched;
            }
        }
    }

    /// All subjects, as a UI pages through them.
    async fn paged(&self, folder: &str) -> Vec<String> {
        let mut subjects = Vec::new();
        let mut marker = None;
        loop {
            let page = self
                .core
                .thread_list(folder.to_owned(), ListFilter::All, marker, 100, None)
                .await
                .expect("list");
            subjects.extend(page.rows.into_iter().map(|row| row.subject));
            marker = page.next_cursor;
            if marker.is_none() {
                return subjects;
            }
        }
    }
}

fn own_folder(purpose: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    format!("{purpose}{}", now.as_nanos())
}

/// Mail number `n`, `n` hours after the start.
async fn append_mails(device: &ImapBackend, path: &str, numbers: impl Iterator<Item = u32>) {
    for n in numbers {
        let at = 1_700_000_000 + i64::from(n) * 3_600;
        let raw = format!(
            "From: Eva <eva@beispiel.example>\r\nTo: {USERNAME}@localhost\r\nSubject: Mail {n}\r\n\
             Message-ID: <{path}-{n}@beispiel.example>\r\nDate: {}\r\n\r\nText {n}\r\n",
            mail_parser::DateTime::from_timestamp(at).to_rfc822()
        );
        device
            .append(path, raw.as_bytes(), at * 1_000, &[Flag::Seen])
            .await
            .expect("append");
    }
}

/// 650 mails: down to the oldest, without gaps, none twice. Then another
/// device changes the flag on one of the oldest and deletes another one.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn six_hundred_fifty_mails_down_to_the_oldest() {
    let device = other_device();
    let path = own_folder("Alt");
    device.create_folder(&path).await.expect("folder");
    append_mails(&device, &path, 1..=650).await;

    let setup = Setup::new(port()).await;
    let folder = format!("{}/{path}", setup.account);
    setup.core.sync(folder.clone()).await.expect("sync");
    let at_server: Vec<u32> = {
        let page = device.headers(&path, None, u32::MAX).await.expect("all");
        let mut uids: Vec<u32> = page
            .headers
            .iter()
            .map(|header| header.id.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    };
    assert_eq!(at_server.len(), 650);
    assert_eq!(setup.uids(&folder), at_server[450..]);

    assert_eq!(setup.to_the_end(&folder).await, [200, 200, 50]);
    assert_eq!(setup.uids(&folder), at_server);
    let expected: Vec<String> = (1..=650).rev().map(|n| format!("Mail {n}")).collect();
    assert_eq!(setup.paged(&folder).await, expected);

    // Flag on mail 2, mail 5 deleted.
    device
        .set_flags(
            &path,
            &at_server[1].to_string(),
            &[Flag::Flagged],
            &[Flag::Seen],
        )
        .await
        .expect("flag");
    device
        .set_flags(&path, &at_server[4].to_string(), &[Flag::Deleted], &[])
        .await
        .expect("delete");
    device.sweep(&path).await.expect("EXPUNGE");
    setup.core.sync(folder.clone()).await.expect("sync");

    setup
        .core
        .set_sort_order(folder.clone(), SortOrder::OldestFirst)
        .await
        .expect("sort");
    let page = setup
        .core
        .thread_list(folder.clone(), ListFilter::All, None, 5, None)
        .await
        .expect("list");
    let subjects: Vec<_> = page.rows.iter().map(|z| z.subject.as_str()).collect();
    assert_eq!(subjects, ["Mail 1", "Mail 2", "Mail 3", "Mail 4", "Mail 6"]);
    assert!(page.rows[1].flagged && page.rows[1].unread);
    assert!(!page.older_at_server);
    let again = setup.core.backfill_older(folder).await.expect("end");
    assert_eq!((again.new_ones, again.more_at_server), (0, false));
}

/// The folder has become a different one at the server while older mail is
/// already here: the old contents go, then everything comes again.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn after_a_new_uidvalidity_everything_comes_again() {
    let device = other_device();
    let path = own_folder("Neu");
    device.create_folder(&path).await.expect("folder");
    append_mails(&device, &path, 1..=450).await;
    let setup = Setup::new(port()).await;
    let folder = format!("{}/{path}", setup.account);
    setup.core.sync(folder.clone()).await.expect("sync");
    setup
        .core
        .backfill_older(folder.clone())
        .await
        .expect("backfill");
    assert_eq!(setup.uids(&folder).len(), 400);

    // GreenMail does not assign a new one on request; instead the old one
    // is made wrong here. For the comparison that is the same.
    let store = setup.store();
    let real = store.uidvalidity(&folder).expect("read").expect("present");
    store.save_uidvalidity(&folder, real ^ 1).expect("tamper");
    let batch = setup
        .core
        .backfill_older(folder.clone())
        .await
        .expect("backfill");
    assert_eq!(setup.uids(&folder).len(), 200, "{batch:?}");
    assert!(batch.more_at_server);
    assert_eq!(setup.to_the_end(&folder).await, [200, 50]);
    let uids = setup.uids(&folder);
    assert_eq!(uids.iter().collect::<HashSet<_>>().len(), 450);
}

/// What it costs to backfill in large folders and to sync afterwards.
/// The folders are in `RUSTYMAIL_MESSORDNER`, separated by commas, and
/// must be filled beforehand; `RUSTYMAIL_MESSRUNDEN` says how often to
/// backfill.
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn measure_backfill() {
    let Ok(folder) = std::env::var("RUSTYMAIL_MESSORDNER") else {
        println!("RUSTYMAIL_MESSORDNER fehlt");
        return;
    };
    let rounds: usize = std::env::var("RUSTYMAIL_MESSRUNDEN")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10);
    for path in folder.split(',') {
        let (stream, bytes) = counting_stream(port()).await;
        let setup = Setup::new(stream).await;
        let folder = format!("{}/{path}", setup.account);
        let sync = || async {
            let done = setup.core.sync(folder.clone()).await;
            done.expect("sync");
        };
        let backfill = || async {
            let batch = setup.core.backfill_older(folder.clone()).await;
            assert_eq!(batch.expect("backfill").new_ones, 200);
        };
        measure(&format!("{path} erster Abgleich"), &bytes, sync()).await;
        measure(&format!("{path} Abgleich mit 200"), &bytes, sync()).await;
        for round in 1..=rounds {
            let what = format!("{path} Nachholen {round}");
            measure(&what, &bytes, backfill()).await;
        }
        let here = setup.uids(&folder).len();
        let what = format!("{path} Abgleich mit {here}");
        measure(&what, &bytes, sync()).await;
        let file = setup.dir.path().join("postfach.sqlite3");
        setup
            .store()
            .connection()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .ok();
        println!(
            "{path} Datenbank mit {here}: {:.1} MB",
            std::fs::metadata(file).expect("file").len() as f64 / 1e6
        );
    }
}
