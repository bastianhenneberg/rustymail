//! What was deleted here stays deleted (#2005).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_proto::{
    AccountBackend, Changes, Flag, Headers, Location, Page, ProtocolError, SyncState,
};
use tokio::sync::Notify;

use crate::backfill::tests::mail;
use crate::core::{Core, CoreConfig};
use crate::error::Result;
use crate::event::{Event, EventListener, RefusedMoves};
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
struct Failures(Mutex<Vec<String>>, Mutex<Vec<RefusedMoves>>);

impl EventListener for Failures {
    fn on_event(&self, event: Event) {
        match event {
            Event::Failure { text } => self.0.lock().unwrap().push(text),
            Event::MoveRefused { text, refused } => {
                self.0.lock().unwrap().push(text);
                self.1.lock().unwrap().push(refused);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Moves {
    #[default]
    Work,
    Refused,
    /// The connection dies on every move, everything else works.
    Drop,
    /// Only the next one dies, as on a connection kept for too long.
    DropOnce,
}

/// A mailbox with spam and trash, answering like IMAP without a change log or
/// like JMAP (`jmap`).
#[derive(Default)]
pub(crate) struct Server {
    pub(crate) spam: Mutex<Vec<Headers>>,
    trash: Mutex<Vec<String>>,
    offline: Mutex<bool>,
    pub(crate) moves: Mutex<Moves>,
    move_calls: Mutex<usize>,
    /// Too much is new for `changes`: only so many of the newest come.
    pub(crate) window: Mutex<Option<usize>>,
    /// How often all ids were asked for.
    pub(crate) id_questions: Mutex<usize>,
    /// The next question for the ids fails.
    pub(crate) ids_withheld: Mutex<bool>,
    /// So many UIDs are counted whose mail cannot be seen yet.
    pub(crate) counted_ahead: Mutex<u32>,
    uidvalidity: Mutex<u32>,
    /// Stops reading between the server's answer and its arrival here.
    hold: Mutex<Option<(Arc<Notify>, Arc<Notify>)>>,
}

impl Server {
    fn reachable(&self) -> mail_proto::Result<()> {
        match *self.offline.lock().unwrap() {
            true => Err(ProtocolError::Unreachable("no network".into())),
            false => Ok(()),
        }
    }

    pub(crate) fn state(&self) -> SyncState {
        SyncState {
            uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
            uidnext: Some(1000 + *self.counted_ahead.lock().unwrap()),
            count: Some(self.spam.lock().unwrap().len() as u32),
            ..SyncState::default()
        }
    }

    async fn on_the_wire(&self) {
        let hold = self.hold.lock().unwrap().take();
        if let Some((asked, go_on)) = hold {
            asked.notify_one();
            go_on.notified().await;
        }
    }
}

fn folder(path: &str, name: &str, role: Option<&str>) -> mail_proto::Folder {
    mail_proto::Folder {
        path: path.into(),
        name: name.into(),
        delimiter: '/',
        parent: None,
        total: 0,
        unread: 0,
        role: role.map(str::to_owned),
        uidvalidity: None,
        highestmodseq: None,
    }
}

#[async_trait::async_trait]
impl AccountBackend for Server {
    async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
        self.reachable()?;
        // Ids as paths, like JMAP: no text may show them.
        Ok(vec![
            folder("a", "Eingang", Some("inbox")),
            folder("j", "Spam", Some("junk")),
            folder("t", "Papierkorb", Some("trash")),
            folder("r", "Rechnungen", None),
        ])
    }
    async fn headers(&self, path: &str, _: Option<&str>, _: u32) -> mail_proto::Result<Page> {
        self.reachable()?;
        let headers = match path {
            "j" => {
                let mut spam = self.spam.lock().unwrap().clone();
                if let Some(window) = *self.window.lock().unwrap() {
                    spam.drain(..spam.len() - window);
                }
                spam
            }
            _ => Vec::new(),
        };
        let state = self.state();
        self.on_the_wire().await;
        Ok(Page {
            headers,
            next_cursor: self.window.lock().unwrap().map(|_| "more".into()),
            uidvalidity: state.uidvalidity,
            sync_state: Some(state),
        })
    }
    async fn changes(
        &self,
        _: &str,
        since: &SyncState,
        known: &[String],
    ) -> mail_proto::Result<Option<Changes>> {
        self.reachable()?;
        if since.uidvalidity != self.state().uidvalidity || self.window.lock().unwrap().is_some() {
            return Ok(None);
        }
        let there: Vec<String> = {
            let spam = self.spam.lock().unwrap();
            spam.iter().map(|mail| mail.id.clone()).collect()
        };
        let state = self.state();
        self.on_the_wire().await;
        Ok(Some(Changes {
            removed: known
                .iter()
                .filter(|id| !there.contains(id))
                .cloned()
                .collect(),
            sync_state: state,
            ..Changes::default()
        }))
    }
    async fn new_ids(
        &self,
        _: &str,
        uidvalidity: Option<u32>,
        cursor: &str,
    ) -> mail_proto::Result<Option<mail_proto::IdList>> {
        self.reachable()?;
        *self.id_questions.lock().unwrap() += 1;
        if std::mem::take(&mut *self.ids_withheld.lock().unwrap()) {
            return Err(ProtocolError::Unreachable("too many requests".into()));
        }
        let from: u32 = cursor.parse().expect("UID");
        let spam = self.spam.lock().unwrap();
        let ids = spam.iter().map(|mail| mail.id.clone());
        Ok(Some(mail_proto::IdList {
            ids: ids
                .filter(|id| id.parse::<u32>().unwrap() >= from)
                .collect(),
            uidvalidity,
            cursor: None,
        }))
    }
    async fn headers_of(
        &self,
        _: &str,
        _: Option<u32>,
        ids: &[String],
    ) -> mail_proto::Result<Option<Vec<Headers>>> {
        self.reachable()?;
        let spam = self.spam.lock().unwrap();
        let wanted = spam.iter().filter(|mail| ids.contains(&mail.id));
        Ok(Some(wanted.cloned().collect()))
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> mail_proto::Result<()> {
        self.reachable()
    }
    async fn move_message(&self, _: &str, id: &str, _: &str) -> mail_proto::Result<()> {
        self.reachable()?;
        *self.move_calls.lock().unwrap() += 1;
        let how = *self.moves.lock().unwrap();
        match how {
            Moves::Work => {}
            Moves::Refused => return Err(ProtocolError::Unexpected("no permission".into())),
            Moves::Drop => return Err(ProtocolError::Unreachable("closed".into())),
            Moves::DropOnce => {
                *self.moves.lock().unwrap() = Moves::Work;
                return Err(ProtocolError::Unreachable("closed".into()));
            }
        }
        let mut spam = self.spam.lock().unwrap();
        if spam.iter().any(|mail| mail.id == id) {
            spam.retain(|mail| mail.id != id);
            self.trash.lock().unwrap().push(id.to_owned());
        }
        Ok(())
    }
    async fn move_located(&self, from: &str, at: &Location, to: &str) -> mail_proto::Result<bool> {
        self.reachable()?;
        if at.uidvalidity != self.state().uidvalidity {
            return Ok(false);
        }
        self.move_message(from, &at.id, to).await.map(|()| true)
    }
    async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn find_by_message_id(&self, _: &str, _: &str) -> mail_proto::Result<mail_proto::Lookup> {
        Ok(mail_proto::Lookup::Absent)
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
    async fn unread(&self, _: &[String]) -> mail_proto::Result<HashMap<String, u32>> {
        Ok(HashMap::new())
    }
}

pub(crate) const SPAM: &str = "k1/j";

pub(crate) struct Phone {
    pub(crate) core: Arc<Core>,
    pub(crate) server: Arc<Server>,
    failures: Arc<Failures>,
    _dir: tempfile::TempDir,
}

impl Phone {
    /// Mails 1 to `count` in spam, synced once.
    pub(crate) async fn new(count: u32) -> Self {
        let dir = tempfile::tempdir().expect("directory");
        let failures = Arc::new(Failures::default());
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(Without),
            failures.clone(),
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
        *server.spam.lock().unwrap() = (1..=count).map(mail).collect();
        core.saved_backends()
            .expect("connections")
            .insert("k1".into(), server.clone());
        let phone = Self {
            core,
            server,
            failures,
            _dir: dir,
        };
        phone.sync().await;
        assert_eq!(phone.shown().len(), count as usize);
        phone
    }

    pub(crate) async fn sync(&self) {
        self.core.sync(SPAM.into()).await.expect("sync");
    }

    pub(crate) fn shown(&self) -> Vec<u32> {
        let store = self.core.store().expect("store");
        let mut ids: Vec<u32> = store
            .server_ids(SPAM)
            .expect("ids")
            .iter()
            .map(|id| id.parse().unwrap())
            .collect();
        ids.sort_unstable();
        ids
    }

    fn threads(&self, numbers: &[u32]) -> Vec<String> {
        let store = self.core.store().expect("store");
        numbers
            .iter()
            .map(|number| {
                store
                    .thread_by_message_id(&format!("m{number}@x"))
                    .expect("read")
                    .expect("thread")
            })
            .collect()
    }

    pub(crate) async fn delete(&self, numbers: &[u32]) {
        self.core
            .put_threads_away(SPAM.into(), self.threads(numbers), FolderRole::Trash)
            .await
            .expect("delete");
    }

    /// The network is lost after the trash was looked up.
    async fn delete_offline(&self, numbers: &[u32]) {
        self.offline(true);
        self.core
            .move_threads(SPAM.into(), self.threads(numbers), "k1/t".into())
            .await
            .expect("queued");
    }

    pub(crate) fn sql(&self, sql: &str) {
        let store = self.core.store().expect("store");
        store.connection().execute_batch(sql).expect("sql");
    }

    fn offline(&self, offline: bool) {
        *self.server.offline.lock().unwrap() = offline;
    }

    fn told(&self) -> Vec<String> {
        self.failures.0.lock().unwrap().clone()
    }

    fn at_server(&self) -> usize {
        self.server.spam.lock().unwrap().len()
    }
}

/// Bug #2005: ten syncs without network used up the attempts, and with the
/// network the deleted mails came back.
#[tokio::test]
async fn deleted_without_network_stays_deleted() {
    for deleted in [vec![1, 2], vec![1, 2, 3, 4]] {
        let phone = Phone::new(4).await;
        phone.delete_offline(&deleted).await;
        for _ in 0..10 {
            let _ = phone.core.sync(SPAM.into()).await;
        }
        let left = 4 - deleted.len();
        assert_eq!(phone.shown().len(), left);
        assert_eq!(
            phone.core.pending_jobs("k1".into()).await.unwrap(),
            deleted.len() as u32
        );

        phone.offline(false);
        phone.sync().await;
        phone.sync().await;
        assert_eq!(phone.shown().len(), left);
        assert_eq!(phone.at_server(), left);
        assert_eq!(phone.server.trash.lock().unwrap().len(), deleted.len());
        assert!(phone.told().is_empty());
    }
}

/// The server says no: hidden while it is tried again, then back with a
/// sentence, once.
#[tokio::test]
async fn a_refused_delete_comes_back_and_says_so() {
    let phone = Phone::new(4).await;
    *phone.server.moves.lock().unwrap() = Moves::Refused;
    // All of them: with an empty list a sync reads the whole folder.
    phone.delete(&[1, 2, 3, 4]).await;
    for _ in 0..3 {
        phone.sync().await;
        assert!(phone.shown().is_empty());
        assert!(phone.told().is_empty());
    }
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 2, 3, 4]);
    let told = phone.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("4 Nachrichten konnten nicht gelöscht werden und bleiben in „Spam“."),
        "{told:?}"
    );
    assert!(told[0].contains("no permission"), "{told:?}");
    for _ in 0..3 {
        phone.sync().await;
    }
    assert_eq!(phone.told().len(), 1);
    assert_eq!(phone.shown(), [1, 2, 3, 4]);
}

/// Some stay in the folder: then a sync only asks for changes, and the
/// refused one is none for the server. It has to come back all the same.
#[tokio::test]
async fn a_single_refused_move_comes_back_too() {
    let phone = Phone::new(4).await;
    *phone.server.moves.lock().unwrap() = Moves::Refused;
    phone
        .core
        .move_threads(SPAM.into(), phone.threads(&[2]), "k1/r".into())
        .await
        .expect("move");
    for _ in 0..4 {
        phone.sync().await;
    }
    assert_eq!(phone.shown(), [1, 2, 3, 4]);
    let told = phone.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("1 Nachricht konnte nicht nach „Rechnungen“ verschoben werden"),
        "{told:?}"
    );
}

/// A connection kept for too long dies at the first command.
#[tokio::test]
async fn a_dead_connection_costs_no_attempt() {
    let phone = Phone::new(2).await;
    *phone.server.moves.lock().unwrap() = Moves::DropOnce;
    phone.delete(&[1]).await;
    assert_eq!(phone.at_server(), 1);
    assert_eq!(phone.core.pending_jobs("k1".into()).await.unwrap(), 0);
}

/// A server that hangs up on this one job, or says "not now": for a day that
/// uses up nothing, and other jobs get through. It must not go on forever.
#[tokio::test]
async fn a_job_the_server_hangs_up_on_ends_with_a_sentence() {
    let phone = Phone::new(2).await;
    *phone.server.moves.lock().unwrap() = Moves::Drop;
    phone.delete(&[1]).await;
    for _ in 0..10 {
        phone.sync().await;
    }
    assert_eq!(phone.shown(), [2]);
    assert!(phone.told().is_empty());
    phone.sql("UPDATE queue SET created_at = created_at - 25 * 60 * 60 * 1000");
    for _ in 0..5 {
        phone.sync().await;
    }
    assert_eq!(phone.shown(), [1, 2]);
    assert_eq!(phone.told().len(), 1);
}

/// "Erneut versuchen" at the notice.
#[tokio::test]
async fn a_refused_delete_can_be_tried_again() {
    let phone = Phone::new(3).await;
    *phone.server.moves.lock().unwrap() = Moves::Refused;
    phone.delete(&[1, 2]).await;
    for _ in 0..4 {
        phone.sync().await;
    }
    assert_eq!(phone.shown(), [1, 2, 3]);
    let refused = phone.failures.1.lock().unwrap().remove(0);
    *phone.server.moves.lock().unwrap() = Moves::Work;
    phone.core.retry_move(refused.clone()).await.expect("retry");
    assert_eq!(phone.shown(), [3]);
    phone.sync().await;
    assert_eq!(phone.shown(), [3]);
    assert_eq!(phone.at_server(), 1);

    // Rebuilt since: the same ids are other mails now.
    *phone.server.uidvalidity.lock().unwrap() = 2;
    *phone.server.spam.lock().unwrap() = (1..=3).map(mail).collect();
    phone.sync().await;
    assert!(phone.core.retry_move(refused).await.is_err());
    phone.sync().await;
    assert_eq!(phone.at_server(), 3);
    assert_eq!(phone.shown(), [1, 2, 3]);
}

/// What the version before #2005 left behind: said once, never carried out.
#[tokio::test]
async fn dead_jobs_of_an_earlier_version_are_reported_once_and_removed() {
    let phone = Phone::new(4).await;
    {
        let store = phone.core.store().expect("store");
        // 9 was deleted again in the meantime.
        for number in [1, 2, 9] {
            let action = mail_sync::PendingOperation::Move {
                local_id: format!("{SPAM}/{number}"),
                to_folder_id: "k1/t".into(),
            };
            store
                .create_job(
                    "k1",
                    "verschieben",
                    &serde_json::to_string(&action).unwrap(),
                )
                .expect("job");
        }
    }
    phone.sql("UPDATE queue SET attempts = 5");
    phone.offline(true);
    let _ = phone.core.sync(SPAM.into()).await;
    assert!(phone.told().is_empty());
    phone.offline(false);
    for _ in 0..3 {
        phone.sync().await;
    }
    assert_eq!(
        phone.told(),
        [
            "2 Mails, die du gelöscht hattest, sind wieder in „Spam“, weil das Löschen den \
          Server nicht erreicht hat. Bitte erneut löschen."
        ]
    );
    assert_eq!(phone.shown(), [1, 2, 3, 4]);
    assert_eq!(*phone.server.move_calls.lock().unwrap(), 0);
    let store = phone.core.store().expect("store");
    assert!(store.stuck_jobs("k1").expect("read").is_empty());
}

/// The button that syncs a whole account (#11907): what still waits stays
/// deleted here, whether the folder is read by its changes or completely.
#[tokio::test]
async fn syncing_the_account_brings_no_waiting_delete_back() {
    let phone = Phone::new(3).await;
    *phone.server.moves.lock().unwrap() = Moves::Refused;
    phone.delete(&[2]).await;
    for completely in [false, true] {
        if completely {
            let store = phone.core.store().expect("store");
            store.forget_sync_state(SPAM).expect("state");
        }
        phone.core.sync_account("k1".into()).await.expect("sync");
        assert_eq!(phone.shown(), [1, 3], "completely: {completely}");
    }
    assert_eq!(phone.at_server(), 3);
}

/// The server answered before the delete, the answer arrives after it.
#[tokio::test]
async fn an_answer_from_before_the_delete_brings_nothing_back() {
    let phone = Phone::new(3).await;
    // Read the folder completely, as after the first start.
    phone
        .core
        .store()
        .unwrap()
        .forget_sync_state(SPAM)
        .expect("state");
    let (asked, go_on) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    *phone.server.hold.lock().unwrap() = Some((asked.clone(), go_on.clone()));
    let core = phone.core.clone();
    let sync = tokio::spawn(async move { core.sync(SPAM.into()).await });
    asked.notified().await;
    phone.delete(&[1, 2, 3]).await;
    assert_eq!(phone.at_server(), 0);
    go_on.notify_one();
    sync.await.unwrap().expect("sync");
    assert!(phone.shown().is_empty());
    phone.sync().await;
    assert!(phone.shown().is_empty());
}

/// The folder was rebuilt while the delete waited for the network: its ids
/// now mean other mails, and none of those may be thrown away.
#[tokio::test]
async fn after_a_rebuild_no_foreign_mail_is_deleted() {
    let phone = Phone::new(3).await;
    phone.delete_offline(&[1]).await;
    *phone.server.uidvalidity.lock().unwrap() = 2;
    phone.offline(false);
    phone.sync().await;
    phone.sync().await;
    assert_eq!(phone.at_server(), 3);
    assert_eq!(*phone.server.move_calls.lock().unwrap(), 0);
    assert_eq!(phone.shown(), [1, 2, 3]);
    let told = phone.told();
    assert!(
        told.iter()
            .any(|text| text.starts_with("1 Nachricht konnte nicht gelöscht")),
        "{told:?}"
    );
}
