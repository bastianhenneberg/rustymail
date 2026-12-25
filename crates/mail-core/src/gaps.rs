//! The safety net under the sync (#2006): a message that is at the server but
//! not on the device is found and fetched, whatever the reason.
//!
//! The sync only asks for what is new since the last time. A message it once
//! missed is never asked for again; without this check it is missing for good.
//!
//! IMAP only: with JMAP the server itself keeps what this device has seen
//! (`state`). Only when its log does not reach back far enough, `catch_up`
//! goes by the time of the last sync.

use std::collections::HashSet;

use mail_proto::{AccountBackend, Changes};

use crate::core::{Core, FIRST_WINDOW, now_ms, parse, store_error};
use crate::error::{CoreError, Result};
use crate::event::NewMessage;
use crate::job_queue::OnTheWay;
use crate::sync;

/// Per folder once after the start, then at this distance.
const DISTANCE_MS: i64 = 24 * 60 * 60 * 1000;

/// The server's clock and ours, and a mail that was on its way for a while.
const CLOCK_TOLERANCE_MS: i64 = 24 * 60 * 60 * 1000;

/// When a folder is due for the next check.
#[derive(Debug, Clone, Copy)]
pub(crate) enum GapCheck {
    /// Checked then (Unix milliseconds).
    Done(i64),
    /// The last sync left this UID open: look from there on, next time.
    From(u32),
}

/// New mail behind the newest window that no UID and no change log leads to.
pub(crate) struct Rest {
    /// The next page.
    pub(crate) cursor: String,
    /// The last sync (Unix milliseconds): older mail is not new.
    pub(crate) since: i64,
    /// The state saved then.
    pub(crate) before: Option<mail_store::FolderSyncState>,
    /// The one to save when everything is here.
    pub(crate) state: Option<mail_proto::SyncState>,
}

/// What a check brought.
#[derive(Default)]
pub(crate) struct Closed {
    pub(crate) count: usize,
    /// Only those that have just arrived; what turns up after a day or more
    /// is not reported as new.
    pub(crate) new_unread: Vec<NewMessage>,
}

/// The first UID between the last state and the new one that did not come
/// along. Usually it was deleted at once. But a server may also count a UID
/// before the message can be seen (GreenMail, with several senders at once),
/// and the sync never asks for it again.
pub(crate) fn first_hole(asked_from: u32, changes: &Changes) -> Option<u32> {
    let came: HashSet<u32> = changes
        .headers
        .iter()
        .filter_map(|header| header.id.parse().ok())
        .collect();
    (asked_from..changes.sync_state.uidnext?).find(|uid| !came.contains(uid))
}

impl Core {
    /// Compares the ids on the device with those at the server and fetches
    /// what is missing in between. Call only while holding the folder's sync
    /// lock, right after a sync.
    ///
    /// - The sync left a **hole**, or after a long absence a whole block
    ///   behind the newest window: only from there on.
    /// - The folder is on the device **completely**: the count from the last
    ///   sync answers it, without a question to the server.
    /// - Otherwise only the newest window is compared. What is missing below
    ///   it is no gap, but not backfilled yet.
    ///
    /// Not while the sync is still between two batches (`more`): what is
    /// missing then is on its way.
    pub(crate) async fn close_gaps(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        more: bool,
    ) -> Result<Closed> {
        if more {
            return Ok(Closed::default());
        }
        let Some(hole) = self.gap_check_due(folder_id)? else {
            return Ok(Closed::default());
        };
        let closed = self.close_gaps_from(backend, folder_id, hole).await;
        if closed.is_err() {
            // Not checked: the next sync tries again, from the same place.
            match hole {
                Some(uid) => self.look_again(folder_id, uid)?,
                None => drop(self.gap_checks()?.remove(folder_id)),
            }
        }
        closed
    }

    async fn close_gaps_from(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        hole: Option<u32>,
    ) -> Result<Closed> {
        let nothing = Closed::default;
        let (account_id, path) = parse(folder_id)?;
        let (state, mut here, on_the_way, complete) = {
            let store = self.store()?;
            let Some(state) = store.folder_sync_state(folder_id).map_err(store_error)? else {
                return Ok(nothing());
            };
            let here: HashSet<String> = store
                .server_ids(folder_id)
                .map_err(store_error)?
                .into_iter()
                .collect();
            let on_the_way = OnTheWay::new(&store, &account_id, folder_id)?;
            let complete = !store.may_have_older(folder_id).map_err(store_error)?;
            (state, here, on_the_way, complete)
        };
        let (Some(_), Some(uidnext)) = (state.uidvalidity, state.uidnext) else {
            return Ok(nothing());
        };
        here.extend(on_the_way.ids(&*self.store()?));
        if complete && state.count == Some(here.len() as u32) {
            return Ok(nothing());
        }
        let mut uids: Vec<u32> = here.iter().filter_map(|id| id.parse().ok()).collect();
        uids.sort_unstable_by(|left, right| right.cmp(left));
        let from = match uids.get(FIRST_WINDOW as usize - 1) {
            _ if hole.is_some() => hole.unwrap_or(1),
            _ if complete => 1,
            Some(uid) => *uid,
            None => match uids.last() {
                Some(uid) => *uid,
                None => return Ok(nothing()),
            },
        };

        let Some(at_server) = backend
            .new_ids(&path, state.uidvalidity, &from.to_string())
            .await?
        else {
            return Ok(nothing());
        };
        let mut missing: Vec<u32> = at_server
            .ids
            .iter()
            .filter(|id| !here.contains(*id))
            .filter_map(|id| id.parse().ok())
            // What arrived just now is the next sync's business: as new mail.
            .filter(|uid| *uid < uidnext)
            .collect();
        if missing.is_empty() {
            return Ok(nothing());
        }
        missing.sort_unstable_by(|left, right| right.cmp(left));
        let all = missing.len() <= FIRST_WINDOW as usize;
        missing.truncate(FIRST_WINDOW as usize);
        let ids: Vec<String> = missing.iter().map(u32::to_string).collect();
        let Some(mut headers) = backend.headers_of(&path, state.uidvalidity, &ids).await? else {
            return Ok(nothing());
        };

        let mut store = self.store()?;
        on_the_way.hold_back(&store, &mut headers);
        let count = headers.len();
        // The folder's unread number is the server's and knows them already.
        let filed = sync::file_older(&mut store, &account_id, folder_id, headers, now_ms())
            .map_err(store_error)?;
        drop(store);
        tracing::warn!(%folder_id, count, "messages were missing here, fetched");
        if !all && count > 0 {
            // The newest came first, the rest with the next sync.
            self.look_again(folder_id, from)?;
        }
        Ok(Closed {
            count,
            new_unread: match hole {
                Some(_) => filed.new_unread,
                None => Vec::new(),
            },
        })
    }

    /// Fetches the pages from `rest.cursor` on, down to mail from before the
    /// last sync, and only then saves the state. Call only while holding the
    /// folder's sync lock.
    pub(crate) async fn catch_up(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        rest: Rest,
        on_the_way: &OnTheWay,
    ) -> Result<sync::Synced> {
        let (account_id, path) = parse(folder_id)?;
        let mut synced = sync::Synced::default();
        let mut held_back = false;
        let mut cursor = Some(rest.cursor);
        while let Some(from) = cursor.take() {
            let mut page = backend.headers(&path, Some(&from), FIRST_WINDOW).await?;
            // A page may hold single old mails: the date is the sender's.
            let newest = page.headers.iter().map(|header| header.sent_at).max();
            if newest.is_none_or(|newest| newest < rest.since - CLOCK_TOLERANCE_MS) {
                break;
            }
            let mut store = self.store()?;
            held_back |= on_the_way.hold_back(&store, &mut page.headers);
            synced.headers += page.headers.len();
            let filed =
                sync::file_older(&mut store, &account_id, folder_id, page.headers, now_ms())
                    .map_err(store_error)?;
            synced.new_unread.extend(filed.new_unread);
            cursor = page.next_cursor.filter(|next| *next != from);
        }
        let store = self.store()?;
        let current = store.folder_sync_state(folder_id).map_err(store_error)?;
        // Not over a state that was reset meanwhile (`give_up`).
        if let Some(state) = rest.state
            && !held_back
            && current == rest.before
        {
            let mut state = sync::as_folder_sync_state(&state);
            // Nobody has asked about the flags of the older ones.
            state.highestmodseq = None;
            store
                .save_folder_sync_state(folder_id, &state, now_ms())
                .map_err(store_error)?;
            store.save_complete(folder_id, false).map_err(store_error)?;
        }
        Ok(synced)
    }

    /// The next sync looks at everything from `uid` on, or from further down
    /// if something is still open there.
    pub(crate) fn look_again(&self, folder_id: &str, uid: u32) -> Result<()> {
        let mut checks = self.gap_checks()?;
        let from = match checks.get(folder_id) {
            Some(GapCheck::From(open)) => uid.min(*open),
            _ => uid,
        };
        checks.insert(folder_id.to_owned(), GapCheck::From(from));
        Ok(())
    }

    /// Whether it is time again, and from which UID if only the end counts.
    /// Counts as checked from now on.
    fn gap_check_due(&self, folder_id: &str) -> Result<Option<Option<u32>>> {
        let now = now_ms();
        let last = self
            .gap_checks()?
            .insert(folder_id.to_owned(), GapCheck::Done(now));
        Ok(match last {
            Some(GapCheck::From(uid)) => Some(Some(uid)),
            Some(GapCheck::Done(at)) if (0..DISTANCE_MS).contains(&(now - at)) => {
                self.gap_checks()?
                    .insert(folder_id.to_owned(), GapCheck::Done(at));
                None
            }
            _ => Some(None),
        })
    }

    fn gap_checks(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, std::collections::HashMap<String, GapCheck>>> {
        self.gap_check.lock().map_err(|_| CoreError::Store {
            reason: mail_texts::reason_lock_poisoned_syncs().into(),
        })
    }
}

#[cfg(test)]
#[path = "gaps_tests.rs"]
mod tests;
