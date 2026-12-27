//! Working off the queue, and what a sync must leave alone meanwhile.
//!
//! What was moved or deleted here is gone from the list at once, while the
//! server may not know it yet. Two rules keep it gone (#2005):
//!
//! - **No network is no refusal.** Only a "no" from the server counts as a
//!   failed attempt. Every folder's sync works off the queue first, so a phone
//!   without network would otherwise use up all attempts within seconds. The
//!   same goes for "not now", for a day ([`PATIENCE_MS`]).
//! - **A sync does not bring back what is on its way** ([`OnTheWay`]).
//!
//! If the server refuses a move for good, the message comes back, and the
//! person is told: never silently.

use std::collections::HashSet;

use mail_proto::AccountBackend;
use mail_store::{Job, Store};
use mail_sync::PendingOperation;

use crate::core::{Core, folder_with_role, now_ms, parse, split_id};
use crate::drag::{job_text, store_error};
use crate::error::{CoreError, Result};
use crate::event::{Event, RefusedMoves};
use crate::year_folder::{FiledPaths, MessageYear};

/// How long a server that is there may fail to get one job through ("try
/// again later", or the connection dies on it) before that counts as a no.
/// Without an end the message would be hidden here and stay at the server.
const PATIENCE_MS: i64 = 24 * 60 * 60 * 1000;

/// A move the server will not carry out, and why.
struct RefusedMove {
    job_id: i64,
    local_id: String,
    /// Where the message is and stays.
    folder_id: String,
    to_folder_id: String,
    year: Option<i32>,
    reason: String,
    /// The id still means this message, so it can be tried once more.
    repeatable: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Tries the moves from an `Event::MoveRefused` once more, as if the
    /// person had moved or deleted the messages again.
    ///
    /// An error means that nothing was moved, e.g. because the folder was
    /// rebuilt at the server and the ids now mean other messages.
    pub async fn retry_move(&self, refused: RefusedMoves) -> Result<()> {
        let (account_id, _) = parse(&refused.from_folder_id)?;
        {
            let store = self.store()?;
            let epoch = store
                .uidvalidity(&refused.from_folder_id)
                .map_err(store_error)?;
            if epoch != refused.uidvalidity {
                return Err(other_epoch());
            }
            // Rolls back when dropped, so on every `?` below.
            let transaction = store
                .connection()
                .unchecked_transaction()
                .map_err(store_error)?;
            for local_id in refused.local_ids {
                let action = PendingOperation::Move {
                    local_id: local_id.clone(),
                    to_folder_id: refused.to_folder_id.clone(),
                    year: refused
                        .years
                        .iter()
                        .find(|filed| filed.id == local_id)
                        .map(|filed| filed.year),
                };
                store
                    .create_job(&account_id, "verschieben", &job_text(&action)?)
                    .map_err(store_error)?;
                store.forget_message(&local_id).map_err(store_error)?;
            }
            transaction.commit().map_err(store_error)?;
        }
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "queue not empty yet");
        }
        Ok(())
    }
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
        let dead = self.dead_moves(account_id)?;
        if jobs.is_empty() && dead.is_empty() {
            return Ok(0);
        }

        let backend = self.backend(account_id)?;
        self.report_dead_moves(backend.as_ref(), dead).await?;
        let mut done = 0;
        let mut refused = Vec::new();
        let mut filed = FiledPaths::new();
        for job in jobs {
            let mut result = self.run_job(backend.as_ref(), &job, &mut filed).await;
            if let Err(CoreError::Unreachable { .. }) = result {
                // Only the kept connection may have died. If the server
                // answers otherwise, once more: every job is repeatable.
                if let Err(error) = backend.folders().await {
                    self.keep_waiting(&job, &error.into())?;
                    break;
                }
                result = self.run_job(backend.as_ref(), &job, &mut filed).await;
                if let Err(error @ CoreError::Unreachable { .. }) = &result
                    && now_ms() - job.created_at < PATIENCE_MS
                {
                    self.keep_waiting(&job, error)?;
                    continue;
                }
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
                        refused.extend(refused_move(&job, &error));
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
            .filter_map(|job| refused_move(job, &other_epoch()))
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
        for group in by_way(refused) {
            let first = &group[0];
            let count = group.len() as u64;
            let (from, to) = names(&folders, first)?;
            let text = match &to {
                None => mail_texts::delete_refused(count, from, &first.reason),
                Some(to) => mail_texts::move_refused(count, to, from, &first.reason),
            };
            if !first.repeatable {
                self.listener.on_event(Event::Failure { text });
                continue;
            }
            let uidvalidity = self
                .store()?
                .uidvalidity(&first.folder_id)
                .map_err(store_error)?;
            self.listener.on_event(Event::MoveRefused {
                text,
                refused: RefusedMoves {
                    from_folder_id: first.folder_id.clone(),
                    to_folder_id: first.to_folder_id.clone(),
                    uidvalidity,
                    years: group
                        .iter()
                        .filter_map(|one| {
                            Some(MessageYear {
                                id: one.local_id.clone(),
                                year: one.year?,
                            })
                        })
                        .collect(),
                    local_ids: group.into_iter().map(|one| one.local_id).collect(),
                },
            });
        }
        Ok(())
    }

    /// Moves that an earlier version gave up without a word. They must not
    /// run any more: the job does not say which epoch of the folder its id is
    /// from, and by now the person may want to keep the message.
    fn dead_moves(&self, account_id: &str) -> Result<Vec<RefusedMove>> {
        let dead = self.store()?.stuck_jobs(account_id).map_err(store_error)?;
        Ok(dead
            .iter()
            .filter_map(|job| refused_move(job, &other_epoch()))
            .collect())
    }

    /// Says once what became of [`Core::dead_moves`], and removes them.
    async fn report_dead_moves(
        &self,
        backend: &dyn AccountBackend,
        dead: Vec<RefusedMove>,
    ) -> Result<()> {
        if dead.is_empty() {
            return Ok(());
        }
        // Without the names it can wait for the next time.
        let Ok(folders) = backend.folders().await else {
            return Ok(());
        };
        let mut back = Vec::new();
        {
            let store = self.store()?;
            for one in dead {
                store.job_done(one.job_id).map_err(store_error)?;
                // Deleted again in the meantime: nothing to say.
                if store.is_here(&one.local_id).map_err(store_error)? {
                    back.push(one);
                }
            }
        }
        for group in by_way(back) {
            let count = group.len() as u64;
            let (from, to) = names(&folders, &group[0])?;
            let text = match to {
                None => mail_texts::delete_never_arrived(count, from),
                Some(to) => mail_texts::move_never_arrived(count, to, from),
            };
            self.listener.on_event(Event::Failure { text });
        }
        Ok(())
    }
}

/// One group per source and target, in the order they came.
fn by_way(moves: Vec<RefusedMove>) -> Vec<Vec<RefusedMove>> {
    let mut groups: Vec<Vec<RefusedMove>> = Vec::new();
    for one in moves {
        let same_way = groups.iter_mut().find(|group| {
            group[0].folder_id == one.folder_id
                && group[0].to_folder_id == one.to_folder_id
                && group[0].repeatable == one.repeatable
        });
        match same_way {
            Some(group) => group.push(one),
            None => groups.push(vec![one]),
        }
    }
    groups
}

/// The names of source and target; no target means: into the trash. With
/// JMAP the path is an id nobody can read.
fn names(folders: &[mail_proto::Folder], one: &RefusedMove) -> Result<(String, Option<String>)> {
    let name = |path: String| {
        folders
            .iter()
            .find(|folder| folder.path == path)
            .map_or_else(|| path.clone(), |folder| folder.name.clone())
    };
    let (_, from) = parse(&one.folder_id)?;
    let (_, to) = parse(&one.to_folder_id)?;
    let deleted = folder_with_role(folders, "trash").as_ref() == Some(&to);
    Ok((name(from), (!deleted).then(|| name(to))))
}

/// The id belongs to a folder that no longer exists like that.
pub(crate) fn other_epoch() -> CoreError {
    CoreError::NotFound {
        what: mail_texts::what_message_in_rebuilt_folder().to_owned(),
    }
}

fn refused_move(job: &Job, error: &CoreError) -> Option<RefusedMove> {
    let (local_id, to_folder_id, year) = as_move(job)?;
    let (folder_id, _) = split_id(&local_id).ok()?;
    Some(RefusedMove {
        job_id: job.id,
        local_id,
        folder_id,
        to_folder_id,
        year,
        reason: error.to_string(),
        repeatable: !matches!(error, CoreError::NotFound { .. }),
    })
}

fn as_move(job: &Job) -> Option<(String, String, Option<i32>)> {
    match serde_json::from_str(&job.payload_json) {
        Ok(PendingOperation::Move {
            local_id,
            to_folder_id,
            year,
        }) => Some((local_id, to_folder_id, year)),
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
            .filter_map(|(local_id, ..)| on_the_way.server_id(&local_id))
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
pub(crate) mod tests;
