//! Fills in, for mail that was stored before version 20 of the database, when
//! it arrived and whether a program sent it (#12120).
//!
//! New mail brings both with its headers (`sync::file`). A sync never asks for
//! the headers of mail it knows, so older mail would stay without. Hence after
//! each sync of a folder one more question for at most [`BATCH`] of them, the
//! newest first, until none is left. What the server does not answer for (it
//! may be gone there without this device having learned of it) is skipped until
//! the next start.

use std::collections::{HashMap, HashSet};
use std::sync::{MutexGuard, PoisonError};

use mail_proto::AccountBackend;
use mail_store::Arrival;

use crate::core::{Core, store_error};
use crate::error::Result;

/// This many messages per sync of a folder.
const BATCH: u32 = 200;

impl Core {
    /// An error here is not an error of the sync: the values are then missing
    /// until next time.
    pub(crate) async fn fill_in_arrivals(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        path: &str,
    ) {
        match self.fill_in_batch(backend, folder_id, path).await {
            Ok(0) => {}
            Ok(count) => tracing::debug!(%folder_id, count, "arrivals filled in"),
            Err(error) => tracing::warn!(%folder_id, %error, "arrivals not filled in"),
        }
    }

    async fn fill_in_batch(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        path: &str,
    ) -> Result<usize> {
        // Otherwise they would come first every time, and the rest would never
        // have its turn.
        let unanswered = self
            .unanswered()
            .get(folder_id)
            .cloned()
            .unwrap_or_default();
        let (mut ids, uidvalidity) = {
            let store = self.store()?;
            (
                store
                    .without_auto_submitted(folder_id, BATCH + unanswered.len() as u32)
                    .map_err(store_error)?,
                store.uidvalidity(folder_id).map_err(store_error)?,
            )
        };
        ids.retain(|id| !unanswered.contains(id));
        ids.truncate(BATCH as usize);
        if ids.is_empty() {
            return Ok(0);
        }
        // `None`: the folder was rebuilt meanwhile, every UID means another
        // mail. The next sync clears it.
        let Some(headers) = backend.headers_of(path, uidvalidity, &ids).await? else {
            return Ok(0);
        };
        let arrivals: Vec<Arrival> = headers
            .into_iter()
            .map(|header| Arrival {
                server_id: header.id,
                received_at: header.received_at,
                auto_submitted: header.auto_submitted,
            })
            .collect();
        let answered: HashSet<&str> = arrivals.iter().map(|a| a.server_id.as_str()).collect();
        ids.retain(|id| !answered.contains(id.as_str()));
        self.unanswered()
            .entry(folder_id.to_owned())
            .or_default()
            .extend(ids);
        self.store()?
            .fill_in_arrivals(folder_id, &arrivals)
            .map_err(store_error)
    }

    fn unanswered(&self) -> MutexGuard<'_, HashMap<String, HashSet<String>>> {
        self.unanswered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}
