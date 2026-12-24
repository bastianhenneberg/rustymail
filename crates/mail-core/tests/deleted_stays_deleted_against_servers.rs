//! What was deleted on the device stays deleted (#2005), against a real
//! server and with a network that goes away in between.
//!
//! The core talks to the server through a relay in this test, so that the
//! network can be cut without touching the server. The mails are put into the
//! spam folder over IMAP, past the core.
//!
//! ```sh
//! # RUSTYMAIL_SPAM_IMAPS: the IMAPS port. For JMAP additionally
//! # RUSTYMAIL_SPAM_JMAP: the HTTP port of the server, whose public URL must be
//! # http://127.0.0.1:18510 — the relay listens there.
//! RUSTYMAIL_SPAM_IMAPS=18501 RUSTYMAIL_SPAM_USER=spam RUSTYMAIL_SPAM_SECRET=geheim \
//!   cargo test -p mail-core --test deleted_stays_deleted_against_servers -- \
//!   --ignored --nocapture --test-threads=1
//! ```

mod support;

use std::sync::Arc;
use std::time::Duration;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, Event, FolderRole, MailProtocol, NewAccount,
    TlsMode, folder_for_role,
};
use mail_proto::AccountBackend;
use mail_proto::imap::ImapBackend;
use support::{PocketKeyring, Recorder};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

/// Passes bytes to the server as long as the network is there.
struct Relay {
    port: u16,
    online: watch::Sender<bool>,
}

impl Relay {
    async fn new(listen_on: u16, target: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", listen_on))
            .await
            .expect("port");
        let port = listener.local_addr().expect("address").port();
        let (online, state) = watch::channel(true);
        tokio::spawn(async move {
            while let Ok((mut device, _)) = listener.accept().await {
                let mut state = state.clone();
                if !*state.borrow_and_update() {
                    continue;
                }
                tokio::spawn(async move {
                    let Ok(mut server) = TcpStream::connect(("127.0.0.1", target)).await else {
                        return;
                    };
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut device, &mut server) => {}
                        _ = state.changed() => {}
                    }
                });
            }
        });
        Self { port, online }
    }

    async fn network(&self, there: bool) {
        self.online.send(there).expect("relay");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The mailbox past the core.
fn server() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_SPAM_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_SPAM_USER"),
        secret: setting("RUSTYMAIL_SPAM_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

struct Phone {
    core: Arc<Core>,
    relay: Relay,
    account: String,
    spam: String,
    spam_path: String,
    trash: String,
    trash_path: String,
    tag: String,
    dir: tempfile::TempDir,
    keyring: Arc<PocketKeyring>,
    recorder: Arc<Recorder>,
}

fn open(
    dir: &tempfile::TempDir,
    keyring: &Arc<PocketKeyring>,
    recorder: &Arc<Recorder>,
) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        keyring.clone(),
        recorder.clone(),
    )
    .expect("core")
}

impl Phone {
    /// A phone with `count` fresh mails in an otherwise empty spam folder.
    async fn new(count: u32) -> Self {
        let server = server();
        let paths = |folders: Vec<mail_proto::Folder>, role: &str| {
            mail_proto::role::folder_with_role(&folders, role)
        };
        for (role, name) in [("junk", "Spam"), ("trash", "Trash")] {
            if paths(server.folders().await.expect("folders"), role).is_none() {
                server.create_folder(name).await.expect("create");
            }
        }
        let spam_path = paths(server.folders().await.expect("folders"), "junk").expect("spam");
        let trash_path = paths(server.folders().await.expect("folders"), "trash").expect("trash");
        for left in server
            .headers(&spam_path, None, 1000)
            .await
            .expect("left over")
            .headers
        {
            let location = mail_proto::Location {
                id: left.id,
                uidvalidity: None,
            };
            let _ = server.delete_permanently(&spam_path, &location).await;
        }
        let tag = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos()
            .to_string();
        for number in 1..=count {
            let raw = format!(
                "From: Gewinn {number} <gewinn{number}@beispiel.example>\r\n\
                 To: spam@beispiel.example\r\nSubject: Gewinn {number}-{tag}\r\n\
                 Date: Mon, 1 Dec 2025 10:00:00 +0100\r\n\
                 Message-ID: <{number}-{tag}@beispiel.example>\r\n\r\nErfunden.\r\n"
            );
            server
                .append(
                    &spam_path,
                    raw.as_bytes(),
                    1_764_579_600_000 + i64::from(number) * 60_000,
                    &[],
                )
                .await
                .expect("append");
        }

        let jmap = std::env::var("RUSTYMAIL_SPAM_JMAP").ok();
        let relay = match &jmap {
            Some(port) => Relay::new(18510, port.parse().expect("port")).await,
            None => {
                let target = setting("RUSTYMAIL_SPAM_IMAPS").parse().expect("port");
                Relay::new(0, target).await
            }
        };
        let session = format!("http://127.0.0.1:{}", relay.port);
        if jmap.is_some() {
            mail_proto::test_net::allow_host(&session);
        }
        let dir = tempfile::tempdir().expect("directory");
        let keyring = Arc::new(PocketKeyring::default());
        let recorder = Arc::new(Recorder::default());
        let core = open(&dir, &keyring, &recorder);
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Spam".into(),
                address: "spam@beispiel.example".into(),
                protocol: if jmap.is_some() {
                    MailProtocol::Jmap
                } else {
                    MailProtocol::Imap
                },
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port: relay.port,
                    username: setting("RUSTYMAIL_SPAM_USER"),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: jmap.map(|_| session),
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: setting("RUSTYMAIL_SPAM_SECRET"),
            })
            .await
            .expect("create");
        let folders = core.folders(account.clone()).await.expect("folders");
        let id = |role| folder_for_role(folders.clone(), role).expect("folder").id;
        let phone = Self {
            spam: id(FolderRole::Spam),
            trash: id(FolderRole::Trash),
            core,
            relay,
            account,
            spam_path,
            trash_path,
            tag,
            dir,
            keyring,
            recorder,
        };
        phone.core.sync(phone.spam.clone()).await.expect("sync");
        assert_eq!(phone.shown().await.len(), count as usize, "all are shown");
        phone
    }

    /// The numbers of the mails the spam list shows, lowest first.
    async fn shown(&self) -> Vec<u32> {
        let rows = self
            .core
            .threads(self.spam.clone(), None, 1000)
            .await
            .expect("list")
            .rows;
        self.numbers(rows.iter().map(|row| row.subject.as_str()))
    }

    async fn at_server(&self, path: &str) -> Vec<u32> {
        let page = server().headers(path, None, 1000).await.expect("headers");
        self.numbers(page.headers.iter().map(|header| header.subject.as_str()))
    }

    fn numbers<'a>(&self, subjects: impl Iterator<Item = &'a str>) -> Vec<u32> {
        let mut numbers: Vec<u32> = subjects
            .filter_map(|subject| {
                subject
                    .strip_prefix("Gewinn ")?
                    .strip_suffix(&format!("-{}", self.tag))?
                    .parse()
                    .ok()
            })
            .collect();
        numbers.sort_unstable();
        numbers
    }

    async fn threads(&self, numbers: &[u32]) -> Vec<String> {
        let rows = self
            .core
            .threads(self.spam.clone(), None, 1000)
            .await
            .expect("list")
            .rows;
        numbers
            .iter()
            .map(|number| {
                let subject = format!("Gewinn {number}-{}", self.tag);
                rows.iter()
                    .find(|row| row.subject == subject)
                    .expect("in the list")
                    .thread_id
                    .clone()
            })
            .collect()
    }

    /// What the app does over time: look at the folder, scroll to the end,
    /// be closed and opened again.
    async fn use_the_folder(&mut self) {
        for restart in [false, true] {
            if restart {
                self.core = open(&self.dir, &self.keyring, &self.recorder);
            }
            for _ in 0..2 {
                self.core.sync(self.spam.clone()).await.expect("sync");
                self.core
                    .backfill_older(self.spam.clone())
                    .await
                    .expect("backfill");
            }
        }
    }

    async fn result(&self, scenario: &str, deleted: &[u32]) -> usize {
        let shown = self.shown().await;
        let back = deleted.iter().filter(|n| shown.contains(n)).count();
        println!(
            "{scenario}: deleted {}, back in the list {back}, still in spam at the server {}, \
             in the trash at the server {}, waiting jobs {}",
            deleted.len(),
            self.at_server(&self.spam_path)
                .await
                .iter()
                .filter(|n| deleted.contains(n))
                .count(),
            self.at_server(&self.trash_path).await.len(),
            self.core
                .pending_jobs(self.account.clone())
                .await
                .expect("jobs"),
        );
        back
    }

    /// The network goes away right after the target was looked up, as when the
    /// phone puts the app to sleep. The watcher then tries every folder.
    async fn delete_without_network(&self, numbers: &[u32]) {
        let threads = self.threads(numbers).await;
        self.relay.network(false).await;
        self.core
            .move_threads(self.spam.clone(), threads, self.trash.clone())
            .await
            .expect("queued");
        for _ in 0..6 {
            let _ = self.core.sync(self.spam.clone()).await;
        }
        self.relay.network(true).await;
    }
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn deleted_with_a_network() {
    let mut phone = Phone::new(6).await;
    for (scenario, numbers) in [("one", vec![1]), ("several", vec![2, 3, 4])] {
        let threads = phone.threads(&numbers).await;
        phone
            .core
            .put_threads_away(phone.spam.clone(), threads, FolderRole::Trash)
            .await
            .expect("delete");
        phone.use_the_folder().await;
        assert_eq!(phone.result(scenario, &numbers).await, 0);
    }
    assert_eq!(phone.shown().await, [5, 6]);
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn some_deleted_without_a_network() {
    let mut phone = Phone::new(6).await;
    phone.delete_without_network(&[1, 2, 3]).await;
    phone.use_the_folder().await;
    let back = phone.result("some, network gone", &[1, 2, 3]).await;
    assert_eq!(back, 0);
    assert_eq!(phone.at_server(&phone.spam_path).await, [4, 5, 6]);
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn all_deleted_without_a_network() {
    let mut phone = Phone::new(6).await;
    phone.delete_without_network(&[1, 2, 3, 4, 5, 6]).await;
    phone.use_the_folder().await;
    let back = phone.result("all, network gone", &[1, 2, 3, 4, 5, 6]).await;
    assert_eq!(back, 0);
    assert!(phone.at_server(&phone.spam_path).await.is_empty());
}

/// A target the server does not have: it says no every time.
#[tokio::test]
#[ignore = "needs a mail server"]
async fn refused_by_the_server() {
    let phone = Phone::new(3).await;
    let threads = phone.threads(&[1, 2]).await;
    phone
        .core
        .move_threads(
            phone.spam.clone(),
            threads,
            format!("{}/zzz-not-there", phone.account),
        )
        .await
        .expect("queued");
    for _ in 0..4 {
        assert_eq!(phone.shown().await, [3]);
        phone.core.sync(phone.spam.clone()).await.expect("sync");
    }
    phone.core.sync(phone.spam.clone()).await.expect("sync");
    let told: Vec<String> = phone
        .recorder
        .0
        .lock()
        .expect("events")
        .iter()
        .filter_map(|event| match event {
            Event::MoveRefused { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    println!("refused: {told:?}");
    assert_eq!(told.len(), 1);
    assert_eq!(phone.shown().await, [1, 2, 3]);
    assert_eq!(phone.at_server(&phone.spam_path).await, [1, 2, 3]);
}
