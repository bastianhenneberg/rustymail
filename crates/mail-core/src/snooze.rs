//! Snooze: put a thread out of the way until it is due again.
//!
//! **Where the state lives.** At the server, so that every device sees it: the
//! messages are in the folder "Schlummern" and carry the keyword
//! `$schlummer-<unixseconds>`. Other programs see a thread that is
//! no longer in the inbox, and a folder that says why. Every
//! device with this core reads the wake time from the keyword — and the
//! device that happens to be running wakes for all. A phone does not have to
//! be awake in the background for that.
//!
//! **Servers without custom keywords** (with IMAP `\*` is missing from
//! PERMANENTFLAGS, usually Exchange): the thread still moves to
//! "Schlummern", but the time is only on this device. Another
//! device sees it lying there and leaves it there — it does not guess a time.
//!
//! The device keeps a copy (`snoozed`, migration 007): the alarm
//! has to know without network what is due, and the thread list puts a
//! woken thread at the top, although a move keeps the mail's date.
//!
//! **Waking** means: find it by Message-ID in the folder "Schlummern",
//! remove the keyword, mark the newest message unread again, back into the
//! inbox. As a job in the queue — without network nothing gets
//! lost, and if another device wakes first, this one finds nothing more.
//!
//! This is a capability of this app of its own, not something taken over from elsewhere.

use std::collections::HashMap;

use crate::core::{Core, now_ms, parse, role};
use crate::drag::{MoveReceipt, PreviousSnooze, job_text, store_error};
use crate::error::{CoreError, Result};
use crate::info::FolderRole;

/// The name of the folder at the server. ASCII, so that IMAP needs no modified
/// UTF-7. German in every language: all devices of an account share the
/// folder, and an English one would otherwise create a second. Only the
/// displayed name follows the language (`folder_display_name`).
pub const SNOOZE_FOLDER: &str = "Schlummern"; // i18n: keep — the folder's name at the server

/// How often a device checks at the server whether another one has
/// snoozed something. Waking its own needs no network and runs on
/// every sync.
const FOREIGN_EVERY_MS: i64 = 5 * 60 * 1000;

/// Is this the snooze folder? By name, because neither IMAP nor JMAP
/// knows a role for it. Also below the inbox
/// ("INBOX.Schlummern"), where some servers require custom folders.
pub(crate) fn is_snooze_folder(folder: &mail_proto::Folder) -> bool {
    folder.name.eq_ignore_ascii_case(SNOOZE_FOLDER)
        || folder
            .path
            .rsplit(['/', '.'])
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case(SNOOZE_FOLDER))
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Puts threads from `folder_id` out of the way until `until` (Unix
    /// milliseconds). Creates the folder "Schlummern" at the server if it is missing.
    ///
    /// The result is a receipt as when moving:
    /// `undo_move` cancels the snooze again.
    ///
    /// If the store fails halfway, the receipt covers the threads that sleep
    /// and says why the rest stayed (`failure`). An error means: nothing moved.
    pub async fn snooze(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        until: i64,
    ) -> Result<MoveReceipt> {
        let (account_id, _) = parse(&folder_id)?;
        // To full seconds: that is how precisely the keyword carries the time, and
        // all devices should see the same one.
        let until = until.div_euclid(1000) * 1000;
        if until <= now_ms() {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::snooze_time_past().to_owned(),
            });
        }

        let backend = self.backend(&account_id)?;
        let folder = backend.folders().await?;
        let path = match folder.iter().find(|o| is_snooze_folder(o)) {
            Some(found) => found.path.clone(),
            None => backend
                .ensure_folder(SNOOZE_FOLDER)
                .await
                .map_err(|error| CoreError::InvalidInput {
                    reason: mail_texts::snooze_folder_not_created(SNOOZE_FOLDER, error),
                })?,
        };
        let snooze_id = format!("{account_id}/{path}");
        let already_there = snooze_id == folder_id;

        // The source must accept the keyword (it is set there) and
        // "Schlummern" must keep it (it moves along there). Otherwise: move
        // anyway, but keep the time only here — a keyword that the server
        // silently drops would be a wake time that exists nowhere.
        let (_, source) = parse(&folder_id)?;
        let mut at_server = true;
        for validate in [source.as_str(), path.as_str()] {
            match backend.supports_own_keywords(validate).await {
                Ok(true) => {}
                Ok(false) => at_server = false,
                Err(error) => {
                    tracing::warn!(%error, "PERMANENTFLAGS not readable — time only local");
                    at_server = false;
                }
            }
            if !at_server || already_there {
                break;
            }
        }
        let word = if at_server {
            mail_store::keyword_for(until)
        } else {
            tracing::info!("the server keeps no custom keywords — wake time only local");
            String::new()
        };

        let mut receipt = MoveReceipt {
            from_folder_id: folder_id.clone(),
            to_folder_id: snooze_id.clone(),
            threads: 0,
            message_ids: Vec::new(),
            without_id: 0,
            keyword: Some(word.clone()).filter(|word| !word.is_empty()),
            snoozed: true,
            failure: None,
            previous_snoozes: Vec::new(),
            years: Vec::new(),
        };

        {
            let store = self.store()?;

            // Check first, then change: a message without a Message-ID
            // would never be found again, it would stay in "Schlummern".
            let mut threads = Vec::new();
            for thread_id in &thread_ids {
                let messages = store
                    .messages_in_thread(&folder_id, thread_id)
                    .map_err(store_error)?;
                if messages
                    .iter()
                    .any(|n| n.message_id.as_deref().is_none_or(str::is_empty))
                {
                    return Err(CoreError::InvalidInput {
                        reason: mail_texts::snooze_message_without_id().to_owned(),
                    });
                }
                if !messages.is_empty() {
                    threads.push((thread_id.clone(), messages));
                }
            }

            for (thread_id, messages) in threads {
                if let Err(error) = queue_thread_snooze(
                    &store,
                    &account_id,
                    &thread_id,
                    messages,
                    until,
                    &mut receipt,
                ) {
                    if receipt.threads == 0 {
                        return Err(error);
                    }
                    tracing::warn!(%error, snoozed = receipt.threads, "snooze stopped halfway");
                    receipt.failure = Some(error.to_string());
                    break;
                }
            }
        }

        if receipt.threads == 0 {
            return Err(CoreError::NotFound {
                what: mail_texts::what_threads_to_snooze().to_owned(),
            });
        }

        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Queue not empty yet");
        }
        // So that "Schlummern" in the sidebar shows right away what is there.
        if let Err(error) = self.sync(snooze_id).await {
            tracing::debug!(%error, "Sync of Schlummern");
        }
        Ok(receipt)
    }

    /// Wakes what is due and returns how many threads it was.
    ///
    /// Cheap when nothing is due: then without network. Every five minutes
    /// it also checks at the server whether another device has
    /// snoozed something. The watcher calls this on every sync; a
    /// platform without a watcher (phone in the background) calls it itself.
    pub async fn wake_snoozed(&self, account_id: String) -> Result<u32> {
        let now = now_ms();

        let check_server = {
            let mut view = self.snooze_check.lock().map_err(store_error)?;
            let due = view
                .get(&account_id)
                .is_none_or(|last| now - last >= FOREIGN_EVERY_MS);
            if due {
                view.insert(account_id.clone(), now);
            }
            due
        };

        let mut folder = None;
        if check_server {
            let list = self.backend(&account_id)?.folders().await?;
            if let Some(snooze_folder) = list.iter().find(|o| is_snooze_folder(o)) {
                let snooze_id = format!("{account_id}/{}", snooze_folder.path);
                self.sync(snooze_id.clone()).await?;
                let new = self
                    .store()?
                    .adopt_snoozes_from_folder(&account_id, &snooze_id)
                    .map_err(store_error)?;
                if new > 0 {
                    tracing::info!(new, "snoozed by another device");
                }
            }
            folder = Some(list);
        }

        let due = {
            let store = self.store()?;
            store.clean_up_snoozes(now).map_err(store_error)?;
            store.due_snoozes(&account_id, now).map_err(store_error)?
        };
        if due.is_empty() {
            return Ok(0);
        }

        let folder = match folder {
            Some(list) => list,
            None => self.backend(&account_id)?.folders().await?,
        };
        let inbox = folder
            .iter()
            .find(|o| role(o) == FolderRole::Inbox)
            .map(|o| format!("{account_id}/{}", o.path))
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_inbox().to_owned(),
            })?;
        let snooze_id = folder
            .iter()
            .find(|o| is_snooze_folder(o))
            .map(|o| format!("{account_id}/{}", o.path));

        // Only the newest message per thread becomes unread. If it were
        // all of them, the thread would stay bold after it has been read — the
        // older ones are collapsed, and only what was expanded counts as read.
        let newest: HashMap<String, String> = match &snooze_id {
            Some(snooze_id) => self
                .store()?
                .newest_per_thread(snooze_id, &due)
                .map_err(store_error)?,
            None => HashMap::new(),
        };

        let mut threads = std::collections::HashSet::new();
        {
            let store = self.store()?;
            for entry in &due {
                threads.insert(entry.thread_key.clone());
                if let Some(snooze_id) = &snooze_id {
                    let unread = newest
                        .get(&entry.thread_key)
                        .is_none_or(|newest| *newest == entry.message_id);
                    let action = mail_sync::PendingOperation::MoveBack {
                        message_id: entry.message_id.clone(),
                        from_folder_id: snooze_id.clone(),
                        to_folder_id: inbox.clone(),
                        unread,
                        remove_keyword: Some(entry.keyword.clone()).filter(|word| !word.is_empty()),
                        set_keyword: None,
                        year: None,
                    };
                    store
                        .create_job(&account_id, "zurueckholen", &job_text(&action)?)
                        .map_err(store_error)?;
                    store
                        .forget_messages_with_message_id(snooze_id, &entry.message_id)
                        .map_err(store_error)?;
                }
                store
                    .snooze_woken(&account_id, &entry.message_id, now)
                    .map_err(store_error)?;
            }
        }

        let account_id_copy = account_id.clone();
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Queue not empty yet");
        }
        if let Err(error) = self.sync(inbox).await {
            tracing::debug!(%error, "Sync of the inbox after waking");
        }
        if let Some(snooze_id) = snooze_id {
            if let Err(error) = self.sync(snooze_id.clone()).await {
                tracing::debug!(%error, "Sync of Schlummern after waking");
            }
            // The rows there are already gone locally before the sync runs —
            // so it reports "nothing changed". Whoever is looking at the folder
            // right now still has to learn about it.
            self.listener.on_event(crate::event::Event::SyncFinished {
                account_id: account_id_copy.clone(),
                folder_id: snooze_id,
                new_ones: 0,
                changed: true,
            });
        }

        tracing::info!(threads = threads.len(), "woken");
        Ok(threads.len() as u32)
    }

    /// When the next thread of this account comes back — for a
    /// platform that wants to set itself an alarm.
    pub async fn next_wake_at(&self, account_id: String) -> Result<Option<i64>> {
        self.store()?.next_wake_at(&account_id).map_err(store_error)
    }
}

/// Puts one thread to sleep: the jobs for the server, the messages out of the
/// folder, and the wake time. All in one transaction, and only after it is the
/// thread on the receipt. A move without its wake time would be a thread that
/// never comes back; if any step fails, the whole thread stays where it is.
fn queue_thread_snooze(
    store: &mail_store::Store,
    account_id: &str,
    thread_id: &str,
    messages: Vec<mail_store::MessageDetail>,
    until: i64,
    receipt: &mut MoveReceipt,
) -> Result<()> {
    let word = receipt.keyword.clone().unwrap_or_default();
    let already_there = receipt.from_folder_id == receipt.to_folder_id;
    let mut message_ids = Vec::with_capacity(messages.len());
    let mut previous = Vec::new();

    // Rolls back when dropped, so on every `?` below.
    let transaction = store
        .connection()
        .unchecked_transaction()
        .map_err(store_error)?;
    for message in messages {
        let message_id = message.message_id.unwrap_or_default();
        let old = store
            .snooze_entry(account_id, &message_id)
            .map_err(store_error)?;
        if let Some(old) = &old {
            previous.push(PreviousSnooze {
                message_id: message_id.clone(),
                thread_id: old.thread_key.clone(),
                until: old.until,
                keyword: Some(old.keyword.clone()).filter(|word| !word.is_empty()),
                woken_at: old.woken_at,
            });
        }

        // Snoozed again: the old keyword must go, otherwise
        // the message carries two times.
        if let Some(old) = old.filter(|old| !old.keyword.is_empty() && old.keyword != word) {
            let gone = mail_sync::PendingOperation::SetFlag {
                local_id: message.id.clone(),
                flag: old.keyword,
                set: false,
            };
            store
                .create_job(account_id, "flagge", &job_text(&gone)?)
                .map_err(store_error)?;
        }
        if !word.is_empty() {
            let set = mail_sync::PendingOperation::SetFlag {
                local_id: message.id.clone(),
                flag: word.clone(),
                set: true,
            };
            store
                .create_job(account_id, "flagge", &job_text(&set)?)
                .map_err(store_error)?;
        }

        if !already_there {
            let move_job = mail_sync::PendingOperation::Move {
                local_id: message.id.clone(),
                to_folder_id: receipt.to_folder_id.clone(),
                year: None,
            };
            store
                .create_job(account_id, "verschieben", &job_text(&move_job)?)
                .map_err(store_error)?;
            store.forget_message(&message.id).map_err(store_error)?;
        }

        store
            .save_snooze(&mail_store::SnoozeRow {
                account_id: account_id.to_owned(),
                message_id: message_id.clone(),
                thread_key: thread_id.to_owned(),
                until,
                keyword: word.clone(),
                woken_at: None,
            })
            .map_err(store_error)?;
        message_ids.push(message_id);
    }
    transaction.commit().map_err(store_error)?;

    receipt.threads += 1;
    receipt.message_ids.extend(message_ids);
    receipt.previous_snoozes.extend(previous);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str, name: &str) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: name.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn the_snooze_folder_is_recognised_by_name() {
        assert!(is_snooze_folder(&folder("Schlummern", "Schlummern")));
        assert!(is_snooze_folder(&folder("INBOX.Schlummern", "Schlummern")));
        // JMAP: the path is an id, the name decides.
        assert!(is_snooze_folder(&folder("b7", "Schlummern")));
        assert!(!is_snooze_folder(&folder(
            "Archiv/Schlummernd",
            "Schlummernd"
        )));
        assert!(!is_snooze_folder(&folder("INBOX", "INBOX")));
    }

    use std::sync::{Arc, Mutex as StdMutex};

    use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
    use crate::core::CoreConfig;
    use crate::event::{Event, EventListener};
    use crate::keyring::Keyring;
    use mail_proto::{AccountBackend, Flag};

    /// A mailbox in memory, shared by two "devices". `own` says
    /// whether it keeps custom keywords — if not, it drops them
    /// silently, like a server without `\*` in PERMANENTFLAGS.
    /// A message at the server: (path, id, Message-ID, flags).
    type ServerCopy = (String, String, String, Vec<Flag>);

    /// The Message-ID up to the first dot or `@`: "c.1" and "c.2" are one
    /// thread with the subject "c".
    fn subject_of(message_id: &str) -> String {
        message_id
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    struct FakeServer {
        own: bool,
        contents: StdMutex<Vec<ServerCopy>>,
        next: StdMutex<u32>,
        set_to: StdMutex<Vec<String>>,
    }

    impl FakeServer {
        fn new(own: bool) -> Arc<Self> {
            Arc::new(Self {
                own,
                contents: StdMutex::new(vec![(
                    "INBOX".into(),
                    "1".into(),
                    "angebot@beispiel.example".into(),
                    Vec::new(),
                )]),
                next: StdMutex::new(2),
                set_to: StdMutex::new(Vec::new()),
            })
        }

        fn position(&self) -> Vec<(String, Vec<Flag>)> {
            self.contents
                .lock()
                .unwrap()
                .iter()
                .map(|(path, _, _, flags)| (path.clone(), flags.clone()))
                .collect()
        }
    }

    #[async_trait::async_trait]
    impl AccountBackend for FakeServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![
                folder("INBOX", "INBOX"),
                folder("Schlummern", "Schlummern"),
            ])
        }
        async fn headers(
            &self,
            path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            let headers = self
                .contents
                .lock()
                .unwrap()
                .iter()
                .filter(|(location, ..)| location == path)
                .map(|(_, id, message_id, flags)| mail_proto::Headers {
                    id: id.clone(),
                    message_id: Some(message_id.clone()),
                    in_reply_to: None,
                    // All refer to the first: that is what makes them one thread.
                    references: vec![format!("{}.1@beispiel.example", subject_of(message_id))],
                    subject: subject_of(message_id),
                    from_name: None,
                    from: "Kunde <kunde@beispiel.example>".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    // In the order of their ids.
                    sent_at: 1_000 + id.parse::<i64>().unwrap_or_default(),
                    received_at: None,
                    auto_submitted: "no".into(),
                    size: 1,
                    flags: flags.clone(),
                })
                .collect();
            Ok(mail_proto::Page {
                headers,
                next_cursor: None,
                uidvalidity: Some(1),
                sync_state: None,
            })
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn set_flags(
            &self,
            path: &str,
            id: &str,
            set: &[Flag],
            delete: &[Flag],
        ) -> mail_proto::Result<()> {
            let mut contents = self.contents.lock().unwrap();
            let Some((_, _, _, flags)) = contents
                .iter_mut()
                .find(|(location, number, ..)| location == path && number == id)
            else {
                return Ok(());
            };
            for flag in set {
                if let Flag::Keyword(word) = flag {
                    self.set_to.lock().unwrap().push(word.clone());
                    if !self.own {
                        continue;
                    }
                }
                // A set, as at a real server.
                if !flags.contains(flag) {
                    flags.push(flag.clone());
                }
            }
            flags.retain(|flag| !delete.contains(flag));
            Ok(())
        }
        async fn move_message(&self, from: &str, id: &str, to: &str) -> mail_proto::Result<()> {
            let mut next = self.next.lock().unwrap();
            for (location, number, ..) in self.contents.lock().unwrap().iter_mut() {
                if location == from && number == id {
                    // Like IMAP MOVE: a new id in the target.
                    *location = to.to_owned();
                    *number = next.to_string();
                    *next += 1;
                }
            }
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
            path: &str,
            message_id: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::from_locations(
                self.contents
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(location, _, mid, _)| location == path && mid == message_id)
                    .map(|(_, id, ..)| mail_proto::Location {
                        id: id.clone(),
                        uidvalidity: Some(1),
                    })
                    .collect(),
            ))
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
        async fn supports_own_keywords(&self, _path: &str) -> mail_proto::Result<bool> {
            Ok(self.own)
        }
    }

    #[derive(Default)]
    struct PocketKeyring(StdMutex<HashMap<String, String>>);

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

    struct Deaf;

    impl EventListener for Deaf {
        fn on_event(&self, _event: Event) {}
    }

    /// One device: its own core, its own directory, the same server.
    async fn device(server: &Arc<FakeServer>) -> (Arc<Core>, String, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("directory");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            Arc::new(Deaf),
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
                secret: "Streng-geheim-42".into(),
            })
            .await
            .expect("account");
        core.saved_backends()
            .expect("connections")
            .insert(account.clone(), server.clone());
        (core, account, dir)
    }

    /// Snoozes the one thread until a little over a second from now. Do not bend the
    /// saved time: the server is the source, a sync
    /// would write it back — rightly so.
    async fn snooze_soon(core: &Core, account: &str) -> MoveReceipt {
        let inbox = format!("{account}/INBOX");
        core.sync(inbox.clone()).await.expect("sync");
        let thread = core
            .threads(inbox.clone(), None, 10)
            .await
            .expect("list")
            .rows[0]
            .thread_id
            .clone();
        core.snooze(inbox, vec![thread], now_ms() + 1_100)
            .await
            .expect("snooze")
    }

    async fn until_it_is_due() {
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    }

    #[tokio::test]
    async fn without_own_keywords_it_only_snoozes_here() {
        let server = FakeServer::new(false);
        let (a, account_a, _va) = device(&server).await;
        let (b, account_b, _vb) = device(&server).await;

        let receipt = snooze_soon(&a, &account_a).await;
        assert!(receipt.snoozed);
        assert_eq!(receipt.keyword, None, "no keyword that does not exist");
        assert!(
            server.set_to.lock().unwrap().is_empty(),
            "not even tried: {:?}",
            server.set_to.lock().unwrap()
        );
        assert_eq!(server.position(), [("Schlummern".to_owned(), Vec::new())]);
        let entry = a
            .store()
            .unwrap()
            .snooze_entry(&account_a, "angebot@beispiel.example")
            .unwrap()
            .expect("the time is here");
        assert_eq!(entry.keyword, "");

        // Device B sees a thread in "Schlummern", but no time — it
        // leaves it there instead of guessing.
        until_it_is_due().await;
        assert_eq!(b.wake_snoozed(account_b.clone()).await.expect("B"), 0);
        assert_eq!(server.position()[0].0, "Schlummern");

        // Device A knows the time and wakes: back, unread.
        assert_eq!(a.wake_snoozed(account_a.clone()).await.expect("A"), 1);
        assert_eq!(server.position(), [("INBOX".to_owned(), Vec::new())]);
        let page = a
            .threads(format!("{account_a}/INBOX"), None, 10)
            .await
            .expect("list");
        assert!(page.rows[0].unread);
        assert_eq!(page.rows[0].snoozed_until, None);

        // And afterwards B wakes nothing twice.
        assert_eq!(b.wake_snoozed(account_b).await.expect("B"), 0);
    }

    #[tokio::test]
    async fn with_own_keywords_the_other_device_reads_the_time() {
        let server = FakeServer::new(true);
        let (a, account_a, _va) = device(&server).await;
        let (b, account_b, _vb) = device(&server).await;

        let receipt = snooze_soon(&a, &account_a).await;
        let word = receipt.keyword.clone().expect("keyword set");
        assert!(word.starts_with(mail_store::SNOOZE_PREFIX));
        assert_eq!(
            server.position(),
            [("Schlummern".to_owned(), vec![Flag::Keyword(word.clone())])]
        );

        // B reads the time from the server even before it is due.
        assert_eq!(b.wake_snoozed(account_b.clone()).await.expect("B"), 0);
        let at_b = b
            .store()
            .unwrap()
            .snooze_entry(&account_b, "angebot@beispiel.example")
            .unwrap()
            .expect("B knows the time");
        assert_eq!(at_b.keyword, word);

        // A wakes — the keyword is removed in the process.
        until_it_is_due().await;
        assert_eq!(a.wake_snoozed(account_a).await.expect("A"), 1);
        assert_eq!(server.position(), [("INBOX".to_owned(), Vec::new())]);
    }

    /// A device whose inbox holds these messages (the part before the `@`)
    /// instead of the one, already synced.
    async fn device_with(
        names: &[&str],
    ) -> (Arc<FakeServer>, Arc<Core>, String, tempfile::TempDir) {
        let server = FakeServer::new(true);
        *server.contents.lock().unwrap() = names
            .iter()
            .enumerate()
            .map(|(number, name)| {
                (
                    "INBOX".to_owned(),
                    (number + 1).to_string(),
                    format!("{name}@beispiel.example"),
                    Vec::new(),
                )
            })
            .collect();
        *server.next.lock().unwrap() = 100;
        let (core, account, dir) = device(&server).await;
        core.sync(format!("{account}/INBOX")).await.expect("sync");
        (server, core, account, dir)
    }

    /// The threads of the inbox by subject.
    async fn threads_by_subject(core: &Core, account: &str) -> HashMap<String, String> {
        core.threads(format!("{account}/INBOX"), None, 10)
            .await
            .expect("list")
            .rows
            .into_iter()
            .map(|row| (row.subject, row.thread_id))
            .collect()
    }

    /// Where the store gives up on a message, as a full disk would: at one of
    /// its jobs, at taking it out of the folder, or at the wake time.
    fn break_at(core: &Core, step: &str, name: &str) {
        let number = {
            let store = core.store().expect("store");
            store
                .connection()
                .query_row(
                    "SELECT id FROM messages WHERE message_id = ?1",
                    [format!("{name}@beispiel.example")],
                    |row| row.get::<_, String>(0),
                )
                .expect("the message")
        };
        let when = match step {
            "keyword" => format!(
                "INSERT ON queue WHEN NEW.kind = 'flagge' AND NEW.payload_json LIKE '%{number}\"%'"
            ),
            "move" => format!(
                "INSERT ON queue WHEN NEW.kind = 'verschieben' AND NEW.payload_json LIKE '%{number}\"%'"
            ),
            "forget" => format!("DELETE ON messages WHEN OLD.id = '{number}'"),
            "wake time" => {
                format!("INSERT ON snoozed WHEN NEW.message_id = '{name}@beispiel.example'")
            }
            other => panic!("unknown step {other}"),
        };
        core.store()
            .expect("store")
            .connection()
            .execute_batch(&format!(
                "CREATE TEMP TRIGGER broken BEFORE {when}
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ))
            .expect("trigger");
    }

    const STEPS: [&str; 4] = ["keyword", "move", "forget", "wake time"];

    /// #11863: what was asleep before the store failed can be undone, and the
    /// thread it failed on stays where it is — whichever step failed.
    #[tokio::test]
    async fn a_snooze_that_stops_halfway_returns_a_receipt_for_what_sleeps() {
        for step in STEPS {
            let (server, core, account, _dir) = device_with(&["a", "b", "c.1", "c.2"]).await;
            let inbox = format!("{account}/INBOX");
            let ids = threads_by_subject(&core, &account).await;
            let threads = ["a", "b", "c"].map(|name| ids[name].clone()).to_vec();
            // The second message of the third thread.
            break_at(&core, step, "c.2");

            let receipt = core
                .snooze(inbox.clone(), threads, now_ms() + 3_600_000)
                .await
                .unwrap_or_else(|error| panic!("{step}: no receipt, only {error}"));
            assert_eq!(receipt.threads, 2, "{step}");
            assert_eq!(
                receipt.message_ids,
                ["a@beispiel.example", "b@beispiel.example"],
                "{step}"
            );
            let failure = receipt.failure.clone().expect("the reason");
            assert!(failure.contains("disk full"), "{step}: {failure}");

            // At the server the two sleep with their keyword; the third lies
            // untouched in the inbox, here and there.
            let word = Flag::Keyword(receipt.keyword.clone().expect("keyword"));
            let asleep = ("Schlummern".to_owned(), vec![word]);
            let untouched = ("INBOX".to_owned(), Vec::new());
            assert_eq!(
                server.position(),
                [asleep.clone(), asleep, untouched.clone(), untouched.clone()],
                "{step}"
            );
            {
                let store = core.store().expect("store");
                let left = store.messages_in_thread(&inbox, &ids["c"]).expect("read");
                assert_eq!(left.len(), 2, "{step}");
                for name in ["c.1", "c.2"] {
                    let entry = store
                        .snooze_entry(&account, &format!("{name}@beispiel.example"))
                        .expect("read");
                    assert_eq!(entry, None, "{step}: {name}");
                }
            }

            core.undo_move(receipt).await.expect("undo");
            assert_eq!(server.position(), vec![untouched; 4], "{step}");
            assert_eq!(core.next_wake_at(account).await.expect("read"), None);
        }
    }

    /// If the first thread already fails, it is an error — and it means that
    /// nothing moves, not even with the next run of the queue.
    #[tokio::test]
    async fn a_snooze_that_fails_at_once_moves_nothing() {
        for step in STEPS {
            let (server, core, account, _dir) = device_with(&["a.1", "a.2"]).await;
            let thread = threads_by_subject(&core, &account).await["a"].clone();
            break_at(&core, step, "a.2");
            let result = core
                .snooze(
                    format!("{account}/INBOX"),
                    vec![thread],
                    now_ms() + 3_600_000,
                )
                .await;
            assert!(
                matches!(result, Err(CoreError::Store { .. })),
                "{step}: {result:?}"
            );
            core.process_queue(account.clone()).await.expect("queue");
            assert_eq!(
                server.position(),
                vec![("INBOX".to_owned(), Vec::new()); 2],
                "{step}"
            );
            assert_eq!(core.next_wake_at(account).await.expect("read"), None);
        }
    }

    const A: &str = "a@beispiel.example";

    /// Bug #1993: "Undo" after choosing another time brings back the time
    /// before, here and at the server — also when both times are the same.
    #[tokio::test]
    async fn undoing_a_new_time_brings_back_the_one_before() {
        for (own, later) in [(true, 3_600_000), (true, 0), (false, 3_600_000)] {
            let (_, core, account, _dir) = device_with(&["a"]).await;
            // The same mailbox, but with or without custom keywords.
            let server = FakeServer::new(own);
            server.contents.lock().unwrap()[0].2 = A.into();
            core.saved_backends()
                .expect("connections")
                .insert(account.clone(), server.clone());
            let thread = threads_by_subject(&core, &account).await["a"].clone();
            let until = now_ms() + 3_600_000;
            core.snooze(format!("{account}/INBOX"), vec![thread.clone()], until)
                .await
                .expect("snooze");
            let entry = |core: &Core| {
                let store = core.store().expect("store");
                store.snooze_entry(&account, A).expect("read")
            };
            let (before, position) = (entry(&core), server.position());
            assert!(before.is_some());

            let receipt = core
                .snooze(
                    format!("{account}/Schlummern"),
                    vec![thread.clone()],
                    until + later,
                )
                .await
                .expect("snooze again");
            core.undo_move(receipt).await.expect("undo");

            assert_eq!(entry(&core), before, "own {own}, later {later}");
            assert_eq!(server.position(), position, "own {own}, later {later}");
            let store = core.store().expect("store");
            let shown = store
                .messages_in_thread(&format!("{account}/Schlummern"), &thread)
                .expect("read");
            assert_eq!(shown.len(), 1, "still in the folder");
        }
    }

    /// A thread that was woken and is snoozed again: undoing brings it back to
    /// the inbox as woken, without its old keyword.
    #[tokio::test]
    async fn undoing_the_snooze_of_a_woken_thread_leaves_it_woken() {
        let server = FakeServer::new(true);
        let (core, account, _dir) = device(&server).await;
        let message_id = "angebot@beispiel.example";
        snooze_soon(&core, &account).await;
        until_it_is_due().await;
        assert_eq!(core.wake_snoozed(account.clone()).await.expect("wake"), 1);
        let entry = |core: &Core| {
            let store = core.store().expect("store");
            store.snooze_entry(&account, message_id).expect("read")
        };
        let before = entry(&core);
        assert!(before.as_ref().is_some_and(|row| row.woken_at.is_some()));

        let receipt = snooze_soon(&core, &account).await;
        core.undo_move(receipt).await.expect("undo");
        assert_eq!(entry(&core), before);
        assert_eq!(server.position(), [("INBOX".to_owned(), Vec::new())]);
    }

    /// If the store fails while undoing, nothing comes back, and every wake
    /// time stays: a half undone receipt could not be undone again.
    #[tokio::test]
    async fn an_undo_that_fails_leaves_everything_asleep() {
        for when in [
            "INSERT ON queue WHEN NEW.payload_json LIKE '%b@beispiel.example%'",
            "DELETE ON snoozed WHEN OLD.message_id = 'b@beispiel.example'",
            "DELETE ON messages WHEN OLD.message_id = 'b@beispiel.example'",
        ] {
            let (server, core, account, _dir) = device_with(&["a", "b"]).await;
            let ids = threads_by_subject(&core, &account).await;
            let receipt = core
                .snooze(
                    format!("{account}/INBOX"),
                    ["a", "b"].map(|name| ids[name].clone()).to_vec(),
                    now_ms() + 3_600_000,
                )
                .await
                .expect("snooze");
            let position = server.position();
            let run = |sql: &str| {
                let store = core.store().expect("store");
                store.connection().execute_batch(sql).expect("trigger");
            };
            run(&format!(
                "CREATE TEMP TRIGGER broken BEFORE {when}
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ));

            let result = core.undo_move(receipt.clone()).await;
            assert!(
                matches!(result, Err(CoreError::Store { .. })),
                "{when}: {result:?}"
            );
            core.process_queue(account.clone()).await.expect("queue");
            assert_eq!(server.position(), position, "{when}");
            for name in [A, "b@beispiel.example"] {
                let store = core.store().expect("store");
                let entry = store.snooze_entry(&account, name).expect("read");
                assert!(entry.is_some(), "{when}: {name} lost its wake time");
            }

            // With room again, the same receipt brings both back.
            run("DROP TRIGGER broken");
            core.undo_move(receipt).await.expect("undo");
            assert_eq!(
                server.position(),
                vec![("INBOX".to_owned(), Vec::new()); 2],
                "{when}"
            );
        }
    }
}
