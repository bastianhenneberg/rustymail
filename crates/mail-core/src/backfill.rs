//! Backfill older headers from the server (#11666).
//!
//! The first sync fetches the newest 200 headers of a folder, every later
//! one only changes. Anything older comes only when someone asks for it:
//! at the end of the list or at the press of a button. Never on its own — a
//! whole mailbox does not belong on a phone unasked.
//!
//! **What is compared is what is missing, not where to start.** A saved
//! position ("I have everything up to UID 4711") is wrong: the server search
//! files single old mails, and after a long holiday the full sync again
//! fetches only the newest 200 and leaves a gap behind them. Backfill always
//! takes the newest ones that are at the server and not here, and so closes
//! such gaps too.
//!
//! After that, backfilled mails are ordinary mails: the sync asks for all
//! known ids, so flags and deletions come along.

use std::collections::HashSet;

use crate::core::{Core, FIRST_WINDOW, now_ms, parse, store_error};
use crate::error::{CoreError, Result};
use crate::sync;

/// What a backfill brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct BackfillResult {
    /// This many mails were added.
    pub new_ones: u32,
    /// There are still older ones at the server.
    pub more_at_server: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Fetches the next older headers of a folder from the server, up to
    /// 200. Read the list again afterwards (`thread_list`): an older
    /// mail can also belong to a thread that is already shown.
    ///
    /// Reports no event and no new mail — whoever asked gets
    /// the answer here.
    pub async fn backfill_older(&self, folder_id: String) -> Result<BackfillResult> {
        let before = self.contents(&folder_id)?;
        let fetched = {
            let lock = self.sync_lock(&folder_id)?;
            let _locked = lock.lock().await;
            let fetched = self.file_missing(&folder_id).await?;
            if fetched.is_some_and(|new_ones| new_ones > 0) {
                let (account_id, path) = parse(&folder_id)?;
                let backend = self.backend(&account_id)?;
                self.detect_attachments(&*backend, &folder_id, &path, 1)
                    .await;
            }
            fetched
        };
        let new_ones = match fetched {
            Some(new_ones) => new_ones,
            // Never synced, or the folder has become a different one at the
            // server: then the newest belong here first.
            None => {
                self.sync(folder_id.clone()).await?;
                self.contents(&folder_id)?.saturating_sub(before)
            }
        };
        let more_at_server = self
            .store()?
            .may_have_older(&folder_id, FIRST_WINDOW)
            .map_err(store_error)?;
        tracing::info!(%folder_id, new_ones, more_at_server, "Backfilled older mails");
        Ok(BackfillResult {
            new_ones,
            more_at_server,
        })
    }
}

impl Core {
    fn contents(&self, folder_id: &str) -> Result<u32> {
        Ok(self
            .store()?
            .server_ids(folder_id)
            .map_err(store_error)?
            .len() as u32)
    }

    /// `None`: the basis is missing here, the folder has to be synced
    /// first. Call only while holding the folder's sync lock.
    async fn file_missing(&self, folder_id: &str) -> Result<Option<u32>> {
        let (account_id, path) = parse(folder_id)?;
        let (mut known, mut without_references, uidvalidity) = {
            let store = self.store()?;
            let state = store.folder_sync_state(folder_id).map_err(store_error)?;
            let Some(state) = state.filter(sync::state_supports_changes) else {
                return Ok(None);
            };
            let known: HashSet<String> = store
                .server_ids(folder_id)
                .map_err(store_error)?
                .into_iter()
                .collect();
            let without_references: HashSet<String> = store
                .without_references(folder_id)
                .map_err(store_error)?
                .into_iter()
                .collect();
            (known, without_references, state.uidvalidity)
        };
        if known.is_empty() {
            return Ok(None);
        }
        // Already moved away here, still at the server: otherwise they would come back.
        let pending = self.pending_moves(&account_id, folder_id)?;
        let all_done = pending.is_empty();
        known.extend(pending);

        let backend = self.backend(&account_id)?;
        loop {
            let batch = backend
                .backfill(&path, &known, &without_references, FIRST_WINDOW)
                .await?;
            // Different UIDVALIDITY: every id then means a different mail.
            if batch.uidvalidity != uidvalidity {
                return Ok(None);
            }
            if batch.headers.is_empty() && !batch.complete {
                return Err(CoreError::Unexpected {
                    reason: format!("{path}: keine Kopfzeilen zu Mails, die der Server nennt"),
                });
            }
            let (again, new_ones): (Vec<_>, Vec<_>) = batch
                .headers
                .into_iter()
                .partition(|header| known.contains(&header.id));
            let count = new_ones.len() as u32;

            let mut store = self.store()?;
            // First: through these the new ones find their replies.
            sync::save_references(&mut store, folder_id, &again).map_err(store_error)?;
            sync::file(&mut store, &account_id, folder_id, new_ones, now_ms())
                .map_err(store_error)?;
            store
                .save_complete(folder_id, batch.complete && all_done)
                .map_err(store_error)?;
            // On a device from before #11666 the first round brings only the
            // references of the newest mails — then go on until something older
            // comes.
            if count > 0 || batch.complete {
                return Ok(Some(count));
            }
            for header in &again {
                without_references.remove(&header.id);
            }
        }
    }

    /// Ids from this folder whose move is still waiting in the queue.
    fn pending_moves(&self, account_id: &str, folder_id: &str) -> Result<Vec<String>> {
        let jobs = self
            .store()?
            .jobs(account_id, u32::MAX)
            .map_err(store_error)?;
        Ok(jobs
            .iter()
            .filter_map(|action| serde_json::from_str(&action.payload_json).ok())
            .filter_map(|operation| match operation {
                mail_sync::PendingOperation::Move { local_id, .. } => local_id
                    .strip_prefix(folder_id)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .map(str::to_owned),
                _ => None,
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "backfill_tests.rs"]
mod tests;
