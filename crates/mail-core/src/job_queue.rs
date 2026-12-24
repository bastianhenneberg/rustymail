//! Working off the queue, and what a sync must leave alone meanwhile.
//!
//! What was moved or deleted here is gone from the list at once, while the
//! server may not know it yet. Two rules keep it gone (#2005):
//!
//! - **No network is no refusal.** Only an answer from the server counts as a
//!   failed attempt. Every folder's sync works off the queue first, so a phone
//!   without network would otherwise use up all attempts within seconds.
//! - **A sync does not bring back what is on its way** ([`OnTheWay`]).
//!
//! If the server refuses a move for good, the message comes back, and the
//! person is told: never silently.

use std::collections::HashSet;

use mail_proto::AccountBackend;
use mail_store::{Job, Store};
use mail_sync::PendingOperation;

use crate::core::{Core, folder_with_role, parse, split_id};
use crate::drag::store_error;
use crate::error::{CoreError, Result};
use crate::event::Event;

/// A move the server will not carry out, and why.
struct RefusedMove {
    job_id: i64,
    /// Where the message is and stays.
    folder_id: String,
    to_folder_id: String,
    reason: String,
}

impl Core {
    /// See [`Core::process_queue`]. One run per account at a time: two of them
    /// would send the same job twice, and the second answer could look like a
    /// refusal.
    pub(crate) async fn work_off_queue(&self, account_id: &str) -> Result<u32> {
        // Folder ids contain a slash after the account; this is none of them.
        let lock = self.sync_lock(&format!("queue:{account_id}"))?;
        let _locked = lock.lock().await;

        let jobs = self
            .store()?
            .jobs(account_id, u32::MAX)
            .map_err(store_error)?;
        if jobs.is_empty() {
            return Ok(0);
        }

        let backend = self.backend(account_id)?;
        let mut done = 0;
        let mut refused = Vec::new();
        for job in jobs {
            let mut result = self.run_job(backend.as_ref(), &job).await;
            if let Err(CoreError::Unreachable { .. }) = result {
                // Only the kept connection may have died. If the server
                // answers otherwise, once more: every job is repeatable.
                if let Err(error) = backend.folders().await {
                    self.keep_waiting(&job, &error.into())?;
                    break;
                }
                result = self.run_job(backend.as_ref(), &job).await;
            }
            match result {
                Ok(()) => {
                    self.store()?.job_done(job.id).map_err(store_error)?;
                    done += 1;
                }
                // Needs the person; until then every job would fail like this.
                Err(error @ CoreError::LoginRejected { .. }) => {
                    self.keep_waiting(&job, &error)?;
                    break;
                }
                Err(error) => {
                    tracing::warn!(job = job.id, %error, "job failed");
                    self.store()?
                        .job_failed(job.id, &error.to_string())
                        .map_err(store_error)?;
                    let for_good = job.attempts + 1 >= mail_store::MAX_ATTEMPTS
                        || matches!(error, CoreError::NotFound { .. });
                    if for_good {
                        refused.extend(refused_move(&job, error.to_string()));
                    }
                }
            }
        }
        self.give_up(backend.as_ref(), refused).await?;
        Ok(done)
    }

    fn keep_waiting(&self, job: &Job, error: &CoreError) -> Result<()> {
        tracing::debug!(job = job.id, %error, "the queue waits for the server");
        self.store()?
            .job_waits(job.id, &error.to_string())
            .map_err(store_error)
    }

    /// Moves out of a folder that was rebuilt at the server: their ids now
    /// mean other messages, so they must never run.
    pub(crate) async fn give_up_moves_from(
        &self,
        backend: &dyn AccountBackend,
        account_id: &str,
        folder_id: &str,
    ) -> Result<()> {
        let jobs = self
            .store()?
            .jobs(account_id, u32::MAX)
            .map_err(store_error)?;
        let refused = jobs
            .iter()
            .filter_map(|job| refused_move(job, other_epoch().to_string()))
            .filter(|refused| refused.folder_id == folder_id)
            .collect();
        self.give_up(backend, refused).await
    }

    /// Takes refused moves out of the queue, lets the next sync read their
    /// folders again, and tells the person.
    async fn give_up(&self, backend: &dyn AccountBackend, refused: Vec<RefusedMove>) -> Result<()> {
        if refused.is_empty() {
            return Ok(());
        }
        {
            let store = self.store()?;
            // Rolls back when dropped, so on every `?` below.
            let transaction = store
                .connection()
                .unchecked_transaction()
                .map_err(store_error)?;
            for refused in &refused {
                store.job_done(refused.job_id).map_err(store_error)?;
                // The changes since the last sync would not name the message:
                // for the server nothing happened to it.
                store
                    .forget_sync_state(&refused.folder_id)
                    .map_err(store_error)?;
            }
            transaction.commit().map_err(store_error)?;
        }

        let folders = backend.folders().await.unwrap_or_default();
        let trash = folder_with_role(&folders, "trash");
        let mut told: Vec<(&str, &str)> = Vec::new();
        for one in &refused {
            let way = (one.folder_id.as_str(), one.to_folder_id.as_str());
            if told.contains(&way) {
                continue;
            }
            told.push(way);
            let count = refused
                .iter()
                .filter(|other| (other.folder_id.as_str(), other.to_folder_id.as_str()) == way)
                .count() as u64;
            // With JMAP the path is an id nobody can read.
            let name = |path: &str| {
                folders
                    .iter()
                    .find(|folder| folder.path == path)
                    .map_or_else(|| path.to_owned(), |folder| folder.name.clone())
            };
            let (_, from) = parse(&one.folder_id)?;
            let (_, to) = parse(&one.to_folder_id)?;
            let text = if trash.as_ref() == Some(&to) {
                mail_texts::delete_refused(count, name(&from), &one.reason)
            } else {
                mail_texts::move_refused(count, name(&to), name(&from), &one.reason)
            };
            self.listener.on_event(Event::Failure { text });
        }
        Ok(())
    }
}

/// The id belongs to a folder that no longer exists like that.
pub(crate) fn other_epoch() -> CoreError {
    CoreError::NotFound {
        what: mail_texts::what_message_in_rebuilt_folder().to_owned(),
    }
}

fn refused_move(job: &Job, reason: String) -> Option<RefusedMove> {
    let (local_id, to_folder_id) = as_move(job)?;
    let (folder_id, _) = split_id(&local_id).ok()?;
    Some(RefusedMove {
        job_id: job.id,
        folder_id,
        to_folder_id,
        reason,
    })
}

fn as_move(job: &Job) -> Option<(String, String)> {
    match serde_json::from_str(&job.payload_json) {
        Ok(PendingOperation::Move {
            local_id,
            to_folder_id,
        }) => Some((local_id, to_folder_id)),
        _ => None,
    }
}

/// Messages that have left a folder here while the server may still list
/// them. Ask for it BEFORE the question to the server and look at it when
/// writing the answer: in between a move can begin and also finish.
pub(crate) struct OnTheWay {
    folder_id: String,
    /// Server ids with a waiting move when the question went out.
    waiting: HashSet<String>,
    mark: usize,
}

impl OnTheWay {
    pub(crate) fn new(store: &Store, account_id: &str, folder_id: &str) -> Result<Self> {
        let jobs = store.jobs(account_id, u32::MAX).map_err(store_error)?;
        let mut on_the_way = Self {
            folder_id: folder_id.to_owned(),
            waiting: HashSet::new(),
            mark: store.forgotten_count(),
        };
        on_the_way.waiting = jobs
            .iter()
            .filter_map(as_move)
            .filter_map(|(local_id, _)| on_the_way.server_id(&local_id))
            .collect();
        Ok(on_the_way)
    }

    fn server_id(&self, local_id: &str) -> Option<String> {
        local_id
            .strip_prefix(&self.folder_id)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(str::to_owned)
    }

    /// The server ids that must not be written now.
    pub(crate) fn ids(&self, store: &Store) -> HashSet<String> {
        let mut ids = self.waiting.clone();
        ids.extend(
            store
                .forgotten_since(self.mark)
                .iter()
                .filter_map(|local_id| self.server_id(local_id)),
        );
        ids
    }

    /// Takes them out of an answer. `true`: there were some. The state the
    /// answer came with must then not be saved, or nobody would ask for them
    /// again should they stay after all.
    pub(crate) fn hold_back(&self, store: &Store, headers: &mut Vec<mail_proto::Headers>) -> bool {
        let ids = self.ids(store);
        let before = headers.len();
        headers.retain(|header| !ids.contains(&header.id));
        headers.len() < before
    }
}

#[cfg(test)]
#[path = "job_queue_tests.rs"]
mod tests;
