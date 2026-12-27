//! Archiving files every mail into the folder of its year (#12026), against
//! a real server and with a network that goes away in between.
//!
//! The core talks to the server through a relay in this test; the mails are
//! delivered and looked for over IMAP, past the core. Every run takes years
//! the archive has no folder for yet, from 2024 downwards.
//!
//! ```sh
//! # RUSTYMAIL_YEAR_IMAPS: the IMAPS port. For JMAP additionally
//! # RUSTYMAIL_YEAR_JMAP: the HTTP port of the server, whose public URL must be
//! # http://127.0.0.1:18710 — the relay listens there.
//! RUSTYMAIL_YEAR_IMAPS=18701 RUSTYMAIL_YEAR_USER=year RUSTYMAIL_YEAR_SECRET=geheim \
//!   cargo test -p mail-core --test archive_by_year_against_servers -- \
//!   --ignored --nocapture --test-threads=1
//! ```

mod support;

use std::sync::Arc;
use std::time::Duration;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, Event, FolderInfo, FolderRole, MailProtocol,
    NewAccount, TlsMode, folder_for_role,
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
        port: setting("RUSTYMAIL_YEAR_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_YEAR_USER"),
        secret: setting("RUSTYMAIL_YEAR_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

struct Device {
    core: Arc<Core>,
    relay: Relay,
    recorder: Arc<Recorder>,
    account: String,
    inbox: String,
    archive_path: String,
    delimiter: char,
    /// Years without a folder yet, newest first.
    years: Vec<i32>,
    tag: String,
    _dir: tempfile::TempDir,
}

impl Device {
    async fn new() -> Self {
        let server = server();
        let archive = |folders: &[mail_proto::Folder]| {
            let path = mail_proto::role::folder_with_role(folders, "archive")?;
            folders.iter().find(|folder| folder.path == path).cloned()
        };
        let mut folders = server.folders().await.expect("folders");
        if archive(&folders).is_none() {
            server.create_folder("Archiv").await.expect("create");
            folders = server.folders().await.expect("folders");
        }
        let archive = archive(&folders).expect("archive");
        let path_of = |year: i32| format!("{}{}{year}", archive.path, archive.delimiter);
        let years: Vec<i32> = (1900..=2024)
            .rev()
            .filter(|year| !folders.iter().any(|folder| folder.path == path_of(*year)))
            .take(2)
            .collect();

        let jmap = std::env::var("RUSTYMAIL_YEAR_JMAP").ok();
        let relay = match &jmap {
            Some(port) => Relay::new(18710, port.parse().expect("port")).await,
            None => {
                let target = setting("RUSTYMAIL_YEAR_IMAPS").parse().expect("port");
                Relay::new(0, target).await
            }
        };
        let session = format!("http://127.0.0.1:{}", relay.port);
        if jmap.is_some() {
            mail_proto::test_net::allow_host(&session);
        }
        let dir = tempfile::tempdir().expect("directory");
        let recorder = Arc::new(Recorder::default());
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            recorder.clone(),
        )
        .expect("core");
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Jahre".into(),
                address: "jahre@beispiel.example".into(),
                protocol: match jmap {
                    Some(_) => MailProtocol::Jmap,
                    None => MailProtocol::Imap,
                },
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port: relay.port,
                    username: setting("RUSTYMAIL_YEAR_USER"),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: jmap.map(|_| session),
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: setting("RUSTYMAIL_YEAR_SECRET"),
            })
            .await
            .expect("create");
        let listed = core.folders(account.clone()).await.expect("folders");
        let inbox = listed
            .iter()
            .find(|folder| folder.role == FolderRole::Inbox)
            .expect("inbox")
            .id
            .clone();
        let tag = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos()
            .to_string();
        Self {
            core,
            relay,
            recorder,
            account,
            inbox,
            archive_path: archive.path,
            delimiter: archive.delimiter,
            years,
            tag,
            _dir: dir,
        }
    }

    fn message_id(&self, year: i32) -> String {
        format!("<{year}-{}@beispiel.example>", self.tag)
    }

    /// A mail of that year in the inbox, synced; its thread.
    async fn deliver(&self, year: i32) -> String {
        let subject = format!("Jahr {year}-{}", self.tag);
        let raw = format!(
            "From: Eva <eva@beispiel.example>\r\nTo: jahre@beispiel.example\r\n\
             Subject: {subject}\r\nDate: 15 Jun {year} 10:00:00 +0200\r\n\
             Message-ID: {}\r\n\r\nErfunden.\r\n",
            self.message_id(year)
        );
        server()
            .append("INBOX", raw.as_bytes(), 1_764_579_600_000, &[])
            .await
            .expect("append");
        self.core.sync(self.inbox.clone()).await.expect("sync");
        self.in_inbox(year).await.expect("in the list")
    }

    async fn in_inbox(&self, year: i32) -> Option<String> {
        let subject = format!("Jahr {year}-{}", self.tag);
        let page = self.core.threads(self.inbox.clone(), None, 1000).await;
        let row = page.expect("list").rows.into_iter();
        row.into_iter()
            .find(|row| row.subject == subject)
            .map(|row| row.thread_id)
    }

    /// Whether the mail lies there at the server, and nowhere it should not.
    async fn lies_in(&self, year: i32, year_folder: bool) {
        let server = server();
        let folder = format!("{}{}{year}", self.archive_path, self.delimiter);
        let there = server
            .folders()
            .await
            .expect("folders")
            .iter()
            .any(|listed| listed.path == folder);
        let count = async |path: &str| {
            server
                .find_by_message_id(path, &self.message_id(year))
                .await
                .expect("search")
                .locations()
                .len()
        };
        let filed = if there { count(&folder).await } else { 0 };
        assert_eq!(filed, usize::from(year_folder), "{folder}");
        assert_eq!(count("INBOX").await, usize::from(!year_folder), "inbox");
        assert_eq!(count(&self.archive_path).await, 0, "loose in the archive");
    }

    /// The year folder as the app shows it, below the archive.
    async fn listed(&self, year: i32) -> Option<FolderInfo> {
        let listed = self.core.folders(self.account.clone()).await;
        let listed = listed.expect("folders");
        let archive = folder_for_role(listed.clone(), FolderRole::Archive).expect("archive");
        listed.into_iter().find(|folder| {
            folder.label == year.to_string() && folder.parent_id.as_ref() == Some(&archive.id)
        })
    }

    fn folders_changed(&self) -> usize {
        let events = self.recorder.0.lock().expect("events");
        events
            .iter()
            .filter(|event| matches!(event, Event::FoldersChanged { .. }))
            .count()
    }
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn archived_into_a_new_year_folder_and_back() {
    let device = Device::new().await;
    let year = device.years[0];
    let thread = device.deliver(year).await;
    assert!(device.listed(year).await.is_none(), "not there before");

    let receipt = device
        .core
        .put_threads_away(device.inbox.clone(), vec![thread], FolderRole::Archive)
        .await
        .expect("archive");
    device.lies_in(year, true).await;
    assert_eq!(device.folders_changed(), 1, "the app is told");
    let folder = device.listed(year).await.expect("in the folder list");
    println!("archived into {} ({})", folder.path, folder.label);
    device.core.sync(folder.id.clone()).await.expect("sync");
    let rows = device
        .core
        .threads(folder.id, None, 10)
        .await
        .expect("list");
    assert_eq!(rows.rows.len(), 1, "shown in the year folder");

    device.core.undo_move(receipt).await.expect("undo");
    device.lies_in(year, false).await;
    let thread = device.in_inbox(year).await.expect("back in the list");

    // Again: now the folder is there already.
    device
        .core
        .archive(device.inbox.clone(), thread)
        .await
        .expect("archive");
    device.lies_in(year, true).await;
    assert_eq!(device.folders_changed(), 1);
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn archived_without_a_network() {
    let device = Device::new().await;
    let [year, other] = device.years[..] else {
        panic!("two years");
    };
    let (thread, undone) = (device.deliver(year).await, device.deliver(other).await);

    device.relay.network(false).await;
    let archive = async |thread| {
        device
            .core
            .put_threads_away(device.inbox.clone(), vec![thread], FolderRole::Archive)
            .await
            .expect("queued")
    };
    archive(thread).await;
    let receipt = archive(undone).await;
    assert!(device.in_inbox(year).await.is_none(), "gone from the list");
    device.core.undo_move(receipt).await.expect("undo queued");
    device.lies_in(year, false).await;

    device.relay.network(true).await;
    device.core.sync(device.inbox.clone()).await.expect("sync");
    device.lies_in(year, true).await;
    device.lies_in(other, false).await;
    assert!(device.listed(year).await.is_some(), "in the folder list");
    assert!(device.in_inbox(other).await.is_some(), "back in the list");
    let jobs = device.core.pending_jobs(device.account.clone()).await;
    assert_eq!(jobs.expect("jobs"), 0);
}
