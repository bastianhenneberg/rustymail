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

/// Ein Ordner mit Nachrichten, aufsteigend nach UID. Rechnet wie der echte
/// Server: erste Seite, Änderungen seit einem Stand, was fehlt.
struct FolderServer {
    mails: Mutex<Vec<Headers>>,
    uidvalidity: Mutex<u32>,
    /// Wie JMAP: ein `state`, aber weder Anzahl noch UIDVALIDITY.
    without_count: bool,
    move_fails: bool,
    fetched: Mutex<usize>,
    /// Nach wie vielen Mails je Anfrage gefragt wurde (`mit_anhang`).
    /// Mail 7 kennt der Server nicht, jede zehnte hat einen Anhang.
    structures: Mutex<Vec<usize>>,
    structures_fail: Mutex<bool>,
}

impl FolderServer {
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
        Ok(Vec::new())
    }
    async fn headers(
        &self,
        _path: &str,
        _marker: Option<&str>,
        count: u32,
    ) -> mail_proto::Result<Page> {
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
        _path: &str,
        state: &SyncState,
        known: &[String],
    ) -> mail_proto::Result<Option<Changes>> {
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
                .filter(|id| !present.contains(id.as_str()))
                .cloned()
                .collect(),
            sync_state: now,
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
    async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
        Err(mail_proto::ProtocolError::NotImplemented("Test"))
    }
    async fn set_flags(&self, _: &str, _: &str, _: &[Flag], _: &[Flag]) -> mail_proto::Result<()> {
        Ok(())
    }
    async fn move_message(&self, _: &str, id: &str, _: &str) -> mail_proto::Result<()> {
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
const INBOX: &str = "k1/INBOX";

/// Mail Nummer `n` ist `n` Tage nach dem Anfang gekommen und gelesen.
fn mail(n: u32) -> Headers {
    Headers {
        id: n.to_string(),
        message_id: Some(format!("<m{n}@x>")),
        in_reply_to: None,
        references: Vec::new(),
        subject: format!("Mail {n}"),
        from_name: None,
        from: "eva@x.de".into(),
        to: Vec::new(),
        cc: Vec::new(),
        sent_at: i64::from(n) * TAG_MS,
        size: 1,
        flags: vec![Flag::Seen],
    }
}

struct Setup {
    core: Arc<Core>,
    server: Arc<FolderServer>,
    recorder: Arc<Recorder>,
    _folder: tempfile::TempDir,
}

impl Setup {
    fn new(mails: Vec<Headers>) -> Self {
        Self::with(mails, |_| {})
    }

    fn with(mails: Vec<Headers>, adjust: impl FnOnce(&mut FolderServer)) -> Self {
        let folder = tempfile::tempdir().expect("Verzeichnis");
        let recorder = Arc::new(Recorder::default());
        let core = Core::new(
            CoreConfig {
                data_dir: folder.path().to_string_lossy().into_owned(),
            },
            Arc::new(Without),
            recorder.clone(),
        )
        .expect("Kern");
        core.store()
            .expect("Speicher")
            .write_account(&mail_store::AccountRow {
                id: "k1".into(),
                label: "Ich".into(),
                address: "ich@x.de".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("Konto");
        let mut server = FolderServer {
            mails: Mutex::new(mails),
            uidvalidity: Mutex::new(1),
            without_count: false,
            move_fails: false,
            fetched: Mutex::new(0),
            structures: Mutex::default(),
            structures_fail: Mutex::default(),
        };
        adjust(&mut server);
        let server = Arc::new(server);
        core.saved_backends()
            .expect("Verbindungen")
            .insert("k1".into(), server.clone());
        Self {
            core,
            server,
            recorder,
            _folder: folder,
        }
    }

    async fn sync(&self) {
        self.core.sync(INBOX.into()).await.expect("Abgleich");
    }

    async fn backfill(&self) -> BackfillResult {
        self.core
            .backfill_older(INBOX.into())
            .await
            .expect("Nachholen")
    }

    /// Holt nach, bis nichts mehr kommt, und zählt die Aufrufe.
    async fn to_the_end(&self) -> Vec<u32> {
        let mut fetched = Vec::new();
        loop {
            let batch = self.backfill().await;
            fetched.push(batch.new_ones);
            assert!(fetched.len() < 50, "hört nicht auf: {fetched:?}");
            if !batch.more_at_server {
                return fetched;
            }
        }
    }

    /// Die UIDs auf dem Gerät, aufsteigend.
    fn here(&self) -> Vec<u32> {
        let store = self.core.store().expect("Speicher");
        let mut uids: Vec<u32> = store
            .server_ids(INBOX)
            .expect("Kennungen")
            .iter()
            .map(|id| id.parse().unwrap())
            .collect();
        uids.sort_unstable();
        uids
    }

    async fn list(&self) -> crate::ThreadPage {
        self.core
            .thread_list(INBOX.into(), ListFilter::All, None, 5_000, None)
            .await
            .expect("Liste")
    }

    fn sql(&self, command: &str) {
        self.core
            .store()
            .expect("Speicher")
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
    // Immer die nächstälteren, nicht irgendwelche.
    assert_eq!(setup.here(), (251..=650).collect::<Vec<_>>());
    assert_eq!(setup.to_the_end().await, [200, 50]);

    assert_eq!(setup.here(), (1..=650).collect::<Vec<_>>());
    let list = setup.list().await;
    assert_eq!(list.rows.len(), 650);
    assert_eq!(list.rows.last().unwrap().subject, "Mail 1");
    assert!(!list.older_at_server);
    assert_eq!(*setup.server.fetched.lock().unwrap(), 450);
}

/// JMAP nennt keine Anzahl. Ohne Merker stünde der Hinweis dort für immer.
#[tokio::test]
async fn without_a_count_from_the_server_the_hint_still_ends() {
    let setup = Setup::with(many(1..=350), |server| server.without_count = true);
    setup.sync().await;
    assert!(setup.list().await.older_at_server);
    assert_eq!(setup.to_the_end().await, [150]);
    setup.sync().await;
    assert!(!setup.list().await.older_at_server);

    // Genau 200: Die erste Seite war schon alles.
    let full = Setup::with(many(1..=200), |server| server.without_count = true);
    full.sync().await;
    assert!(!full.list().await.older_at_server);
}

/// Die Serversuche legt einzelne alte Mails ab, und nach langer Abwesenheit
/// holt der volle Abgleich nur die neuesten 200. Beides hinterlässt Lücken.
#[tokio::test]
async fn gaps_are_closed() {
    let setup = Setup::new(many(1..=300));
    setup.sync().await;
    sync::file(
        &mut setup.core.store().expect("Speicher"),
        "k1",
        INBOX,
        vec![mail(36)],
        0,
    )
    .expect("Fund");
    assert_eq!(setup.to_the_end().await, [99]);
    assert_eq!(setup.here(), (1..=300).collect::<Vec<_>>());

    setup.server.mails.lock().unwrap().extend(many(301..=750));
    setup.sync().await;
    assert_eq!(setup.here().len(), 500);
    assert!(
        setup.list().await.older_at_server,
        "die Lücke bleibt verschwiegen"
    );
    assert_eq!(setup.to_the_end().await, [200, 50]);
    assert_eq!(setup.here(), (1..=750).collect::<Vec<_>>());
}

/// Nach dem Nachholen laufen alte Mails im gewöhnlichen Abgleich mit.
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
    // Und die gelöschte kommt nicht zurück.
    assert_eq!(setup.backfill().await.new_ones, 0);
    assert_eq!(setup.here().len(), 449);
}

/// Die Antwort ist da, ihre Ausgangsmail kommt erst mit dem Nachholen.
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
    assert_eq!(rows.len(), 299, "das Gespräch steht zweimal da");
    // Unter demselben Schlüssel: Es kann gerade offen sein.
    let after = rows
        .iter()
        .find(|z| z.thread_id == response.thread_id)
        .unwrap();
    assert_eq!(after.count, 2);
}

/// Ein Gerät, das schon vor dieser Fassung abgeglichen hat, kennt die Bezüge
/// seiner Mails nicht. Ein Aufruf bringt trotzdem gleich etwas Älteres.
#[tokio::test]
async fn an_existing_device_fills_in_the_references() {
    let setup = Setup::new(thread_across_the_boundary());
    setup.sync().await;
    setup.sql(
        "DELETE FROM bezuege; UPDATE nachrichten SET bezuege_bekannt = 0;
         UPDATE ordner SET vollstaendig = NULL;",
    );
    assert_eq!(setup.to_the_end().await, [100]);
    assert_eq!(setup.list().await.rows.len(), 299);
    // Einmal nachgetragen, nie wieder geholt.
    let fetched = *setup.server.fetched.lock().unwrap();
    assert_eq!(fetched, 300);
    setup.backfill().await;
    assert_eq!(*setup.server.fetched.lock().unwrap(), fetched);
}

/// „Re: Angebot" von vor zwei Jahren gehört nicht zum „Angebot" von gestern.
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
    };
    {
        let store = setup.core.store().expect("Speicher");
        store
            .create_job(
                "k1",
                "verschieben",
                &serde_json::to_string(&action).unwrap(),
            )
            .expect("Auftrag");
        store.forget_message(&format!("{INBOX}/200")).expect("weg");
    }
    assert_eq!(setup.backfill().await.new_ones, 50);
    let here = setup.here();
    assert_eq!(here.len(), 249);
    assert!(!here.contains(&200));
}

/// Was seit dem letzten Abgleich ankam, gehört dem Abgleich: Holte es das
/// Nachholen, wäre es danach bekannt und klingelte nie.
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

/// Ungelesene alte Mails sind keine neue Post.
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
    // Dieselben UIDs, andere Mails.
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
        .expect("merken");
    assert_eq!(setup.list().await.rows[0].subject, "Mail 51");
    setup.to_the_end().await;
    assert_eq!(setup.list().await.rows[0].subject, "Mail 1");
}

/// Die Büroklammer (#11665): Was nachgeholt wird, hat sie sofort; der
/// Altbestand bekommt sie einmal, in Schüben, und keiner hält den Rest auf.
#[tokio::test]
async fn every_mail_is_asked_for_its_attachment_once() {
    let setup = Setup::new((1..=450).map(mail).collect());
    let asked = || std::mem::take(&mut *setup.server.structures.lock().unwrap());
    let with_attachment = || {
        let store = setup.core.store().expect("Speicher");
        let number = "SELECT count(*) FROM nachrichten WHERE hat_anhang = 1";
        let number: u32 = store
            .connection()
            .query_row(number, [], |row| row.get(0))
            .expect("Zahl");
        number
    };
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200], 20));
    setup.to_the_end().await;
    assert_eq!((asked(), with_attachment()), (vec![200, 50], 45));

    // Mail 7 bleibt offen und wird wieder gefragt, die anderen nicht.
    setup.sync().await;
    assert_eq!(asked(), [1]);

    // Nach der Wanderung ist alles offen. Scheitert die Frage, gelingt der
    // Abgleich trotzdem.
    setup
        .core
        .store()
        .expect("Speicher")
        .connection()
        .execute(
            "UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0",
            [],
        )
        .expect("offen");
    *setup.server.structures_fail.lock().unwrap() = true;
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200], 0));
    *setup.server.structures_fail.lock().unwrap() = false;
    setup.sync().await;
    assert_eq!((asked(), with_attachment()), (vec![200, 200, 50], 45));
}
