//! Ältere Kopfzeilen vom Server nachholen (#11666).
//!
//! Der erste Abgleich holt die neuesten 200 Kopfzeilen eines Ordners, jeder
//! weitere nur Änderungen. Was älter ist, kommt erst, wenn jemand danach
//! fragt: am Ende der Liste oder auf Knopfdruck. Nie von selbst — ein ganzes
//! Postfach gehört nicht ungefragt auf ein Telefon.
//!
//! **Verglichen wird, was fehlt, nicht ab wo.** Eine gemerkte Stelle („bis
//! UID 4711 habe ich alles") stimmt nicht: Die Serversuche legt einzelne alte
//! Mails ab, und nach einem langen Urlaub holt der volle Abgleich wieder nur
//! die neuesten 200 und lässt dahinter eine Lücke. Das Nachholen nimmt immer
//! die neuesten, die beim Server liegen und hier nicht, und schliesst damit
//! auch solche Lücken.
//!
//! Danach sind nachgeholte Mails gewöhnliche Mails: Der Abgleich fragt nach
//! allen bekannten Kennungen, also kommen Flaggen und Löschungen mit.

use std::collections::HashSet;

use crate::core::{Core, FIRST_WINDOW, now_ms, parse, store_error};
use crate::error::{CoreError, Result};
use crate::sync;

/// Was ein Nachholen gebracht hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct BackfillResult {
    /// So viele Mails sind dazugekommen.
    pub new_ones: u32,
    /// Es liegen noch ältere beim Server.
    pub more_at_server: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Holt die nächsten älteren Kopfzeilen eines Ordners vom Server, bis zu
    /// 200. Die Liste liest man danach neu (`gespraechsliste`): Eine ältere
    /// Mail kann auch zu einem Gespräch gehören, das schon dasteht.
    ///
    /// Meldet kein Ereignis und keine neue Post — wer gefragt hat, bekommt
    /// die Antwort hier.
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
            // Nie abgeglichen, oder der Ordner ist beim Server ein anderer
            // geworden: Dann gehören zuerst die neuesten her.
            None => {
                self.sync(folder_id.clone()).await?;
                self.contents(&folder_id)?.saturating_sub(before)
            }
        };
        let more_at_server = self
            .store()?
            .may_have_older(&folder_id, FIRST_WINDOW)
            .map_err(store_error)?;
        tracing::info!(%folder_id, new_ones, more_at_server, "Ältere nachgeholt");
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

    /// `None`: Hier fehlt die Grundlage, der Ordner muss erst abgeglichen
    /// werden. Nur unter der Abgleichsperre des Ordners rufen.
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
        // Hier schon weggeräumt, beim Server noch da: Sie kämen sonst zurück.
        let pending = self.pending_moves(&account_id, folder_id)?;
        let all_done = pending.is_empty();
        known.extend(pending);

        let backend = self.backend(&account_id)?;
        loop {
            let batch = backend
                .backfill(&path, &known, &without_references, FIRST_WINDOW)
                .await?;
            // Andere UIDVALIDITY: Jede Kennung meint dann eine andere Mail.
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
            // Zuerst: Die neuen finden darüber zu ihren Antworten.
            sync::save_references(&mut store, folder_id, &again).map_err(store_error)?;
            sync::file(&mut store, &account_id, folder_id, new_ones, now_ms())
                .map_err(store_error)?;
            store
                .save_complete(folder_id, batch.complete && all_done)
                .map_err(store_error)?;
            // Auf einem Gerät von vor #11666 bringt die erste Runde nur die
            // Bezüge der neuesten Mails — danach weiter, bis etwas Älteres
            // kommt.
            if count > 0 || batch.complete {
                return Ok(Some(count));
            }
            for header in &again {
                without_references.remove(&header.id);
            }
        }
    }

    /// Kennungen aus diesem Ordner, deren Umzug noch in der Warteschlange
    /// steht.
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
