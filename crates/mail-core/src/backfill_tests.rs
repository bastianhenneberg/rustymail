use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use mail_proto::{AccountBackend, Backfill, Changes, Flag, Headers, Location, Page, SyncState};

use super::*;
use crate::core::CoreConfig;
use crate::event::{Event, EventListener};
use crate::keyring::Keyring;
use crate::{ListFilter, SortOrder};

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
struct Recorder(Mutex<Vec<String>>);

impl EventListener for Recorder {
    fn on_event(&self, event: Event) {
        if let Event::NewMail { messages, .. } = event {
            let subjects = messages.into_iter().map(|mail| mail.subject);
            self.0.lock().unwrap().extend(subjects);
        }
    }
}

/// A folder with messages, ascending by UID. Computes like the real server:
/// first page, changes since a sync state, what is missing.
pub(crate) struct FolderServer {
    pub(crate) mails: Mutex<Vec<Headers>>,
    uidvalidity: Mutex<u32>,
    /// Like JMAP: a `state`, but neither count nor UIDVALIDITY.
    without_count: bool,
    /// The change log no longer knows of deletions, as with JMAP after a long
    /// absence.
    deletions_lost: bool,
    move_fails: bool,
    /// Without network: reading and writing fail.
    pub(crate) offline: Mutex<bool>,
    fetched: Mutex<usize>,
    /// How many mails were asked about per request (`has_attachments`).
    /// The server does not know mail 7; every tenth has an attachment.
    structures: Mutex<Vec<usize>>,
    structures_fail: Mutex<bool>,
    /// How many mails were asked about per `headers_of`.
    asked_headers: Mutex<Vec<usize>>,
    headers_of_fail: Mutex<bool>,
    /// The folder list; every folder holds the same `mails`.
    pub(crate) listed: Mutex<Vec<mail_proto::Folder>>,
    /// What was asked, in order: "read <path>" and "flag <id>".
    pub(crate) log: Mutex<Vec<String>>,
    /// A folder the server refuses to read.
    pub(crate) broken: Mutex<Option<&'static str>>,
    pub(crate) flags_fail: Mutex<bool>,
    /// Happens once, while the next folder is being read.
    pub(crate) meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl FolderServer {
    fn reachable(&self) -> mail_proto::Result<()> {
        match *self.offline.lock().unwrap() {
            true => Err(mail_proto::ProtocolError::Unreachable("Test".into())),
            false => Ok(()),
        }
    }

    fn read(&self, path: &str) -> mail_proto::Result<()> {
        self.log.lock().unwrap().push(format!("read {path}"));
        let meanwhile = self.meanwhile.lock().unwrap().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile();
        }
        match *self.broken.lock().unwrap() {
            Some(broken) if broken == path => {
                Err(mail_proto::ProtocolError::Unexpected("Test".into()))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn unread_count(&self) -> u32 {
        let mails = self.mails.lock().unwrap();
        let unread = mails.iter().filter(|m| !m.flags.contains(&Flag::Seen));
        unread.count() as u32
    }

    fn state(&self) -> SyncState {
        let mails = self.mails.lock().unwrap();
        let uidnext = mails.iter().map(uid).max().unwrap_or(0) + 1;
        if self.without_count {
            return SyncState {
                state: Some(uidnext.to_string()),
                ..SyncState::default()
            };
        }
        SyncState {
            uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
            uidnext: Some(uidnext),
            count: Some(mails.len() as u32),
            ..SyncState::default()
        }
    }

    fn descending(&self) -> Vec<Headers> {
        let mut mails = self.mails.lock().unwrap().clone();
        mails.sort_by_key(|mail| std::cmp::Reverse(uid(mail)));
        mails
    }
}

fn uid(mail: &Headers) -> u32 {
    mail.id.parse().unwrap()
}

#[async_trait::async_trait]
impl AccountBackend for FolderServer {
    async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
        self.reachable()?;
        Ok(self.listed.lock().unwrap().clone())
    }
    async fn headers(
        &self,
        path: &str,
        _marker: Option<&str>,
        count: u32,
    ) -> mail_proto::Result<Page> {
        self.read(path)?;
        let all = self.descending();
        let state = self.state();
        Ok(Page {
            next_cursor: (all.len() > count as usize).then(|| "weiter".to_owned()),
            headers: all.into_iter().take(count as usize).collect(),
            uidvalidity: state.uidvalidity,
            sync_state: Some(state),
        })
    }
    async fn changes(
        &self,
        path: &str,
        state: &SyncState,
        known: &[String],
    ) -> mail_proto::Result<Option<Changes>> {
        self.reachable()?;
        self.read(path)?;
        let now = self.state();
        let since = match &state.state {
            Some(state) => state.parse().unwrap(),
            None => state.uidnext.unwrap(),
        };
        let mails = self.descending();
        let headers: Vec<_> = mails.iter().filter(|m| uid(m) >= since).cloned().collect();
        if now.uidvalidity != state.uidvalidity || headers.len() > 200 {
            return Ok(None);
        }
        let present: HashSet<&str> = mails.iter().map(|mail| mail.id.as_str()).collect();
        Ok(Some(Changes {
            headers,
            flags: mails
                .iter()
                .filter(|mail| known.contains(&mail.id))
                .map(|mail| (mail.id.clone(), mail.flags.clone()))
                .collect(),
            removed: known
                .iter()
                .filter(|id| !self.deletions_lost && !present.contains(id.as_str()))
                .cloned()
                .collect(),
            sync_state: now,
            more: false,
        }))
    }
    async fn backfill(
        &self,
        _path: &str,
        known: &HashSet<String>,
        again: &HashSet<String>,
        count: u32,
    ) -> mail_proto::Result<Backfill> {
        let mails = self.descending();
        let (missing, complete) = mail_proto::missing_ids(
            mails.iter().map(|mail| mail.id.clone()),
            known,
            again,
            count,
        );
        *self.fetched.lock().unwrap() += missing.len();
        Ok(Backfill {
            headers: mails
                .into_iter()
                .filter(|mail| missing.contains(&mail.id))
                .collect(),
            complete,
            uidvalidity: self.state().uidvalidity,
        })
    }
    async fn has_attachments(
        &self,
        _: &str,
        ids: &[String],
    ) -> mail_proto::Result<Vec<(String, bool)>> {
        self.structures.lock().unwrap().push(ids.len());
        if *self.structures_fail.lock().unwrap() {
            return Err(mail_proto::ProtocolError::Unexpected("Test".into()));
        }
        let known = ids.iter().filter(|uid| *uid != "7");
        Ok(known.map(|uid| (uid.clone(), uid.ends_with('0'))).collect())
    }
    async fn headers_of(
        &self,
        _: &str,
        uidvalidity: Option<u32>,
        ids: &[String],
    ) -> mail_proto::Result<Option<Vec<Headers>>> {
        self.asked_headers.lock().unwrap().push(ids.len());
        if *self.headers_of_fail.lock().unwrap() {
            return Err(mail_proto::ProtocolError::Unexpected("Test".into()));
        }
        if uidvalidity != self.state().uidvalidity {
            return Ok(None);
        }
        let mut headers = self.descending();
        headers.retain(|mail| ids.contains(&mail.id));
        Ok(Some(headers))
    }
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(mail_proto::ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(
        &self,
        _: &str,
        id: &str,
        add: &[Flag],
        remove: &[Flag],
    ) -> mail_proto::Result<()> {
        self.reachable()?;
        self.log.lock().unwrap().push(format!("flag {id}"));
        if *self.flags_fail.lock().unwrap() {
            return Err(mail_proto::ProtocolError::Unexpected("Test".into()));
        }
        for mail in self.mails.lock().unwrap().iter_mut() {
            if mail.id == id {
                mail.flags.retain(|flag| !remove.contains(flag));
                mail.flags.extend(add.iter().cloned());
            }
        }
        Ok(())
    }
    async fn unread(
        &self,
        paths: &[String],
    ) -> mail_proto::Result<std::collections::HashMap<String, u32>> {
        self.reachable()?;
        let count = self.unread_count();
        Ok(paths.iter().map(|path| (path.clone(), count)).collect())
    }
    async fn move_message(&self, _: &str, id: &str, _: &str) -> mail_proto::Result<()> {
        self.reachable()?;
        if self.move_fails {
            return Err(mail_proto::ProtocolError::Unreachable("Test".into()));
        }
        self.mails.lock().unwrap().retain(|m| m.id != id);
        Ok(())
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
        Err(mail_proto::ProtocolError::NotImplemented("Test"))
    }
    async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
        Ok(())
    }
}

const TAG_MS: i64 = 24 * 60 * 60 * 1000;
pub(crate) const INBOX: &str = "k1/INBOX";

/// Mail number `n` arrived `n` days after the beginning and is seen.
pub(crate) fn mail(n: u32) -> Headers {
    Headers {
        id: n.to_string(),
        message_id: Some(format!("<m{n}@x>")),
        in_reply_to: None,
        references: Vec::new(),
        subject: format!("Mail {n}"),
        from_name: None,
        from: "eva@x.example".into(),
        to: Vec::new(),
        cc: Vec::new(),
        sent_at: i64::from(n) * TAG_MS,
        received_at: None,
        auto_submitted: "no".into(),
        size: 1,
        flags: vec![Flag::Seen],
    }
}

pub(crate) struct Setup {
    pub(crate) core: Arc<Core>,
    pub(crate) server: Arc<FolderServer>,
    recorder: Arc<Recorder>,
    _folder: tempfile::TempDir,
}

impl Setup {
    pub(crate) fn new(mails: Vec<Headers>) -> Self {
        Self::with(mails, |_| {})
    }

    fn with(mails: Vec<Headers>, adjust: impl FnOnce(&mut FolderServer)) -> Self {
        let folder = tempfile::tempdir().expect("directory");
        let recorder = Arc::new(Recorder::default());
        let core = Core::new(
            CoreConfig {
                data_dir: folder.path().to_string_lossy().into_owned(),
            },
            Arc::new(Without),
            recorder.clone(),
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
        let mut server = FolderServer {
            mails: Mutex::new(mails),
            uidvalidity: Mutex::new(1),
            without_count: false,
            deletions_lost: false,
            move_fails: false,
            offline: Mutex::default(),
            fetched: Mutex::new(0),
            structures: Mutex::default(),
            structures_fail: Mutex::default(),
            asked_headers: Mutex::default(),
            headers_of_fail: Mutex::default(),
            listed: Mutex::default(),
            log: Mutex::default(),
            broken: Mutex::default(),
            flags_fail: Mutex::default(),
            meanwhile: Mutex::default(),
        };
        adjust(&mut server);
        let server = Arc::new(server);
        core.saved_backends()
            .expect("connections")
            .insert("k1".into(), server.clone());
        Self {
            core,
            server,
            recorder,
            _folder: folder,
        }
    }

    pub(crate) async fn sync(&self) {
        self.core.sync(INBOX.into()).await.expect("sync");
    }

    pub(crate) async fn backfill(&self) -> BackfillResult {
        self.core
            .backfill_older(INBOX.into())
            .await
            .expect("backfill")
    }

    /// Backfills until nothing more comes, and counts the calls.
    pub(crate) async fn to_the_end(&self) -> Vec<u32> {
        let mut fetched = Vec::new();
        loop {
            let batch = self.backfill().await;
            fetched.push(batch.new_ones);
            assert!(fetched.len() < 50, "does not stop: {fetched:?}");
            if !batch.more_at_server {
                return fetched;
            }
        }
    }

    /// The UIDs on the device, ascending.
    pub(crate) fn here(&self) -> Vec<u32> {
        let store = self.core.store().expect("store");
        let mut uids: Vec<u32> = store
            .server_ids(INBOX)
            .expect("ids")
            .iter()
            .map(|id| id.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    }

    pub(crate) async fn list(&self) -> crate::ThreadPage {
        self.core
            .thread_list(INBOX.into(), ListFilter::All, None, 5_000, None)
            .await
            .expect("list")
    }

    fn sql(&self, command: &str) {
        self.core
            .store()
            .expect("store")
            .connection()
            .execute_batch(command)
            .expect("SQL");
    }
}

fn many(range: std::ops::RangeInclusive<u32>) -> Vec<Headers> {
    range.map(mail).collect()
}

#[tokio::test]
async fn to_the_oldest_without_gaps_or_duplicates() {
    let setup = Setup::new(many(1..=650));
    setup.sync().await;
    assert_eq!(setup.here(), (451..=650).collect::<Vec<_>>());
    assert!(setup.list().await.older_at_server);

    assert_eq!(setup.backfill().await.new_ones, 200);
    // Always the next older ones, not just any.
    assert_eq!(setup.here(), (251..=650).collect::<Vec<_>>());
    assert_eq!(setup.to_the_end().await, [200, 50]);

    assert_eq!(setup.here(), (1..=650).collect::<Vec<_>>());
    let list = setup.list().await;
    assert_eq!(list.rows.len(), 650);
    assert_eq!(list.rows.last().unwrap().subject, "Mail 1");
    assert!(!list.older_at_server);
    assert_eq!(*setup.server.fetched.lock().unwrap(), 450);
}

/// JMAP gives no count. Without a marker the hint would stay there forever.
#[tokio::test]
async fn without_a_count_from_the_server_the_hint_still_ends() {
    let setup = Setup::with(many(1..=350), |server| server.without_count = true);
    setup.sync().await;
    assert!(setup.list().await.older_at_server);
    assert_eq!(setup.to_the_end().await, [150]);
    setup.sync().await;
    assert!(!setup.list().await.older_at_server);

    // Exactly 200: the first page was already everything.
    let full = Setup::with(many(1..=200), |server| server.without_count = true);
    full.sync().await;
    assert!(!full.list().await.older_at_server);
}

/// A database from before version 14 never recorded `complete`, and JMAP gives
/// no count. One of the first 200 archived since then, and the list claimed
/// to be at its end: 199 rows on the phone, 600 at the server.
#[tokio::test]
async fn an_old_database_asks_the_server_instead_of_guessing() {
    let old = |server: &mut FolderServer| server.without_count = true;
    let setup = Setup::with(many(1..=600), old);
    // Never synced: nothing to continue from.
    assert!(!setup.list().await.older_at_server);
    setup.sync().await;
    setup.sql(
        "UPDATE folders SET complete = NULL;
         UPDATE messages SET references_known = 0;",
    );
    setup.server.mails.lock().unwrap().retain(|m| uid(m) != 500);
    setup.sync().await;
    assert_eq!(setup.here().len(), 199);
    assert!(setup.list().await.older_at_server);

    // The first round also catches up on the references of the 199.
    assert_eq!(setup.to_the_end().await, [1, 200, 199]);
    assert_eq!(setup.list().await.rows.len(), 599);
    // Settled now, and a sync does not unsettle it.
    setup.sync().await;
    assert!(!setup.list().await.older_at_server);

    // A small or empty folder is settled with the first question.
    for count in [0, 3] {
        let small = Setup::with(many(1..=count), old);
        small.sync().await;
        small.sql("UPDATE folders SET complete = NULL");
        assert!(small.list().await.older_at_server);
        assert_eq!(small.to_the_end().await, [0], "{count} mails");
        assert!(!small.list().await.older_at_server);
    }
}

/// The server search stores single old mails, and after a long absence the
/// full sync fetches only the newest 200. Both leave gaps.
#[tokio::test]
async fn gaps_are_closed() {
    let setup = Setup::new(many(1..=300));
    setup.sync().await;
    sync::file(
        &mut setup.core.store().expect("store"),
        "k1",
        INBOX,
        vec![mail(36)],
        0,
    )
    .expect("hit");
    assert_eq!(setup.to_the_end().await, [99]);
    assert_eq!(setup.here(), (1..=300).collect::<Vec<_>>());

    setup.server.mails.lock().unwrap().extend(many(301..=750));
    setup.sync().await;
    assert_eq!(setup.here().len(), 500);
    assert!(setup.list().await.older_at_server, "the gap is kept quiet");
    assert_eq!(setup.to_the_end().await, [200, 50]);
    assert_eq!(setup.here(), (1..=750).collect::<Vec<_>>());
}

/// After the backfill, old mails are part of the ordinary sync.
#[tokio::test]
async fn flags_and_deletions_of_old_mail_arrive() {
    let setup = Setup::new(many(1..=450));
    setup.sync().await;
    setup.to_the_end().await;
    {
        let mut mails = setup.server.mails.lock().unwrap();
        mails[4].flags = vec![Flag::Flagged];
        mails.remove(9);
    }
    setup.sync().await;
    let rows = setup.list().await.rows;
    let old = rows.iter().find(|z| z.subject == "Mail 5").unwrap();
    assert!(old.flagged && old.unread);
    assert!(!rows.iter().any(|z| z.subject == "Mail 10"));
    // And the deleted one does not come back.
    assert_eq!(setup.backfill().await.new_ones, 0);
    assert_eq!(setup.here().len(), 449);
}

/// The reply is there; its original mail only comes with the backfill.
fn thread_across_the_boundary() -> Vec<Headers> {
    let mut mails = many(1..=300);
    mails[279].subject = "Re: Dachziegel".into();
    mails[279].references = vec!["<m50@x>".into()];
    mails[49].subject = "Dachziegel".into();
    mails
}

#[tokio::test]
async fn the_outgoing_mail_finds_its_reply() {
    let setup = Setup::new(thread_across_the_boundary());
    setup.sync().await;
    let before = setup.list().await.rows;
    let response = before
        .iter()
        .find(|z| z.subject == "Re: Dachziegel")
        .unwrap();
    assert_eq!(response.count, 1);

    setup.to_the_end().await;
    let rows = setup.list().await.rows;
    assert_eq!(rows.len(), 299, "the thread is listed twice");
    // Under the same key: it may be open right now.
    let after = rows
        .iter()
        .find(|z| z.thread_id == response.thread_id)
        .unwrap();
    assert_eq!(after.count, 2);
}

/// A device that already synced before this version does not know the
/// references of its mails. One call still brings something older right away.
#[tokio::test]
async fn an_existing_device_fills_in_the_references() {
    let setup = Setup::new(thread_across_the_boundary());
    setup.sync().await;
    setup.sql(
        "DELETE FROM message_references; UPDATE messages SET references_known = 0;
         UPDATE folders SET complete = NULL;",
    );
    assert_eq!(setup.to_the_end().await, [100]);
    assert_eq!(setup.list().await.rows.len(), 299);
    // Filled in once, never fetched again.
    let fetched = *setup.server.fetched.lock().unwrap();
    assert_eq!(fetched, 300);
    setup.backfill().await;
    assert_eq!(*setup.server.fetched.lock().unwrap(), fetched);
}

/// "Re: Angebot" from two years ago does not belong to the "Angebot" from
/// yesterday.
#[tokio::test]
async fn an_old_subject_does_not_join_a_new_thread() {
    let today = (now_ms() / TAG_MS) as u32;
    let mut mails = many(today - 700..=today - 400);
    mails[0].subject = "Re: Angebot".into();
    let mut new = mail(today);
    new.subject = "Angebot".into();
    mails.push(new);
    let setup = Setup::new(mails);
    setup.sync().await;
    setup.to_the_end().await;
    let rows = setup.list().await.rows;
    assert_eq!(rows.len(), 302);
    assert!(rows.iter().all(|row| row.count == 1));
}

#[tokio::test]
async fn filed_away_does_not_come_back() {
    let setup = Setup::with(many(1..=250), |server| server.move_fails = true);
    setup.sync().await;
    let action = mail_sync::PendingOperation::Move {
        local_id: format!("{INBOX}/200"),
        to_folder_id: "k1/Archive".into(),
        year: None,
    };
    {
        let store = setup.core.store().expect("store");
        store
            .create_job(
                "k1",
                "verschieben",
                &serde_json::to_string(&action).unwrap(),
            )
            .expect("job");
        store.forget_message(&format!("{INBOX}/200")).expect("gone");
    }
    assert_eq!(setup.backfill().await.new_ones, 50);
    let here = setup.here();
    assert_eq!(here.len(), 249);
    assert!(!here.contains(&200));
}

/// What arrived since the last sync belongs to the sync: if the backfill
/// fetched it, it would be known afterwards and would never ring.
#[tokio::test]
async fn new_mail_is_left_to_the_sync() {
    let setup = Setup::new(many(1..=250));
    setup.sync().await;
    let mut new = mail(251);
    new.flags.clear();
    setup.server.mails.lock().unwrap().push(new);

    assert_eq!(setup.backfill().await.new_ones, 50);
    assert!(!setup.here().contains(&251));
    assert!(setup.recorder.0.lock().unwrap().is_empty());
    setup.sync().await;
    assert_eq!(*setup.recorder.0.lock().unwrap(), ["Mail 251"]);
}

/// Unread old mails are not new mail.
#[tokio::test]
async fn backfilled_mail_does_not_notify() {
    let mut mails = many(1..=250);
    mails.iter_mut().for_each(|mail| mail.flags.clear());
    let setup = Setup::new(mails);
    setup.sync().await;
    setup.to_the_end().await;
    setup.sync().await;
    assert!(setup.recorder.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_new_uidvalidity_discards_the_old_epoch() {
    let setup = Setup::new(many(1..=450));
    setup.sync().await;
    setup.backfill().await;
    // The same UIDs, different mails.
    *setup.server.uidvalidity.lock().unwrap() = 2;
    for mail in setup.server.mails.lock().unwrap().iter_mut() {
        mail.subject = format!("Anders {}", mail.id);
    }
    setup.backfill().await;
    assert_eq!(setup.here(), (251..=450).collect::<Vec<_>>());
    setup.to_the_end().await;
    let rows = setup.list().await.rows;
    assert_eq!(rows.len(), 450);
    assert!(rows.iter().all(|z| z.subject.starts_with("Anders")));
}

#[tokio::test]
async fn a_never_synced_folder_is_synced_first() {
    let setup = Setup::new(many(1..=250));
    let batch = setup.backfill().await;
    assert_eq!(
        batch,
        BackfillResult {
            new_ones: 200,
            more_at_server: true
        }
    );
}

#[tokio::test]
async fn oldest_first_starts_at_the_oldest_after_backfill() {
    let setup = Setup::new(many(1..=250));
    setup.sync().await;
    setup
        .core
        .set_sort_order(INBOX.into(), SortOrder::OldestFirst)
        .await
        .expect("save");
    assert_eq!(setup.list().await.rows[0].subject, "Mail 51");
    setup.to_the_end().await;
    assert_eq!(setup.list().await.rows[0].subject, "Mail 1");
}

/// The paper clip (#11665): what is backfilled has it at once; existing
/// mail gets it once, in batches, and none holds up the rest.
#[tokio::test]
async fn every_mail_is_asked_for_its_attachment_once() {
    let setup = Setup::new((1..=450).map(mail).collect());
    let asked = || std::mem::take(&mut *setup.server.structures.lock().unwrap());
    let with_attachment = || {
        let store = setup.core.store().expect("store");
        let number = "SELECT count(*) FROM messages WHERE has_attachment = 1";
        let number: u32 = store
            .connection()
            .query_row(number, [], |row| row.get(0))
            .expect("number");
        number
    };
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200], 20));
    setup.to_the_end().await;
    assert_eq!((asked(), with_attachment()), (vec![200, 50], 45));

    // Mail 7 stays pending and is asked about again, the others are not.
    setup.sync().await;
    assert_eq!(asked(), [1]);

    // After the migration everything is pending. If the question fails, the
    // sync still succeeds.
    setup
        .core
        .store()
        .expect("store")
        .connection()
        .execute(
            "UPDATE messages SET has_attachment = 0, attachment_checked = 0",
            [],
        )
        .expect("pending");
    *setup.server.structures_fail.lock().unwrap() = true;
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200], 0));
    *setup.server.structures_fail.lock().unwrap() = false;
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200, 200, 50], 45));
}

/// Mail from before version 20 (#12120): after each sync 200 of them, the
/// newest first, and only these two values.
#[tokio::test]
async fn arrival_is_filled_in_for_mail_from_before() {
    let arrived = |n: u32| Headers {
        received_at: Some(i64::from(n) * TAG_MS + 1_000),
        auto_submitted: if n.is_multiple_of(10) {
            "auto-replied"
        } else {
            "no"
        }
        .into(),
        ..mail(n)
    };
    let setup = Setup::new((1..=450).map(arrived).collect());
    setup.sync().await;
    setup.to_the_end().await;
    let asked = || std::mem::take(&mut *setup.server.asked_headers.lock().unwrap());
    assert!(asked().is_empty(), "new mail brings both along");

    // The UIDs that are filled in, and whether all of them are right.
    let filled = || {
        let store = setup.core.store().expect("store");
        let rows: Vec<(u32, Option<i64>, String, String)> = store
            .connection()
            .prepare(
                "SELECT CAST(server_id AS INTEGER), received_at, auto_submitted, subject
                 FROM messages WHERE auto_submitted IS NOT NULL ORDER BY 1",
            )
            .expect("query")
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .expect("rows")
            .collect::<std::result::Result<_, _>>()
            .expect("rows");
        for (uid, received_at, auto_submitted, subject) in &rows {
            let at_server = arrived(*uid);
            assert_eq!(*received_at, at_server.received_at, "{uid}");
            assert_eq!(*auto_submitted, at_server.auto_submitted, "{uid}");
            assert_eq!(*subject, format!("Seen {uid}"), "nothing else is touched");
        }
        rows.iter().map(|row| row.0).collect::<Vec<_>>()
    };
    setup.sql(
        "UPDATE messages SET received_at = NULL, auto_submitted = NULL,
                             subject = 'Seen ' || server_id;",
    );

    // If the question fails, the sync still succeeds.
    *setup.server.headers_of_fail.lock().unwrap() = true;
    setup.sync().await;
    assert_eq!((asked(), filled()), (vec![200], vec![]));
    *setup.server.headers_of_fail.lock().unwrap() = false;

    setup.sync().await;
    assert_eq!((asked(), filled()), (vec![200], (251..=450).collect()));
    setup.sync().await;
    assert_eq!((asked(), filled()), (vec![200], (51..=450).collect()));
    setup.sync().await;
    assert_eq!((asked(), filled()), (vec![50], (1..=450).collect()));
    // Settled: from now on it costs nothing.
    setup.sync().await;
    assert!(asked().is_empty());
}

/// What the server no longer has can stay here (JMAP, its change log does not
/// reach back far enough). Such mail is never answered for and must not keep
/// the rest from being filled in.
#[tokio::test]
async fn mail_the_server_does_not_name_does_not_hold_up_the_rest() {
    for deletions_lost in [true, false] {
        let setup = Setup::with(many(1..=420), |server| {
            server.without_count = deletions_lost;
            server.deletions_lost = deletions_lost;
        });
        setup.sync().await;
        setup.to_the_end().await;
        setup.sql("UPDATE messages SET auto_submitted = NULL");
        // 200 of them go, more than one page arrives.
        {
            let mut mails = setup.server.mails.lock().unwrap();
            mails.retain(|mail| uid(mail) <= 220);
            mails.extend(many(421..=640));
        }
        let asked = || std::mem::take(&mut *setup.server.asked_headers.lock().unwrap());
        asked();
        for _ in 0..3 {
            setup.sync().await;
        }
        let open = || {
            let store = setup.core.store().expect("store");
            store.without_auto_submitted(INBOX, 1_000).expect("open")
        };
        // First the 200 that are gone, then the others, never more at once.
        assert_eq!(asked(), [200, 200, 20], "{deletions_lost}");
        // With the log they have gone here as well.
        let mut gone: Vec<String> = Vec::new();
        if deletions_lost {
            gone.extend((221..=420).rev().map(|n: u32| n.to_string()));
        }
        assert_eq!(open(), gone, "{deletions_lost}");
        // Only those are remembered, not every mail ever asked about.
        let remembered = setup.core.unanswered.lock().unwrap()[INBOX].len();
        assert_eq!(remembered, 200, "{deletions_lost}");
        // And they are not asked about with every sync.
        setup.sync().await;
        assert!(asked().is_empty(), "{deletions_lost}");
    }
}
