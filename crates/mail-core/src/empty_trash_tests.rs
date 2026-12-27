//! Emptying the trash, against a mailbox in memory.

use std::sync::{Arc, Mutex};

use mail_proto::{
    AccountBackend, Flag, Headers, IdList, Location, Lookup, Page, ProtocolError, TrashDeletion,
};
use mail_sync::PendingOperation;

use crate::backfill::tests::mail;
use crate::core::{Core, CoreConfig};
use crate::error::{CoreError, Result};
use crate::event::{Event, EventListener};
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
struct Progress(Mutex<Vec<(u32, u32)>>);

impl EventListener for Progress {
    fn on_event(&self, event: Event) {
        if let Event::TrashProgress { done, total, .. } = event {
            self.0.lock().unwrap().push((done, total));
        }
    }
}

/// An IMAP mailbox: the trash "t" and an inbox "a".
#[derive(Default)]
struct Server {
    trash: Mutex<Vec<Headers>>,
    uidvalidity: Mutex<u32>,
    offline: Mutex<bool>,
    /// So many batches get through, then the connection dies in the middle of
    /// one: half of it is deleted.
    dies_after: Mutex<Option<usize>>,
    /// This one the server keeps.
    keeps: Mutex<Option<String>>,
}

impl Server {
    fn reachable(&self) -> mail_proto::Result<()> {
        match *self.offline.lock().unwrap() {
            true => Err(ProtocolError::Unreachable("no network".into())),
            false => Ok(()),
        }
    }

    fn left(&self) -> Vec<String> {
        let trash = self.trash.lock().unwrap();
        trash.iter().map(|mail| mail.id.clone()).collect()
    }
}

fn folder(path: &str, role: Option<&str>) -> mail_proto::Folder {
    mail_proto::Folder {
        path: path.into(),
        name: path.into(),
        delimiter: '/',
        parent: None,
        role: role.map(str::to_owned),
        total: 0,
        unread: 0,
        uidvalidity: None,
        highestmodseq: None,
    }
}

#[async_trait::async_trait]
impl AccountBackend for Server {
    async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
        self.reachable()?;
        Ok(vec![folder("a", Some("inbox")), folder("t", Some("trash"))])
    }
    async fn headers(&self, path: &str, _: Option<&str>, _: u32) -> mail_proto::Result<Page> {
        self.reachable()?;
        let mut headers = match path {
            "t" => self.trash.lock().unwrap().clone(),
            _ => vec![mail(1)],
        };
        headers.reverse();
        Ok(Page {
            headers,
            next_cursor: None,
            uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
            sync_state: None,
        })
    }
    async fn ids(&self, path: &str) -> mail_proto::Result<IdList> {
        self.reachable()?;
        assert_eq!(path, "t");
        Ok(IdList {
            ids: self.left(),
            uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
            cursor: None,
        })
    }
    async fn delete_from_trash(
        &self,
        path: &str,
        uidvalidity: Option<u32>,
        ids: &[String],
    ) -> mail_proto::Result<Option<TrashDeletion>> {
        self.reachable()?;
        assert_eq!(path, "t");
        if uidvalidity != Some(*self.uidvalidity.lock().unwrap()) {
            return Ok(None);
        }
        let dies = match &mut *self.dies_after.lock().unwrap() {
            Some(0) => true,
            Some(batches) => {
                *batches -= 1;
                false
            }
            None => false,
        };
        let ids = if dies { &ids[..ids.len() / 2] } else { ids };
        let keeps = self.keeps.lock().unwrap().clone();
        let gone: Vec<String> = ids
            .iter()
            .filter(|id| Some(*id) != keeps.as_ref())
            .cloned()
            .collect();
        self.trash
            .lock()
            .unwrap()
            .retain(|mail| !gone.contains(&mail.id));
        if dies {
            return Err(ProtocolError::Unreachable("closed".into()));
        }
        Ok(Some(TrashDeletion {
            refused: (gone.len() < ids.len()).then(|| "locked".to_owned()),
            gone,
        }))
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> mail_proto::Result<()> {
        Err(ProtocolError::Unreachable("closed".into()))
    }
    /// Moves never get through, so that the job stays in the queue.
    async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
        Err(ProtocolError::Unreachable("closed".into()))
    }
    async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn find_by_message_id(&self, _: &str, _: &str) -> mail_proto::Result<Lookup> {
        Err(ProtocolError::Unreachable("closed".into()))
    }
    async fn delete_permanently(&self, _: &str, _: &Location) -> mail_proto::Result<bool> {
        panic!("not for the trash")
    }
    async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
        Ok(())
    }
}

const TRASH: &str = "k1/t";
const INBOX: &str = "k1/a";

struct Phone {
    core: Arc<Core>,
    server: Arc<Server>,
    progress: Arc<Progress>,
    _dir: tempfile::TempDir,
}

impl Phone {
    /// `count` mails in the trash, one in the inbox, all of them synced.
    async fn new(count: u32) -> Self {
        let dir = tempfile::tempdir().expect("directory");
        let progress = Arc::new(Progress::default());
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(Without),
            progress.clone(),
        )
        .expect("core");
        core.store()
            .expect("store")
            .write_account(&mail_store::AccountRow {
                id: "k1".into(),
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
        let server = Arc::new(Server::default());
        *server.uidvalidity.lock().unwrap() = 1;
        *server.trash.lock().unwrap() = (1..=count).map(mail).collect();
        core.saved_backends()
            .expect("connections")
            .insert("k1".into(), server.clone());
        for folder in [INBOX, TRASH] {
            core.sync(folder.into()).await.expect("sync");
        }
        let phone = Self {
            core,
            server,
            progress,
            _dir: dir,
        };
        assert_eq!(phone.here(TRASH).len(), count as usize);
        phone
    }

    fn here(&self, folder: &str) -> Vec<String> {
        let store = self.core.store().expect("store");
        let mut ids = store.server_ids(folder).expect("ids");
        ids.sort_by_key(|id| id.parse::<u32>().unwrap());
        ids
    }

    fn queue(&self, kind: &str, operation: &PendingOperation) {
        let job = serde_json::to_string(operation).expect("job");
        let store = self.core.store().expect("store");
        store.create_job("k1", kind, &job).expect("queued");
    }

    fn progress(&self) -> Vec<(u32, u32)> {
        self.progress.0.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn what_arrives_after_the_question_stays() {
    let phone = Phone::new(3).await;
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    assert_eq!(contents.count, 3);

    phone.server.trash.lock().unwrap().push(mail(4));
    let result = phone.core.empty_trash(contents).await.expect("empty");

    assert_eq!((result.total, result.left, result.reason), (3, 0, None));
    assert_eq!(phone.server.left(), ["4"]);
    assert_eq!(phone.here(TRASH), ["4"]);
    assert_eq!(phone.here(INBOX), ["1"]);
}

#[tokio::test]
async fn mails_never_loaded_here_go_too() {
    let phone = Phone::new(2).await;
    phone.server.trash.lock().unwrap().push(mail(3));
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    assert_eq!(contents.count, 3);
    phone.core.empty_trash(contents).await.expect("empty");
    assert!(phone.server.left().is_empty());
}

/// Whatever the caller passes: only the trash is emptied.
#[tokio::test]
async fn another_folder_is_never_emptied() {
    let phone = Phone::new(2).await;
    let refused = phone.core.trash_contents(INBOX.into()).await;
    assert!(matches!(refused, Err(CoreError::InvalidInput { .. })));

    let mut contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    contents.folder_id = INBOX.into();
    let refused = phone.core.empty_trash(contents).await;
    assert!(matches!(refused, Err(CoreError::InvalidInput { .. })));
    assert_eq!(phone.server.left().len(), 2);
    assert_eq!(phone.here(INBOX), ["1"]);
}

#[tokio::test]
async fn without_network_nothing_happens_and_nothing_is_queued() {
    let phone = Phone::new(2).await;
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    *phone.server.offline.lock().unwrap() = true;

    let asked = phone.core.trash_contents(TRASH.into()).await;
    assert!(matches!(asked, Err(CoreError::Unreachable { .. })));
    let emptied = phone.core.empty_trash(contents).await;
    assert!(matches!(emptied, Err(CoreError::Unreachable { .. })));
    assert_eq!(phone.core.pending_jobs("k1".into()).await.expect("jobs"), 0);
    assert_eq!(phone.here(TRASH), ["1", "2"]);
}

/// 200 are through, of the next 200 the server gets half done.
#[tokio::test]
async fn an_interruption_leaves_here_what_the_server_still_has() {
    let phone = Phone::new(450).await;
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    *phone.server.dies_after.lock().unwrap() = Some(1);

    let result = phone.core.empty_trash(contents).await.expect("empty");

    assert_eq!((result.total, result.left), (450, 150));
    assert!(result.reason.expect("reason").contains("closed"));
    assert_eq!(phone.server.left().len(), 150);
    assert_eq!(phone.here(TRASH), phone.server.left());
    assert_eq!(phone.progress(), [(200, 450)]);
}

#[tokio::test]
async fn what_the_server_keeps_stays_here_and_is_reported() {
    let phone = Phone::new(3).await;
    *phone.server.keeps.lock().unwrap() = Some("2".into());
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    let result = phone.core.empty_trash(contents).await.expect("empty");
    assert_eq!(result.left, 1);
    assert_eq!(result.reason.as_deref(), Some("locked"));
    assert_eq!(phone.here(TRASH), ["2"]);
}

/// Taken out of the trash without the server knowing: before the question,
/// and between question and deletion.
#[tokio::test]
async fn what_was_taken_out_here_survives() {
    let phone = Phone::new(3).await;
    let take_out = |id: &str| {
        phone.queue(
            "verschieben",
            &PendingOperation::Move {
                year: None,
                local_id: format!("{TRASH}/{id}"),
                to_folder_id: INBOX.into(),
            },
        );
    };
    take_out("1");
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    assert_eq!(contents.server_ids, ["2", "3"]);
    take_out("2");
    phone.core.empty_trash(contents).await.expect("empty");
    assert_eq!(phone.server.left(), ["1", "2"]);
}

#[tokio::test]
async fn while_an_undone_deletion_is_waiting_nothing_is_deleted() {
    let phone = Phone::new(2).await;
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    phone.queue(
        "zurueckholen",
        &PendingOperation::MoveBack {
            year: None,
            message_id: "m1@x".into(),
            from_folder_id: TRASH.into(),
            to_folder_id: INBOX.into(),
            unread: false,
            remove_keyword: None,
            set_keyword: None,
        },
    );
    let asked = phone.core.trash_contents(TRASH.into()).await;
    assert!(matches!(asked, Err(CoreError::InvalidInput { .. })));
    assert!(phone.core.empty_trash(contents).await.is_err());
    assert_eq!(phone.server.left().len(), 2);
}

/// The ids mean other mails now.
#[tokio::test]
async fn a_rebuilt_folder_is_left_alone() {
    let phone = Phone::new(2).await;
    let contents = phone.core.trash_contents(TRASH.into()).await.expect("ask");
    *phone.server.uidvalidity.lock().unwrap() = 2;
    let emptied = phone.core.empty_trash(contents).await;
    assert!(matches!(emptied, Err(CoreError::NotFound { .. })));
    assert_eq!(phone.server.left().len(), 2);
}
