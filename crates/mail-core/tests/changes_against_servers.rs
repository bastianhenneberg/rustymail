//! Syncing a folder with many mails on the device fetches only what changed
//! (#11673), against a real IMAP server. The path taken depends on the server:
//! Dovecot and Stalwart keep a change log (CONDSTORE, QRESYNC), GreenMail does
//! not; the outcome must be the same.
//!
//! User `nachholen` (password `geheim`), or what `RUSTYMAIL_BENUTZER` and
//! `RUSTYMAIL_GEHEIMNIS` say. The port is in `RUSTYMAIL_GREENMAIL_PORT`,
//! otherwise 3993. Dovecot in a container:
//!
//! ```sh
//! docker run -d --name dovecot -p 127.0.0.1:4993:31993 \
//!   -e 'USER_PASSWORD={PLAIN}geheim' dovecot/dovecot:latest
//! RUSTYMAIL_GREENMAIL_PORT=4993 \
//!   cargo test -p mail-core --test changes_against_servers -- --ignored --nocapture
//! ```

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, MailProtocol, NewAccount, TlsMode,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Flag};
use support::{PocketKeyring, Recorder, counting_stream};

fn username() -> String {
    std::env::var("RUSTYMAIL_BENUTZER").unwrap_or_else(|_| "nachholen".into())
}

fn secret() -> String {
    std::env::var("RUSTYMAIL_GEHEIMNIS").unwrap_or_else(|_| "geheim".into())
}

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
        username: username(),
        secret: secret(),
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
        Self::with_keyring(port, Arc::new(PocketKeyring::default())).await
    }

    async fn with_keyring(port: u16, keyring: Arc<PocketKeyring>) -> Self {
        let dir = tempfile::tempdir().expect("directory");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            keyring,
            Arc::new(Recorder::default()),
        )
        .expect("core");
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Changes".into(),
                address: "nachholen@localhost".into(),
                protocol: MailProtocol::Imap,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port,
                    username: username(),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: None,
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: secret(),
            })
            .await
            .expect("create");
        Self { core, account, dir }
    }

    async fn everything(&self, folder: &str) {
        self.core.sync(folder.to_owned()).await.expect("sync");
        while self
            .core
            .backfill_older(folder.to_owned())
            .await
            .expect("backfill")
            .more_at_server
        {}
        self.core.sync(folder.to_owned()).await.expect("sync");
    }

    /// The unread number at the folder, as every app reads it.
    async fn number(&self, folder: &str) -> u32 {
        let numbers = self.core.count_unread(self.account.clone()).await;
        numbers.expect("count")[folder]
    }

    /// (UID, seen, flagged), oldest first.
    fn contents(&self, folder: &str) -> Vec<(u32, bool, bool)> {
        let store =
            mail_store::Store::open(&self.dir.path().join("postfach.sqlite3")).expect("database");
        let mut query = store
            .connection()
            .prepare(
                "SELECT CAST(server_id AS INTEGER), seen, flagged FROM messages
                 WHERE folder_id = ?1 ORDER BY 1",
            )
            .expect("query");
        query
            .query_map([folder], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("rows")
    }
}

async fn append_mails(device: &ImapBackend, path: &str, numbers: std::ops::RangeInclusive<u32>) {
    for n in numbers {
        let raw = format!(
            "From: Eva <eva@beispiel.example>\r\nTo: a@beispiel.example\r\nSubject: Mail {n}\r\n\
             Message-ID: <{path}-{n}@beispiel.example>\r\n\r\nText {n}\r\n"
        );
        device
            .append(
                path,
                raw.as_bytes(),
                (1_700_000_000 + i64::from(n) * 3_600) * 1_000,
                &[Flag::Seen],
            )
            .await
            .expect("append");
    }
}

/// The server's own view, to compare the device with.
async fn at_server(path: &str) -> Vec<(u32, bool, bool)> {
    let page = other_device()
        .headers(path, None, u32::MAX)
        .await
        .expect("all");
    let mut contents: Vec<_> = page
        .headers
        .iter()
        .map(|header| {
            (
                header.id.parse().expect("UID"),
                header.flags.contains(&Flag::Seen),
                header.flags.contains(&Flag::Flagged),
            )
        })
        .collect();
    contents.sort_unstable();
    contents
}

/// Flags and deletions of mails far below the newest 200 arrive, alone and
/// together, also together with new mail and after a burst of it that is
/// too large for the short path.
#[tokio::test]
#[ignore = "needs an IMAP server"]
async fn old_flags_and_deletions_arrive() {
    let device = other_device();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let path = format!("Changes{}", stamp.as_nanos());
    device.create_folder(&path).await.expect("folder");
    append_mails(&device, &path, 1..=450).await;
    let setup = Setup::new(port()).await;
    let folder = format!("{}/{path}", setup.account);
    setup.everything(&folder).await;
    let start = at_server(&path).await;
    assert_eq!(start.len(), 450);
    assert_eq!(setup.contents(&folder), start);

    let flag = async |index: usize| {
        device
            .set_flags(
                &path,
                &start[index].0.to_string(),
                &[Flag::Flagged],
                &[Flag::Seen],
            )
            .await
            .expect("flag");
    };
    let delete = async |indexes: &[usize]| {
        for &index in indexes {
            device
                .set_flags(&path, &start[index].0.to_string(), &[Flag::Deleted], &[])
                .await
                .expect("mark deleted");
        }
        device.sweep(&path).await.expect("EXPUNGE");
    };
    let synced = async |what: &str, count: usize| {
        setup.core.sync(folder.clone()).await.expect("sync");
        let here = setup.contents(&folder);
        assert_eq!(here, at_server(&path).await, "{what}");
        assert_eq!(here.len(), count, "{what}");
        let unread = here.iter().filter(|(_, seen, _)| !seen).count() as u32;
        assert_eq!(setup.number(&folder).await, unread, "{what}");
    };

    flag(1).await;
    synced("flag", 450).await;
    delete(&[4, 7]).await;
    synced("deletion", 448).await;
    flag(10).await;
    delete(&[11]).await;
    append_mails(&device, &path, 451..=453).await;
    synced("everything at once", 450).await;

    // More new mail than the short path takes: the full one only reads the
    // newest 200, and what changed below them must not get lost.
    flag(20).await;
    delete(&[21]).await;
    append_mails(&device, &path, 454..=700).await;
    setup.core.sync(folder.clone()).await.expect("sync");
    setup.everything(&folder).await;
    synced("after a long absence", 696).await;
}

/// The number at a folder is the server's, long before all of its mail is on
/// the device; backfill does not change it (#11674).
#[tokio::test]
#[ignore = "needs an IMAP server"]
async fn the_unread_number_is_the_servers() {
    let device = other_device();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let path = format!("Unread {}", stamp.as_nanos());
    device.create_folder(&path).await.expect("folder");
    append_mails(&device, &path, 1..=450).await;
    let uids = at_server(&path).await;
    for index in (0..450).step_by(10) {
        device
            .set_flags(&path, &uids[index].0.to_string(), &[], &[Flag::Seen])
            .await
            .expect("unread");
    }
    let setup = Setup::new(port()).await;
    let folder = format!("{}/{path}", setup.account);
    setup.core.sync(folder.clone()).await.expect("sync");
    assert_eq!(setup.contents(&folder).len(), 200);
    assert_eq!(setup.number(&folder).await, 45);
    setup.everything(&folder).await;
    assert_eq!(setup.contents(&folder).len(), 450);
    assert_eq!(setup.number(&folder).await, 45);

    // Another device reads the oldest one.
    device
        .set_flags(&path, &uids[0].0.to_string(), &[Flag::Seen], &[])
        .await
        .expect("seen");
    setup.core.sync(folder.clone()).await.expect("sync");
    assert_eq!(setup.number(&folder).await, 44);
}

/// What a sync costs with everything on the device. The folder is in
/// `RUSTYMAIL_MESSORDNER` and must be filled beforehand.
#[tokio::test]
#[ignore = "a measurement, no verdict"]
async fn measure_changes() {
    let Ok(path) = std::env::var("RUSTYMAIL_MESSORDNER") else {
        println!("RUSTYMAIL_MESSORDNER is missing");
        return;
    };
    let device = other_device();
    let (stream, bytes) = counting_stream(port()).await;
    let setup = Setup::new(stream).await;
    let folder = format!("{}/{path}", setup.account);
    setup.everything(&folder).await;
    let here = setup.contents(&folder);
    println!("{} mails on the device", here.len());

    let mut results: [Vec<(f64, u64)>; 3] = Default::default();
    for round in 0..7 {
        for (kind, results) in results.iter_mut().enumerate() {
            let (uid, _, flagged) = here[100 + 10 * round + kind];
            let uid = uid.to_string();
            match kind {
                0 => {}
                1 if flagged => device
                    .set_flags(&path, &uid, &[], &[Flag::Flagged])
                    .await
                    .expect("flag"),
                1 => device
                    .set_flags(&path, &uid, &[Flag::Flagged], &[])
                    .await
                    .expect("flag"),
                _ => {
                    device
                        .set_flags(&path, &uid, &[Flag::Deleted], &[])
                        .await
                        .expect("mark deleted");
                    device.sweep(&path).await.expect("EXPUNGE");
                }
            }
            results.push(cost(&bytes, setup.core.sync(folder.clone())).await);
        }
    }
    for (what, mut results) in ["nothing", "one flag", "one deletion"].iter().zip(results) {
        results.sort_by(|a, b| a.partial_cmp(b).expect("number"));
        let (ms, bytes) = results[results.len() / 2];
        println!("{what}: median {ms:.1} ms, {bytes} bytes; all {results:?}");
    }
}

/// What the first sync after a start of the app costs, and a later one, when
/// nothing has changed: once with the newest 200 on the device, once with
/// everything. The check for gaps (#2006) is in the first one.
#[tokio::test]
#[ignore = "a measurement, no verdict"]
async fn measure_a_quiet_start() {
    let device = other_device();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let path = format!("Quiet{}", stamp.as_nanos());
    device.create_folder(&path).await.expect("folder");
    append_mails(&device, &path, 1..=1000).await;
    let (stream, bytes) = counting_stream(port()).await;
    for everything in [false, true] {
        let keyring = Arc::new(PocketKeyring::default());
        let setup = Setup::with_keyring(stream, keyring.clone()).await;
        let folder = format!("{}/{path}", setup.account);
        if everything {
            setup.everything(&folder).await;
        } else {
            setup.core.sync(folder.clone()).await.expect("sync");
        }
        let here = setup.contents(&folder).len();
        let config = CoreConfig {
            data_dir: setup.dir.path().to_string_lossy().into_owned(),
        };
        let started = Core::new(config, keyring, Arc::new(Recorder::default())).expect("core");
        let mut costs = Vec::new();
        for _ in 0..4 {
            costs.push(cost(&bytes, started.sync(folder.clone())).await.1);
        }
        println!("{here} mails here, bytes per sync after a start: {costs:?}");
    }
}

async fn cost(bytes: &AtomicU64, work: impl Future<Output = mail_core::Result<()>>) -> (f64, u64) {
    let before = bytes.load(Ordering::Relaxed);
    let start = Instant::now();
    work.await.expect("sync");
    (
        start.elapsed().as_secs_f64() * 1e3,
        bytes.load(Ordering::Relaxed) - before,
    )
}
