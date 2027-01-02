//! When new mail is worth a notification.
//!
//! The sync knows which messages were not in the folder before and are
//! unread (`sync::Synced::new_unread`). Here that becomes `Event::NewMail` —
//! but only if it really is new mail and not something merely seen for the
//! first time:
//!
//! - **Only the inbox.** Whatever lands in "Gesendet" or a rule folder does
//!   not ring.
//! - **Not on the first sync of a folder since start.** Then everything that
//!   came since the last run is "new", or for a fresh account the whole
//!   contents. That is old stock, not an arrival. The exception is a sync
//!   that a push asked for (`push`): there the server has just said that
//!   something was delivered.
//! - **Not after a new UIDVALIDITY.** The folder is then read again
//!   completely (see `Core::full_sync`).
//! - **Not what this program itself put into the inbox** — an undo after
//!   archiving, a drag back into the inbox.
//! - **Not what already sits in another folder of the same account.** That
//!   is what it looks like when another device moved something back.
//!
//! What applies lives only in the memory of this run: after a restart every
//! folder is on "for the first time" again, and that is exactly what is
//! wanted.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::core::{Core, parse};
use crate::event::{Event, NewMessage};

/// The memory of this run for `NewMail`.
#[derive(Default)]
pub(crate) struct NewMailLedger {
    /// The inbox per account, as `Core::folders` last saw it. With JMAP the
    /// path is a mailbox id; there the inbox is recognised only by its role,
    /// and that is not in the database.
    inboxes: Mutex<HashMap<String, String>>,
    /// Folders that have been synced at least once since start.
    synced: Mutex<HashSet<String>>,
    /// Message-IDs that this program itself moved into an inbox and whose
    /// arrival therefore should not ring. An entry counts once.
    self_filed: Mutex<HashSet<String>>,
    /// The sent folder per account, as `Core::folders` last saw it. The own
    /// replies of a thread come from it.
    sent_messages: Mutex<HashMap<String, String>>,
}

impl NewMailLedger {
    pub(crate) fn remember_inbox(&self, account_id: &str, folder_id: &str) {
        if let Ok(mut inboxes) = self.inboxes.lock() {
            inboxes.insert(account_id.to_owned(), folder_id.to_owned());
        }
    }

    pub(crate) fn save_sent(&self, account_id: &str, folder_id: &str) {
        if let Ok(mut sent_messages) = self.sent_messages.lock() {
            sent_messages.insert(account_id.to_owned(), folder_id.to_owned());
        }
    }

    /// The sent folder of an account, if the folder list has named it
    /// already.
    pub(crate) fn sent(&self, account_id: &str) -> Option<String> {
        self.sent_messages
            .lock()
            .ok()
            .and_then(|sent_messages| sent_messages.get(account_id).cloned())
    }

    /// The inbox: remembered from the folder list, otherwise — for IMAP
    /// without a folder list — the path `INBOX` that RFC 3501 defines.
    pub(crate) fn is_inbox(&self, folder_id: &str) -> bool {
        let saved = self
            .inboxes
            .lock()
            .map(|inboxes| inboxes.values().any(|inbox| inbox == folder_id))
            .unwrap_or(false);
        saved
            || parse(folder_id)
                .map(|(_, path)| path.eq_ignore_ascii_case("INBOX"))
                .unwrap_or(false)
    }

    /// Whether this is the folder's first sync since start. Remembers it
    /// while doing so: the second call says `false`.
    fn first_sync(&self, folder_id: &str) -> bool {
        self.synced
            .lock()
            .map(|mut synced| synced.insert(folder_id.to_owned()))
            .unwrap_or(true)
    }

    /// Whether a sync of this folder has been through since start.
    pub(crate) fn was_synced(&self, folder_id: &str) -> bool {
        self.synced
            .lock()
            .is_ok_and(|synced| synced.contains(folder_id))
    }

    /// As after a start.
    #[cfg(test)]
    pub(crate) fn forget(&self, folder_id: &str) {
        self.synced.lock().unwrap().remove(folder_id);
    }

    /// The next sync of this folder may ring, even if it is the first since
    /// start (see `push`).
    pub(crate) fn expect_new_mail(&self, folder_id: &str) {
        self.first_sync(folder_id);
    }

    pub(crate) fn self_filed(&self, message_ids: &[String]) {
        if let Ok(mut saved) = self.self_filed.lock() {
            saved.extend(message_ids.iter().map(|id| clean(id)));
        }
    }

    fn was_filed_by_us(&self, message_id: &str) -> bool {
        self.self_filed
            .lock()
            .map(|mut saved| saved.remove(&clean(message_id)))
            .unwrap_or(false)
    }
}

/// Message-IDs come sometimes with, sometimes without angle brackets.
fn clean(message_id: &str) -> String {
    message_id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_owned()
}

impl Core {
    /// After a successful sync: reports `NewMail` if any of it really is new
    /// mail (see above). Must be called on EVERY sync, even without anything
    /// new — otherwise the next one would still count as the first.
    pub(crate) fn report_new_mail(
        &self,
        account_id: &str,
        folder_id: &str,
        new_unread: Vec<NewMessage>,
    ) {
        let first_time = self.new_mail_ledger.first_sync(folder_id);
        if first_time || new_unread.is_empty() || !self.new_mail_ledger.is_inbox(folder_id) {
            return;
        }

        let messages: Vec<NewMessage> = {
            let Ok(store) = self.store() else {
                return;
            };
            new_unread
                .into_iter()
                .filter(|new| {
                    let elsewhere = store.message_id_elsewhere(&new.local_id).unwrap_or(false);
                    let self_ref = store
                        .message_id_of(&new.local_id)
                        .ok()
                        .flatten()
                        .is_some_and(|id| self.new_mail_ledger.was_filed_by_us(&id));
                    !elsewhere && !self_ref
                })
                .collect()
        };
        if messages.is_empty() {
            return;
        }

        tracing::debug!(%folder_id, count = messages.len(), "new mail");
        self.listener.on_event(Event::NewMail {
            account_id: account_id.to_owned(),
            folder_id: folder_id.to_owned(),
            messages,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mail_proto::{Changes, Flag, Headers, Page, SyncState};

    use super::*;
    use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
    use crate::{CoreConfig, EventListener, Keyring, Result};

    #[derive(Default)]
    struct PocketKeyring(Mutex<HashMap<String, String>>);

    impl Keyring for PocketKeyring {
        fn read(&self, id: String) -> Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(&id).cloned())
        }
        fn write(&self, id: String, secret: String) -> Result<()> {
            self.0.lock().unwrap().insert(id, secret);
            Ok(())
        }
        fn delete(&self, id: String) -> Result<()> {
            self.0.lock().unwrap().remove(&id);
            Ok(())
        }
    }

    /// Listens in and hands out the subjects per `NewMail`.
    #[derive(Default)]
    struct Listener(Mutex<Vec<Event>>);

    impl EventListener for Listener {
        fn on_event(&self, event: Event) {
            self.0.lock().unwrap().push(event);
        }
    }

    impl Listener {
        /// The subjects per `NewMail` since the last call.
        fn new_mail(&self) -> Vec<Vec<String>> {
            std::mem::take(&mut *self.0.lock().unwrap())
                .into_iter()
                .filter_map(|event| match event {
                    Event::NewMail { messages, .. } => {
                        Some(messages.into_iter().map(|new| new.subject).collect())
                    }
                    _ => None,
                })
                .collect()
        }
    }

    /// An in-memory mailbox with inbox and archive (SPECIAL-USE).
    /// `jmap_kind`: the changes path delivers every message with headers,
    /// even the merely changed ones — like JMAP `Email/changes` + `get`.
    #[derive(Default)]
    struct FakeMailbox {
        uidvalidity: Mutex<u32>,
        folder: Mutex<HashMap<String, Vec<Headers>>>,
        jmap_kind: bool,
    }

    impl FakeMailbox {
        fn deliver(&self, path: &str, id: &str, subject: &str, flags: Vec<Flag>) {
            self.folder
                .lock()
                .unwrap()
                .entry(path.to_owned())
                .or_default()
                .push(Headers {
                    id: id.into(),
                    message_id: Some(format!("<{subject}@beispiel.example>")),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: subject.into(),
                    from_name: None,
                    from: "kunde@beispiel.example".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_765_706_400_000,
                    received_at: None,
                    auto_submitted: "no".into(),
                    size: 100,
                    flags,
                });
        }

        fn flag(&self, path: &str, id: &str, flag: Flag) {
            let mut folder = self.folder.lock().unwrap();
            for header in folder.get_mut(path).into_iter().flatten() {
                if header.id == id {
                    header.flags.push(flag.clone());
                }
            }
        }

        fn state(&self, headers: &[Headers]) -> SyncState {
            let highest = headers
                .iter()
                .filter_map(|header| header.id.parse::<u32>().ok())
                .max()
                .unwrap_or(0);
            SyncState {
                uidvalidity: Some(*self.uidvalidity.lock().unwrap()),
                uidnext: Some(highest + 1),
                count: Some(headers.len() as u32),
                highestmodseq: None,
                state: None,
            }
        }
    }

    fn folder(path: &str, role: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: path.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: role.map(Into::into),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[async_trait::async_trait]
    impl mail_proto::AccountBackend for FakeMailbox {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![
                folder("INBOX", None),
                folder("Archiv", Some("archive")),
            ])
        }
        async fn headers(
            &self,
            path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<Page> {
            let headers = self
                .folder
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_default();
            let state = self.state(&headers);
            Ok(Page {
                headers,
                next_cursor: None,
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
            if state.uidvalidity != Some(*self.uidvalidity.lock().unwrap()) {
                return Ok(None);
            }
            let all = self
                .folder
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_default();
            let is_known = |header: &Headers| known.contains(&header.id);
            Ok(Some(Changes {
                headers: all
                    .iter()
                    .filter(|header| self.jmap_kind || !is_known(header))
                    .cloned()
                    .collect(),
                flags: all
                    .iter()
                    .filter(|header| is_known(header))
                    .map(|header| (header.id.clone(), header.flags.clone()))
                    .collect(),
                removed: known
                    .iter()
                    .filter(|id| !all.iter().any(|header| &header.id == *id))
                    .cloned()
                    .collect(),
                sync_state: self.state(&all),
                more: false,
            }))
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn set_flags(
            &self,
            _: &str,
            _: &str,
            _: &[Flag],
            _: &[Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
        }
        async fn delete_permanently(
            &self,
            _: &str,
            _: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
    }

    struct Setup {
        core: Arc<Core>,
        listener: Arc<Listener>,
        mailbox: Arc<FakeMailbox>,
        account: String,
        _dir: tempfile::TempDir,
    }

    impl Setup {
        async fn new(jmap_kind: bool) -> Self {
            let dir = tempfile::tempdir().expect("directory");
            let listener = Arc::new(Listener::default());
            let core = Core::new(
                CoreConfig {
                    data_dir: dir.path().to_string_lossy().into_owned(),
                },
                Arc::new(PocketKeyring::default()),
                listener.clone(),
            )
            .expect("core");
            let account = core
                .create_account(NewAccount {
                    sender_name: None,
                    label: "Arbeit".into(),
                    address: "post@beispiel.example".into(),
                    protocol: MailProtocol::Imap,
                    connection: ConnectionSettings {
                        host: "mail.beispiel.example".into(),
                        port: 993,
                        username: "post@beispiel.example".into(),
                        tls_mode: TlsMode::Tls,
                        auth_method: AuthMethod::Password,
                        provider: None,
                        jmap_session: None,
                        smtp_host: None,
                        smtp_port: None,
                    },
                    secret: "x".into(),
                })
                .await
                .expect("create");
            let mailbox = Arc::new(FakeMailbox {
                uidvalidity: Mutex::new(7),
                jmap_kind,
                ..FakeMailbox::default()
            });
            core.saved_backends()
                .expect("connections")
                .insert(account.clone(), mailbox.clone());
            Self {
                core,
                listener,
                mailbox,
                account,
                _dir: dir,
            }
        }

        async fn sync(&self, path: &str) -> Vec<Vec<String>> {
            self.core
                .sync(format!("{}/{path}", self.account))
                .await
                .expect("sync");
            self.listener.new_mail()
        }
    }

    /// The first sync brings the old stock — quietly. Whatever comes after
    /// that reports itself, once.
    #[tokio::test]
    async fn first_sync_quiet_then_new_mail() {
        for jmap_kind in [false, true] {
            let probe = Setup::new(jmap_kind).await;
            probe.mailbox.deliver("INBOX", "1", "Alt eins", vec![]);
            probe.mailbox.deliver("INBOX", "2", "Alt zwei", vec![]);

            assert!(probe.sync("INBOX").await.is_empty(), "old stock");

            probe.mailbox.deliver("INBOX", "3", "Angebot", vec![]);
            assert_eq!(probe.sync("INBOX").await, [["Angebot"]], "{jmap_kind}");
            assert!(
                probe.sync("INBOX").await.is_empty(),
                "once, not on every tick"
            );
        }
    }

    /// A fresh account with a full inbox: the contents that arrive the first
    /// time are not new mail either.
    #[tokio::test]
    async fn a_new_account_does_not_notify_for_its_existing_mail() {
        let probe = Setup::new(false).await;
        for number in 1..=50 {
            probe.mailbox.deliver(
                "INBOX",
                &number.to_string(),
                &format!("Bestand {number}"),
                vec![],
            );
        }
        assert!(probe.sync("INBOX").await.is_empty());
    }

    /// Seen or flagged on another device only changes flags. Counter-check
    /// in the same setup: a real new mail reports itself.
    #[tokio::test]
    async fn seen_and_flag_from_elsewhere_do_not_notify() {
        for jmap_kind in [false, true] {
            let probe = Setup::new(jmap_kind).await;
            probe.mailbox.deliver("INBOX", "1", "Eins", vec![]);
            probe.mailbox.deliver("INBOX", "2", "Zwei", vec![]);
            probe.sync("INBOX").await;

            probe.mailbox.flag("INBOX", "1", Flag::Seen);
            assert!(probe.sync("INBOX").await.is_empty(), "seen, {jmap_kind}");
            probe.mailbox.flag("INBOX", "2", Flag::Flagged);
            assert!(probe.sync("INBOX").await.is_empty(), "flagged, {jmap_kind}");

            probe.mailbox.deliver("INBOX", "3", "Drei", vec![]);
            assert_eq!(probe.sync("INBOX").await, [["Drei"]], "{jmap_kind}");
        }
    }

    /// Arrived already seen (opened on the phone before the sync here):
    /// nothing. Several new ones: one notice with all of them.
    #[tokio::test]
    async fn already_seen_quiet_several_together() {
        let probe = Setup::new(false).await;
        probe.sync("INBOX").await;

        probe
            .mailbox
            .deliver("INBOX", "1", "Gelesen", vec![Flag::Seen]);
        assert!(probe.sync("INBOX").await.is_empty());

        probe.mailbox.deliver("INBOX", "2", "A", vec![]);
        probe.mailbox.deliver("INBOX", "3", "B", vec![]);
        probe.mailbox.deliver("INBOX", "4", "C", vec![]);
        assert_eq!(probe.sync("INBOX").await, [["A", "B", "C"]]);
    }

    /// Only the inbox rings — counter-check in the same setup.
    #[tokio::test]
    async fn other_folders_do_not_notify() {
        let probe = Setup::new(false).await;
        probe
            .core
            .folders(probe.account.clone())
            .await
            .expect("folders");
        probe.sync("Archiv").await;
        probe.sync("INBOX").await;

        probe.mailbox.deliver("Archiv", "1", "Abgelegt", vec![]);
        probe.mailbox.deliver("INBOX", "1", "Angekommen", vec![]);
        assert!(probe.sync("Archiv").await.is_empty());
        assert_eq!(probe.sync("INBOX").await, [["Angekommen"]]);
    }

    const RING: &[u8] = br#"{"@type":"StateChange","changed":{"c":{"EmailDelivery":"s1"}}}"#;

    impl Setup {
        /// Like after a new start of the process: the contents are there,
        /// the memory of the last run is gone.
        fn restart(&self) {
            self.core.new_mail_ledger.synced.lock().unwrap().clear();
        }

        async fn ring(&self) -> Vec<Vec<String>> {
            self.core
                .push_received(self.account.clone(), RING.to_vec())
                .await
                .expect("push");
            self.listener.new_mail()
        }
    }

    /// The push starts the app: its first sync has to ring, or no closed
    /// app ever reports anything. Counter-check: an ordinary first sync
    /// stays quiet.
    #[tokio::test]
    async fn a_push_rings_on_the_first_sync_of_a_run() {
        let probe = Setup::new(true).await;
        probe.mailbox.deliver("INBOX", "1", "Alt", vec![]);
        probe.sync("INBOX").await;

        probe.restart();
        probe.mailbox.deliver("INBOX", "2", "Angebot", vec![]);
        assert_eq!(probe.ring().await, [["Angebot"]]);
        assert!(probe.ring().await.is_empty(), "once, not on every push");

        probe.restart();
        probe.mailbox.deliver("INBOX", "3", "Still", vec![]);
        assert!(probe.sync("INBOX").await.is_empty(), "without a push");
    }

    /// A push for an inbox that was never read: its contents are old stock.
    #[tokio::test]
    async fn a_push_before_the_first_sync_stays_quiet() {
        let probe = Setup::new(true).await;
        for number in 1..=5 {
            let id = number.to_string();
            probe
                .mailbox
                .deliver("INBOX", &id, &format!("Bestand {id}"), vec![]);
        }
        assert!(probe.ring().await.is_empty());

        probe.mailbox.deliver("INBOX", "6", "Neu", vec![]);
        assert_eq!(probe.ring().await, [["Neu"]]);
    }

    /// What is no ring syncs nothing, and a server without push (this
    /// mailbox) is no error.
    #[tokio::test]
    async fn other_push_messages_do_not_sync() {
        let probe = Setup::new(true).await;
        probe.sync("INBOX").await;
        probe.mailbox.deliver("INBOX", "1", "Neu", vec![]);
        for content in [
            &b"hello"[..],
            br#"{"@type":"PushVerification","pushSubscriptionId":"c","verificationCode":"x"}"#,
        ] {
            let outcome = probe
                .core
                .push_received(probe.account.clone(), content.to_vec())
                .await
                .expect("ignored");
            assert_eq!(outcome, crate::PushOutcome::Ignored);
        }
        assert!(probe.listener.new_mail().is_empty());
        let account = probe.account.clone();
        assert_eq!(probe.core.push_server(account.clone()).await.unwrap(), None);
        assert!(!probe.core.push_renew(account, "d".into()).await.unwrap());
    }

    /// The server rebuilds the inbox: everything unknown, nothing new.
    #[tokio::test]
    async fn a_new_uidvalidity_does_not_notify() {
        let probe = Setup::new(false).await;
        probe.mailbox.deliver("INBOX", "1", "Eins", vec![]);
        probe.sync("INBOX").await;

        *probe.mailbox.uidvalidity.lock().unwrap() = 8;
        probe.mailbox.deliver("INBOX", "2", "Zwei", vec![]);
        assert!(probe.sync("INBOX").await.is_empty());

        probe.mailbox.deliver("INBOX", "3", "Drei", vec![]);
        assert_eq!(probe.sync("INBOX").await, [["Drei"]], "again afterwards");
    }

    /// Brought back by ourselves (undo after archiving) or moved back by
    /// another device from a known folder: no new mail. The third, really
    /// new one, does.
    #[tokio::test]
    async fn moved_back_does_not_notify() {
        let probe = Setup::new(false).await;
        probe.mailbox.deliver("Archiv", "1", "Abgelegt", vec![]);
        probe.sync("Archiv").await;
        probe.sync("INBOX").await;

        // The other device moves "Abgelegt" back; this one brings
        // "Rueckgaengig" back itself.
        probe
            .core
            .new_mail_ledger
            .self_filed(&["<Rueckgaengig@beispiel.example>".to_owned()]);
        probe.mailbox.deliver("INBOX", "5", "Abgelegt", vec![]);
        probe.mailbox.deliver("INBOX", "6", "Rueckgaengig", vec![]);
        probe.mailbox.deliver("INBOX", "7", "Wirklich neu", vec![]);

        assert_eq!(probe.sync("INBOX").await, [["Wirklich neu"]]);
    }

    #[test]
    fn inbox_is_inbox_or_remembered() {
        let ledger = NewMailLedger::default();
        assert!(ledger.is_inbox("k1/INBOX"));
        assert!(ledger.is_inbox("k1/inbox"));
        assert!(!ledger.is_inbox("k1/Mb7"));
        ledger.remember_inbox("k1", "k1/Mb7");
        assert!(ledger.is_inbox("k1/Mb7"));
        assert!(!ledger.is_inbox("k2/Mb7"));
    }

    #[test]
    fn first_sync_only_once() {
        let ledger = NewMailLedger::default();
        assert!(ledger.first_sync("k1/INBOX"));
        assert!(!ledger.first_sync("k1/INBOX"));
        assert!(ledger.first_sync("k1/Archiv"));
    }

    #[test]
    fn self_filed_counts_once_and_without_brackets() {
        let ledger = NewMailLedger::default();
        ledger.self_filed(&["<a@b>".to_owned()]);
        assert!(ledger.was_filed_by_us("a@b"));
        assert!(!ledger.was_filed_by_us("a@b"));
    }
}
