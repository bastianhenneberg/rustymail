//! Archiving into the folder of the year (#12026), against a mailbox in
//! memory whose folders have ids for paths, as with JMAP.

use std::sync::{Arc, Mutex};

use mail_proto::{Flag, Headers, Location, Lookup, Page};

use super::*;
use crate::core::CoreConfig;
use crate::event::{EventListener, RefusedMoves};
use crate::info::FolderRole;
use crate::keyring::Keyring;

struct Without;

impl Keyring for Without {
    fn read(&self, _id: String) -> Result<Option<String>> {
        Ok(None)
    }
    fn write(&self, _id: String, _secret: String) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _id: String) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Recorder {
    folders_changed: Mutex<usize>,
    refused: Mutex<Vec<RefusedMoves>>,
}

impl EventListener for Recorder {
    fn on_event(&self, event: Event) {
        match event {
            Event::FoldersChanged { .. } => *self.folders_changed.lock().unwrap() += 1,
            Event::MoveRefused { refused, .. } => self.refused.lock().unwrap().push(refused),
            _ => {}
        }
    }
}

/// How the server answers a request for a new folder.
#[derive(Default, Clone, Copy, PartialEq)]
enum Create {
    #[default]
    Works,
    /// No folders below others.
    Refused,
    /// Another device has created it a moment before.
    TooLate,
}

struct Server {
    folders: Mutex<Vec<Folder>>,
    /// (folder, id, Message-ID, date)
    mails: Mutex<Vec<(String, u32, String, i64)>>,
    offline: Mutex<bool>,
    create: Mutex<Create>,
    created: Mutex<usize>,
    refuse_moves: Mutex<bool>,
}

fn folder(path: &str, name: &str, parent: Option<&str>, role: Option<&str>) -> Folder {
    Folder {
        path: path.into(),
        name: name.into(),
        delimiter: '/',
        parent: parent.map(str::to_owned),
        total: 0,
        unread: 0,
        role: role.map(str::to_owned),
        uidvalidity: None,
        highestmodseq: None,
    }
}

impl Server {
    fn reachable(&self) -> mail_proto::Result<()> {
        match *self.offline.lock().unwrap() {
            true => Err(ProtocolError::Unreachable("no network".into())),
            false => Ok(()),
        }
    }
}

#[async_trait::async_trait]
impl AccountBackend for Server {
    async fn folders(&self) -> mail_proto::Result<Vec<Folder>> {
        self.reachable()?;
        Ok(self.folders.lock().unwrap().clone())
    }
    async fn create_folder_below(&self, parent: &Folder, name: &str) -> mail_proto::Result<()> {
        self.reachable()?;
        let how = *self.create.lock().unwrap();
        if how != Create::Refused {
            let new = folder(&format!("new{name}"), name, Some(&parent.path), None);
            self.folders.lock().unwrap().push(new);
            *self.created.lock().unwrap() += 1;
        }
        match how {
            Create::Works => Ok(()),
            _ => Err(ProtocolError::Unexpected("no".into())),
        }
    }
    async fn headers(&self, path: &str, _: Option<&str>, _: u32) -> mail_proto::Result<Page> {
        self.reachable()?;
        let mails = self.mails.lock().unwrap();
        let headers = mails
            .iter()
            .filter(|(folder, ..)| folder == path)
            .map(|(_, id, message_id, sent_at)| Headers {
                id: id.to_string(),
                message_id: Some(message_id.clone()),
                in_reply_to: None,
                // "a.1" and "a.2" are one thread.
                references: vec![format!("{}.1@x", message_id.split('.').next().unwrap())],
                subject: message_id.split('.').next().unwrap().to_owned(),
                from_name: None,
                from: "eva@x.example".into(),
                to: Vec::new(),
                cc: Vec::new(),
                sent_at: *sent_at,
                received_at: None,
                auto_submitted: "no".into(),
                size: 1,
                flags: Vec::new(),
            })
            .collect();
        Ok(Page {
            headers,
            next_cursor: None,
            uidvalidity: Some(1),
            sync_state: None,
        })
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> mail_proto::Result<()> {
        self.reachable()
    }
    async fn move_message(&self, from: &str, id: &str, to: &str) -> mail_proto::Result<()> {
        self.reachable()?;
        if *self.refuse_moves.lock().unwrap() {
            return Err(ProtocolError::Unexpected("no permission".into()));
        }
        let mut mails = self.mails.lock().unwrap();
        // A new id in the target, as with IMAP.
        let next = mails.iter().map(|mail| mail.1).max().unwrap_or(0) + 1;
        for mail in mails.iter_mut() {
            if mail.0 == from && mail.1.to_string() == id {
                mail.0 = to.to_owned();
                mail.1 = next;
            }
        }
        Ok(())
    }
    async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn find_by_message_id(&self, path: &str, message_id: &str) -> mail_proto::Result<Lookup> {
        self.reachable()?;
        let mails = self.mails.lock().unwrap();
        Ok(Lookup::from_locations(
            mails
                .iter()
                .filter(|(folder, _, id, _)| folder == path && id == message_id)
                .map(|(_, id, ..)| Location {
                    id: id.to_string(),
                    uidvalidity: Some(1),
                })
                .collect(),
        ))
    }
    async fn delete_permanently(&self, _: &str, _: &Location) -> mail_proto::Result<bool> {
        Ok(true)
    }
    async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
        Ok(())
    }
}

/// Noon on 30.12.2024 and 2.1.2025: the same year in every time zone.
const DECEMBER: i64 = 1_735_560_000_000;
const JANUARY: i64 = 1_735_819_200_000;

struct Device {
    core: Arc<Core>,
    server: Arc<Server>,
    recorder: Arc<Recorder>,
    _dir: tempfile::TempDir,
}

impl Device {
    /// `mails`: (folder, Message-ID, date). `i` is the inbox, `a` the archive.
    async fn new(mails: &[(&str, &str, i64)]) -> Self {
        let archive = folder("a", "Ablage", None, Some("archive"));
        Self::with(archive, mails).await
    }

    async fn with(archive: Folder, mails: &[(&str, &str, i64)]) -> Self {
        let dir = tempfile::tempdir().expect("directory");
        let recorder = Arc::new(Recorder::default());
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(Without),
            recorder.clone(),
        )
        .expect("core");
        core.store()
            .expect("store")
            .write_account(&mail_store::AccountRow {
                id: "k".into(),
                label: "Ich".into(),
                address: "ich@x.example".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        let mut folders = vec![folder("i", "Eingang", None, Some("inbox")), archive];
        if mails.iter().any(|(folder, ..)| *folder == "y24") {
            folders.push(folder("y24", "2024", Some("a"), None));
        }
        let server = Arc::new(Server {
            folders: Mutex::new(folders),
            mails: Mutex::new(
                mails
                    .iter()
                    .zip(1..)
                    .map(|((folder, id, at), number)| ((*folder).into(), number, (*id).into(), *at))
                    .collect(),
            ),
            offline: Mutex::default(),
            create: Mutex::default(),
            created: Mutex::default(),
            refuse_moves: Mutex::default(),
        });
        core.saved_backends()
            .expect("connections")
            .insert("k".into(), server.clone());
        core.folders("k".into()).await.expect("folders");
        for path in ["i", "a", "y24"] {
            if mails.iter().any(|(folder, ..)| *folder == path) {
                core.sync(format!("k/{path}")).await.expect("sync");
            }
        }
        Self {
            core,
            server,
            recorder,
            _dir: dir,
        }
    }

    fn offline(&self, offline: bool) {
        *self.server.offline.lock().unwrap() = offline;
    }

    fn thread(&self, message_id: &str) -> String {
        let store = self.core.store().expect("store");
        store
            .thread_by_message_id(message_id)
            .expect("read")
            .expect("thread")
    }

    async fn archive(&self, from: &str, message_ids: &[&str]) -> Result<crate::MoveReceipt> {
        let threads = message_ids.iter().map(|id| self.thread(id)).collect();
        self.core
            .put_threads_away(format!("k/{from}"), threads, FolderRole::Archive)
            .await
    }

    /// Folder and Message-ID of everything at the server.
    fn at_server(&self) -> Vec<(String, String)> {
        let mails = self.server.mails.lock().unwrap();
        let mut found: Vec<_> = mails
            .iter()
            .map(|mail| (mail.0.clone(), mail.2.clone()))
            .collect();
        found.sort();
        found
    }

    fn here(&self, folder: &str) -> usize {
        let store = self.core.store().expect("store");
        store.server_ids(&format!("k/{folder}")).expect("ids").len()
    }

    fn created(&self) -> usize {
        *self.server.created.lock().unwrap()
    }
}

fn places(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(folder, id)| ((*folder).into(), (*id).into()))
        .collect()
}

#[tokio::test]
async fn every_message_goes_into_the_folder_of_its_own_year() {
    let device = Device::new(&[
        ("i", "a.1@x", DECEMBER),
        ("i", "a.2@x", JANUARY),
        ("i", "b.1@x", DECEMBER),
    ])
    .await;
    let receipt = device
        .archive("i", &["a.1@x", "b.1@x"])
        .await
        .expect("archive");
    assert_eq!(receipt.threads, 2);
    assert_eq!(receipt.to_folder_id, "k/a");
    assert_eq!(
        device.at_server(),
        places(&[
            ("new2024", "a.1@x"),
            ("new2024", "b.1@x"),
            ("new2025", "a.2@x")
        ])
    );
    assert_eq!(device.created(), 2, "each folder once");

    // The UI is told, and the list has them below the archive.
    assert_eq!(*device.recorder.folders_changed.lock().unwrap(), 2);
    let folders = device.core.folders("k".into()).await.expect("folders");
    let year = folders
        .iter()
        .find(|folder| folder.label == "2024")
        .expect("there");
    assert_eq!(year.parent_id.as_deref(), Some("k/a"));
    // And the background fetches what lies in them.
    let fresh = device.core.folders_kept_fresh("k").expect("fresh");
    assert!(fresh.contains(&"k/new2024".to_owned()), "{fresh:?}");

    // The way back, also for what was synced in the meantime.
    device.core.sync("k/new2024".into()).await.expect("sync");
    assert_eq!(device.here("new2024"), 2);
    device.core.undo_move(receipt).await.expect("undo");
    assert_eq!(
        device.at_server(),
        places(&[("i", "a.1@x"), ("i", "a.2@x"), ("i", "b.1@x")])
    );
    assert_eq!((device.here("new2024"), device.here("i")), (0, 3));
}

#[tokio::test]
async fn an_existing_year_folder_is_used() {
    let device = Device::new(&[("y24", "old.1@x", DECEMBER), ("i", "a.1@x", DECEMBER)]).await;
    device.archive("i", &["a.1@x"]).await.expect("archive");
    assert_eq!(
        device.at_server(),
        places(&[("y24", "a.1@x"), ("y24", "old.1@x")])
    );
    assert_eq!(device.created(), 0);
    assert_eq!(*device.recorder.folders_changed.lock().unwrap(), 0);
}

#[tokio::test]
async fn without_network_the_folder_is_created_later() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    device.offline(true);
    device.archive("i", &["a.1@x"]).await.expect("queued");
    assert_eq!(device.here("i"), 0, "gone from the list at once");
    assert_eq!(device.at_server(), places(&[("i", "a.1@x")]));
    assert_eq!(device.core.pending_jobs("k".into()).await.expect("jobs"), 1);

    device.offline(false);
    device.core.process_queue("k".into()).await.expect("queue");
    assert_eq!(device.at_server(), places(&[("new2024", "a.1@x")]));
}

#[tokio::test]
async fn archived_and_undone_without_network() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    device.offline(true);
    let receipt = device.archive("i", &["a.1@x"]).await.expect("queued");
    device.core.undo_move(receipt).await.expect("undo");
    device.offline(false);
    device.core.sync("k/i".into()).await.expect("sync");
    assert_eq!(device.at_server(), places(&[("i", "a.1@x")]));
    assert_eq!(device.here("i"), 1);
}

/// Never listed, so nobody knows the archive: an error, and the mail stays.
#[tokio::test]
async fn without_network_and_without_a_known_archive_nothing_moves() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    device
        .core
        .store()
        .expect("store")
        .save_folder_roles("k", &[])
        .expect("roles");
    device.offline(true);
    let result = device.archive("i", &["a.1@x"]).await;
    assert!(
        matches!(result, Err(CoreError::Unreachable { .. })),
        "{result:?}"
    );
    assert_eq!(device.here("i"), 1);
}

#[tokio::test]
async fn a_server_without_subfolders_gets_it_into_the_archive() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    *device.server.create.lock().unwrap() = Create::Refused;
    let receipt = device.archive("i", &["a.1@x"]).await.expect("archive");
    assert_eq!(device.at_server(), places(&[("a", "a.1@x")]));
    device.core.undo_move(receipt).await.expect("undo");
    assert_eq!(device.at_server(), places(&[("i", "a.1@x")]));

    // Out of the archive into its year: there is none, so it stays, and it
    // is in the list again.
    device.archive("i", &["a.1@x"]).await.expect("archive");
    device.core.sync("k/a".into()).await.expect("sync");
    device.archive("a", &["a.1@x"]).await.expect("archive");
    device.core.sync("k/a".into()).await.expect("sync");
    assert_eq!(device.at_server(), places(&[("a", "a.1@x")]));
    assert_eq!(device.here("a"), 1);
}

#[tokio::test]
async fn another_device_creates_the_folder_first() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    *device.server.create.lock().unwrap() = Create::TooLate;
    device.archive("i", &["a.1@x"]).await.expect("archive");
    assert_eq!(device.at_server(), places(&[("new2024", "a.1@x")]));
}

/// What lies loose in the archive can be sorted in; what is in its year stays.
#[tokio::test]
async fn archiving_inside_the_archive() {
    let device = Device::new(&[("a", "a.1@x", DECEMBER), ("y24", "b.1@x", DECEMBER)]).await;
    let receipt = device.archive("a", &["a.1@x"]).await.expect("archive");
    assert_eq!(
        device.at_server(),
        places(&[("y24", "a.1@x"), ("y24", "b.1@x")])
    );
    device.core.undo_move(receipt).await.expect("undo");
    assert_eq!(
        device.at_server(),
        places(&[("a", "a.1@x"), ("y24", "b.1@x")])
    );

    let result = device.archive("y24", &["b.1@x"]).await;
    assert!(
        matches!(result, Err(CoreError::InvalidInput { .. })),
        "{result:?}"
    );
    assert_eq!(device.here("y24"), 1);
}

/// A folder the person picks takes the mail as it is; the archive sorts it,
/// however it gets there (dragging, a suggestion).
#[tokio::test]
async fn only_the_archive_sorts_by_year() {
    let device = Device::new(&[
        ("y24", "old.1@x", DECEMBER),
        ("i", "a.1@x", JANUARY),
        ("i", "b.1@x", JANUARY),
    ])
    .await;
    for (message_id, to) in [("a.1@x", "k/y24"), ("b.1@x", "k/a")] {
        let threads = vec![device.thread(message_id)];
        device
            .core
            .move_threads("k/i".into(), threads, to.into())
            .await
            .expect("move");
    }
    assert_eq!(
        device.at_server(),
        places(&[("new2025", "b.1@x"), ("y24", "a.1@x"), ("y24", "old.1@x")])
    );
}

#[tokio::test]
async fn gmails_all_mail_has_no_years() {
    let all_mail = folder("a", "Alle Nachrichten", None, Some("all"));
    let device = Device::with(all_mail, &[("i", "a.1@x", DECEMBER)]).await;
    device.archive("i", &["a.1@x"]).await.expect("archive");
    assert_eq!(device.at_server(), places(&[("a", "a.1@x")]));
    assert_eq!(device.created(), 0);

    // Without network as well.
    device.core.sync("k/i".into()).await.expect("sync");
    device.offline(true);
    let target = device.core.put_away_target("k", "archive").await;
    assert_eq!(target.expect("known"), "k/a");
}

#[tokio::test]
async fn a_second_try_after_a_refusal_keeps_the_year() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER)]).await;
    *device.server.refuse_moves.lock().unwrap() = true;
    device.archive("i", &["a.1@x"]).await.expect("queued");
    for _ in 0..mail_store::MAX_ATTEMPTS {
        device.core.process_queue("k".into()).await.expect("queue");
    }
    let refused = device.recorder.refused.lock().unwrap().pop().expect("told");
    device.core.sync("k/i".into()).await.expect("sync");
    assert_eq!(device.here("i"), 1, "back in the list");

    *device.server.refuse_moves.lock().unwrap() = false;
    device.core.retry_move(refused).await.expect("again");
    assert_eq!(device.at_server(), places(&[("new2024", "a.1@x")]));
}

/// Known by its name only, with year folders of the user's own below.
#[tokio::test]
async fn an_archive_without_a_role_at_the_server() {
    let archive = folder("a", "Archiv", None, None);
    let mails = [
        ("i", "a.1@x", DECEMBER),
        ("i", "b.1@x", JANUARY),
        ("y24", "c.1@x", DECEMBER),
    ];
    let device = Device::with(archive, &mails).await;
    device.archive("i", &["a.1@x"]).await.expect("archive");
    device.offline(true);
    device.archive("i", &["b.1@x"]).await.expect("queued");
    device.offline(false);
    device.core.folders("k".into()).await.expect("folders");
    device.core.sync("k/i".into()).await.expect("sync");
    assert_eq!(
        device.at_server(),
        places(&[("new2025", "b.1@x"), ("y24", "a.1@x"), ("y24", "c.1@x")])
    );
    assert_eq!(device.created(), 1);
}

/// A store from before #12026 has folders, and no roles for them.
#[tokio::test]
async fn a_store_from_before_learns_the_archive_by_itself() {
    let device = Device::new(&[("i", "a.1@x", DECEMBER), ("i", "b.1@x", DECEMBER)]).await;
    let forget = || {
        let mut store = device.core.store().expect("store");
        store.save_folder_roles("k", &[]).expect("write");
    };
    forget();
    device.archive("i", &["a.1@x"]).await.expect("archive");
    assert_eq!(
        device.at_server(),
        places(&[("i", "b.1@x"), ("new2024", "a.1@x")])
    );
    // Without a network it is as it was before: refused, nothing is lost.
    forget();
    device.offline(true);
    assert!(device.archive("i", &["b.1@x"]).await.is_err());
    assert_eq!(device.here("i"), 1);
}
