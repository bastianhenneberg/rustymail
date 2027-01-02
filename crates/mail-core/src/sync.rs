//! Fetch headers, assign them to threads, save them.
//!
//! The separation that matters: **here** someone talks to the server, and
//! **only here**. The thread list reads exclusively from the database. A
//! list that reaches into the network itself has nothing to show when the
//! network is missing — and it shows gaps while paging as soon as someone
//! else moves something in the mailbox.

use std::collections::HashSet;

use mail_proto::{Changes, Flag, Headers, SyncState};
use mail_store::{FlagState, FolderSyncState, MessageRow, References, Store, StoreError};
use mail_sync::threading::{self, KnownThreads, ThreadInput};

use crate::correspondents;
use crate::event::NewMessage;

/// How far the subject fallback may look: four weeks before and after the
/// message.
///
/// Without a limit, a reply with the subject "Angebot" attaches to whichever
/// matter happened to be called that first — even if it is two years old.
const SUBJECT_WINDOW_MS: i64 = 28 * 24 * 60 * 60 * 1000;

/// What the database already knows. The own batch need NOT be tracked here
/// — `group` computes the batch as a whole and knows its members itself.
struct Memory<'a> {
    store: &'a Store,
    now_ms: i64,
}

impl KnownThreads for Memory<'_> {
    fn by_message_id(&self, message_id: &str) -> Option<String> {
        self.store.thread_by_message_id(message_id).ok().flatten()
    }

    fn by_subject(&self, normalized_subject: &str, sent_at: i64) -> Option<String> {
        self.store
            .thread_by_subject(
                normalized_subject,
                // A clock that runs fast does not make the message younger.
                sent_at.min(self.now_ms) - SUBJECT_WINDOW_MS,
                sent_at + SUBJECT_WINDOW_MS,
            )
            .ok()
            .flatten()
    }

    fn replying_to(&self, message_id: &str) -> Vec<String> {
        self.store
            .threads_referencing(message_id)
            .unwrap_or_default()
    }
}

/// What the sync changed. Nobody reads it yet — the return value is here so
/// that the caller CAN report it as soon as the UI has a place for it.
#[allow(dead_code)]
pub struct SyncOutcome {
    pub written: usize,
    pub merged: usize,
    /// What was not in the folder before this batch and is unread — without
    /// drafts. Whether that becomes a notification is up to the core (inbox?
    /// first sync?).
    pub new_unread: Vec<NewMessage>,
}

/// Assigns a whole batch of headers and writes it.
///
/// The batch is computed as a whole, not message by message. The difference
/// is not academic: a reply and its original mail often carry the same
/// second, and processing them one at a time depends on the chance of the
/// order. That is exactly where the first version failed — three messages
/// became three threads instead of two.
pub fn file(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    headers: Vec<Headers>,
    now_ms: i64,
) -> Result<SyncOutcome, mail_store::StoreError> {
    let batch: Vec<ThreadInput> = headers
        .iter()
        .map(|header| ThreadInput {
            message_id: header.message_id.clone(),
            in_reply_to: header.in_reply_to.clone(),
            references: header.references.clone(),
            subject: header.subject.clone(),
            sent_at: header.sent_at,
        })
        .collect();

    // BEFORE writing: afterwards the contents know everything, and JMAP also
    // delivers changed messages that are not new.
    let known: HashSet<String> = store.server_ids(folder_id)?.into_iter().collect();

    let grouping = {
        let memory = Memory { store, now_ms };
        threading::group(&batch, &memory)
    };

    let rows: Vec<MessageRow> = headers
        .iter()
        .zip(&grouping.key)
        .map(|(header, key)| MessageRow {
            // The id must be stable: the same sync must not create the same
            // message twice, and after a restart it must have exactly the
            // same name again.
            id: format!("{folder_id}/{}", header.id),
            account_id: account_id.to_owned(),
            folder_id: folder_id.to_owned(),
            server_id: header.id.clone(),
            message_id: header.message_id.as_deref().map(threading::clean_id),
            thread_key: key.clone(),
            subject: header.subject.clone(),
            subject_normalized: threading::normalize_subject(&header.subject),
            from_name: header.from_name.clone(),
            from_address: header.from.clone(),
            sent_at: header.sent_at,
            received_at: header.received_at,
            auto_submitted: Some(header.auto_submitted.clone()),
            size: header.size,
            flags: flags_as_text(&header.flags),
            seen: header.flags.contains(&Flag::Seen),
            flagged: header.flags.contains(&Flag::Flagged),
            // Determined afterwards by `Core::detect_attachments`.
            has_attachment: false,
            recipients: Some(correspondents::as_json(
                &correspondents::addresses(&header.to),
                &correspondents::addresses(&header.cc),
            )),
        })
        .collect();

    store.write_messages(&rows)?;
    save_references(store, folder_id, &headers)?;

    let mut merged = 0;
    for (from, to) in &grouping.merges {
        merged += store.merge_threads(&[from.clone()], to)?;
    }

    // The thread as it is called after the merge — otherwise a click on the
    // notification would open a key that no longer exists.
    let is_final = |key: &str| {
        grouping
            .merges
            .iter()
            .find(|(from, _)| from == key)
            .map_or_else(|| key.to_owned(), |(_, to)| to.clone())
    };
    let new_unread = headers
        .iter()
        .zip(&rows)
        .filter(|(header, _)| {
            !known.contains(&header.id)
                && !header.flags.contains(&Flag::Seen)
                && !header.flags.contains(&Flag::Draft)
        })
        .map(|(header, row)| NewMessage {
            local_id: row.id.clone(),
            thread_id: is_final(&row.thread_key),
            from: correspondents::display_name(&crate::info::Address {
                name: header.from_name.clone(),
                address: header.from.clone(),
            }),
            subject: header.subject.clone(),
            sent_at: header.sent_at,
        })
        .collect();

    Ok(SyncOutcome {
        written: rows.len(),
        merged,
        new_unread,
    })
}

/// Like `file`, for mail that was at the server all along and only now comes
/// onto the device (backfill, server search). The unread ones among it were
/// already in the folder's number; it must not grow by them (#11674).
pub fn file_older(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    headers: Vec<Headers>,
    now_ms: i64,
) -> Result<SyncOutcome, StoreError> {
    let before = store.unread_here(folder_id)?;
    let filed = file(store, account_id, folder_id, headers, now_ms)?;
    let came_here = store.unread_here(folder_id)?.saturating_sub(before);
    store.unread_came_here(folder_id, came_here)?;
    Ok(filed)
}

/// Saves what these messages reply to — in case their original mail is only
/// backfilled later.
pub fn save_references(
    store: &mut Store,
    folder_id: &str,
    headers: &[Headers],
) -> Result<(), StoreError> {
    let references: Vec<References> = headers
        .iter()
        .map(|header| References {
            server_id: header.id.clone(),
            message_ids: header
                .in_reply_to
                .iter()
                .chain(&header.references)
                .map(|value| threading::clean_id(value))
                .filter(|value| !value.is_empty())
                .collect(),
        })
        .collect();
    store.write_references(folder_id, &references)
}

/// What a sync changed in the local contents.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// How many headers the server delivered — what went over the network,
    /// not merely what was new.
    pub headers: usize,
    /// Known messages whose flags changed.
    pub flags: usize,
    /// Messages removed locally (deleted or moved at the server).
    pub removed: usize,
    /// Previously unknown and unread (see [`SyncOutcome::new_unread`]).
    pub new_unread: Vec<NewMessage>,
}

impl Synced {
    /// Together with what else the same sync brought.
    pub fn add(&mut self, other: Synced) {
        self.headers += other.headers;
        self.flags += other.flags;
        self.removed += other.removed;
        self.new_unread.extend(other.new_unread);
    }
}

/// Checks the UIDVALIDITY the server reports right now against the saved one.
///
/// Returns `Some((old, deleted))` if the folder was discarded: every stored
/// UID then points to a different message — or to none. The sync state goes
/// with the folder (see `Store::reset_folder`), otherwise the next sync would
/// skip everything below a UIDNEXT that belongs to a different folder.
pub fn check_uidvalidity(
    store: &Store,
    folder_id: &str,
    from_server: u32,
) -> Result<Option<(u32, usize)>, StoreError> {
    match store.uidvalidity(folder_id)? {
        Some(old) if old != from_server => {
            let deleted = store.reset_folder(folder_id, from_server)?;
            Ok(Some((old, deleted)))
        }
        Some(_) => Ok(None),
        None => {
            store.save_uidvalidity(folder_id, from_server)?;
            Ok(None)
        }
    }
}

/// The full path: file a page of headers and save the sync state.
///
/// `complete` means: the page contains EVERYTHING in the folder (there is no
/// further one). Only then can one conclude from it that a locally known
/// message is missing at the server. With a partial page the missing one may
/// just be further back. And whether the folder lies entirely on the device
/// is settled afterwards only by the full page: behind a partial page there
/// may be a gap after a long absence.
pub fn apply_page(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    headers: Vec<Headers>,
    complete: bool,
    state: Option<&SyncState>,
    now_ms: i64,
) -> Result<Synced, StoreError> {
    let delivered = headers.len();
    let on_page: HashSet<&str> = headers.iter().map(|header| header.id.as_str()).collect();
    let not_on_page: Vec<String> = store
        .server_ids(folder_id)?
        .into_iter()
        .filter(|id| !on_page.contains(id.as_str()))
        .collect();
    // Nobody has asked about these older ones since the previous state. With
    // the new HIGHESTMODSEQ the server would from then on only name what
    // changes after it, and their flags would stay wrong for good. Without
    // it the next sync compares all of them once.
    let older_unchecked = !complete && !not_on_page.is_empty();
    let removed = if complete {
        store.remove_messages(folder_id, &not_on_page)?
    } else {
        0
    };

    let filed = file(store, account_id, folder_id, headers, now_ms)?;

    if let Some(state) = state {
        let mut state = as_folder_sync_state(state);
        if older_unchecked {
            state.highestmodseq = None;
        }
        store.save_folder_sync_state(folder_id, &state, now_ms)?;
        store.save_complete(folder_id, complete)?;
    }

    Ok(Synced {
        headers: delivered,
        flags: 0,
        removed,
        new_unread: filed.new_unread,
    })
}

/// The short path: only what has happened since the saved sync state.
///
/// Order: first remove, then flags, then what is new. An id that is gone AND
/// new does not exist (UIDs are not reused, JMAP ids neither) — but should a
/// server do it anyway, the new one wins because it is written last.
pub fn apply_changes(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    changes: Changes,
    now_ms: i64,
) -> Result<Synced, StoreError> {
    let removed = store.remove_messages(folder_id, &changes.removed)?;

    let states: Vec<FlagState> = changes
        .flags
        .iter()
        .map(|(id, flags)| FlagState {
            server_id: id.clone(),
            flags: flags_as_text(flags),
            seen: flags.contains(&Flag::Seen),
            flagged: flags.contains(&Flag::Flagged),
        })
        .collect();
    let flags = store.update_flags(folder_id, &states)?;

    let delivered = changes.headers.len();
    let mut new_unread = Vec::new();
    if delivered > 0 {
        new_unread = file(store, account_id, folder_id, changes.headers, now_ms)?.new_unread;
    }

    store.save_folder_sync_state(
        folder_id,
        &as_folder_sync_state(&changes.sync_state),
        now_ms,
    )?;

    Ok(Synced {
        headers: delivered,
        flags,
        removed,
        new_unread,
    })
}

pub fn as_folder_sync_state(state: &SyncState) -> FolderSyncState {
    FolderSyncState {
        uidvalidity: state.uidvalidity,
        uidnext: state.uidnext,
        count: state.count,
        highestmodseq: state.highestmodseq,
        state: state.state.clone(),
    }
}

pub fn as_sync_state(state: &FolderSyncState) -> SyncState {
    SyncState {
        uidvalidity: state.uidvalidity,
        uidnext: state.uidnext,
        count: state.count,
        highestmodseq: state.highestmodseq,
        state: state.state.clone(),
    }
}

/// Whether a saved sync state supports a change path at all. Without UIDNEXT
/// (IMAP) and without `state` (JMAP) there is nothing to ask against.
pub fn state_supports_changes(state: &FolderSyncState) -> bool {
    state.uidnext.is_some() || state.state.is_some()
}

fn flags_as_text(flags: &[Flag]) -> String {
    flags.iter().map(flag_as_text).collect::<Vec<_>>().join(",")
}

fn flag_as_text(flag: &Flag) -> String {
    match flag {
        Flag::Seen => "gelesen".to_owned(),
        Flag::Flagged => "markiert".to_owned(),
        Flag::Answered => "beantwortet".to_owned(),
        Flag::Forwarded => "weitergeleitet".to_owned(),
        Flag::Draft => "entwurf".to_owned(),
        Flag::Deleted => "geloescht".to_owned(),
        Flag::Keyword(name) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_store::AccountRow;

    const FOLDER: &str = "k1/INBOX";
    const NOW: i64 = 1_765_706_400_000;

    fn store() -> Store {
        let store = Store::in_memory().expect("database");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.example".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        store
            .save_folder(FOLDER, "k1", "INBOX", '/')
            .expect("folder");
        store
    }

    fn header(id: &str, flags: Vec<Flag>) -> Headers {
        Headers {
            id: id.into(),
            message_id: Some(format!("<{id}@beispiel.example>")),
            in_reply_to: None,
            references: Vec::new(),
            subject: format!("Nachricht {id}"),
            from_name: Some("Lena Sommer".into()),
            from: "a@beispiel.example".into(),
            to: vec![mail_proto::Address {
                name: Some("Eva Klein".into()),
                address: "eva@beispiel.example".into(),
            }],
            cc: Vec::new(),
            sent_at: NOW,
            received_at: None,
            auto_submitted: "no".into(),
            size: 100,
            flags,
        }
    }

    fn imap_sync_state(uidnext: u32, count: u32) -> SyncState {
        SyncState {
            uidvalidity: Some(7),
            uidnext: Some(uidnext),
            count: Some(count),
            highestmodseq: None,
            state: None,
        }
    }

    /// (id, seen, flagged), sorted by id.
    fn contents(store: &Store) -> Vec<(String, bool, bool)> {
        let mut command = store
            .connection()
            .prepare(
                "SELECT server_id, seen, flagged FROM messages
                 WHERE folder_id = ?1 ORDER BY CAST(server_id AS INTEGER)",
            )
            .expect("query");
        command
            .query_map([FOLDER], |z| Ok((z.get(0)?, z.get(1)?, z.get(2)?)))
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    /// A folder with 1, 2, 3 — as the first full sync lays it down.
    fn read_in() -> Store {
        let mut store = store();
        assert_eq!(check_uidvalidity(&store, FOLDER, 7).expect("check"), None);
        apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![
                header("3", vec![]),
                header("2", vec![]),
                header("1", vec![]),
            ],
            true,
            Some(&imap_sync_state(4, 3)),
            NOW,
        )
        .expect("read in");
        store
    }

    #[test]
    fn sync_stores_the_sender_name() {
        let store = read_in();
        let thread = &store.threads(FOLDER, None, 1).expect("list")[0].thread_key;
        let sender = store
            .other_senders("k1", Some(FOLDER), thread, "test@beispiel.example")
            .expect("read")
            .remove(0);
        assert_eq!(sender.name.as_deref(), Some("Lena Sommer"));
        assert_eq!(sender.address, "a@beispiel.example");
        let to = store.recipients_of_newest(FOLDER, thread).expect("read");
        assert_eq!(
            to.recipients.as_deref(),
            Some(r#"[[["Eva Klein","eva@beispiel.example"]],[]]"#)
        );
    }

    #[test]
    fn without_a_sync_state_no_change_path_works_and_the_full_one_saves_it() {
        let store = store();
        let state = store
            .folder_sync_state(FOLDER)
            .expect("read")
            .expect("folder");
        assert!(
            !state_supports_changes(&state),
            "a fresh folder has no sync state"
        );

        let store = read_in();
        let state = store
            .folder_sync_state(FOLDER)
            .expect("read")
            .expect("folder");
        assert!(state_supports_changes(&state));
        assert_eq!(state.uidnext, Some(4));
        assert_eq!(state.count, Some(3));
        assert_eq!(state.uidvalidity, Some(7));
        assert_eq!(contents(&store).len(), 3);
    }

    #[test]
    fn a_new_message_arrives_and_the_sync_state_advances() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                headers: vec![header("4", vec![])],
                sync_state: imap_sync_state(5, 4),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");

        let thread_id = result
            .new_unread
            .first()
            .map(|new| new.thread_id.clone())
            .unwrap_or_default();
        assert_eq!(
            result,
            Synced {
                headers: 1,
                flags: 0,
                removed: 0,
                new_unread: vec![NewMessage {
                    local_id: format!("{FOLDER}/4"),
                    thread_id,
                    from: "Lena Sommer".into(),
                    subject: "Nachricht 4".into(),
                    sent_at: NOW,
                }],
            }
        );
        assert_eq!(contents(&store).len(), 4);
        let state = store
            .folder_sync_state(FOLDER)
            .expect("read")
            .expect("folder");
        assert_eq!(state.uidnext, Some(5));
        assert_eq!(state.count, Some(4));
    }

    #[test]
    fn a_notification_without_a_usable_name_shows_the_address() {
        let mut store = read_in();
        let named = |id: &str, name: Option<&str>| Headers {
            from_name: name.map(Into::into),
            ..header(id, vec![])
        };
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                headers: vec![
                    named("4", None),
                    named("5", Some(" \"\" ")),
                    named("6", Some("\"Sommer, Lena\"")),
                ],
                sync_state: imap_sync_state(7, 6),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");
        let from: Vec<&str> = result
            .new_unread
            .iter()
            .map(|new| new.from.as_str())
            .collect();
        assert_eq!(
            from,
            ["a@beispiel.example", "a@beispiel.example", "Sommer, Lena"]
        );
    }

    #[test]
    fn changed_flags_are_applied_and_unchanged_ones_not_counted() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                flags: vec![
                    ("1".into(), vec![]),
                    ("2".into(), vec![Flag::Seen, Flag::Flagged]),
                    ("3".into(), vec![]),
                ],
                sync_state: imap_sync_state(4, 3),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");

        assert_eq!(result.flags, 1, "only number 2 changed");
        assert_eq!(result.headers, 0, "flags cost no headers");
        assert_eq!(
            contents(&store),
            vec![
                ("1".into(), false, false),
                ("2".into(), true, true),
                ("3".into(), false, false)
            ]
        );
        let flags: String = store
            .connection()
            .query_row(
                "SELECT flags FROM messages WHERE id = 'k1/INBOX/2'",
                [],
                |z| z.get(0),
            )
            .expect("flags");
        assert_eq!(flags, "gelesen,markiert");
    }

    #[test]
    fn deleted_message_disappears_locally_and_foreign_ids_do_no_harm() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                // "99" never existed here — with JMAP, `Email/changes` reports
                // the whole account, not just this folder.
                removed: vec!["2".into(), "99".into()],
                sync_state: imap_sync_state(4, 2),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");

        assert_eq!(result.removed, 1);
        assert_eq!(
            contents(&store),
            vec![("1".into(), false, false), ("3".into(), false, false)]
        );
    }

    #[test]
    fn changed_uidvalidity_discards_messages_and_sync_state() {
        let store = read_in();
        let discarded = check_uidvalidity(&store, FOLDER, 8).expect("check");
        assert_eq!(discarded, Some((7, 3)));

        assert!(contents(&store).is_empty());
        let state = store
            .folder_sync_state(FOLDER)
            .expect("read")
            .expect("folder");
        assert_eq!(state.uidvalidity, Some(8));
        // A UIDNEXT from the old folder would make the change path skip
        // everything below it.
        assert!(
            !state_supports_changes(&state),
            "the old sync state survives: {state:?}"
        );
    }

    /// After a long absence only the newest page is read. The flags of the
    /// older ones on the device were not asked for, so the next sync has to
    /// compare all of them: no HIGHESTMODSEQ to start from (#11673).
    #[test]
    fn a_page_that_leaves_older_mail_out_saves_no_modseq() {
        let state = |uidnext| SyncState {
            highestmodseq: Some(50),
            ..imap_sync_state(uidnext, 4)
        };
        let saved = |store: &Store| {
            let state = store.folder_sync_state(FOLDER).expect("read");
            state.expect("folder").highestmodseq
        };
        let page = |store: &mut Store, ids: &[&str], state: SyncState| {
            let headers = ids.iter().map(|id| header(id, vec![])).collect();
            apply_page(store, "k1", FOLDER, headers, false, Some(&state), NOW).expect("page");
        };

        // On the device: 1, 2, 3.
        let mut store = read_in();
        page(&mut store, &["9", "8"], state(10));
        assert_eq!(saved(&store), None);

        // Everything that is here was on the page.
        page(&mut store, &["9", "8", "3", "2", "1"], state(10));
        assert_eq!(saved(&store), Some(50));
    }

    #[test]
    fn full_page_cleans_up_partial_page_does_not() {
        // Partial page: what is missing may just be further back.
        let mut store = read_in();
        let result = apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![header("3", vec![])],
            false,
            Some(&imap_sync_state(4, 3)),
            NOW,
        )
        .expect("partial page");
        assert_eq!(result.removed, 0);
        assert_eq!(contents(&store).len(), 3);

        // Complete: what is missing no longer exists at the server.
        let result = apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![header("3", vec![])],
            true,
            Some(&imap_sync_state(4, 1)),
            NOW,
        )
        .expect("full page");
        assert_eq!(result.removed, 2);
        assert_eq!(contents(&store), vec![("3".into(), false, false)]);
    }

    /// JMAP delivers changed messages along with their headers. They are not
    /// new — otherwise every "seen" from the phone would ring.
    #[test]
    fn a_delivered_known_message_is_not_new() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                // 2 is known and comes along (unread) once more.
                headers: vec![header("2", vec![]), header("4", vec![])],
                sync_state: imap_sync_state(5, 4),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");

        let new: Vec<&str> = result
            .new_unread
            .iter()
            .map(|new| new.local_id.as_str())
            .collect();
        assert_eq!(new, [format!("{FOLDER}/4")]);
    }

    /// New, but already seen (on the phone, before this sync ran) or a draft:
    /// nothing that should ring.
    #[test]
    fn new_but_seen_or_draft_does_not_count() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                headers: vec![
                    header("4", vec![Flag::Seen]),
                    header("5", vec![Flag::Draft]),
                    header("6", vec![Flag::Flagged]),
                ],
                sync_state: imap_sync_state(7, 6),
                ..Changes::default()
            },
            NOW,
        )
        .expect("apply");

        let new: Vec<&str> = result
            .new_unread
            .iter()
            .map(|new| new.local_id.as_str())
            .collect();
        assert_eq!(new, [format!("{FOLDER}/6")]);
        assert_eq!(
            contents(&store).len(),
            6,
            "everything is written all the same"
        );
    }

    #[test]
    fn sync_stores_when_a_mail_arrived_and_whether_a_program_sent_it() {
        let mut store = store();
        let away = Headers {
            received_at: Some(NOW + 5_000),
            auto_submitted: "auto-replied".into(),
            ..header("1", vec![])
        };
        file(&mut store, "k1", FOLDER, vec![away], NOW).expect("file");
        let stored: (i64, i64, String) = store
            .connection()
            .query_row(
                "SELECT sent_at, received_at, auto_submitted FROM messages",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("row");
        assert_eq!(stored, (NOW, NOW + 5_000, "auto-replied".to_owned()));
    }
}
