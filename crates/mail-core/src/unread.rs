//! The unread number at a folder (#11674).
//!
//! It is the server's number, not the one of this device: older unread mail
//! that was never fetched counts too, and every device shows the same. Kept
//! is only the part that is not here (`unread_at_server`); the rest is
//! counted from the contents. That is how a local change enters: mark as
//! seen, archive or delete, and the number falls at once, with or without
//! network. Without network the last known part stays.
//!
//! In the target of a move the number only rises once the server has it
//! there: until then nobody knows under which id it will come back.

use std::collections::HashMap;

use mail_proto::AccountBackend;
use mail_store::Store;

use crate::core::{Core, store_error};
use crate::error::Result;
use crate::event::Event;

/// What the server counted, with what was here at the time.
#[derive(Default)]
pub(crate) struct ServerUnread(Vec<Counted>);

struct Counted {
    folder_id: String,
    at_server: u32,
    here: u32,
}

impl ServerUnread {
    /// The numbers that still belong to the contents: if the user has marked
    /// or moved something since the question, the server did not know that
    /// yet, and its number would undo the change on the screen. Then the old
    /// part stays, and the next sync asks again. Call it with the store that
    /// is written to next.
    pub(crate) fn still_valid(self, store: &Store, account_id: &str) -> Result<Vec<(String, u32)>> {
        let mut valid = Vec::new();
        if self.0.is_empty() || !store.jobs(account_id, 1).map_err(store_error)?.is_empty() {
            return Ok(valid);
        }
        for counted in self.0 {
            if store.unread_here(&counted.folder_id).map_err(store_error)? == counted.here {
                valid.push((counted.folder_id, counted.at_server));
            }
        }
        Ok(valid)
    }
}

pub(crate) fn save(store: &Store, unread: &[(String, u32)]) -> Result<()> {
    for (folder_id, count) in unread {
        store
            .save_server_unread(folder_id, *count)
            .map_err(store_error)?;
    }
    Ok(())
}

impl Core {
    /// Asks the server for the numbers of these folders (id and path). An
    /// error is none for the caller: the last known numbers stay.
    pub(crate) async fn ask_unread(
        &self,
        backend: &dyn AccountBackend,
        account_id: &str,
        folders: Vec<(String, String)>,
    ) -> Result<ServerUnread> {
        let here: Vec<u32> = {
            let store = self.store()?;
            // Something the server does not know yet: its number would be the
            // one from before.
            if !store.jobs(account_id, 1).map_err(store_error)?.is_empty() {
                return Ok(ServerUnread::default());
            }
            folders
                .iter()
                .map(|(id, _)| store.unread_here(id).map_err(store_error))
                .collect::<Result<_>>()?
        };
        let paths: Vec<String> = folders.iter().map(|(_, path)| path.clone()).collect();
        let at_server = match backend.unread(&paths).await {
            Ok(at_server) => at_server,
            Err(error) => {
                tracing::debug!(%error, "unread numbers not fetched");
                HashMap::new()
            }
        };
        Ok(ServerUnread(
            folders
                .into_iter()
                .zip(here)
                .filter_map(|((folder_id, path), here)| {
                    Some(Counted {
                        at_server: *at_server.get(&path)?,
                        folder_id,
                        here,
                    })
                })
                .collect(),
        ))
    }

    /// Fetches the numbers of all folders, also of those nobody has opened
    /// yet, and reports the ones that changed.
    pub(crate) async fn refresh_unread(&self, account_id: &str) -> Result<()> {
        let folders = self
            .store()?
            .folder_paths(account_id)
            .map_err(store_error)?;
        let backend = self.backend(account_id)?;
        let unread = self.ask_unread(&*backend, account_id, folders).await?;
        let changed: Vec<String> = {
            let store = self.store()?;
            let before = store.unread_per_folder(account_id).map_err(store_error)?;
            let unread = unread.still_valid(&store, account_id)?;
            save(&store, &unread)?;
            let now = store.unread_per_folder(account_id).map_err(store_error)?;
            unread
                .into_iter()
                .map(|(folder_id, _)| folder_id)
                .filter(|id| before.get(id) != now.get(id))
                .collect()
        };
        for folder_id in changed {
            self.listener.on_event(Event::SyncFinished {
                account_id: account_id.to_owned(),
                folder_id,
                new_ones: 0,
                changed: true,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "unread_tests.rs"]
mod tests;
