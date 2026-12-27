//! Emptying the trash (#12027).
//!
//! The only place where the app deletes received mail for good. So three rules:
//!
//! - **Deleted is what was counted.** [`Core::trash_contents`] asks the server
//!   which mails lie in the trash, also those never loaded here, and the
//!   person is asked about exactly these. [`Core::empty_trash`] deletes these
//!   ids and no others: what falls into the trash after the question stays.
//! - **Only with a connection.** Nothing goes into the queue. A deletion that
//!   catches up hours later, unseen, cannot be stopped any more.
//! - **What was taken out of the trash stays alive**, even if the server has
//!   not heard of it yet.
//!
//! The server goes first, batch by batch, and only what it has confirmed
//! disappears here. If it breaks off, the rest is still there on both sides.

use std::collections::HashSet;

use mail_proto::AccountBackend;
use mail_store::Store;
use mail_sync::PendingOperation;

use crate::core::{Core, folder_with_role, parse, split_id};
use crate::drag::store_error;
use crate::error::{CoreError, Result};
use crate::event::Event;
use crate::job_queue::other_epoch;

/// So many mails per request: progress is visible, and an interruption leaves
/// little in doubt.
const BATCH: usize = 200;

/// What lies in the trash at the server, as the person is asked about it.
/// Opaque to the UI except for `count`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TrashContents {
    pub folder_id: String,
    pub count: u32,
    pub server_ids: Vec<String>,
    /// Which epoch of the folder the ids belong to (IMAP only).
    pub uidvalidity: Option<u32>,
}

/// How [`Core::empty_trash`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EmptiedTrash {
    pub total: u32,
    /// So many of them are not confirmed as deleted; 0 means all are gone.
    pub left: u32,
    /// Why some are left.
    pub reason: Option<String>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Asks the server what lies in the trash. For the question before
    /// [`Core::empty_trash`]; without network it fails with `Unreachable`.
    pub async fn trash_contents(&self, folder_id: String) -> Result<TrashContents> {
        let (account_id, path) = parse(&folder_id)?;
        // First what was deleted or taken out here a moment ago.
        if let Err(error) = self.process_queue(account_id.clone()).await {
            tracing::debug!(%error, "queue not empty before counting the trash");
        }
        let backend = self.backend(&account_id)?;
        only_the_trash(&*backend, &path).await?;
        let mut list = backend.ids(&path).await?;
        let taken_out = taken_out(&*self.store()?, &account_id, &folder_id)?;
        list.ids.retain(|id| !taken_out.contains(id));
        Ok(TrashContents {
            folder_id,
            count: list.ids.len() as u32,
            server_ids: list.ids,
            uidvalidity: list.uidvalidity,
        })
    }

    /// Deletes these mails for good, at the server and here. Only call this
    /// after the person has confirmed it.
    ///
    /// Reports `Event::TrashProgress` after every batch, and `SyncFinished`
    /// so that lists read again. An error means that nothing was deleted; if
    /// it breaks off halfway, `EmptiedTrash::left` says how many remain.
    pub async fn empty_trash(&self, contents: TrashContents) -> Result<EmptiedTrash> {
        let folder_id = contents.folder_id;
        let (account_id, path) = parse(&folder_id)?;
        let backend = self.backend(&account_id)?;
        only_the_trash(&*backend, &path).await?;

        let ids = contents.server_ids;
        let total = ids.len();
        let (mut done, mut left) = (0, 0);
        let mut reason = None;
        for batch in ids.chunks(BATCH) {
            match self
                .delete_batch(&*backend, &folder_id, contents.uidvalidity, batch)
                .await
            {
                Ok((kept, refused)) => {
                    done += batch.len();
                    left += kept;
                    reason = reason.or(refused);
                }
                Err(error) => {
                    // Nobody knows how far the server got with this batch.
                    let open = &ids[done..];
                    let still_there = self
                        .look_what_is_left(&*backend, &folder_id, contents.uidvalidity, open)
                        .await
                        .unwrap_or(open.len());
                    if done == 0 && still_there == total {
                        return Err(error);
                    }
                    left += still_there;
                    reason = Some(error.to_string());
                    break;
                }
            }
            self.listener.on_event(Event::TrashProgress {
                folder_id: folder_id.clone(),
                done: done as u32,
                total: total as u32,
            });
        }
        tracing::info!(%folder_id, total, left, "emptied the trash");
        // Brings what has arrived since the question, and the unread number.
        if let Err(error) = self.sync_folder(folder_id, false).await {
            tracing::debug!(%error, "trash not synced after emptying it");
        }
        Ok(EmptiedTrash {
            total: total as u32,
            left: left as u32,
            reason,
        })
    }
}

impl Core {
    /// Deletes one batch at the server, then here. Returns how many the
    /// server kept, and why.
    async fn delete_batch(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        uidvalidity: Option<u32>,
        batch: &[String],
    ) -> Result<(usize, Option<String>)> {
        let (account_id, path) = parse(folder_id)?;
        // A sync that has asked before and writes afterwards would bring them
        // back.
        let lock = self.sync_lock(folder_id)?;
        let _locked = lock.lock().await;

        let taken_out = taken_out(&*self.store()?, &account_id, folder_id)?;
        let wanted: Vec<String> = batch
            .iter()
            .filter(|id| !taken_out.contains(*id))
            .cloned()
            .collect();
        if wanted.is_empty() {
            return Ok((0, None));
        }
        let deletion = backend
            .delete_from_trash(&path, uidvalidity, &wanted)
            .await?
            .ok_or_else(other_epoch)?;
        self.forget_deleted(&account_id, folder_id, &deletion.gone)?;
        Ok((wanted.len() - deletion.gone.len(), deletion.refused))
    }

    /// After an interruption: which of `open` does the server still have? The
    /// others are removed here as well.
    async fn look_what_is_left(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        uidvalidity: Option<u32>,
        open: &[String],
    ) -> Result<usize> {
        let (account_id, path) = parse(folder_id)?;
        let lock = self.sync_lock(folder_id)?;
        let _locked = lock.lock().await;
        let list = backend.ids(&path).await?;
        if list.uidvalidity != uidvalidity {
            return Err(other_epoch());
        }
        let there: HashSet<String> = list.ids.into_iter().collect();
        let gone: Vec<String> = open
            .iter()
            .filter(|id| !there.contains(*id))
            .cloned()
            .collect();
        self.forget_deleted(&account_id, folder_id, &gone)?;
        Ok(open.len() - gone.len())
    }

    fn forget_deleted(&self, account_id: &str, folder_id: &str, gone: &[String]) -> Result<()> {
        if gone.is_empty() {
            return Ok(());
        }
        {
            let store = self.store()?;
            // Rolls back when dropped, so on every `?` below.
            let transaction = store
                .connection()
                .unchecked_transaction()
                .map_err(store_error)?;
            for id in gone {
                store
                    .forget_message(&format!("{folder_id}/{id}"))
                    .map_err(store_error)?;
            }
            transaction.commit().map_err(store_error)?;
        }
        self.listener.on_event(Event::SyncFinished {
            account_id: account_id.to_owned(),
            folder_id: folder_id.to_owned(),
            new_ones: 0,
            changed: true,
        });
        Ok(())
    }
}

/// The server is asked, not the caller believed: a wrong folder id must not
/// delete an inbox.
async fn only_the_trash(backend: &dyn AccountBackend, path: &str) -> Result<()> {
    let folders = backend.folders().await?;
    if folder_with_role(&folders, "trash").as_deref() == Some(path) {
        return Ok(());
    }
    Err(CoreError::InvalidInput {
        reason: mail_texts::only_the_trash_can_be_emptied().to_owned(),
    })
}

/// The server ids that have left the trash here while the server may not know
/// it yet.
///
/// An undone deletion is found by its Message-ID, not by an id. While one is
/// waiting, nobody can say which mail it means, so nothing is deleted.
fn taken_out(store: &Store, account_id: &str, folder_id: &str) -> Result<HashSet<String>> {
    let mut ids = HashSet::new();
    for job in store.jobs(account_id, u32::MAX).map_err(store_error)? {
        match serde_json::from_str(&job.payload_json) {
            Ok(PendingOperation::Move { local_id, .. }) => {
                let (from, id) = split_id(&local_id)?;
                if from == folder_id {
                    ids.insert(id);
                }
            }
            Ok(PendingOperation::MoveBack { from_folder_id, .. })
                if from_folder_id == folder_id =>
            {
                return Err(CoreError::InvalidInput {
                    reason: mail_texts::trash_undo_is_waiting().to_owned(),
                });
            }
            _ => {}
        }
    }
    Ok(ids)
}

#[cfg(test)]
#[path = "empty_trash_tests.rs"]
mod tests;
