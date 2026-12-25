//! A big block of new mail arrives while the app is off (#11978). Afterwards
//! it is all on the device, without anybody scrolling, even if the app is
//! ended after the first batch.
//!
//! ```sh
//! # A fresh account whose inbox is empty. The mails are delivered over IMAPS.
//! # With RUSTYMAIL_BLOCK_JMAP (the address of the server) the app reads over
//! # JMAP, otherwise over IMAP.
//! RUSTYMAIL_BLOCK_IMAPS=18501 RUSTYMAIL_BLOCK_USER=block RUSTYMAIL_BLOCK_SECRET=… \
//!   cargo test -p mail-core --test big_block_against_servers -- \
//!   --ignored --nocapture --test-threads=1
//! ```

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, Event, FolderRole, MailProtocol, NewAccount,
    TlsMode,
};
use mail_proto::AccountBackend;
use mail_proto::imap::ImapBackend;
use support::{PocketKeyring, Recorder};

const BEFORE: usize = 5;
const BLOCK: usize = 1000;

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn jmap() -> Option<String> {
    let session = std::env::var("RUSTYMAIL_BLOCK_JMAP").ok()?;
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&session);
    Some(session)
}

/// Always over IMAP: Stalwart takes only so many uploads over JMAP.
fn server() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_BLOCK_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_BLOCK_USER"),
        secret: setting("RUSTYMAIL_BLOCK_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

async fn deliver(count: usize) {
    let server = server();
    for number in 0..count {
        let raw = format!(
            "From: Absender <a{number}@nummer.example>\r\nTo: block@beispiel.example\r\n\
             Subject: Nummer {number}\r\n\
             Message-ID: <{}@nummer.example>\r\n\r\nErfunden.\r\n",
            uuid::Uuid::new_v4()
        );
        // Stalwart limits the requests per minute.
        for attempt in 0.. {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock");
            let received_at = now.as_millis() as i64;
            match server
                .append("INBOX", raw.as_bytes(), received_at, &[])
                .await
            {
                Ok(()) => break,
                Err(error) if attempt == 60 => panic!("deliver: {error}"),
                Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
            }
        }
    }
}

/// One phone: the directory stays when the app is ended.
struct Phone {
    dir: tempfile::TempDir,
    keyring: Arc<PocketKeyring>,
    inbox: String,
}

impl Phone {
    /// Account created, inbox synced once, app ended.
    async fn new() -> Self {
        let mut phone = Self {
            dir: tempfile::tempdir().expect("directory"),
            keyring: Arc::default(),
            inbox: String::new(),
        };
        let (core, _) = phone.start();
        let session = jmap();
        let protocol = match session {
            Some(_) => MailProtocol::Jmap,
            None => MailProtocol::Imap,
        };
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Block".into(),
                address: "block@beispiel.example".into(),
                protocol,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port: setting("RUSTYMAIL_BLOCK_IMAPS").parse().expect("port"),
                    username: setting("RUSTYMAIL_BLOCK_USER"),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: session,
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: setting("RUSTYMAIL_BLOCK_SECRET"),
            })
            .await
            .expect("create");
        let folders = core.folders(account).await.expect("folders");
        let inbox = folders
            .into_iter()
            .find(|folder| folder.role == FolderRole::Inbox);
        phone.inbox = inbox.expect("inbox").id;
        core.sync(phone.inbox.clone()).await.expect("first sync");
        phone
    }

    fn start(&self) -> (Arc<Core>, Arc<Recorder>) {
        let recorder = Arc::new(Recorder::default());
        let core = Core::new(
            CoreConfig {
                data_dir: self.dir.path().to_string_lossy().into_owned(),
            },
            self.keyring.clone(),
            recorder.clone(),
        );
        (core.expect("core"), recorder)
    }

    /// Straight from the database, not from the list.
    fn on_the_device(&self) -> usize {
        let database = self.dir.path().join("postfach.sqlite3");
        let store = mail_store::Store::open(&database).expect("database");
        store.server_ids(&self.inbox).expect("ids").len()
    }

    /// Starts the app and syncs a few times. Nobody scrolls.
    async fn syncs(&self) -> Vec<usize> {
        let (core, _) = self.start();
        let mut counts = Vec::new();
        for _ in 0..6 {
            let begin = Instant::now();
            for attempt in 0.. {
                match core.sync(self.inbox.clone()).await {
                    Ok(()) => break,
                    Err(error) if attempt == 60 => panic!("sync: {error}"),
                    // Stalwart's limit again.
                    Err(error) => println!("  sync: {error}"),
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            counts.push(self.on_the_device());
            println!("  {:?} after {:?}", counts.last(), begin.elapsed());
        }
        counts
    }
}

/// Everything archived, nothing left on the device to ask from. Runs first,
/// while the inbox is still empty.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a mail server"]
async fn a_bare_inbox_gets_the_whole_block() {
    let phone = Phone::new().await;
    assert_eq!(phone.on_the_device(), 0, "the inbox is not empty");
    deliver(BLOCK).await;
    let counts = phone.syncs().await;
    println!("before 0, after each sync {counts:?}");
    assert_eq!(counts, [BLOCK; 6]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a mail server"]
async fn a_big_block_comes_without_scrolling() {
    deliver(BEFORE).await;
    let phone = Phone::new().await;
    let before = phone.on_the_device();
    deliver(BLOCK).await;
    let counts = phone.syncs().await;
    println!("before {before}, after each sync {counts:?}");
    assert_eq!(counts[0], before + BLOCK);
    assert_eq!(counts.last(), counts.first(), "older mail came unasked");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a mail server"]
async fn a_big_block_goes_on_after_the_app_was_ended() {
    deliver(BEFORE).await;
    let phone = Phone::new().await;
    let before = phone.on_the_device();
    deliver(BLOCK).await;

    let (core, recorder) = phone.start();
    let running = tokio::spawn({
        let (core, inbox) = (core.clone(), phone.inbox.clone());
        async move { core.sync(inbox).await }
    });
    let first_batch = || {
        let events = recorder.0.lock().expect("recorder");
        let brought = |event: &Event| matches!(event, Event::SyncFinished { new_ones: 1.., .. });
        events.iter().any(brought)
    };
    while !first_batch() {
        assert!(!running.is_finished(), "ended without a batch");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    running.abort();
    let _ = running.await;
    drop(core);
    let at_the_end = phone.on_the_device();
    println!("before {before}, when the app was ended {at_the_end}");
    assert!((before + 1..before + BLOCK).contains(&at_the_end));

    let counts = phone.syncs().await;
    println!("after each sync {counts:?}");
    assert_eq!(counts[0], before + BLOCK);
    assert_eq!(counts.last(), counts.first(), "older mail came unasked");
}
