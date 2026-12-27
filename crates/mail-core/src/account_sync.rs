//! Syncing a whole account at the press of a button (#11907).
//!
//! The same folders the watcher keeps fresh, only now and with an error that
//! somebody sees. A folder nobody has ever opened gets its unread number, not
//! its mails: once synced it would be polled in the background for good, and
//! one press would do that to every folder of the account.

use std::collections::HashSet;

use crate::core::{Core, store_error};
use crate::error::{CoreError, Result};
use crate::info::FolderRole;

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Syncs an account now: first what waits in the queue, then the folder
    /// list, the inbox and every folder synced before. The lists learn about
    /// it folder by folder through `SyncFinished`.
    ///
    /// If one folder fails, the others still come, and the first error is
    /// returned at the end. Without a connection or login it stops at once
    /// instead of running into the same wall per folder.
    pub async fn sync_account(&self, account_id: String) -> Result<()> {
        self.send_waiting(&account_id).await;
        let mut tried = self.waiting_jobs(&account_id)?;

        // After the queue: a move may have created its target folder.
        let listed = self.folders(account_id.clone()).await?;
        let inbox = listed
            .iter()
            .find(|folder| folder.role == FolderRole::Inbox)
            .map(|folder| folder.id.clone());
        let present: HashSet<&str> = listed.iter().map(|folder| folder.id.as_str()).collect();
        let others = self.folders_kept_fresh(&account_id)?;
        let others = others
            .into_iter()
            // Deleted at the server since: not an error of this sync.
            .filter(|id| present.contains(id.as_str()) && Some(id) != inbox.as_ref());

        let mut first_error = None;
        for folder_id in inbox.iter().cloned().chain(others) {
            // Marked or moved while this runs: that has to reach the server
            // before the folder is read, or the reading undoes it. What has
            // already failed in this run does not get another attempt.
            let new_job = !self.waiting_jobs(&account_id)?.is_subset(&tried);
            let result = self.sync_folder(folder_id.clone(), new_job).await;
            if new_job {
                tried = self.waiting_jobs(&account_id)?;
            }
            match result {
                Ok(()) => {}
                Err(error @ (CoreError::Unreachable { .. } | CoreError::LoginRejected { .. })) => {
                    return Err(error);
                }
                Err(error) => {
                    tracing::warn!(%folder_id, %error, "folder not synced");
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Err(error) = self.refresh_unread(&account_id).await {
            tracing::warn!(%error, "unread numbers not refreshed");
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Core {
    /// The folders that were synced at least once. "Gesendet" belongs to
    /// them, even if nobody ever opened it: otherwise the own replies are
    /// missing from every thread.
    pub(crate) fn folders_kept_fresh(&self, account_id: &str) -> Result<Vec<String>> {
        let mut folders = self
            .store()?
            .synced_folders(account_id)
            .map_err(store_error)?;
        if let Some(sent) = self.new_mail_ledger.sent(account_id)
            && !folders.contains(&sent)
        {
            folders.push(sent);
        }
        for filed_into in self.filed_into(account_id) {
            if !folders.contains(&filed_into) {
                folders.push(filed_into);
            }
        }
        Ok(folders)
    }

    pub(crate) fn waiting_jobs(&self, account_id: &str) -> Result<HashSet<i64>> {
        let jobs = self.store()?.jobs(account_id, 1000).map_err(store_error)?;
        Ok(jobs.into_iter().map(|job| job.id).collect())
    }
}

#[cfg(test)]
#[path = "account_sync_tests.rs"]
mod tests;
