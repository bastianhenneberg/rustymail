//! What goes into the archive goes into the folder of its year (#12026).
//!
//! "Archive / 2024" takes the mail from 2024, on every device and without
//! any setting at the server. Three rules:
//!
//! - **Every message by its own date**, in local time, not the thread by its
//!   newest. So a mail lies where somebody looks for it by its date, and a
//!   reply in January moves nothing that was filed in December.
//! - **The job carries archive and year, not the folder.** Which folder that
//!   is, the queue asks when it runs, and creates it if it is missing. With
//!   JMAP a folder has no id before it exists, so without network nobody
//!   could name it. An older version reads such a job as "into the archive".
//! - **No year folder is no reason to keep the mail.** A server that allows no
//!   folder below the archive gets it into the archive itself, as before.
//!
//! Gmail's "All Mail" is no folder to sort into: archiving there takes the
//! inbox label off, and that is all.

use std::collections::{HashMap, HashSet};

use mail_proto::{AccountBackend, Folder, ProtocolError};
use mail_store::Store;

use crate::core::{Core, folder_with_role, parse};
use crate::drag::store_error;
use crate::error::{CoreError, Result};
use crate::event::Event;

/// Which year a message was filed under. `id` is the Message-ID in a
/// [`crate::MoveReceipt`] and the local id in [`crate::RefusedMoves`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MessageYear {
    pub id: String,
    pub year: i32,
}

/// Archive and year to the path where this run of the queue files.
pub(crate) type FiledPaths = HashMap<(String, i32), String>;

/// The stored role of a year folder.
fn year_role(year: i32) -> String {
    format!("archive/{year}")
}

/// The roles this device needs to know without network, by path.
fn roles_to_store(folders: &[Folder]) -> Vec<(&str, String)> {
    let mut roles = Vec::new();
    let path_of = |path: String| {
        folders
            .iter()
            .find(|folder| folder.path == path)
            .map(|folder| folder.path.as_str())
    };
    if let Some(trash) = folder_with_role(folders, "trash").and_then(path_of) {
        roles.push((trash, "trash".to_owned()));
    }
    let Some(archive) = folder_with_role(folders, "archive").and_then(path_of) else {
        return roles;
    };
    let all_mail = folders
        .iter()
        .any(|folder| folder.path == archive && folder.role.as_deref() == Some("all"));
    if all_mail {
        roles.push((archive, "all".to_owned()));
        return roles;
    }
    roles.push((archive, "archive".to_owned()));
    roles.extend(
        folders
            .iter()
            .filter(|folder| folder.parent.as_deref() == Some(archive))
            .filter(|folder| mail_assistant::is_year_name(&folder.name))
            .map(|folder| (folder.path.as_str(), format!("archive/{}", folder.name))),
    );
    roles
}

fn year_folder_in(folders: &[Folder], archive: &str, year: i32) -> Option<String> {
    let name = year.to_string();
    folders
        .iter()
        .find(|folder| folder.parent.as_deref() == Some(archive) && folder.name == name)
        .map(|folder| folder.path.clone())
}

/// The year under which a message goes into `to_folder_id`; `None` if that is
/// not the archive, or the date is none anybody would look for.
pub(crate) fn filing_year(store: &Store, to_folder_id: &str, sent_at: i64) -> Result<Option<i32>> {
    let role = store.folder_role(to_folder_id).map_err(store_error)?;
    if role.as_deref() != Some("archive") {
        return Ok(None);
    }
    let year = store.local_year(sent_at).map_err(store_error)?;
    Ok(year.filter(|year| mail_assistant::is_year_name(&year.to_string())))
}

/// The folder of that year, as far as this device knows it.
pub(crate) fn known_year_folder(
    store: &Store,
    account_id: &str,
    year: i32,
) -> Result<Option<String>> {
    store
        .folder_with_stored_role(account_id, &year_role(year))
        .map_err(store_error)
}

impl Core {
    /// Remembers the folders the server listed and what archive and trash
    /// are, for the time without network. `true`: some were not known yet.
    pub(crate) fn learn_folders(&self, account_id: &str, folders: &[Folder]) -> Result<bool> {
        let id = |path: &str| format!("{account_id}/{path}");
        let listed: Vec<_> = folders
            .iter()
            .map(|folder| (id(&folder.path), folder.path.clone(), folder.delimiter))
            .collect();
        let roles: Vec<_> = roles_to_store(folders)
            .into_iter()
            .map(|(path, role)| (id(path), role))
            .collect();
        let mut store = self.store()?;
        let known: HashSet<String> = store
            .folder_paths(account_id)
            .map_err(store_error)?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        store
            .save_listed_folders(account_id, &listed)
            .map_err(store_error)?;
        store
            .save_folder_roles(account_id, &roles)
            .map_err(store_error)?;
        Ok(listed.iter().any(|(id, ..)| !known.contains(id)))
    }

    /// As [`Core::learn_folders`], for a list the UI did not ask for: it is
    /// told if there is a folder it cannot know.
    fn learn_and_tell(&self, account_id: &str, folders: &[Folder]) -> Result<()> {
        if self.learn_folders(account_id, folders)? {
            self.listener.on_event(Event::FoldersChanged {
                account_id: account_id.to_owned(),
            });
        }
        Ok(())
    }

    /// The id of the folder that takes what is archived or deleted. Asks the
    /// server; without network the one it named last counts.
    pub(crate) async fn put_away_target(&self, account_id: &str, role: &str) -> Result<String> {
        match self.backend(account_id)?.folders().await {
            Ok(folders) => {
                self.learn_and_tell(account_id, &folders)?;
                folder_with_role(&folders, role)
                    .map(|path| format!("{account_id}/{path}"))
                    .ok_or_else(|| CoreError::NotFound {
                        what: mail_texts::what_folder_with_role(role),
                    })
            }
            Err(error @ ProtocolError::Unreachable(_)) => {
                let store = self.store()?;
                let stored = |role| {
                    store
                        .folder_with_stored_role(account_id, role)
                        .map_err(store_error)
                };
                let known = match stored(role)? {
                    None if role == "archive" => stored("all")?,
                    known => known,
                };
                known.ok_or_else(|| error.into())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The path a message of that year goes to. Creates the folder.
    pub(crate) async fn path_for_year(
        &self,
        backend: &dyn AccountBackend,
        archive_id: &str,
        year: i32,
        filed: &mut FiledPaths,
    ) -> Result<String> {
        let key = (archive_id.to_owned(), year);
        if let Some(path) = filed.get(&key) {
            return Ok(path.clone());
        }
        let (account_id, archive) = parse(archive_id)?;
        let mut folders = backend.folders().await?;
        if year_folder_in(&folders, &archive, year).is_none()
            // Without the archive there is nothing to create a folder in: the
            // move is refused, and the person is told.
            && let Some(parent) = folders.iter().find(|folder| folder.path == archive)
        {
            match backend.create_folder_below(parent, &year.to_string()).await {
                Ok(()) => tracing::info!(year, "year folder created"),
                Err(error @ (ProtocolError::Unreachable(_) | ProtocolError::LoginRejected(_))) => {
                    return Err(error.into());
                }
                Err(error) => tracing::warn!(year, %error, "year folder not created"),
            }
            // Also after a no: another device may have been faster.
            folders = backend.folders().await?;
        }
        self.learn_and_tell(&account_id, &folders)?;
        let path = match year_folder_in(&folders, &archive, year) {
            Some(path) => {
                self.keep_filed_fresh(&account_id, &format!("{account_id}/{path}"));
                path
            }
            None => archive,
        };
        filed.insert(key, path.clone());
        Ok(path)
    }

    /// Where a message filed under that year can be now: its year folder, or
    /// the archive itself if there was none.
    pub(crate) async fn filed_in(
        &self,
        backend: &dyn AccountBackend,
        archive_id: &str,
        year: i32,
    ) -> Result<Vec<String>> {
        let (account_id, archive) = parse(archive_id)?;
        let folders = backend.folders().await?;
        Ok(year_folder_in(&folders, &archive, year)
            .map(|path| format!("{account_id}/{path}"))
            .into_iter()
            .chain([archive_id.to_owned()])
            .collect())
    }

    /// The background syncs only folders that were synced before. Without
    /// this, what was just archived would be missing from the search until
    /// somebody opens the folder.
    fn keep_filed_fresh(&self, account_id: &str, folder_id: &str) {
        if let Ok(mut filed_into) = self.filed_into.lock() {
            filed_into.insert((account_id.to_owned(), folder_id.to_owned()));
        }
    }

    /// The year folders something was filed into since the start.
    pub(crate) fn filed_into(&self, account_id: &str) -> Vec<String> {
        self.filed_into
            .lock()
            .map(|filed_into| {
                filed_into
                    .iter()
                    .filter(|(account, _)| account == account_id)
                    .map(|(_, folder_id)| folder_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "year_folder_tests.rs"]
mod tests;
