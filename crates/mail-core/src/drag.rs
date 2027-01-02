//! Bring threads into another folder — by dragging, several at
//! once — and take that back again.
//!
//! **Why undo goes through the Message-ID.** After an IMAP `MOVE`
//! the message is in the target under a new UID. The server names it
//! (COPYUID), but async-imap does not hand it out. What keeps the message
//! recognisable across the move is its Message-ID: the way back looks for
//! it in the target and pushes it back. With JMAP the id does stay
//! the same, but the way is the same anyway — one rule for both.
//!
//! **Why the way back is a job.** There and back both run through
//! the queue, in the order in which they were created. Whoever moves
//! offline and undoes at once sends the server both later — and
//! the way back finds the message because the way there ran first.

use crate::core::{Core, folder_with_role, parse};
use crate::error::{CoreError, Result};
use crate::info::{FolderInfo, FolderRole};
use crate::year_folder::{MessageYear, filing_year, known_year_folder};

/// The receipt of a move — everything undoing it needs. The
/// UI holds it as long as "Rückgängig" is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MoveReceipt {
    pub from_folder_id: String,
    pub to_folder_id: String,
    /// How many threads there were.
    pub threads: u32,
    /// The Message-IDs of the moved messages.
    pub message_ids: Vec<String>,
    /// Messages without a Message-ID. They are moved, but cannot be
    /// brought back — the UI says so instead of pretending.
    pub without_id: u32,
    /// When snoozing, the keyword that was set; otherwise empty — also
    /// when the server does not keep custom keywords.
    pub keyword: Option<String>,
    /// Whether it was a snooze. Not readable from `keyword`: without a
    /// keyword at the server the thread still sleeps, just locally.
    pub snoozed: bool,
    /// Why the move stopped halfway, as a sentence for the person; `None`
    /// when it went through. The receipt then covers what had moved until
    /// then, only whole threads: the one it stopped in stays where it is.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub failure: Option<String>,
    /// What these messages had before this snooze: another wake time, or that
    /// they were woken. Undoing brings it back instead of leaving a thread in
    /// "Schlummern" that nobody wakes.
    #[cfg_attr(feature = "ffi", uniffi(default = []))]
    pub previous_snoozes: Vec<PreviousSnooze>,
    /// Archived: `to_folder_id` is the archive, and each of these messages
    /// went into the folder of its year below it (`year_folder.rs`).
    #[cfg_attr(feature = "ffi", uniffi(default = []))]
    pub years: Vec<MessageYear>,
}

/// The snooze a message had before it was snoozed again.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PreviousSnooze {
    pub message_id: String,
    pub thread_id: String,
    /// Unix milliseconds.
    pub until: i64,
    /// The keyword at the server; `None` when only this device knew the time.
    pub keyword: Option<String>,
    /// When it was woken; `None` when it was still asleep.
    pub woken_at: Option<i64>,
}

pub(crate) fn store_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::Store {
        reason: error.to_string(),
    }
}

pub(crate) fn job_text(operation: &mail_sync::PendingOperation) -> Result<String> {
    serde_json::to_string(operation).map_err(|error| CoreError::Store {
        reason: mail_texts::reason_job_not_writable(error),
    })
}

/// The folder of an account into which archive, delete or "Spam" put a
/// thread — by the same rule by which `put_threads_away`
/// looks for it: first the role the server names, then the name.
///
/// For a UI that wants to offer an action only if the account
/// can do it. `FolderInfo::role` alone is not enough for that: it comes only
/// from SPECIAL-USE, and without that (GreenMail, many Dovecot) every account
/// would be without an archive, although the core finds its own by name.
///
/// `folder` is the folders of ONE account, as `folders` returns them. Only
/// Archive, Trash, Spam, Sent and Drafts; otherwise `None`. Gmail's
/// "All Mail" (`all`) counts as the archive — as when putting away.
pub fn folder_info_for_role(folder: &[FolderInfo], role: FolderRole) -> Option<&FolderInfo> {
    let wanted = server_role(&role)?;
    let raw: Vec<mail_proto::Folder> = folder
        .iter()
        .map(|info| mail_proto::Folder {
            path: info.path.clone(),
            name: info.label.clone(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            // The server's raw role first: only it knows `all`.
            role: info
                .server_role
                .clone()
                .or_else(|| server_role(&info.role).map(str::to_owned)),
            uidvalidity: None,
            highestmodseq: None,
        })
        .collect();
    let path = folder_with_role(&raw, wanted)?;
    folder.iter().find(|info| info.path == path)
}

/// [`folder_info_for_role`] for the apps: takes and returns owned values,
/// because a borrowed slice does not cross the FFI boundary.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn folder_for_role(folders: Vec<FolderInfo>, role: FolderRole) -> Option<FolderInfo> {
    folder_info_for_role(&folders, role).cloned()
}

/// The role as the server names it (SPECIAL-USE without backslash).
fn server_role(role: &FolderRole) -> Option<&'static str> {
    match role {
        FolderRole::Archive => Some("archive"),
        FolderRole::Trash => Some("trash"),
        FolderRole::Spam => Some("junk"),
        FolderRole::Sent => Some("sent"),
        FolderRole::Drafts => Some("drafts"),
        FolderRole::Inbox | FolderRole::Snoozed | FolderRole::Other => None,
    }
}

/// Not exported: only the desktop files into several folders at once.
impl Core {
    /// Moves threads from one folder into several others, one result per
    /// entry of `moves` (target folder, threads). One that fails does not
    /// stop the others.
    ///
    /// Not the same as [`Self::move_threads`] in a loop: here all of them are
    /// gone locally before the server hears of the first. In a loop, a sync in
    /// between shows the ones that wait for their turn again.
    pub async fn move_threads_apart(
        &self,
        folder_id: String,
        moves: Vec<(String, Vec<String>)>,
    ) -> Vec<Result<MoveReceipt>> {
        let results: Vec<_> = moves
            .iter()
            .map(|(to_folder_id, thread_ids)| self.queue_move(&folder_id, thread_ids, to_folder_id))
            .collect();
        if results.iter().any(Result::is_ok)
            && let Ok((account_id, _)) = parse(&folder_id)
            // As in `move_threads`: the next sync takes it along.
            && let Err(error) = self.process_queue(account_id).await
        {
            tracing::debug!(%error, "Queue not empty yet");
        }
        results
    }

    /// The local half of a move: the threads are gone from the folder and
    /// wait in the queue. Asks no server.
    fn queue_move(
        &self,
        folder_id: &str,
        thread_ids: &[String],
        to_folder_id: &str,
    ) -> Result<MoveReceipt> {
        let (account_id, _) = parse(folder_id)?;
        let (target_account, _) = parse(to_folder_id)?;
        if account_id != target_account {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::move_between_accounts().to_owned(),
            });
        }
        let same_folder = || CoreError::InvalidInput {
            reason: mail_texts::move_same_folder().to_owned(),
        };

        let mut receipt = MoveReceipt {
            from_folder_id: folder_id.to_owned(),
            to_folder_id: to_folder_id.to_owned(),
            threads: 0,
            message_ids: Vec::new(),
            without_id: 0,
            keyword: None,
            snoozed: false,
            failure: None,
            previous_snoozes: Vec::new(),
            years: Vec::new(),
        };

        let mut already_there = false;
        {
            let store = self.store()?;
            for thread_id in thread_ids {
                match queue_thread_move(&store, &account_id, thread_id, &mut receipt) {
                    Ok(stays) => already_there |= stays,
                    Err(error) => {
                        if receipt.threads == 0 {
                            return Err(error);
                        }
                        tracing::warn!(%error, moved = receipt.threads, "move stopped halfway");
                        receipt.failure = Some(error.to_string());
                        break;
                    }
                }
            }
        }

        if receipt.threads == 0 && already_there {
            return Err(same_folder());
        }
        if receipt.threads == 0 {
            return Err(CoreError::NotFound {
                what: mail_texts::what_threads_to_move().to_owned(),
            });
        }
        // Dragged back into the inbox is not new mail.
        if self.new_mail_ledger.is_inbox(to_folder_id) {
            self.new_mail_ledger.self_filed(&receipt.message_ids);
        }

        Ok(receipt)
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Moves threads from `folder_id` to `to_folder_id` (a
    /// folder id of the same account, as `folders` returns it). Into the
    /// archive means: every message into the folder of its year there.
    ///
    /// Locally they are gone at once, the server gets it through the
    /// queue. The result is the receipt for
    /// `undo_move`.
    ///
    /// If the store fails halfway, the receipt covers what has moved and
    /// says why the rest stayed (`failure`). An error means: nothing moved.
    pub async fn move_threads(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        to_folder_id: String,
    ) -> Result<MoveReceipt> {
        let (account_id, _) = parse(&folder_id)?;
        let receipt = self.queue_move(&folder_id, &thread_ids, &to_folder_id)?;

        // Try right away. If it fails, that is no error for the
        // caller: locally everything is right, the next sync takes it along.
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Queue not empty yet");
        }

        Ok(receipt)
    }

    /// Puts threads into the archive or the trash — like
    /// `archive` and `delete`, but for several at once and with a
    /// receipt for `undo_move`.
    ///
    /// The core looks for the target as there: first by the role the server
    /// names, then by the name. A UI that only knows `folders`
    /// would find no archive without SPECIAL-USE — and would offer no undo.
    pub async fn put_threads_away(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        target: FolderRole,
    ) -> Result<MoveReceipt> {
        let role = match target {
            FolderRole::Archive => "archive",
            FolderRole::Trash => "trash",
            _ => {
                return Err(CoreError::InvalidInput {
                    reason: mail_texts::put_away_archive_or_trash().to_owned(),
                });
            }
        };
        let (account_id, _) = parse(&folder_id)?;
        let target = self.put_away_target(&account_id, role).await?;
        self.move_threads(folder_id, thread_ids, target).await
    }

    /// Undoes a move: the messages go back into their old
    /// folder, found by their Message-ID. If it was a snooze, the
    /// snooze is thereby cancelled, and the wake time from before it, if
    /// there was one, applies again.
    ///
    /// All or nothing: an error means that nothing comes back, and the receipt
    /// is still good for another try.
    ///
    /// Without network the way back waits in the queue; the messages
    /// reappear as soon as the server is reachable.
    pub async fn undo_move(&self, receipt: MoveReceipt) -> Result<()> {
        let (account_id, _) = parse(&receipt.from_folder_id)?;
        // What comes back into the inbox is not new mail.
        if self.new_mail_ledger.is_inbox(&receipt.from_folder_id) {
            self.new_mail_ledger.self_filed(&receipt.message_ids);
        }

        {
            let store = self.store()?;
            // Rolls back when dropped, so on every `?` below.
            let transaction = store
                .connection()
                .unchecked_transaction()
                .map_err(store_error)?;
            for message_id in &receipt.message_ids {
                let year = receipt
                    .years
                    .iter()
                    .find(|filed| filed.id == *message_id)
                    .map(|filed| filed.year);
                let same_folder = receipt.from_folder_id == receipt.to_folder_id && year.is_none();
                let previous = receipt
                    .previous_snoozes
                    .iter()
                    .find(|previous| previous.message_id == *message_id);
                if let Some(previous) = previous {
                    store
                        .save_snooze(&mail_store::SnoozeRow {
                            account_id: account_id.clone(),
                            message_id: message_id.clone(),
                            thread_key: previous.thread_id.clone(),
                            until: previous.until,
                            keyword: previous.keyword.clone().unwrap_or_default(),
                            woken_at: previous.woken_at,
                        })
                        .map_err(store_error)?;
                } else if receipt.snoozed {
                    store
                        .forget_snooze(&account_id, message_id)
                        .map_err(store_error)?;
                }
                // Waking took the keyword off, so a woken one gets none back.
                let mut set_keyword = previous
                    .filter(|previous| previous.woken_at.is_none())
                    .and_then(|previous| previous.keyword.clone());
                let mut remove_keyword = receipt.keyword.clone();
                if set_keyword == remove_keyword {
                    // The same time again: the message already carries it.
                    set_keyword = None;
                    remove_keyword = None;
                }
                if same_folder && set_keyword.is_none() && remove_keyword.is_none() {
                    continue;
                }
                let action = mail_sync::PendingOperation::MoveBack {
                    message_id: message_id.clone(),
                    from_folder_id: receipt.to_folder_id.clone(),
                    to_folder_id: receipt.from_folder_id.clone(),
                    unread: false,
                    remove_keyword,
                    set_keyword,
                    year,
                };
                store
                    .create_job(&account_id, "zurueckholen", &job_text(&action)?)
                    .map_err(store_error)?;
                // Whatever of it was already synced in the target is no longer
                // there — otherwise it would briefly be in both places.
                if !same_folder {
                    store
                        .forget_messages_with_message_id(&receipt.to_folder_id, message_id)
                        .map_err(store_error)?;
                }
                if let Some(year) = year
                    && let Some(filed_in) = known_year_folder(&store, &account_id, year)?
                {
                    store
                        .forget_messages_with_message_id(&filed_in, message_id)
                        .map_err(store_error)?;
                }
            }
            transaction.commit().map_err(store_error)?;
        }

        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Queue not empty yet");
        }
        // The ones brought back carry new ids in the old folder; the
        // sync brings them into the contents.
        if let Err(error) = self.sync(receipt.from_folder_id.clone()).await {
            tracing::debug!(%error, "Sync after undo");
        }
        Ok(())
    }
}

/// Puts the moves of one thread into the queue and takes its messages out of
/// the folder. All in one transaction, and only after it is the thread on the
/// receipt; if any step fails, the whole thread stays where it is.
///
/// `true`: at least one message is where it belongs already and stays.
fn queue_thread_move(
    store: &mail_store::Store,
    account_id: &str,
    thread_id: &str,
    receipt: &mut MoveReceipt,
) -> Result<bool> {
    let messages = store
        .messages_in_thread(&receipt.from_folder_id, thread_id)
        .map_err(store_error)?;
    if messages.is_empty() {
        // Gone already, or the key is none of a thread at all (#2003: a draft
        // was one). The receipt counts it out; if it was the only one, the
        // caller gets an error.
        tracing::warn!(%thread_id, folder_id = %receipt.from_folder_id, "no such thread to move");
        return Ok(false);
    }
    let mut staying = 0;
    let mut years = Vec::new();
    let mut message_ids = Vec::with_capacity(messages.len());
    let mut without_id = 0;
    // Rolls back when dropped, so on every `?` below.
    let transaction = store
        .connection()
        .unchecked_transaction()
        .map_err(store_error)?;
    let count = messages.len();
    for message in messages {
        let year = filing_year(store, &receipt.to_folder_id, message.sent_at)?;
        let target = match year {
            Some(year) => known_year_folder(store, account_id, year)?,
            None => Some(receipt.to_folder_id.clone()),
        };
        if target.as_deref() == Some(receipt.from_folder_id.as_str()) {
            staying += 1;
            continue;
        }
        let action = mail_sync::PendingOperation::Move {
            local_id: message.id.clone(),
            to_folder_id: receipt.to_folder_id.clone(),
            year,
        };
        store
            .create_job(account_id, "verschieben", &job_text(&action)?)
            .map_err(store_error)?;
        match message.message_id {
            Some(message_id) if !message_id.is_empty() => {
                years.extend(year.map(|year| MessageYear {
                    id: message_id.clone(),
                    year,
                }));
                message_ids.push(message_id);
            }
            _ => without_id += 1,
        }
        store.forget_message(&message.id).map_err(store_error)?;
    }
    transaction.commit().map_err(store_error)?;
    if staying == count {
        return Ok(true);
    }

    receipt.threads += 1;
    receipt.message_ids.extend(message_ids);
    receipt.without_id += without_id;
    receipt.years.extend(years);
    Ok(staying > 0)
}

/// Runs a `MoveBack` job. If nothing is found, that is a
/// success: already back, or another device was faster. `false` then.
pub(crate) async fn move_back(
    backend: &dyn mail_proto::AccountBackend,
    message_id: &str,
    from_folder_id: &str,
    to_folder_id: &str,
    unread: bool,
    keyword_removed: Option<&str>,
    keyword_set: Option<&str>,
) -> Result<bool> {
    let (_, from) = parse(from_folder_id)?;
    let (_, to) = parse(to_folder_id)?;

    let mut found = false;
    for location in backend
        .find_by_message_id(&from, message_id)
        .await?
        .locations()
    {
        found = true;
        let mut gone = Vec::new();
        if unread {
            gone.push(mail_proto::Flag::Seen);
        }
        if let Some(word) = keyword_removed {
            gone.push(mail_proto::Flag::Keyword(word.to_owned()));
        }
        let back: Vec<_> = keyword_set
            .map(|word| mail_proto::Flag::Keyword(word.to_owned()))
            .into_iter()
            .collect();
        // It stays in its folder (a new wake time undone): the flags are the
        // whole job, so an error counts and the job runs again.
        if from == to {
            if gone.is_empty() && back.is_empty() {
                continue;
            }
            backend.set_flags(&from, &location.id, &back, &gone).await?;
            continue;
        }
        // First the flags, then the move: afterwards it is under an
        // id we do not know.
        if !(gone.is_empty() && back.is_empty())
            && let Err(error) = backend.set_flags(&from, &location.id, &back, &gone).await
        {
            // A server without custom keywords rejects this. Then
            // the message comes back anyway — more important than the flag.
            tracing::warn!(%error, "Flags while moving back");
        }
        backend.move_message(&from, &location.id, &to).await?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
    use crate::{CoreConfig, Event, EventListener, Keyring};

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

    struct Deaf;

    impl EventListener for Deaf {
        fn on_event(&self, _event: Event) {}
    }

    /// A server without SPECIAL-USE, like GreenMail: archive and trash
    /// are recognised only by name. Records what it was asked to move.
    #[derive(Default)]
    struct NameOnlyServer {
        moved: Mutex<Vec<(String, String, String)>>,
        /// Runs whenever it is asked to move something.
        at_move: Mutex<Option<Box<dyn Fn() + Send>>>,
        /// The Message-IDs it was asked to find (the way back).
        looked_for: Mutex<Vec<String>>,
    }

    fn folder(path: &str) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: path.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[async_trait::async_trait]
    impl mail_proto::AccountBackend for NameOnlyServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![folder("INBOX"), folder("Archive"), folder("Trash")])
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn set_flags(
            &self,
            _: &str,
            _: &str,
            _: &[mail_proto::Flag],
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, from: &str, id: &str, to: &str) -> mail_proto::Result<()> {
            if let Some(look) = &*self.at_move.lock().unwrap() {
                look();
            }
            self.moved
                .lock()
                .unwrap()
                .push((from.into(), id.into(), to.into()));
            Ok(())
        }
        async fn append(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _: &str,
            message_id: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            self.looked_for.lock().unwrap().push(message_id.into());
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
        server: Arc<NameOnlyServer>,
        account: String,
        inbox: String,
        _dir: tempfile::TempDir,
    }

    /// A core with one account at [`NameOnlyServer`] and these messages in the
    /// inbox: (name, thread). The local ids count from 1.
    async fn setup(messages: &[(&str, &str)]) -> Setup {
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
                secret: "x".into(),
            })
            .await
            .expect("create");
        let inbox = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("store");
            store
                .save_folder(&inbox, &account, "INBOX", '/')
                .expect("folder");
            let rows: Vec<_> = messages
                .iter()
                .enumerate()
                .map(|(number, (message, thread))| mail_store::MessageRow {
                    id: format!("{inbox}/{}", number + 1),
                    account_id: account.clone(),
                    folder_id: inbox.clone(),
                    server_id: (number + 1).to_string(),
                    message_id: Some(format!("{message}@beispiel.example")),
                    thread_key: (*thread).into(),
                    subject: (*thread).into(),
                    subject_normalized: (*thread).into(),
                    from_name: None,
                    from_address: "kunde@beispiel.example".into(),
                    sent_at: number as i64 + 1,
                    received_at: None,
                    auto_submitted: None,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                })
                .collect();
            store.write_messages(&rows).expect("write");
        }
        let server = Arc::new(NameOnlyServer::default());
        core.saved_backends()
            .expect("connections")
            .insert(account.clone(), server.clone());
        Setup {
            core,
            server,
            account,
            inbox,
            _dir: dir,
        }
    }

    /// Makes the store fail on the job for the message with this local id, as
    /// a full disk would.
    fn break_at(setup: &Setup, number: u32) {
        let store = setup.core.store().expect("store");
        store
            .connection()
            .execute_batch(&format!(
                "CREATE TEMP TRIGGER broken BEFORE INSERT ON queue
                 WHEN NEW.payload_json LIKE '%/INBOX/{number}\"%'
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            ))
            .expect("trigger");
    }

    /// #11816: what had moved before the store failed can be undone.
    #[tokio::test]
    async fn a_move_that_stops_halfway_returns_a_receipt_for_what_moved() {
        let setup = setup(&[("a", "a"), ("b", "b"), ("c", "c")]).await;
        break_at(&setup, 3);
        let threads = vec!["a".into(), "b".into(), "c".into()];
        let receipt = setup
            .core
            .put_threads_away(setup.inbox.clone(), threads, FolderRole::Archive)
            .await
            .expect("receipt despite the failure");
        assert_eq!(receipt.threads, 2);
        assert_eq!(
            receipt.message_ids,
            ["a@beispiel.example", "b@beispiel.example"]
        );
        let failure = receipt.failure.clone().expect("the reason");
        assert!(failure.contains("disk full"), "{failure}");
        assert_eq!(setup.server.moved.lock().unwrap().len(), 2);

        // The third is still in the inbox, and the way back exists.
        let left = {
            let store = setup.core.store().expect("store");
            store.messages_in_thread(&setup.inbox, "c").expect("read")
        };
        assert_eq!(left.len(), 1);
        setup.core.undo_move(receipt).await.expect("undo");
        assert_eq!(
            *setup.server.looked_for.lock().unwrap(),
            ["a@beispiel.example", "b@beispiel.example"]
        );
    }

    /// Into several folders at once (#11904): a target that is none does not
    /// stop the others, and when the server hears of the first, the others are
    /// gone locally too. Otherwise a sync in between shows them again.
    #[tokio::test]
    async fn moving_apart_empties_the_folder_before_the_server_is_asked() {
        let setup = setup(&[("a", "a"), ("b", "b"), ("c", "c")]).await;
        let left = |core: &Core, inbox: &str| -> Vec<&'static str> {
            let store = core.store().expect("store");
            ["a", "b", "c"]
                .into_iter()
                .filter(|thread| !store.messages_in_thread(inbox, thread).unwrap().is_empty())
                .collect()
        };
        let seen = Arc::new(Mutex::new(Vec::new()));
        *setup.server.at_move.lock().unwrap() = Some(Box::new({
            let (core, inbox) = (Arc::downgrade(&setup.core), setup.inbox.clone());
            let seen = seen.clone();
            move || {
                let core = core.upgrade().expect("core");
                seen.lock().unwrap().push(left(&core, &inbox));
            }
        }));
        let archive = format!("{}/Archive", setup.account);
        let trash = format!("{}/Trash", setup.account);
        let results = setup
            .core
            .move_threads_apart(
                setup.inbox.clone(),
                vec![
                    (archive.clone(), vec!["a".into()]),
                    ("other/INBOX".into(), vec!["b".into()]),
                    (trash.clone(), vec!["c".into()]),
                ],
            )
            .await;
        assert_eq!(*seen.lock().unwrap(), [["b"], ["b"]]);
        assert!(matches!(results[1], Err(CoreError::InvalidInput { .. })));
        let receipts: Vec<_> = results.into_iter().flatten().collect();
        assert_eq!(receipts.len(), 2);
        assert_eq!(receipts[0].to_folder_id, archive);
        assert_eq!(receipts[1].to_folder_id, trash);

        // Each receipt brings its own back.
        for receipt in receipts {
            setup.core.undo_move(receipt).await.expect("undo");
        }
        assert_eq!(
            *setup.server.looked_for.lock().unwrap(),
            ["a@beispiel.example", "c@beispiel.example"]
        );
    }

    /// The job exists, but the message cannot be taken out of the folder: the
    /// whole thread stays, here and at the server, and is not on the receipt.
    #[tokio::test]
    async fn a_thread_that_cannot_leave_the_folder_is_not_moved() {
        let setup = setup(&[("a", "a"), ("b1", "b"), ("b2", "b")]).await;
        let store = || setup.core.store().expect("store");
        store()
            .connection()
            .execute_batch(
                "CREATE TEMP TRIGGER broken BEFORE DELETE ON messages
                 WHEN OLD.id LIKE '%/INBOX/3'
                 BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )
            .expect("trigger");
        let target = format!("{}/Archive", setup.account);
        let receipt = setup
            .core
            .move_threads(
                setup.inbox.clone(),
                vec!["a".into(), "b".into()],
                target.clone(),
            )
            .await
            .expect("receipt");
        assert_eq!(receipt.threads, 1);
        assert_eq!(receipt.message_ids, ["a@beispiel.example"]);
        assert!(receipt.failure.is_some());
        assert_eq!(setup.server.moved.lock().unwrap().len(), 1);
        let left = store().messages_in_thread(&setup.inbox, "b").expect("read");
        assert_eq!(left.len(), 2);

        // On its own it is an error, and no job is left behind.
        let alone = setup
            .core
            .move_threads(setup.inbox.clone(), vec!["b".into()], target)
            .await;
        assert!(matches!(alone, Err(CoreError::Store { .. })), "{alone:?}");
        assert!(store().jobs(&setup.account, 10).expect("read").is_empty());
    }

    /// Stopped inside a thread: none of it moves, not even the message whose
    /// job had worked. If nothing moved at all, it stays an error.
    #[tokio::test]
    async fn a_thread_never_moves_in_part() {
        let setup = setup(&[("a1", "a"), ("a2", "a")]).await;
        break_at(&setup, 2);
        let target = format!("{}/Archive", setup.account);
        let result = setup
            .core
            .move_threads(setup.inbox.clone(), vec!["a".into()], target)
            .await;
        assert!(matches!(result, Err(CoreError::Store { .. })), "{result:?}");
        let store = setup.core.store().expect("store");
        let left = store.messages_in_thread(&setup.inbox, "a").expect("read");
        assert_eq!(left.len(), 2);
        assert!(store.jobs(&setup.account, 10).expect("read").is_empty());
        assert!(setup.server.moved.lock().unwrap().is_empty());
    }

    /// Asked to move what is no thread, the core says so instead of reporting
    /// success (#2003). Next to a real one, the receipt counts only that.
    #[tokio::test]
    async fn moving_what_is_not_there_is_no_success() {
        let setup = setup(&[("a", "a")]).await;
        let put_away = async |threads: &[&str]| {
            let threads = threads.iter().map(|id| (*id).to_owned()).collect();
            setup
                .core
                .put_threads_away(setup.inbox.clone(), threads, FolderRole::Trash)
                .await
        };
        let nothing = put_away(&["entwurf:x"]).await;
        assert!(
            matches!(nothing, Err(CoreError::NotFound { .. })),
            "{nothing:?}"
        );
        let one = put_away(&["entwurf:x", "a"]).await.expect("the real one");
        assert_eq!(one.threads, 1);
    }

    #[tokio::test]
    async fn file_away_finds_archive_and_trash_by_name_and_returns_a_receipt() {
        let Setup {
            core,
            server,
            account,
            inbox,
            _dir,
        } = setup(&[("a", "a"), ("b", "b")]).await;

        let receipt = core
            .put_threads_away(inbox.clone(), vec!["a".into()], FolderRole::Archive)
            .await
            .expect("archive");
        assert_eq!(receipt.to_folder_id, format!("{account}/Archive"));
        assert_eq!(receipt.message_ids, ["a@beispiel.example"]);
        let receipt = core
            .put_threads_away(inbox.clone(), vec!["b".into()], FolderRole::Trash)
            .await
            .expect("delete");
        assert_eq!(receipt.to_folder_id, format!("{account}/Trash"));
        assert_eq!(
            *server.moved.lock().unwrap(),
            [
                ("INBOX".to_owned(), "1".to_owned(), "Archive".to_owned()),
                ("INBOX".to_owned(), "2".to_owned(), "Trash".to_owned()),
            ]
        );
        assert!(matches!(
            core.put_threads_away(inbox, vec!["a".into()], FolderRole::Sent)
                .await,
            Err(CoreError::InvalidInput { .. })
        ));
    }

    fn info(path: &str, role: FolderRole) -> FolderInfo {
        FolderInfo {
            id: format!("k/{path}"),
            path: path.into(),
            label: path.rsplit('/').next().unwrap_or(path).into(),
            role,
            total: 0,
            unread: 0,
            server_role: None,
            parent_id: None,
        }
    }

    /// Gmail: no archive folder, only `[Gmail]/All Mail` with `\All`. That is where
    /// the core archives (`folder_with_role`), so the UI finds
    /// the archive there too — menu and toolbar do not drift
    /// apart. Trash and Spam come through their roles.
    #[test]
    fn folder_with_role_takes_all_mail_as_archive_at_gmail() {
        let gmail = |path: &str, role: FolderRole, server: Option<&str>| FolderInfo {
            server_role: server.map(str::to_owned),
            ..info(path, role)
        };
        let folder = [
            gmail("INBOX", FolderRole::Inbox, None),
            gmail("[Gmail]/All Mail", FolderRole::Other, Some("all")),
            gmail("[Gmail]/Trash", FolderRole::Trash, Some("trash")),
            gmail("[Gmail]/Spam", FolderRole::Spam, Some("junk")),
            gmail("[Gmail]/Sent Mail", FolderRole::Sent, Some("sent")),
        ];
        let path = |role| folder_info_for_role(&folder, role).map(|o| o.path.as_str());
        assert_eq!(path(FolderRole::Archive), Some("[Gmail]/All Mail"));
        assert_eq!(path(FolderRole::Trash), Some("[Gmail]/Trash"));
        assert_eq!(path(FolderRole::Spam), Some("[Gmail]/Spam"));

        // Without the raw role "All Mail" would be a folder like any other
        // — exactly the gap that showed the menu greyed out.
        let without: Vec<_> = folder
            .iter()
            .cloned()
            .map(|o| FolderInfo {
                server_role: None,
                ..o
            })
            .collect();
        assert!(folder_info_for_role(&without, FolderRole::Archive).is_none());
    }

    /// Without SPECIAL-USE (GreenMail) everything is `FolderRole::Other` — the UI still
    /// finds archive and spam, like the core when putting away.
    #[test]
    fn folder_with_role_finds_by_name() {
        let folder = [
            info("INBOX", FolderRole::Inbox),
            info("Archive", FolderRole::Other),
            info("INBOX/Junk", FolderRole::Other),
            info("Rechnungen gesendet 2024", FolderRole::Other),
        ];
        let path = |role| folder_info_for_role(&folder, role).map(|o| o.path.as_str());
        assert_eq!(path(FolderRole::Archive), Some("Archive"));
        assert_eq!(path(FolderRole::Spam), Some("INBOX/Junk"));
        assert_eq!(path(FolderRole::Trash), None);
        assert_eq!(path(FolderRole::Sent), None);
        assert_eq!(path(FolderRole::Inbox), None);
    }

    /// If the server names the role, it takes precedence over the name.
    #[test]
    fn folder_with_role_prefers_the_server_role() {
        let folder = [
            info("Archiv", FolderRole::Other),
            info("Ablage", FolderRole::Archive),
        ];
        assert_eq!(
            folder_info_for_role(&folder, FolderRole::Archive).map(|o| o.path.as_str()),
            Some("Ablage")
        );
    }

    /// The exported form finds the same folder as `folder_info_for_role`.
    #[test]
    fn folder_for_role_returns_an_owned_copy() {
        let folders = vec![
            info("INBOX", FolderRole::Inbox),
            info("INBOX/Junk", FolderRole::Other),
        ];
        let found = folder_for_role(folders, FolderRole::Spam).map(|o| o.path);
        assert_eq!(found.as_deref(), Some("INBOX/Junk"));
    }
}
