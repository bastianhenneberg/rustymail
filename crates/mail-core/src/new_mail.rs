//! Wann neue Post eine Benachrichtigung wert ist.
//!
//! Der Abgleich weiss, welche Nachrichten vorher nicht im Ordner lagen und
//! ungelesen sind (`abgleich::Angeglichen::neu_ungelesen`). Daraus wird hier
//! `Ereignis::NeuePost` — aber nur, wenn es wirklich neue Post ist und nicht
//! etwas, das bloss zum ersten Mal gesehen wird:
//!
//! - **Nur der Eingang.** Was in „Gesendet“ oder einem Regelordner landet,
//!   klingelt nicht.
//! - **Nicht beim ersten Abgleich eines Ordners seit dem Start.** Dann ist
//!   alles „neu“, was seit dem letzten Lauf kam, oder bei einem frischen
//!   Konto der ganze Bestand. Das ist Altbestand, keine Ankunft.
//! - **Nicht nach einer neuen UIDVALIDITY.** Der Ordner wird dann
//!   vollständig neu gelesen (siehe `Kern::voll_abgleichen`).
//! - **Nicht, was dieses Programm selbst in den Eingang gelegt hat** — ein
//!   Rückgängig nach dem Archivieren, ein Ziehen zurück in den Eingang.
//! - **Nicht, was im selben Konto schon in einem anderen Ordner liegt.** So
//!   sieht es aus, wenn ein anderes Gerät etwas zurückgeschoben hat.
//!
//! Was gilt, steht nur im Speicher dieses Laufs: Nach einem Neustart ist
//! jeder Ordner wieder „zum ersten Mal“ dran, und genau das ist gewollt.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::core::{Core, parse};
use crate::event::{Event, NewMessage};

/// Das Gedächtnis dieses Laufs für `NeuePost`.
#[derive(Default)]
pub(crate) struct NewMailLedger {
    /// Der Eingang je Konto, wie `Kern::ordner` ihn zuletzt gesehen hat. Bei
    /// JMAP ist der Pfad eine Mailbox-Id; den Eingang erkennt man dort nur
    /// an der Rolle, und die steht nicht in der Datenbank.
    inboxes: Mutex<HashMap<String, String>>,
    /// Ordner, die seit dem Start schon einmal abgeglichen wurden.
    synced: Mutex<HashSet<String>>,
    /// Message-IDs, die dieses Programm selbst in einen Eingang verschoben
    /// hat und deren Ankunft deshalb nicht klingeln soll. Ein Eintrag gilt
    /// einmal.
    self_filed: Mutex<HashSet<String>>,
    /// Der Gesendet-Ordner je Konto, wie `Kern::ordner` ihn zuletzt gesehen
    /// hat. Aus ihm kommen die eigenen Antworten eines Gesprächs.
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

    /// Der Gesendet-Ordner eines Kontos, falls die Ordnerliste ihn schon
    /// genannt hat.
    pub(crate) fn sent(&self, account_id: &str) -> Option<String> {
        self.sent_messages
            .lock()
            .ok()
            .and_then(|sent_messages| sent_messages.get(account_id).cloned())
    }

    /// Der Eingang: gemerkt aus der Ordnerliste, sonst — bei IMAP ohne
    /// Ordnerliste — der Pfad `INBOX`, den RFC 3501 festlegt.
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

    /// Ob dies der erste Abgleich des Ordners seit dem Start ist. Merkt ihn
    /// sich dabei: Der zweite Aufruf sagt `false`.
    fn first_sync(&self, folder_id: &str) -> bool {
        self.synced
            .lock()
            .map(|mut synced| synced.insert(folder_id.to_owned()))
            .unwrap_or(true)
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

/// Message-IDs stehen mal mit, mal ohne spitze Klammern.
fn clean(message_id: &str) -> String {
    message_id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_owned()
}

impl Core {
    /// Nach einem erfolgreichen Abgleich: meldet `NeuePost`, wenn etwas davon
    /// wirklich neue Post ist (siehe oben). Muss bei JEDEM Abgleich gerufen
    /// werden, auch ohne Neues — sonst gälte der nächste noch als erster.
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

        tracing::debug!(%folder_id, count = messages.len(), "neue Post");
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

    /// Hört mit und gibt je `NeuePost` die Betreffs heraus.
    #[derive(Default)]
    struct Listener(Mutex<Vec<Event>>);

    impl EventListener for Listener {
        fn on_event(&self, event: Event) {
            self.0.lock().unwrap().push(event);
        }
    }

    impl Listener {
        /// Die Betreffs je `NeuePost` seit dem letzten Aufruf.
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

    /// Ein Postfach im Speicher, mit Eingang und Archiv (SPECIAL-USE).
    /// `jmap_art`: Der Änderungsweg liefert jede Nachricht mit Kopfzeilen,
    /// auch die bloss geänderten — so wie JMAP `Email/changes` + `get`.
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
                    message_id: Some(format!("<{subject}@beispiel.de>")),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: subject.into(),
                    from_name: None,
                    from: "kunde@beispiel.de".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_765_706_400_000,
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
            let dir = tempfile::tempdir().expect("Verzeichnis");
            let listener = Arc::new(Listener::default());
            let core = Core::new(
                CoreConfig {
                    data_dir: dir.path().to_string_lossy().into_owned(),
                },
                Arc::new(PocketKeyring::default()),
                listener.clone(),
            )
            .expect("Kern");
            let account = core
                .create_account(NewAccount {
                    sender_name: None,
                    label: "Arbeit".into(),
                    address: "post@beispiel.de".into(),
                    protocol: MailProtocol::Imap,
                    connection: ConnectionSettings {
                        host: "mail.beispiel.de".into(),
                        port: 993,
                        username: "post@beispiel.de".into(),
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
                .expect("anlegen");
            let mailbox = Arc::new(FakeMailbox {
                uidvalidity: Mutex::new(7),
                jmap_kind,
                ..FakeMailbox::default()
            });
            core.saved_backends()
                .expect("Verbindungen")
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
                .expect("abgleichen");
            self.listener.new_mail()
        }
    }

    /// Der erste Abgleich bringt den Altbestand — still. Was danach kommt,
    /// meldet sich, einmal.
    #[tokio::test]
    async fn first_sync_quiet_then_new_mail() {
        for jmap_kind in [false, true] {
            let probe = Setup::new(jmap_kind).await;
            probe.mailbox.deliver("INBOX", "1", "Alt eins", vec![]);
            probe.mailbox.deliver("INBOX", "2", "Alt zwei", vec![]);

            assert!(probe.sync("INBOX").await.is_empty(), "Altbestand");

            probe.mailbox.deliver("INBOX", "3", "Angebot", vec![]);
            assert_eq!(probe.sync("INBOX").await, [["Angebot"]], "{jmap_kind}");
            assert!(
                probe.sync("INBOX").await.is_empty(),
                "einmal, nicht bei jedem Takt"
            );
        }
    }

    /// Ein frisches Konto mit vollem Eingang: Auch der Bestand, der beim
    /// ersten Mal ankommt, ist keine neue Post.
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

    /// Gelesen oder markiert auf einem anderen Gerät ändert nur Flaggen.
    /// Gegenprobe im selben Aufbau: Eine echte neue Mail meldet sich.
    #[tokio::test]
    async fn seen_and_flag_from_elsewhere_do_not_notify() {
        for jmap_kind in [false, true] {
            let probe = Setup::new(jmap_kind).await;
            probe.mailbox.deliver("INBOX", "1", "Eins", vec![]);
            probe.mailbox.deliver("INBOX", "2", "Zwei", vec![]);
            probe.sync("INBOX").await;

            probe.mailbox.flag("INBOX", "1", Flag::Seen);
            assert!(probe.sync("INBOX").await.is_empty(), "gelesen, {jmap_kind}");
            probe.mailbox.flag("INBOX", "2", Flag::Flagged);
            assert!(
                probe.sync("INBOX").await.is_empty(),
                "markiert, {jmap_kind}"
            );

            probe.mailbox.deliver("INBOX", "3", "Drei", vec![]);
            assert_eq!(probe.sync("INBOX").await, [["Drei"]], "{jmap_kind}");
        }
    }

    /// Schon gelesen angekommen (am Telefon geöffnet, bevor hier
    /// abgeglichen wurde): nichts. Mehrere neue: eine Meldung mit allen.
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

    /// Nur der Eingang klingelt — Gegenprobe im selben Aufbau.
    #[tokio::test]
    async fn other_folders_do_not_notify() {
        let probe = Setup::new(false).await;
        probe
            .core
            .folders(probe.account.clone())
            .await
            .expect("Ordner");
        probe.sync("Archiv").await;
        probe.sync("INBOX").await;

        probe.mailbox.deliver("Archiv", "1", "Abgelegt", vec![]);
        probe.mailbox.deliver("INBOX", "1", "Angekommen", vec![]);
        assert!(probe.sync("Archiv").await.is_empty());
        assert_eq!(probe.sync("INBOX").await, [["Angekommen"]]);
    }

    /// Der Server baut den Eingang neu auf: alles unbekannt, nichts neu.
    #[tokio::test]
    async fn a_new_uidvalidity_does_not_notify() {
        let probe = Setup::new(false).await;
        probe.mailbox.deliver("INBOX", "1", "Eins", vec![]);
        probe.sync("INBOX").await;

        *probe.mailbox.uidvalidity.lock().unwrap() = 8;
        probe.mailbox.deliver("INBOX", "2", "Zwei", vec![]);
        assert!(probe.sync("INBOX").await.is_empty());

        probe.mailbox.deliver("INBOX", "3", "Drei", vec![]);
        assert_eq!(probe.sync("INBOX").await, [["Drei"]], "danach wieder");
    }

    /// Selbst zurückgeholt (Rückgängig nach dem Archivieren) oder von einem
    /// anderen Gerät aus einem bekannten Ordner zurückgeschoben: keine neue
    /// Post. Die dritte, wirklich neue, schon.
    #[tokio::test]
    async fn moved_back_does_not_notify() {
        let probe = Setup::new(false).await;
        probe.mailbox.deliver("Archiv", "1", "Abgelegt", vec![]);
        probe.sync("Archiv").await;
        probe.sync("INBOX").await;

        // Das andere Gerät schiebt „Abgelegt“ zurück; dieses hier holt
        // „Rueckgaengig“ selbst zurück.
        probe
            .core
            .new_mail_ledger
            .self_filed(&["<Rueckgaengig@beispiel.de>".to_owned()]);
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
