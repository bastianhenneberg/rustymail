//! The facade. Everything the UIs call is here.
//!
//! Rules for this file:
//!
//! 1. **Commands in, infos out.** No accessor functions for single fields,
//!    no handles to inner objects. A core that offers `subject(id)` on its
//!    own gets called several times per row by the list.
//! 2. **Nothing blocking.** Every method that touches network or disk is
//!    `async`; UniFFI turns that into Swift `async` and Kotlin `suspend`.
//! 3. **No panics.** Errors are returned. A panic across the FFI boundary
//!    is undefined behaviour, across JNI it kills the runtime — on the
//!    device both look like a crash without a cause.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

pub(crate) use mail_proto::role::folder_with_role;
use mail_proto::{AccountBackend, ServerAccess};
use mail_store::{AccountRow, Store};
use mail_sync::threading;

use crate::account::{
    AccountArea, AccountChange, AccountSettings, ConnectionSettings, MailProtocol, NewAccount,
    keyring_id, name_or_none,
};
use crate::attachment::{self, AttachmentContent};
use crate::attachment_check;
use crate::body;
use crate::compose::{self, ComposeKind, ComposeTemplate, OutgoingMail};
use crate::error::{CoreError, Result};
use crate::event::EventListener;
use crate::info::Address;
use crate::info::{
    AccountInfo, FolderInfo, FolderRole, Health, MessageInfo, SearchHit, SearchResult, ThreadPage,
    ThreadSummary,
};
use crate::job_queue::OnTheWay;
use crate::keyring::Keyring;
use crate::login::{LOGIN_REQUIRED, Logins, login_required_text};
use crate::search;
use crate::sort_order::{ListFilter, SortOrder};
use crate::sync;
use crate::unread;
use crate::watcher::{self, Watch};

/// This many headers the first sync of a folder fetches, the newest.
/// Older ones do not follow so far (#11666).
pub(crate) const FIRST_WINDOW: u32 = 200;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreConfig {
    /// Where the local database belongs. On mobile the directory assigned by
    /// the platform — the core must not pick one itself.
    pub data_dir: String,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Core {
    store: Mutex<Store>,
    /// One backend per account, reused. Both protocols are built for it:
    /// IMAP keeps its logged-in connection, JMAP its session and its open
    /// HTTPS connections. Whoever builds a new one for every request pays
    /// for connection setup, encryption and login every time — measured on
    /// 2026-12-14 at about 100 ms per step, even for requests that
    /// themselves need only a fraction of that.
    backends: Mutex<HashMap<String, Arc<dyn AccountBackend>>>,
    pub(crate) keyring: Arc<dyn Keyring>,
    pub(crate) listener: Arc<dyn EventListener>,
    /// Running browser logins and the access tokens afterwards.
    pub(crate) logins: Logins,
    /// For the token source in the backends, which has to get back to the core.
    pub(crate) self_ref: Weak<Core>,
    /// One lock per folder for `sync`. The watcher syncs in the background,
    /// the UI when the folder changes — at the same time on the same folder
    /// both would compute from the same old state.
    sync_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// When the server was last checked per account for mail snoozed
    /// elsewhere (`wake_snoozed`).
    pub(crate) snooze_check: Mutex<HashMap<String, i64>>,
    /// When a folder was last checked for gaps (`close_gaps`).
    pub(crate) gap_check: Mutex<HashMap<String, crate::gaps::GapCheck>>,
    /// Per folder the mail the server did not answer for (see `fill_in`).
    pub(crate) unanswered: Mutex<HashMap<String, HashSet<String>>>,
    /// When a sync turns into `NewMail` (see `new_mail`).
    pub(crate) new_mail_ledger: crate::new_mail::NewMailLedger,
    /// What the mailbox assistant is currently doing or has ready per
    /// thread, in memory only.
    pub(crate) assistant_ledger: crate::assistant::AssistantLedger,
    /// Account and id of the year folders filed into (`year_folder.rs`).
    pub(crate) filed_into: Mutex<std::collections::HashSet<(String, String)>>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(
        config: CoreConfig,
        keyring: Arc<dyn Keyring>,
        listener: Arc<dyn EventListener>,
    ) -> Result<Arc<Self>> {
        let dir = PathBuf::from(&config.data_dir);
        std::fs::create_dir_all(&dir).map_err(|error| CoreError::Store {
            reason: mail_texts::reason_dir_not_creatable(dir.display(), error),
        })?;

        let store =
            Store::open(&dir.join("postfach.sqlite3")).map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;

        if let Err(error) = store.clean_up_drafts(now_ms() - crate::draft::TOMBSTONE_KEEP_MS) {
            tracing::warn!(%error, "old drafts not cleaned up");
        }

        let core = Arc::new_cyclic(|self_ref| Self {
            store: Mutex::new(store),
            backends: Mutex::new(HashMap::new()),
            keyring,
            listener,
            logins: Logins::default(),
            self_ref: self_ref.clone(),
            sync_locks: Mutex::new(HashMap::new()),
            filed_into: Mutex::default(),
            snooze_check: Mutex::new(HashMap::new()),
            gap_check: Mutex::new(HashMap::new()),
            unanswered: Mutex::default(),
            new_mail_ledger: Default::default(),
            assistant_ledger: crate::assistant::AssistantLedger::new(&dir),
        });
        #[cfg(feature = "test-support")]
        core.load_test_provider(&dir);
        Ok(core)
    }

    pub async fn accounts(&self) -> Result<Vec<AccountInfo>> {
        let store = self.store()?;
        let rows = store.accounts().map_err(store_error)?;
        let areas = store.account_areas().map_err(store_error)?;
        drop(store);

        Ok(rows
            .into_iter()
            .map(|row| {
                let area = areas.get(&row.id).map_or("", String::as_str);
                as_info(row, AccountArea::from_text(area))
            })
            .collect())
    }

    /// Creates an account and returns its id.
    ///
    /// The order is deliberate: **first the keyring, then the row.** If the
    /// keyring fails, there is no account pointing to a secret that does not
    /// exist — otherwise the UI would show a mailbox that silently refuses
    /// every connection attempt. If, the other way round, the row fails, the
    /// keyring entry is removed again; if it stayed, garbage would pile up
    /// in the user's keyring that nobody can attribute any more.
    pub async fn create_account(&self, draft: NewAccount) -> Result<String> {
        if draft.address.trim().is_empty() {
            return Err(CoreError::NotFound {
                what: mail_texts::what_an_address().into(),
            });
        }

        let id = uuid::Uuid::new_v4().to_string();
        let keyring_key = keyring_id(&id);

        self.keyring
            .write(keyring_key.clone(), draft.secret.clone())?;

        let server_access_json =
            serde_json::to_string(&draft.connection).map_err(|error| CoreError::Store {
                reason: mail_texts::reason_access_not_writable(error),
            })?;

        let row = AccountRow {
            id: id.clone(),
            label: if draft.label.trim().is_empty() {
                draft.address.clone()
            } else {
                draft.label.clone()
            },
            address: draft.address.clone(),
            protocol: draft.protocol.as_text().to_owned(),
            server_access_json: Some(server_access_json),
            keyring_id: Some(keyring_key.clone()),
            last_checked_at: None,
            health: None,
            sender_name: name_or_none(draft.sender_name.clone()),
        };

        let written = self.store().and_then(|store| {
            store.write_account(&row).map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })
        });

        if let Err(error) = written {
            let _ = self.keyring.delete(keyring_key);
            return Err(error);
        }

        Ok(id)
    }

    /// An account's settings, without the secret.
    pub async fn account_settings(&self, account_id: String) -> Result<AccountSettings> {
        let row = self.account_row(&account_id)?;
        let connection = read_connection_settings(&row)?;
        let store = self.store()?;
        let area = store.account_area(&account_id).map_err(store_error)?;
        Ok(AccountSettings {
            id: row.id,
            label: row.label,
            address: row.address,
            sender_name: row.sender_name,
            protocol: MailProtocol::from_text(&row.protocol),
            connection,
            signature: store.signature(&account_id).map_err(store_error)?,
            area: AccountArea::from_text(area.as_deref().unwrap_or_default()),
        })
    }

    /// Which area the account belongs to. Nothing else changes: not the
    /// connection, not the mails. A new account is private, whether it was
    /// created with a password or in the browser.
    ///
    /// Not part of `AccountChange`: that one is about the server access and
    /// makes the account count as unchecked.
    pub async fn set_account_area(&self, account_id: String, area: AccountArea) -> Result<()> {
        let present = self
            .store()?
            .write_account_area(&account_id, area.as_text())
            .map_err(store_error)?;
        if !present {
            return Err(CoreError::NotFound {
                what: mail_texts::what_account(&account_id),
            });
        }
        Ok(())
    }

    /// Changes an account.
    ///
    /// If the account then points to a different server (other protocol,
    /// other host, other user), the local contents are cleared: the stored
    /// ids are not valid there.
    ///
    /// As when creating, the secret is written FIRST and restored if the
    /// row fails — otherwise there would be an account with old connection
    /// settings and a new password that fits no server.
    pub async fn edit_account(&self, account_id: String, mut change: AccountChange) -> Result<()> {
        self.forget_backend(&account_id);
        let address = change.address.trim().to_owned();
        if address.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::account_needs_address().into(),
            });
        }
        if change.connection.host.trim().is_empty() {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::account_needs_server().into(),
            });
        }

        let old = self.account_row(&account_id)?;
        let old_connection = read_connection_settings(&old).ok();
        // Server and server access of an account logged in in the browser
        // belong to the login. A password typed in here would overwrite the
        // refresh token, and the account would be locked out.
        if let Some(before) = old_connection.as_ref().filter(|v| v.provider.is_some()) {
            change.connection = before.clone();
            change.secret = None;
        }
        let new_protocol = change.protocol.as_text();
        let server_changed = old.protocol != new_protocol
            || old_connection.as_ref().is_none_or(|before| {
                before.host != change.connection.host
                    || before.port != change.connection.port
                    || before.username != change.connection.username
                    || before.jmap_session != change.connection.jmap_session
            });

        let keyring_key = old
            .keyring_id
            .clone()
            .unwrap_or_else(|| keyring_id(&account_id));
        let new_secret = change.secret.clone().filter(|secret| !secret.is_empty());
        let old_secret = match &new_secret {
            Some(secret) => {
                let before = self.keyring.read(keyring_key.clone())?;
                self.keyring.write(keyring_key.clone(), secret.clone())?;
                Some(before)
            }
            None => None,
        };

        let server_access_json =
            serde_json::to_string(&change.connection).map_err(|error| CoreError::Store {
                reason: mail_texts::reason_access_not_writable(error),
            })?;
        let row = AccountRow {
            id: account_id.clone(),
            label: if change.label.trim().is_empty() {
                address.clone()
            } else {
                change.label.trim().to_owned()
            },
            address,
            protocol: new_protocol.to_owned(),
            server_access_json: Some(server_access_json),
            keyring_id: Some(keyring_key.clone()),
            // After a change nobody knows whether it still works.
            last_checked_at: None,
            health: None,
            sender_name: name_or_none(change.sender_name),
        };

        let written = self.store().and_then(|store| {
            let store_error = |error: mail_store::StoreError| CoreError::Store {
                reason: error.to_string(),
            };
            store.write_account(&row).map_err(store_error)?;
            if server_changed {
                store
                    .clear_account_contents(&account_id)
                    .map_err(store_error)?;
            }
            Ok(())
        });

        if let Err(error) = written {
            match old_secret {
                Some(Some(before)) => {
                    let _ = self.keyring.write(keyring_key, before);
                }
                Some(None) => {
                    let _ = self.keyring.delete(keyring_key);
                }
                None => {}
            }
            return Err(error);
        }

        if server_changed {
            tracing::info!(%account_id, "account points to a different server — contents cleared");
        }
        Ok(())
    }

    /// Logs in to a saved account, reads and sends nothing, and saves the
    /// result. A failure is not an error here but the result:
    /// `Health::Broken` with the reason.
    pub async fn check_connection(&self, account_id: String) -> Result<Health> {
        // A backend of its own, not the saved one: a check should really
        // log in, not confirm a connection from an hour ago.
        let result = match self.new_backend(&account_id) {
            Ok(backend) => backend.check_connection().await.map_err(CoreError::from),
            Err(error) => Err(error),
        };
        let (health, save) = match result {
            Ok(()) => (Health::Good, "gut".to_owned()),
            Err(_) if self.refused(&account_id).await => (
                Health::LoginRequired {
                    reason: login_required_text().to_owned(),
                },
                LOGIN_REQUIRED.to_owned(),
            ),
            Err(error) => {
                let reason = error.to_string();
                (
                    Health::Broken {
                        reason: reason.clone(),
                    },
                    reason,
                )
            }
        };
        self.store()?
            .save_health(&account_id, &save, now_ms())
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        Ok(health)
    }

    /// Checks connection settings BEFORE they are saved. With `account_id`
    /// and an empty secret, the saved password of that account applies —
    /// when editing, nobody has to type it again in order to check.
    pub async fn check_draft(
        &self,
        draft: NewAccount,
        account_id: Option<String>,
    ) -> Result<Health> {
        let backend = match (draft.secret.is_empty(), account_id) {
            // Logged in in the browser: the saved server access is checked,
            // because the form cannot enter a different one.
            (_, Some(account_id)) if draft.connection.provider.is_some() => {
                self.new_backend(&account_id)?
            }
            (true, Some(account_id)) => build_backend(
                draft.protocol,
                &draft.connection,
                self.server_access(&account_id)?.1,
                None,
            ),
            _ => build_backend(
                draft.protocol,
                &draft.connection,
                draft.secret.clone(),
                None,
            ),
        };
        Ok(match backend.check_connection().await {
            Ok(()) => Health::Good,
            Err(error) => Health::Broken {
                reason: CoreError::from(error).to_string(),
            },
        })
    }

    /// Removes the account, everything attached to it and the keyring entry.
    pub async fn remove_account(&self, account_id: String) -> Result<()> {
        self.forget_backend(&account_id);
        let keyring_key = self
            .store()?
            .account(&account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .and_then(|row| row.keyring_id)
            .unwrap_or_else(|| keyring_id(&account_id));

        let deleted =
            self.store()?
                .delete_account(&account_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

        if !deleted {
            return Err(CoreError::NotFound {
                what: mail_texts::what_account(&account_id),
            });
        }
        self.forget_token(&account_id);

        // The keyring entry is removed AFTER the row and its failure is not
        // passed on: the account is gone, and a secret without an account is
        // unpleasant, but not dangerous. The other order could leave behind
        // an account whose secret is missing.
        if let Err(error) = self.keyring.delete(keyring_key) {
            tracing::warn!(%account_id, %error, "keyring entry left behind");
        }

        Ok(())
    }

    pub async fn folders(&self, account_id: String) -> Result<Vec<FolderInfo>> {
        let backend = self.backend(&account_id)?;
        let folders = backend.folders().await?;
        // If the server names no drafts folder, the one with the usual name
        // applies — the same one the core puts the drafts into.
        let drafts = folder_with_role(&folders, "drafts");
        // Likewise "Gesendet": the own replies of a thread come from it, and
        // the background therefore syncs it as well.
        if let Some(sent) = folder_with_role(&folders, "sent") {
            self.new_mail_ledger
                .save_sent(&account_id, &format!("{account_id}/{sent}"));
        }
        self.learn_folders(&account_id, &folders)?;
        let unread = {
            let store = self.store()?;
            // JMAP delivers its numbers along. IMAP does not and leaves them
            // all at 0; there the syncs ask (`unread.rs`). While a change
            // waits in the queue, the server's number is the old one.
            let counted = folders.iter().any(|folder| folder.unread > 0);
            if counted && store.jobs(&account_id, 1).map_err(store_error)?.is_empty() {
                for folder in &folders {
                    let id = format!("{account_id}/{}", folder.path);
                    store
                        .save_server_unread(&id, folder.unread)
                        .map_err(store_error)?;
                }
            }
            store.unread_per_folder(&account_id).map_err(store_error)?
        };
        // Before the folders are used up: a parent is always one in this
        // list (#11775).
        let parent_ids: HashMap<String, String> = folders
            .iter()
            .filter_map(|folder| {
                let parent = listed_parent(folder, &folders)?;
                Some((folder.path.clone(), format!("{account_id}/{parent}")))
            })
            .collect();

        Ok(folders
            .into_iter()
            .map(|folders| {
                let id = format!("{account_id}/{}", folders.path);
                let unread = unread.get(&id).copied().unwrap_or(0);
                (id, folders, unread)
            })
            .map(|(id, folders, unread)| FolderInfo {
                // The id carries the account along: two accounts both have
                // an INBOX, and the UI holds only this string in its hand.
                id,
                server_role: folders.role.clone(),
                label: folders.name.clone(),
                role: if drafts.as_ref() == Some(&folders.path) {
                    FolderRole::Drafts
                } else if crate::snooze::is_snooze_folder(&folders) {
                    FolderRole::Snoozed
                } else {
                    role(&folders)
                },
                parent_id: parent_ids.get(&folders.path).cloned(),
                path: folders.path,
                total: folders.total,
                unread,
            })
            .inspect(|info| {
                if info.role == FolderRole::Inbox {
                    self.new_mail_ledger.remember_inbox(&account_id, &info.id);
                }
            })
            .collect())
    }

    /// Preloads the bodies of a folder's newest messages, so that opening
    /// does not wait for the server. Returns how many were fetched. Meant for
    /// the background after a sync: an error here is no error for reading —
    /// opening fetches them anyway.
    pub async fn preload(&self, folder_id: String, count: u32) -> Result<u32> {
        let (account_id, path) = parse(&folder_id)?;
        let missing = self
            .store()?
            .without_body(&folder_id, count)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        if missing.is_empty() {
            return Ok(0);
        }
        let count = missing.len() as u32;
        // A connection of its own: with IMAP, opening a mail would otherwise
        // queue up behind 25 to be preloaded.
        let backend = self.new_backend(&account_id)?;
        self.fetch_body(backend.as_ref(), &path, missing).await?;
        Ok(count)
    }

    /// The unread number of every folder, without network: what is unread on
    /// this device plus what only the server has, as of the last sync
    /// (`unread.rs`). For the numbers on the folders after something was read or
    /// synced: fetching the folder list from the server again for that would
    /// mean a new login every time, and that slows down everything running
    /// at the same time.
    pub async fn count_unread(
        &self,
        account_id: String,
    ) -> Result<std::collections::HashMap<String, u32>> {
        self.store()?
            .unread_per_folder(&account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })
    }

    /// A page of thread rows, newest first and unfiltered — **only from the
    /// database**. Whoever wants fresh mail calls `sync` first; whoever
    /// wants to filter or sort uses `thread_list`.
    ///
    /// `marker` is `None` for the first page and otherwise the `next_cursor`
    /// of the previous one. No page numbers: an IMAP folder changes under
    /// one's hands, a cursor survives that.
    pub async fn threads(
        &self,
        folder_id: String,
        marker: Option<String>,
        count: u32,
    ) -> Result<ThreadPage> {
        self.read_list(
            &folder_id,
            ListFilter::All,
            SortOrder::NewestFirst,
            marker.as_deref(),
            count,
            None,
        )
    }

    /// All messages of a thread, oldest first.
    ///
    /// Missing bodies are fetched once and stored. The second opening thus
    /// works without network — and without the wait that a mail otherwise
    /// costs every time over a mobile connection.
    pub async fn thread(&self, folder_id: String, thread_id: String) -> Result<Vec<MessageInfo>> {
        let (account_id, path) = parse(&folder_id)?;
        tracing::debug!(%folder_id, %thread_id, "fetching thread");

        // The own replies are in "Gesendet", not in the opened folder.
        // Without them half of every thread is missing, and other people's
        // replies quote messages that are nowhere to be seen. A thread's key
        // is valid across folders (`threading::group`).
        let mut sources = vec![(folder_id.clone(), path)];
        if let Some(sent) = self.new_mail_ledger.sent(&account_id)
            && sent != folder_id
        {
            let (_, sent_path) = parse(&sent)?;
            sources.push((sent, sent_path));
        }

        let mut rows = Vec::new();
        for (position, (source, source_path)) in sources.iter().enumerate() {
            let found = self
                .store()?
                .messages_in_thread(source, &thread_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

            // First collect WHAT is missing, then fetch. The lock on the store
            // must not be held across a network access — otherwise the whole
            // UI stands still while a server dawdles.
            let missing: Vec<(String, String)> = found
                .iter()
                .filter(|row| !row.body_fetched)
                .map(|row| (row.id.clone(), row.server_id.clone()))
                .collect();

            if !missing.is_empty() {
                let backend = self.backend(&account_id)?;
                let fetched = self
                    .fetch_body(backend.as_ref(), source_path, missing)
                    .await;
                match fetched {
                    Ok(()) => {}
                    // The opened folder must work; "Gesendet" is an extra
                    // and must not prevent the thread.
                    Err(error) if position > 0 => {
                        tracing::warn!(%error, "own replies not fetched");
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }

            // Read once more — now with bodies.
            rows.extend(
                self.store()?
                    .messages_in_thread(source, &thread_id)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?
                    .into_iter()
                    .filter(|row| position == 0 || row.body_fetched),
            );
        }

        // The same message in both folders (a copy to oneself): the one from
        // the opened folder stays, it comes first.
        let mut seen = std::collections::HashSet::new();
        rows.retain(|row| {
            row.message_id
                .as_ref()
                .is_none_or(|id| seen.insert(id.clone()))
        });
        rows.sort_by_key(|row| row.sent_at);

        let store = self.store()?;
        let own_address = store
            .account(&account_id)
            .ok()
            .flatten()
            .map(|account| account.address.trim().to_lowercase());
        let by_message_id: std::collections::HashMap<String, String> = rows
            .iter()
            .filter_map(|row| {
                let id = row.message_id.as_deref()?;
                Some((threading::clean_id(id), row.id.clone()))
            })
            .collect();

        let mut infos = Vec::with_capacity(rows.len());
        for row in rows {
            let attachments = store
                .attachments(&row.id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

            // Recipients are not in columns of their own, but in the raw
            // message stored with the body. If it is missing, the sender from
            // the sync's headers is all there is.
            let raw_data = store
                .raw_message(&row.id)
                .ok()
                .flatten()
                .and_then(|(_, raw_data)| raw_data);
            let (from, to, cc) = raw_data
                .as_deref()
                .and_then(compose::participants)
                .unwrap_or_default();
            let reply_to_id = raw_data
                .as_deref()
                .and_then(|raw_data| mail_parser::MessageParser::default().parse(raw_data))
                .and_then(|message| {
                    message
                        .in_reply_to()
                        .and_then(|list| list.iter().next().map(|id| id.to_string()))
                })
                .and_then(|id| by_message_id.get(&threading::clean_id(&id)))
                .filter(|reference| **reference != row.id)
                .cloned();
            // The HTML fresh from the raw message: it is stored the way the
            // sanitizer left it when fetching. If a newer version fixes a bug
            // in it (#11523: comments swallowed parts of the mail), that
            // would otherwise only apply to new mail.
            let html = raw_data
                .as_deref()
                .and_then(|raw_data| body::parse(raw_data, &row.id))
                .and_then(|parsed| parsed.html)
                .or(row.html);
            let from = from
                .filter(|address| !address.address.is_empty())
                .unwrap_or(Address {
                    name: None,
                    address: row.from_address,
                });
            let from_me = own_address
                .as_deref()
                .is_some_and(|own| from.address.trim().eq_ignore_ascii_case(own));

            infos.push(MessageInfo {
                id: row.id,
                thread_id: thread_id.clone(),
                subject: row.subject,
                from,
                to,
                cc,
                bcc: Vec::new(),
                sent_at: row.sent_at,
                unread: !row.seen,
                body: body::as_body(row.text, html),
                attachments: attachments
                    .into_iter()
                    // Inline images are in the text, not in the list
                    // below it.
                    .filter(|attachment| !attachment.inline)
                    .map(|attachment| crate::info::AttachmentInfo {
                        id: attachment.id,
                        file_name: attachment.filename,
                        media_type: attachment.media_type,
                        size: attachment.size as u64,
                        inline: attachment.inline,
                        content_id: attachment.content_id,
                    })
                    .collect(),
                from_me,
                reply_to_id,
                quote_fold: None,
            });
        }

        // Quoted history and repeated signatures — only once all are there:
        // what is hidden must provably occur in the thread.
        let folds = crate::thread::fold(&infos);
        for (info, quote_fold) in infos.iter_mut().zip(folds) {
            info.quote_fold = Some(quote_fold);
        }

        Ok(infos)
    }

    /// Prefills a compose form: recipients, subject, quote, attachments.
    ///
    /// Mostly one replies to something one is reading right now; then the
    /// raw message is local and nothing goes to the network. If the message
    /// was never opened, the core fetches it here.
    pub async fn compose_template(
        &self,
        account_id: String,
        kind: ComposeKind,
        reference_local_id: Option<String>,
    ) -> Result<ComposeTemplate> {
        let account = self.account_row(&account_id)?;
        let formatted = self.read_compose_format(&account_id)?;
        // An HTML signature is not in the text; then no plain-text signature
        // to insert. Whoever writes "Nur Text" gets its text version in the
        // text — the mail then goes out as plain text.
        let html_part = self.signature_part(&account_id, true)?;
        let html_signature = html_part.is_some() && formatted;
        let signature = match html_part {
            Some(part) if !formatted => compose::signature_block(&part.text_version),
            Some(_) => None,
            None => self
                .store()?
                .signature(&account_id)
                .map_err(store_error)?
                .and_then(|text| compose::signature_block(&text)),
        };
        let Some(local_id) = reference_local_id.filter(|_| kind != ComposeKind::New) else {
            return Ok(ComposeTemplate {
                signature,
                html_signature,
                formatted,
                ..compose::template(kind, &account_id, &account.address, None)
            });
        };
        let header = self.read_reference(&account_id, &local_id).await?;
        Ok(ComposeTemplate {
            signature,
            html_signature,
            formatted,
            ..compose::template(
                kind,
                &account_id,
                &account.address,
                Some((&local_id, &header)),
            )
        })
    }

    /// Sends a mail and puts the copy into "Gesendet".
    ///
    /// The order is deliberate: **first send, then store the copy.** If the
    /// copy fails, the mail is on its way nonetheless — and exactly that is
    /// reported, instead of presenting the whole operation as an error. A
    /// client that reports a successful sending as a failure makes people
    /// send a second time.
    pub async fn send(&self, action: OutgoingMail) -> Result<()> {
        let to = compose::read_addresses(&action.to)?;
        let cc = compose::read_addresses(&action.cc)?;
        let bcc = compose::read_addresses(&action.bcc)?;
        if to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::mail_no_recipient().into(),
            });
        }

        let account = self.account_row(&action.account_id)?;

        // What is needed from the reference: for replies the chain, for
        // forwarding the attachments. A new mail has no reference.
        let mut reference_id = None;
        let mut chain = Vec::new();
        let mut attachments = Vec::new();
        if let Some(local_id) = action.reference_local_id.as_deref() {
            match action.kind {
                ComposeKind::Reply | ComposeKind::ReplyAll => {
                    let header = self.read_reference(&action.account_id, local_id).await?;
                    reference_id = header.message_id;
                    chain = header.references;
                }
                ComposeKind::Forward => {
                    attachments = compose::attachments(
                        &self.read_raw_message(&action.account_id, local_id).await?,
                    );
                }
                ComposeKind::New => {}
            }
        }
        // The own files after the forwarded ones, and the limit over all of
        // them together: the server counts the whole mail, not the origin of
        // its attachments.
        attachments.extend(compose::attachments_from_files(action.files));
        compose::check_size(&attachments)?;

        let signature = self.signature_part(&action.account_id, true)?;
        let outgoing = compose::Outcome {
            from_name: account.sender_name.as_deref(),
            from_address: &account.address,
            to: &to,
            cc: &cc,
            bcc: &bcc,
            subject: &action.subject,
            text: &action.text,
            reference: reference_id.as_deref(),
            references: &chain,
            attachments: &attachments,
            sent_at: now_ms(),
            // Without a draft there is no switch per mail: an HTML signature
            // of the account goes along, as every new mail carries it. The
            // template then does not add it to the text (`compose_template`)
            // — it never appears twice.
            signature: signature.as_ref(),
            document: None,
            images: &[],
        };
        self.submit(&account, &outgoing).await?;
        self.mark_reference(
            &action.account_id,
            action.kind,
            action.reference_local_id.as_deref(),
            reference_id.as_deref(),
        )
        .await;
        Ok(())
    }
}

impl Core {
    /// The second part of `send`: send off the finished mail and store the
    /// copy. `send_draft` goes through here as well.
    pub(crate) async fn submit(
        &self,
        account: &AccountRow,
        outgoing: &compose::Outcome<'_>,
    ) -> Result<()> {
        let (_, id) = compose::build(outgoing, false);
        self.submit_as(account, outgoing, &id).await
    }

    /// Like `submit`, under a Message-Id assigned beforehand — so that the
    /// mail can be found again in "Gesendet" after a crash (see
    /// `sending.rs`).
    pub(crate) async fn submit_as(
        &self,
        account: &AccountRow,
        outgoing: &compose::Outcome<'_>,
        id: &str,
    ) -> Result<()> {
        let now = outgoing.sent_at;
        let sending = compose::build_with_id(outgoing, false, id);
        let sent_copy = compose::build_with_id(outgoing, true, id);

        // The envelope carries everyone — including the bcc, which is missing from the header.
        let recipients: Vec<String> = outgoing
            .to
            .iter()
            .chain(outgoing.cc.iter())
            .chain(outgoing.bcc.iter())
            .map(|address| address.address.clone())
            .collect();

        let backend = self.backend(&account.id)?;
        backend
            .send(&sending, &account.address, &recipients)
            .await?;
        crate::sending::checkpoint(id, crate::sending::SendStage::Submitted)?;

        // Gmail and Microsoft store themselves what goes through their
        // outgoing server. A second copy would appear twice in "Gesendet".
        if read_connection_settings(account)?.provider.is_some() {
            return Ok(());
        }

        // From here on the mail is gone. Whatever goes wrong now must not
        // turn the sending into an error after the fact.
        match self
            .file_sent(backend.as_ref(), &account.id, &sent_copy, now)
            .await
        {
            Ok(folders) => tracing::debug!(%folders, "copy stored"),
            Err(error) => {
                tracing::warn!(%error, "copy to Gesendet failed");
                self.listener.on_event(crate::event::Event::Failure {
                    text: mail_texts::sent_copy_failed(error),
                });
            }
        }

        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Replies to the sender of the newest message of a thread — the short
    /// form of `compose_template` + `send`.
    pub async fn reply(&self, folder_id: String, thread_id: String, text: String) -> Result<()> {
        let (account_id, _path) = parse(&folder_id)?;
        let newest = self
            .store()?
            .messages_in_thread(&folder_id, &thread_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .pop()
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_thread(&thread_id),
            })?;

        let template = self
            .compose_template(account_id.clone(), ComposeKind::Reply, Some(newest.id))
            .await?;
        let list = |addresses: &[Address]| {
            addresses
                .iter()
                .map(|address| address.address.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.send(OutgoingMail {
            account_id,
            kind: ComposeKind::Reply,
            reference_local_id: template.reference_local_id,
            to: list(&template.to),
            cc: String::new(),
            bcc: String::new(),
            subject: template.subject,
            text,
            files: Vec::new(),
        })
        .await
    }

    /// The content of an attachment, for opening or saving.
    pub async fn attachment(&self, attachment_id: String) -> Result<AttachmentContent> {
        let absent = || CoreError::NotFound {
            what: mail_texts::what_attachment(&attachment_id),
        };
        let (local_id, position) = attachment::split_id(&attachment_id).ok_or_else(absent)?;
        let raw_data = self.raw_message_without_account(local_id).await?;
        attachment::at_position(&raw_data, position).ok_or_else(absent)
    }

    /// An inline image (`cid:…`) of a message. It is inside the mail itself;
    /// showing it gives nothing away to anybody.
    pub async fn inline_image(
        &self,
        local_id: String,
        content_id: String,
    ) -> Result<AttachmentContent> {
        let raw_data = self.raw_message_without_account(&local_id).await?;
        attachment::by_content_id(&raw_data, &content_id).ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_image(&content_id),
        })
    }

    /// A remote image. Call ONLY at the person's explicit request — the fetch
    /// is a read receipt to the sender. The request may also apply to all
    /// mails of a sender: `Core::remote_content_state`.
    pub async fn remote_image(&self, address: String) -> Result<AttachmentContent> {
        let (content, media_type) = mail_proto::image::fetch(&address).await?;
        let file_name =
            attachment::safe_file_name(address.split(['?', '#']).next().unwrap_or_default());
        Ok(AttachmentContent {
            file_name,
            media_type,
            content,
        })
    }

    pub async fn message(&self, _local_id: String) -> Result<MessageInfo> {
        Err(CoreError::pending(mail_texts::what_single_message()))
    }

    /// Sets a whole thread to seen or unread.
    pub async fn set_seen(&self, folder_id: String, thread_id: String, read: bool) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, None, "gelesen", read)
            .await
    }

    /// Sets single messages of a thread to seen or unread; the others stay
    /// as they are. For an open thread into which mail is arriving right
    /// now: seen is what was on the screen — not what has come in since.
    pub async fn set_messages_seen(
        &self,
        folder_id: String,
        thread_id: String,
        local_ids: Vec<String>,
        read: bool,
    ) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, Some(&local_ids), "gelesen", read)
            .await
    }

    pub async fn set_flagged(
        &self,
        folder_id: String,
        thread_id: String,
        flagged: bool,
    ) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, None, "markiert", flagged)
            .await
    }

    /// How many local changes are still waiting for the server.
    ///
    /// The UI can show that — "3 Änderungen noch nicht übertragen" is more
    /// honest than a checkmark pretending everything is done.
    pub async fn pending_jobs(&self, account_id: String) -> Result<u32> {
        let pending = self
            .store()?
            .jobs(&account_id, 1000)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        Ok(pending.len() as u32)
    }

    /// Works off what happened locally and is not at the server yet, and
    /// returns how many jobs got through.
    ///
    /// Without network everything stays queued for as long as it takes. If
    /// the server refuses a job, that is counted, and the next sync tries
    /// again, `MAX_ATTEMPTS` times. A move refused for good leaves the queue:
    /// the message comes back into its folder, and `Event::MoveRefused` says
    /// so.
    pub async fn process_queue(&self, account_id: String) -> Result<u32> {
        self.work_off_queue(&account_id).await
    }

    /// Puts a thread into the archive, every message into the folder of its
    /// year (`year_folder.rs`).
    pub async fn archive(&self, folder_id: String, thread_id: String) -> Result<()> {
        self.put_threads_away(folder_id, vec![thread_id], FolderRole::Archive)
            .await
            .map(drop)
    }

    /// Throws a thread into the trash.
    ///
    /// Not delete, but move: `\Deleted` plus EXPUNGE would be final, and an
    /// accidental slip could no longer be undone. The user empties the trash
    /// themselves.
    pub async fn delete(&self, folder_id: String, thread_id: String) -> Result<()> {
        self.put_threads_away(folder_id, vec![thread_id], FolderRole::Trash)
            .await
            .map(drop)
    }

    /// Searches the own contents of an account — subject, sender,
    /// recipients, text —, across all folders. Newest hits first, one row
    /// per folder and thread.
    ///
    /// Without network and fast enough for every keystroke. What was never
    /// synced it does not find (`SearchResult::local_only`). An empty input
    /// is not an error, but no hit.
    pub async fn search(
        &self,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let rows = self
            .store()?
            .search_messages(&account_id, &query, count.max(1))
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;

        // Compute snippets without the lock: that is text work, and the
        // thread list should be able to read meanwhile.
        Ok(SearchResult {
            hits: self.with_correspondents(search_hits(rows, &query))?,
            query,
            local_only: true,
            not_searched_folders: Vec::new(),
        })
    }

    /// Also searches at the server — for mails that are not here: older ones
    /// than the sync fetches, and folders that were never opened. Meant for
    /// an explicit action ("Auch auf dem Server suchen", Enter), not for
    /// every keystroke: with IMAP that is one command per folder.
    ///
    /// What the server finds and is missing here is stored as headers (as
    /// in the sync, filed into the thread), and for the first ten the body
    /// is fetched as well, so that snippet and highlighting are right.
    /// Everything is shown through the local search — ONE hit list that
    /// contains the server's hits, even where the own index does not match
    /// them.
    ///
    /// `local_only` is `false` afterwards. Folders that rejected the search
    /// command (or whose contents changed at the server) are in
    /// `not_searched_folders`; the others are searched nonetheless.
    pub async fn search_on_server(
        &self,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let count = count.max(1);
        if query.trim().is_empty() {
            return Ok(SearchResult {
                query,
                hits: Vec::new(),
                local_only: false,
                not_searched_folders: Vec::new(),
            });
        }

        // A connection of its own: a search across all folders takes a
        // while, and opening a mail should not queue up behind it.
        let backend = self.new_backend(&account_id)?;
        self.search_at(backend.as_ref(), account_id, query, count)
            .await
    }

    /// Fills in at most `count` messages missing from the search index, and
    /// says how many there were — 0 means: done.
    ///
    /// First recipients and sender names for the list, where they are
    /// missing from the time before version 11 — the same occasion, the same
    /// loop, and so no UI has to know about it.
    ///
    /// For contents from before the index: first headers, then recipients
    /// and text of bodies already fetched, from the stored raw message,
    /// without network. Meant for the background, in a loop until 0. Every
    /// call commits what it managed; if the app is ended midway, the next
    /// start continues with the rest. The lock on the store is taken only
    /// for reading and writing, not for parsing.
    pub async fn fill_in_search(&self, count: u32) -> Result<u32> {
        let count = count.max(1);
        let store_error = |error: mail_store::StoreError| CoreError::Store {
            reason: error.to_string(),
        };

        let recipients = self.fill_in_recipients(count)?;
        if recipients > 0 {
            return Ok(recipients);
        }

        let headers = self
            .store()?
            .fill_in_search_headers(count)
            .map_err(store_error)?;
        if headers > 0 {
            return Ok(headers as u32);
        }

        let pending = self
            .store()?
            .bodies_pending_search(count)
            .map_err(store_error)?;
        let mut done = Vec::with_capacity(pending.len());
        for (local_id, raw_data) in &pending {
            done.push((
                local_id,
                body::parse(raw_data, local_id).map(|parsed| search::index_text(&parsed)),
            ));
        }

        let store = self.store()?;
        for (local_id, index_text) in &done {
            match index_text {
                Some((to, text)) => store.set_search_body(local_id, to, text),
                None => store.set_search_without_body(local_id),
            }
            .map_err(store_error)?;
        }
        Ok(done.len() as u32)
    }

    /// Keeps the account fresh without anybody clicking: listens to the
    /// server's notifier (IMAP IDLE, JMAP push) and polls on the tick where
    /// none rings. What arrives is reported by `SyncFinished`. Runs until the
    /// `Watch` is ended or dropped — the platform decides when (see
    /// `watcher`).
    pub async fn watch(self: Arc<Self>, account_id: String) -> Result<Arc<Watch>> {
        self.account_row(&account_id)?;
        Ok(Arc::new(watcher::start(
            Arc::new(CorePostOffice {
                core: Arc::downgrade(&self),
                account_id,
            }),
            watcher::Intervals::default(),
        )))
    }

    /// Fetches the newest headers of a folder and writes them.
    ///
    /// Only what changed since the last time, where the server can tell
    /// (`AccountBackend::changes`); otherwise the newest page. It is fetched
    /// once, assigned once, written once, and the UI learns about it through
    /// an event.
    pub async fn sync(&self, folder_id: String) -> Result<()> {
        self.sync_folder(folder_id, true).await
    }
}

impl Core {
    /// What this device still owes the server: queue, then drafts. An error
    /// does not hold up the sync.
    pub(crate) async fn send_waiting(&self, account_id: &str) {
        if let Err(error) = self.process_queue(account_id.to_owned()).await {
            tracing::warn!(%error, "queue not empty before the sync");
        }
        if let Err(error) = self.upload_drafts(account_id, false).await {
            tracing::warn!(%error, "drafts not uploaded before the sync");
        }
    }

    /// `send_first`: work off the queue and the drafts before reading.
    /// `false` only where the caller has just done that (`account_sync.rs`):
    /// a job that fails would otherwise lose one attempt per folder.
    ///
    /// After a long absence it takes several passes, one per batch. Each saves
    /// how far it got: if the app is ended in between, the next sync goes on
    /// from there (#11978). The folder is free between two passes, so what the
    /// person does meanwhile reaches the server first.
    pub(crate) async fn sync_folder(&self, folder_id: String, send_first: bool) -> Result<()> {
        let (account_id, _) = parse(&folder_id)?;
        let mut run = SyncRun::default();
        let result = loop {
            match self
                .sync_pass(folder_id.clone(), send_first, &mut run)
                .await
            {
                Ok(true) => run.first_batch_done = true,
                Ok(false) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        // Once for all batches: only the first sync since the start is quiet,
        // and it is not over if it failed halfway.
        if result.is_ok() || self.new_mail_ledger.was_synced(&folder_id) {
            self.report_new_mail(&account_id, &folder_id, run.new_unread);
        }
        result
    }

    /// One pass of `sync_folder`. `true`: more is waiting at the server.
    async fn sync_pass(
        &self,
        folder_id: String,
        send_first: bool,
        run: &mut SyncRun,
    ) -> Result<bool> {
        let (account_id, path) = parse(&folder_id)?;
        let lock = self.sync_lock(&folder_id)?;
        let _locked = lock.lock().await;

        self.listener.on_event(crate::event::Event::SyncRunning {
            account_id: account_id.clone(),
            folder_id: folder_id.clone(),
        });

        // FIRST the queue, THEN read. The other way round, the state from
        // the server overwrites the local change that has not even arrived
        // there yet — and the mail marked as seen is unread again.
        //
        // In a later pass only if something was added: what has just failed
        // does not lose another attempt.
        let send = match run.first_batch_done {
            false => send_first,
            true => !self.waiting_jobs(&account_id)?.is_subset(&run.tried_jobs),
        };
        if send {
            self.send_waiting(&account_id).await;
        }
        run.tried_jobs = self.waiting_jobs(&account_id)?;

        let backend = self.backend(&account_id)?;

        // First ask what has changed. For a quiet folder that costs one small
        // request instead of 200 headers. If that does not work — no state,
        // different folder, server cannot do it —, then complete as before.
        let (state, known, unread_before, on_the_way) = {
            let store = self.store()?;
            let state = store.folder_sync_state(&folder_id).map_err(store_error)?;
            let unread = store.unread_per_folder(&account_id).map_err(store_error)?;
            let known = store.server_ids(&folder_id).map_err(store_error)?;
            let on_the_way = OnTheWay::new(&store, &account_id, &folder_id)?;
            (state, known, unread.get(&folder_id).copied(), on_the_way)
        };
        let asked_from = state.clone();
        let mut changes = match state.filter(sync::state_supports_changes) {
            Some(state) if !known.is_empty() => {
                backend
                    .changes(&path, &sync::as_sync_state(&state), &known)
                    .await?
            }
            _ => None,
        };

        let mut synced = sync::Synced::default();
        let mut skipped = None;
        // The batches come oldest first. Nobody should wait for the newest
        // mails until all of them are through.
        let newest_first = changes.as_ref().is_some_and(|changes| changes.more);
        if changes.is_none() || (newest_first && !run.first_batch_done) {
            let window = self
                .full_sync(
                    &*backend,
                    &account_id,
                    &folder_id,
                    &path,
                    &on_the_way,
                    changes.is_some(),
                )
                .await?;
            synced = window.synced;
            if let Some(rest) = window.rest {
                let older = self.catch_up(&*backend, &folder_id, rest, &on_the_way);
                synced.add(older.await?);
            }
            if window.rebuilt {
                changes = None;
                self.give_up_moves_from(&*backend, &account_id, &folder_id)
                    .await?;
            } else if changes.is_none() && !known.is_empty() {
                // The newest window only. Between it and what was here before
                // there may be more new mail than fits into it.
                skipped = asked_from.as_ref().and_then(|state| state.uidnext);
            }
        }
        // What the server has announced but not handed out.
        let hole = changes
            .as_ref()
            .and_then(|changes| crate::gaps::first_hole(asked_from.as_ref()?.uidnext?, changes));
        let mut more = false;
        if let Some(mut changes) = changes {
            // After the changes: what arrives in between is then missing
            // here but in the number, and that is right.
            let folder = vec![(folder_id.clone(), path.clone())];
            let unread = self.ask_unread(&*backend, &account_id, folder).await?;
            let mut store = self.store()?;
            let unread = unread.still_valid(&store, &account_id)?;
            // Someone may have reset the state meanwhile (`give_up`), so
            // that the folder is read completely next time.
            let current = store.folder_sync_state(&folder_id).map_err(store_error)?;
            if (on_the_way.hold_back(&store, &mut changes.headers) || current != asked_from)
                && let Some(current) = current
            {
                changes.sync_state = sync::as_sync_state(&current);
            }
            // Not from the same place again: the next sync does that.
            more = changes.more
                && asked_from.as_ref() != Some(&sync::as_folder_sync_state(&changes.sync_state));
            synced.add(
                sync::apply_changes(&mut store, &account_id, &folder_id, changes, now_ms())
                    .map_err(store_error)?,
            );
            unread::save(&store, &unread)?;
        }
        tracing::debug!(%folder_id, ?synced, "synced");
        if let Some(block) = skipped {
            self.look_again(&folder_id, block)?;
        }
        let gaps_closed = match self.close_gaps(&*backend, &folder_id, more).await {
            Ok(closed) => {
                synced.new_unread.extend(closed.new_unread);
                closed.count
            }
            Err(error) => {
                tracing::warn!(%folder_id, %error, "not checked for gaps");
                0
            }
        };
        if let Some(hole) = hole {
            self.look_again(&folder_id, hole)?;
        }
        // What is new now has its paper clip before the list shows it.
        let detected = self
            .detect_attachments(&*backend, &folder_id, &path, 1)
            .await;
        let vanished = self
            .store()?
            .catch_up_drafts(&folder_id)
            .map_err(store_error)?;
        let unread_now = self
            .store()?
            .unread_per_folder(&account_id)
            .map_err(store_error)?;
        let count = synced.headers as u32;
        let changed = synced.headers > 0
            || unread_now.get(&folder_id).copied() != unread_before
            || synced.flags > 0
            || synced.removed > 0
            || gaps_closed > 0
            || vanished > 0
            || detected.with_attachment > 0;

        self.listener.on_event(crate::event::Event::SyncFinished {
            account_id: account_id.clone(),
            folder_id: folder_id.clone(),
            new_ones: count,
            changed,
        });
        run.new_unread.extend(synced.new_unread);
        if more {
            return Ok(true);
        }

        // The old contents, once after the update: no new mail waits for
        // that.
        if detected.more {
            let rest = self
                .detect_attachments(&*backend, &folder_id, &path, usize::MAX)
                .await;
            if rest.with_attachment > 0 {
                self.listener.on_event(crate::event::Event::SyncFinished {
                    account_id,
                    folder_id: folder_id.clone(),
                    new_ones: 0,
                    changed: true,
                });
            }
        }
        self.fill_in_arrivals(&*backend, &folder_id, &path).await;

        Ok(false)
    }
}

/// What the passes of one sync have in common.
#[derive(Default)]
struct SyncRun {
    first_batch_done: bool,
    /// Jobs that were still waiting after the last attempt.
    tried_jobs: std::collections::HashSet<i64>,
    /// New mail of all batches.
    new_unread: Vec<crate::event::NewMessage>,
}

/// What `full_sync` found.
struct NewestWindow {
    synced: sync::Synced,
    /// The folder was rebuilt at the server (new UIDVALIDITY).
    rebuilt: bool,
    /// What may still be new further back.
    rest: Option<crate::gaps::Rest>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Syncs "Gesendet", provided the folder list (`folders`) has named it —
    /// the own replies of a thread come from there. A folder that nobody
    /// ever opens would otherwise never be synced.
    /// `false`: none is known (yet).
    ///
    /// For the apps as well: only the core knows the folder when the server
    /// names no role and it can be recognised by its name alone.
    pub async fn sync_sent(&self, account_id: String) -> Result<bool> {
        let Some(sent) = self.new_mail_ledger.sent(&account_id) else {
            return Ok(false);
        };
        self.sync(sent).await?;
        Ok(true)
    }
}

impl Core {
    /// The path of `search_on_server` with a given backend.
    async fn search_at(
        &self,
        backend: &dyn AccountBackend,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let folders = backend.folders().await?;
        let paths: Vec<String> = folders.iter().map(|folders| folders.path.clone()).collect();
        let on_the_way = {
            let store = self.store()?;
            paths
                .iter()
                .map(|path| format!("{account_id}/{path}"))
                .map(|id| Ok((id.clone(), OnTheWay::new(&store, &account_id, &id)?)))
                .collect::<Result<HashMap<_, _>>>()?
        };
        let wanted = backend.search(&paths, &query, count).await?;
        tracing::debug!(
            hits = wanted.hits.len(),
            rejected = wanted.rejected.len(),
            "search at the server"
        );

        let mut not_searched_folders: Vec<String> = wanted
            .rejected
            .iter()
            .map(|path| format!("{account_id}/{path}"))
            .collect();
        let mut per_folder: std::collections::BTreeMap<String, Vec<mail_proto::ServerHit>> =
            std::collections::BTreeMap::new();
        for hit in wanted.hits {
            per_folder.entry(hit.path.clone()).or_default().push(hit);
        }

        let mut found: Vec<String> = Vec::new();
        let mut without_body: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for (path, hits) in per_folder {
            let folder_id = format!("{account_id}/{path}");
            let delimiter = folders
                .iter()
                .find(|folders| folders.path == path)
                .map_or('/', |folders| folders.delimiter);
            // Do not write at the same time as a sync of the same folder:
            // both file into the thread.
            let lock = self.sync_lock(&folder_id)?;
            let _locked = lock.lock().await;
            let mut store = self.store()?;
            store
                .save_folder(&folder_id, &account_id, &path, delimiter)
                .map_err(store_error)?;

            // A UID is only valid with its UIDVALIDITY. If the saved one
            // differs, every stored UID points to something else — the next
            // sync cleans that up, not the search. Until then the folder is
            // left out.
            if let Some(from_server) = hits.first().and_then(|hit| hit.uidvalidity) {
                match store.uidvalidity(&folder_id).map_err(store_error)? {
                    Some(saved) if saved != from_server => {
                        tracing::warn!(%folder_id, saved, from_server, "search: sync the folder first");
                        not_searched_folders.push(folder_id);
                        continue;
                    }
                    Some(_) => {}
                    None => store
                        .save_uidvalidity(&folder_id, from_server)
                        .map_err(store_error)?,
                }
            }

            let known: std::collections::HashSet<String> = store
                .server_ids(&folder_id)
                .map_err(store_error)?
                .into_iter()
                .collect();
            let moved_away = match on_the_way.get(&folder_id) {
                Some(on_the_way) => on_the_way.ids(&store),
                None => Default::default(),
            };
            let mut new = Vec::new();
            for hit in hits {
                if moved_away.contains(&hit.headers.id) {
                    continue;
                }
                let id = hit.headers.id.clone();
                found.push(format!("{folder_id}/{id}"));
                if !known.contains(&id) {
                    new.push(hit.headers);
                }
            }
            if new.is_empty() {
                continue;
            }
            let new_ids: Vec<(String, String)> = new
                .iter()
                .map(|header| (format!("{folder_id}/{}", header.id), header.id.clone()))
                .collect();
            sync::file_older(&mut store, &account_id, &folder_id, new, now_ms())
                .map_err(store_error)?;
            without_body.push((path, new_ids));
        }

        for (path, _) in &without_body {
            let folder_id = format!("{account_id}/{path}");
            self.detect_attachments(backend, &folder_id, path, 1).await;
        }

        // Body of the first ten new hits: without it no snippet, and the mail
        // would be in the list for no visible reason. An error here costs
        // only the snippet.
        let mut rest = SERVER_HITS_WITH_BODY;
        for (path, ids) in without_body {
            if rest == 0 {
                break;
            }
            let ids: Vec<(String, String)> = ids.into_iter().take(rest).collect();
            rest -= ids.len();
            if let Err(error) = self.fetch_body(backend, &path, ids).await {
                tracing::warn!(%path, %error, "search: bodies of the hits not fetched");
            }
        }

        let rows = self
            .store()?
            .search_messages_with(&account_id, &query, count, &found)
            .map_err(store_error)?;
        Ok(SearchResult {
            hits: self.with_correspondents(search_hits(rows, &query))?,
            query,
            local_only: false,
            not_searched_folders,
        })
    }
}

impl Core {
    /// The full sync: fetch the newest 200 headers and file them.
    ///
    /// Runs the first time, after a changed UIDVALIDITY and when the server
    /// cannot name changes. Afterwards it saves the state, so that the next
    /// sync can take the short path.
    ///
    /// `only_window`: the changes since the last sync are known and still to
    /// be filed. The state stays as it is, it belongs to them.
    async fn full_sync(
        &self,
        backend: &dyn mail_proto::AccountBackend,
        account_id: &str,
        folder_id: &str,
        path: &str,
        on_the_way: &OnTheWay,
        only_window: bool,
    ) -> Result<NewestWindow> {
        let mut page = backend.headers(path, None, FIRST_WINDOW).await?;
        let folder = vec![(folder_id.to_owned(), path.to_owned())];
        let unread = self.ask_unread(backend, account_id, folder).await?;

        let mut store = self.store()?;
        let unread = unread.still_valid(&store, account_id)?;
        store
            .save_folder(folder_id, account_id, path, '/')
            .map_err(store_error)?;

        // Check the UIDVALIDITY FIRST, before writing.
        //
        // If it changes, every stored UID points to a different message.
        // Whoever simply goes on writing keeps old subjects under new ids —
        // the list shows messages that never existed like that, and the real
        // ones are missing. Exactly that happened on 2026-11-12, after the
        // test server was restarted.
        let mut rebuilt = false;
        if let Some(from_server) = page.uidvalidity
            && let Some((old, deleted)) =
                sync::check_uidvalidity(&store, folder_id, from_server).map_err(store_error)?
        {
            tracing::warn!(
                %folder_id, old, new = from_server, deleted,
                "UIDVALIDITY has changed — folder read again"
            );
            rebuilt = true;
            self.listener.on_event(crate::event::Event::Failure {
                text: mail_texts::folder_rebuilt(path),
            });
        }

        // After a rebuild the ids that were on their way mean other messages.
        if !rebuilt && on_the_way.hold_back(&store, &mut page.headers) {
            page.sync_state = None;
        }

        // New mail may reach further back than this page. By UID the caller
        // finds it; otherwise the state is saved only once the pages down to
        // the last sync are here. Until then the next sync, also after a new
        // start, begins again from the old one.
        let mut rest = None;
        if only_window && !rebuilt {
            page.sync_state = None;
        } else if !rebuilt && let Some(cursor) = page.next_cursor.clone() {
            let before = store.folder_sync_state(folder_id).map_err(store_error)?;
            let by_uid = before.as_ref().is_some_and(|state| state.uidnext.is_some())
                && !store.server_ids(folder_id).map_err(store_error)?.is_empty();
            if !by_uid && let Some(since) = store.synced_at(folder_id).map_err(store_error)? {
                rest = Some(crate::gaps::Rest {
                    cursor,
                    since,
                    before,
                    state: page.sync_state.take(),
                });
            }
        }

        // Cleanup happens only for a page that provably comes from the
        // server: with UIDVALIDITY (IMAP) or `state` (JMAP). An empty
        // response from a silently closed connection has neither — and
        // would otherwise empty the whole folder locally.
        let real = page
            .sync_state
            .as_ref()
            .is_some_and(|state| state.uidvalidity.is_some() || state.state.is_some());
        let complete = page.next_cursor.is_none() && real;
        let mut synced = sync::apply_page(
            &mut store,
            account_id,
            folder_id,
            page.headers,
            complete,
            page.sync_state.as_ref(),
            now_ms(),
        )
        .map_err(store_error)?;
        unread::save(&store, &unread)?;
        // Read again does not mean newly arrived: after a new UIDVALIDITY
        // every message is unknown.
        if rebuilt {
            synced.new_unread.clear();
        }
        Ok(NewestWindow {
            synced,
            rebuilt,
            rest,
        })
    }
}

impl Core {
    /// Locally at once, at the server eventually.
    ///
    /// The order is the heart of the matter: **first locally, then into the
    /// queue, then try.** The UI shows the change at once, and whether the
    /// server is reachable right now does not matter. The other way round —
    /// first to the server, then locally — every change hangs on the network
    /// connection, and on the train nothing happens.
    ///
    /// `only`: limited to these messages of the thread; `None` means the
    /// whole one.
    pub(crate) async fn set_flag(
        &self,
        folder_id: &str,
        thread_id: &str,
        only: Option<&[String]>,
        flag: &str,
        set_to: bool,
    ) -> Result<()> {
        let (account_id, _path) = parse(folder_id)?;

        let messages = {
            let store = self.store()?;
            let mut messages = store
                .messages_in_thread(folder_id, thread_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            if let Some(only) = only {
                messages.retain(|message| only.contains(&message.id));
            }

            for message in &messages {
                match flag {
                    "gelesen" => {
                        store
                            .save_seen(&message.id, set_to)
                            .map_err(|error| CoreError::Store {
                                reason: error.to_string(),
                            })?
                    }
                    "markiert" => store.save_flagged(&message.id, set_to).map_err(|error| {
                        CoreError::Store {
                            reason: error.to_string(),
                        }
                    })?,
                    crate::answered::ANSWERED | crate::answered::FORWARDED => store
                        .save_flag(&message.id, flag, set_to)
                        .map_err(store_error)?,
                    other => {
                        return Err(CoreError::NotFound {
                            what: mail_texts::what_flag(other),
                        });
                    }
                }

                let action = mail_sync::PendingOperation::SetFlag {
                    local_id: message.id.clone(),
                    flag: flag.to_owned(),
                    set: set_to,
                };
                let payload = serde_json::to_string(&action).map_err(|error| CoreError::Store {
                    reason: mail_texts::reason_job_not_writable(error),
                })?;
                store
                    .create_job(&account_id, "flagge", &payload)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?;
            }

            messages
        };

        if messages.is_empty() {
            return Err(CoreError::NotFound {
                what: mail_texts::what_thread(thread_id),
            });
        }

        // The attempt to get rid of it right away. If it fails, that is NOT
        // an error for the caller: locally everything is right, and the next
        // sync takes the job along.
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "queue not empty yet");
        }

        Ok(())
    }

    pub(crate) async fn run_job(
        &self,
        backend: &dyn AccountBackend,
        action: &mail_store::Job,
        filed: &mut crate::year_folder::FiledPaths,
    ) -> Result<()> {
        let operation: mail_sync::PendingOperation = serde_json::from_str(&action.payload_json)
            .map_err(|error| CoreError::Store {
                reason: mail_texts::reason_job_unreadable(error),
            })?;

        match operation {
            mail_sync::PendingOperation::SetFlag {
                local_id,
                flag,
                set: set_to,
            } => {
                let (folder_id, id) = split_id(&local_id)?;
                let (_account, path) = parse(&folder_id)?;
                let flag = match flag.as_str() {
                    "gelesen" => mail_proto::Flag::Seen,
                    "markiert" => mail_proto::Flag::Flagged,
                    crate::answered::ANSWERED => mail_proto::Flag::Answered,
                    crate::answered::FORWARDED => mail_proto::Flag::Forwarded,
                    other => mail_proto::Flag::Keyword(other.to_owned()),
                };

                // `$Forwarded` is a keyword, and not every IMAP server keeps
                // those (`snooze.rs`). There the job would fail until it is
                // stuck, for a mark that only other programs show.
                if flag == mail_proto::Flag::Forwarded
                    && !backend.supports_own_keywords(&path).await?
                {
                    return Ok(());
                }

                let (set, delete): (&[mail_proto::Flag], &[mail_proto::Flag]) = if set_to {
                    (std::slice::from_ref(&flag), &[])
                } else {
                    (&[], std::slice::from_ref(&flag))
                };

                backend.set_flags(&path, &id, set, delete).await?;
                Ok(())
            }
            mail_sync::PendingOperation::Move {
                local_id,
                to_folder_id,
                year,
            } => {
                let (folder_id, id) = split_id(&local_id)?;
                let (_account, from) = parse(&folder_id)?;
                let to = match year {
                    Some(year) => {
                        self.path_for_year(backend, &to_folder_id, year, filed)
                            .await?
                    }
                    None => parse(&to_folder_id)?.1,
                };
                if from == to {
                    // Filed out of the archive, and the server allows no
                    // folder in it. The next sync shows the message again.
                    return self
                        .store()?
                        .forget_sync_state(&folder_id)
                        .map_err(store_error);
                }
                // The id is from the folder as it is known here.
                let uidvalidity = self.store()?.uidvalidity(&folder_id).map_err(store_error)?;
                let location = mail_proto::Location { id, uidvalidity };
                if !backend.move_located(&from, &location, &to).await? {
                    return Err(crate::job_queue::other_epoch());
                }
                Ok(())
            }
            mail_sync::PendingOperation::MoveBack {
                message_id,
                from_folder_id,
                to_folder_id,
                unread,
                remove_keyword: keyword_removed,
                set_keyword: keyword_set,
                year,
            } => {
                let places = match year {
                    Some(year) => self.filed_in(backend, &from_folder_id, year).await?,
                    None => vec![from_folder_id],
                };
                for place in places {
                    let found = crate::drag::move_back(
                        backend,
                        &message_id,
                        &place,
                        &to_folder_id,
                        unread,
                        keyword_removed.as_deref(),
                        keyword_set.as_deref(),
                    )
                    .await?;
                    if found {
                        break;
                    }
                }
                Ok(())
            }
            other => Err(CoreError::NotYetBuilt {
                what: mail_texts::what_job_kind(format_args!("{other:?}")),
            }),
        }
    }

    /// Puts the copy into the sent folder.
    ///
    /// The folder is looked up by its ROLE, not by its name: depending on
    /// provider and language setting it is called "Sent", "Gesendet",
    /// "Sent Items" or "[Gmail]/Gesendet".
    async fn file_sent(
        &self,
        backend: &dyn AccountBackend,
        account_id: &str,
        raw_data: &[u8],
        now: i64,
    ) -> Result<String> {
        let folders = backend.folders().await?;
        let target = match find_sent(&folders) {
            Some(target) => target,
            // Without a copy at the server nobody would know after a crash
            // whether the mail is out (bug #1851, `sending.rs`).
            None => {
                let target = backend.create_sent_folder().await.map_err(|error| {
                    tracing::warn!(%error, "sent folder cannot be created");
                    CoreError::NotFound {
                        what: mail_texts::what_sent_folder(account_id),
                    }
                })?;
                tracing::info!(path = %target, "sent folder created");
                target
            }
        };

        // With the time of sending, not of storing — and as seen, since one
        // wrote it oneself, after all.
        backend
            .append(&target, raw_data, now, &[mail_proto::Flag::Seen])
            .await?;

        Ok(target)
    }
}

/// What does NOT cross the boundary. A block of its own without
/// `uniffi::export`: the attribute takes along every method of its block,
/// regardless of visibility, and then fails on return types that do not
/// exist in Swift and Kotlin.
impl Core {
    /// An account's connection settings, secret included. Only for the core
    /// itself — this does not go out across the FFI boundary.
    ///
    /// So far only the test calls it; the first caller in production is the
    /// IMAP binding (task #9863).
    #[allow(dead_code)]
    pub(crate) fn server_access(&self, account_id: &str) -> Result<(ConnectionSettings, String)> {
        let row = self
            .store()?
            .account(account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_account(account_id),
            })?;

        let raw_data = row.server_access_json.ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_access(account_id),
        })?;
        let connection: ConnectionSettings =
            serde_json::from_str(&raw_data).map_err(|error| CoreError::Store {
                reason: mail_texts::reason_access_unreadable(error),
            })?;

        let id = row.keyring_id.unwrap_or_else(|| keyring_id(account_id));
        let secret = self.keyring.read(id)?.ok_or(CoreError::LoginRejected {
            reason: mail_texts::reason_no_secret().into(),
        })?;

        Ok((connection, secret))
    }

    /// Builds the protocol backend for an account. Every call builds a new
    /// one — reusing the connection is the backend's own business, and
    /// connection management across accounts belongs in the sync (#9864),
    /// not here.
    /// Fetches raw messages from the server and stores bodies and attachments.
    ///
    /// The lock on the store is taken only for writing, never held across a
    /// network access — otherwise the whole UI stands still while a server
    /// dawdles. Fetching the same message twice (opening and preloading at
    /// the same time) does no harm: both writes replace.
    pub(crate) async fn fetch_body(
        &self,
        backend: &dyn AccountBackend,
        path: &str,
        missing: Vec<(String, String)>,
    ) -> Result<()> {
        tracing::debug!(count = missing.len(), "bodies missing");
        for (local_id, id) in missing {
            tracing::debug!(%id, "fetching raw message");
            let raw_data = backend.raw_message(path, &id).await?;
            tracing::debug!(%id, bytes = raw_data.len(), "raw message here");
            let Some(parsed) = body::parse(&raw_data, &local_id) else {
                tracing::warn!(%local_id, "raw message cannot be parsed");
                continue;
            };

            let mut store = self.store()?;
            store
                .write_body(
                    &local_id,
                    parsed.text.as_deref(),
                    parsed.html.as_deref(),
                    &raw_data,
                )
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            let (to, text) = search::index_text(&parsed);
            store
                .set_search_body(&local_id, &to, &text)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            attachment_check::save(&mut store, &local_id, &parsed)?;
        }
        Ok(())
    }

    /// The account's saved backend, built the first time.
    pub(crate) fn backend(&self, account_id: &str) -> Result<Arc<dyn AccountBackend>> {
        if let Some(backend) = self.saved_backends()?.get(account_id) {
            return Ok(backend.clone());
        }
        // Build outside the lock: that reads the keyring, and that can take
        // a while. If two build at the same time, the first wins; the second
        // is only a surplus connection, not an error.
        let new: Arc<dyn AccountBackend> = Arc::from(self.new_backend(account_id)?);
        Ok(self
            .saved_backends()?
            .entry(account_id.to_owned())
            .or_insert(new)
            .clone())
    }

    /// A fresh backend with a connection of its own, not saved. For checks
    /// and for long work in the background that should not block the saved
    /// one (IMAP works through one thing after the other on a connection).
    pub(crate) fn new_backend(&self, account_id: &str) -> Result<Box<dyn AccountBackend>> {
        let row = self.account_row(account_id)?;
        let protocol = MailProtocol::from_text(&row.protocol);
        let connection = read_connection_settings(&row)?;
        if connection.provider.is_some() {
            // Pass no secret: the keyring holds the refresh token, and that
            // has no business at the mail server.
            let source = self.token_source(account_id);
            return Ok(build_backend(
                protocol,
                &connection,
                String::new(),
                Some(source),
            ));
        }
        let (connection, secret) = self.server_access(account_id)?;
        Ok(build_backend(protocol, &connection, secret, None))
    }

    /// Discard the saved backend — after every change to server, login or
    /// password, otherwise it goes on working with the old server access.
    pub(crate) fn forget_backend(&self, account_id: &str) {
        if let Ok(mut backends) = self.saved_backends() {
            backends.remove(account_id);
        }
    }

    pub(crate) fn sync_lock(&self, folder_id: &str) -> Result<Arc<tokio::sync::Mutex<()>>> {
        let mut lock = self.sync_locks.lock().map_err(|_| CoreError::Store {
            reason: mail_texts::reason_lock_poisoned_syncs().into(),
        })?;
        Ok(lock.entry(folder_id.to_owned()).or_default().clone())
    }

    pub(crate) fn saved_backends(
        &self,
    ) -> Result<MutexGuard<'_, HashMap<String, Arc<dyn AccountBackend>>>> {
        self.backends.lock().map_err(|_| CoreError::Store {
            reason: mail_texts::reason_lock_poisoned_connections().into(),
        })
    }

    pub(crate) fn store(&self) -> Result<MutexGuard<'_, Store>> {
        // A poisoned lock means: another thread died DURING a write. Going on
        // would mean working on a state of which nobody knows how half-done
        // it is.
        self.store.lock().map_err(|_| CoreError::Store {
            reason: mail_texts::reason_lock_poisoned().into(),
        })
    }

    pub(crate) fn account_row(&self, account_id: &str) -> Result<AccountRow> {
        self.store()?
            .account(account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_account(account_id),
            })
    }

    /// The raw message of a message of THIS account. A message from another
    /// account counts as not found: otherwise a forward with foreign
    /// attachments would go out from the wrong address.
    pub(crate) async fn read_raw_message(
        &self,
        account_id: &str,
        local_id: &str,
    ) -> Result<Vec<u8>> {
        self.save_raw_message(Some(account_id), local_id).await
    }

    /// The raw message of a message, from whichever account. Only for
    /// reading — when sending, `read_raw_message` with its account check
    /// applies.
    async fn raw_message_without_account(&self, local_id: &str) -> Result<Vec<u8>> {
        self.save_raw_message(None, local_id).await
    }

    /// From the contents, and if it is missing there, from the server —
    /// including storing it, as when opening. Whoever replies from the list
    /// has never opened the mail; that is not the person's fault.
    async fn save_raw_message(
        &self,
        only_account: Option<&str>,
        local_id: &str,
    ) -> Result<Vec<u8>> {
        let (owner, raw_data) = self.raw_message_in_store(local_id)?;
        // Check before fetching: for a foreign message nothing goes to the network.
        if only_account.is_some_and(|account_id| account_id != owner) {
            return Err(CoreError::NotFound {
                what: mail_texts::what_message(local_id),
            });
        }
        if let Some(raw_data) = raw_data {
            return Ok(raw_data);
        }

        let (folder_id, id) = split_id(local_id)?;
        let (_, path) = parse(&folder_id)?;
        let backend = self.backend(&owner)?;
        self.fetch_body(backend.as_ref(), &path, vec![(local_id.to_owned(), id)])
            .await?;
        self.raw_message_in_store(local_id)?
            .1
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_content(local_id),
            })
    }

    /// Account and, if already fetched, raw message of a message.
    fn raw_message_in_store(&self, local_id: &str) -> Result<(String, Option<Vec<u8>>)> {
        self.store()?
            .raw_message(local_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_message(local_id),
            })
    }

    pub(crate) async fn read_reference(
        &self,
        account_id: &str,
        local_id: &str,
    ) -> Result<compose::Header> {
        let raw_data = self.read_raw_message(account_id, local_id).await?;
        let mut header =
            compose::read_header(&raw_data, local_id).ok_or_else(|| CoreError::Store {
                reason: mail_texts::reason_message_unparsable(local_id),
            })?;
        // Without `Date:` the quote would say "Am 01.01.1970". Then the date
        // that the list and the reading view show as well: the arrival at
        // the server (#11537).
        if header.sent_at <= 0
            && let Some(at) = self.store()?.sent_at(local_id).map_err(store_error)?
        {
            header.sent_at = at;
        }
        Ok(header)
    }
}

/// This many new hits of the server search get their body right away.
const SERVER_HITS_WITH_BODY: usize = 10;

/// The store's search rows as hits for the UI: subject and snippet with the
/// searched words highlighted.
fn search_hits(rows: Vec<mail_store::SearchRow>, query: &str) -> Vec<SearchHit> {
    let words = search::words(query);
    rows.into_iter()
        .map(|row| {
            let text = match (row.text, row.html) {
                (Some(text), _) if !text.trim().is_empty() => Some(text),
                (_, Some(html)) => Some(body::text_from_html(&html)),
                (text, None) => text,
            };
            let snippet = text
                .map(|text| search::snippet(&text, &words))
                .unwrap_or_default();
            let subject = if row.subject.trim().is_empty() {
                mail_texts::no_subject().to_owned()
            } else {
                row.subject
            };
            SearchHit {
                folder_id: row.folder_id,
                folder_path: row.folder_path,
                subject: search::pieces(&subject, &words),
                row: ThreadSummary {
                    thread_id: row.thread_key,
                    subject,
                    // All three are set by `Core::with_correspondents`.
                    participants: Vec::new(),
                    sender_avatar: None,
                    answered: false,
                    preview: snippet.iter().map(|piece| piece.text.as_str()).collect(),
                    last_message_at: row.last_message_at,
                    count: row.count,
                    unread: row.unread,
                    flagged: row.flagged,
                    has_attachment: row.has_attachment,
                    snoozed_until: None,
                },
                snippet,
            }
        })
        .collect()
}

pub(crate) fn store_error(error: mail_store::StoreError) -> CoreError {
    CoreError::Store {
        reason: error.to_string(),
    }
}

/// Builds the protocol backend from connection settings and secret. Every
/// call builds a new one — reusing the connection is the backend's own
/// business.
fn build_backend(
    protocol: MailProtocol,
    connection: &ConnectionSettings,
    secret: String,
    source: Option<Arc<dyn mail_proto::TokenSource>>,
) -> Box<dyn AccountBackend> {
    let tls_mode = match connection.tls_mode {
        crate::account::TlsMode::Tls => mail_proto::TlsMode::Tls,
        crate::account::TlsMode::Starttls => mail_proto::TlsMode::Starttls,
    };

    let smtp_port = connection.smtp_port.unwrap_or(465);
    let server_access = ServerAccess {
        host: connection.host.clone(),
        port: connection.port,
        username: connection.username.clone(),
        secret,
        tls_mode,
        auth_method: match connection.auth_method {
            crate::account::AuthMethod::Password => mail_proto::AuthMethod::Password,
            crate::account::AuthMethod::XOauth2 => mail_proto::AuthMethod::XOauth2,
        },
        send: Some(mail_proto::OutgoingServer {
            host: connection
                .smtp_host
                .clone()
                .unwrap_or_else(|| connection.host.clone()),
            port: smtp_port,
            // 465 is implicit TLS, 587 STARTTLS (RFC 8314). If the server
            // offers no STARTTLS on 587, that is an error — there is no
            // fallback to plain text.
            tls_mode: if smtp_port == 587 {
                mail_proto::TlsMode::Starttls
            } else {
                mail_proto::TlsMode::Tls
            },
        }),
    };

    match protocol {
        MailProtocol::Imap => {
            // The unverified path exists only with `test-support` and is
            // therefore a cfg here, not a field on the account: a field
            // would end up as a checkbox in the UI at some point.
            #[cfg(feature = "test-support")]
            let backend = mail_proto::imap::ImapBackend::new_unverified(server_access);
            #[cfg(not(feature = "test-support"))]
            let backend = mail_proto::imap::ImapBackend::new(server_access);
            Box::new(match source {
                Some(source) => backend.with_token_source(source),
                None => backend,
            })
        }
        MailProtocol::Jmap => Box::new(mail_proto::jmap::JmapBackend::new(
            // Without a session address of its own, the host itself — JMAP
            // finds the rest via `/.well-known/jmap`.
            connection
                .jmap_session
                .clone()
                .unwrap_or_else(|| jmap_base(&connection.host, connection.port)),
            connection.username.clone(),
            server_access.secret,
        )),
    }
}

/// Without a session address of its own: the server itself, with a port
/// only if it is not the usual one. Port 0 (old accounts without one) counts as 443.
fn jmap_base(host: &str, port: u16) -> String {
    match port {
        0 | 443 => format!("https://{host}"),
        port => format!("https://{host}:{port}"),
    }
}

pub(crate) fn read_connection_settings(row: &AccountRow) -> Result<ConnectionSettings> {
    let raw_data = row
        .server_access_json
        .as_deref()
        .ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_access(&row.id),
        })?;
    serde_json::from_str(raw_data).map_err(|error| CoreError::Store {
        reason: mail_texts::reason_access_unreadable(error),
    })
}

fn as_info(row: AccountRow, area: AccountArea) -> AccountInfo {
    AccountInfo {
        id: row.id,
        label: row.label,
        address: row.address,
        sender_name: row.sender_name,
        health: match row.health.as_deref() {
            Some("gut") => Health::Good,
            Some(LOGIN_REQUIRED) => Health::LoginRequired {
                reason: login_required_text().to_owned(),
            },
            Some(reason) => Health::Broken {
                reason: reason.to_owned(),
            },
            // Never connected yet — that is not an error, and the UI should
            // not show a red sign for it.
            None => Health::Unknown,
        },
        // Comes from the sync, task #9864.
        unread: 0,
        area,
    }
}

/// Take `<account-id>/<path>` apart again.
///
/// The account id is a UUID and contains no slash; a folder path may
/// contain one. That is why the split is at the FIRST one and not at the
/// last.
pub(crate) fn parse(folder_id: &str) -> Result<(String, String)> {
    folder_id
        .split_once('/')
        .map(|(account, path)| (account.to_owned(), path.to_owned()))
        .ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_folder_id_without_account(folder_id),
        })
}

/// `<account>/<path>/<id>` → (`<account>/<path>`, id).
///
/// Split from the RIGHT: the folder path may contain slashes, the server id
/// may not — neither an IMAP UID nor a JMAP id.
pub(crate) fn split_id(local_id: &str) -> Result<(String, String)> {
    local_id
        .rsplit_once('/')
        .map(|(folder_id, id)| (folder_id.to_owned(), id.to_owned()))
        .ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_message_id(local_id),
        })
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn find_sent(folders: &[mail_proto::Folder]) -> Option<String> {
    folder_with_role(folders, "sent")
}

/// The path of the nearest ancestor of `folder` that is in `listed`, or
/// `None`. IMAP lists no `\Noselect` folder, so the direct parent can be
/// missing (`[Gmail]` above `[Gmail]/Sent Mail`); then the next one up
/// counts. A JMAP id holds no delimiter, so a missing `parentId` ends here.
fn listed_parent(folder: &mail_proto::Folder, listed: &[mail_proto::Folder]) -> Option<String> {
    let mut candidate = folder.parent.as_deref();
    while let Some(path) = candidate {
        if path != folder.path && listed.iter().any(|other| other.path == path) {
            return Some(path.to_owned());
        }
        candidate = path
            .rsplit_once(folder.delimiter)
            .map(|(parent, _)| parent)
            .filter(|parent| !parent.is_empty());
    }
    None
}

/// The role comes from SPECIAL-USE, not from the name — with INBOX as the
/// only exception, because RFC 3501 fixes it by name.
pub(crate) fn role(folders: &mail_proto::Folder) -> FolderRole {
    if folders.path.eq_ignore_ascii_case("INBOX") {
        return FolderRole::Inbox;
    }

    match folders.role.as_deref() {
        // With JMAP the path is a mailbox id; there the inbox can only be
        // recognised by its role.
        Some("inbox") => FolderRole::Inbox,
        Some("sent") => FolderRole::Sent,
        Some("drafts") => FolderRole::Drafts,
        Some("trash") => FolderRole::Trash,
        Some("junk") => FolderRole::Spam,
        Some("archive") => FolderRole::Archive,
        _ => FolderRole::Other,
    }
}

/// The watcher's way into the core. Holds the core only weakly: if it is
/// gone, the watcher ends instead of keeping it alive.
pub(crate) struct CorePostOffice {
    pub(crate) core: std::sync::Weak<Core>,
    pub(crate) account_id: String,
}

impl CorePostOffice {
    fn core(&self) -> Result<Arc<Core>> {
        self.core.upgrade().ok_or_else(|| CoreError::NotFound {
            what: mail_texts::what_core().into(),
        })
    }
}

#[async_trait::async_trait]
impl watcher::PostOffice for CorePostOffice {
    fn is_alive(&self) -> bool {
        self.core.strong_count() > 0
    }

    fn restart_connecting(&self) {
        // Only the saved one: whoever has none yet is not waiting either.
        if let Ok(core) = self.core()
            && let Ok(backends) = core.saved_backends()
            && let Some(backend) = backends.get(&self.account_id)
        {
            backend.restart_connecting();
        }
    }

    async fn inbox(&self) -> Result<(String, String)> {
        let folders = self.core()?.folders(self.account_id.clone()).await?;
        folders
            .iter()
            .find(|o| o.role == FolderRole::Inbox)
            .or_else(|| {
                folders
                    .iter()
                    .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
            })
            .map(|o| (o.id.clone(), o.path.clone()))
            .ok_or_else(|| CoreError::NotFound {
                what: mail_texts::what_inbox().into(),
            })
    }

    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn mail_proto::Notifier>>> {
        let backend = self.core()?.backend(&self.account_id)?;
        Ok(backend.notifier(path).await?)
    }

    async fn sync(&self, folder_id: &str) -> Result<()> {
        let core = self.core()?;
        // On every tick the alarm clock as well: without network as long as
        // nothing is due. If it fails, that must not hold up the sync.
        if let Err(error) = core.wake_snoozed(self.account_id.clone()).await {
            tracing::debug!(%error, "snooze alarm");
        }
        core.sync(folder_id.to_owned()).await
    }

    async fn refresh_unread(&self) -> Result<()> {
        self.core()?.refresh_unread(&self.account_id).await
    }

    fn synced_folders(&self) -> Result<Vec<String>> {
        self.core()?.folders_kept_fresh(&self.account_id)
    }
}

#[cfg(feature = "test-support")]
impl Core {
    /// Like `watch`, with intervals of its own — for tests that do not want
    /// to wait minutes or that check the path without a notifier.
    pub async fn watch_with(
        self: Arc<Self>,
        account_id: String,
        interval: std::time::Duration,
        push: bool,
    ) -> Result<Arc<Watch>> {
        self.account_row(&account_id)?;
        Ok(Arc::new(watcher::start(
            Arc::new(CorePostOffice {
                core: Arc::downgrade(&self),
                account_id,
            }),
            watcher::Intervals {
                shown: interval,
                others: interval * 5,
                push,
                ..watcher::Intervals::default()
            },
        )))
    }
}

/// The database's notion of protocol is a string; here it becomes the type
/// again. It is here and not in the UI, so that not each of the three
/// platforms invents its own reading.
pub fn protocol_from_text(text: &str) -> MailProtocol {
    MailProtocol::from_text(text)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;

    use super::*;
    use crate::account::TlsMode;
    use crate::event::Event;

    /// Keyring for tests. Not the real keyring: a test that writes into the
    /// user's keyring leaves entries there and fails on every machine
    /// without a running service.
    #[derive(Default)]
    struct PocketKeyring {
        content: StdMutex<HashMap<String, String>>,
    }

    impl Keyring for PocketKeyring {
        fn read(&self, id: String) -> Result<Option<String>> {
            Ok(self.content.lock().unwrap().get(&id).cloned())
        }

        fn write(&self, id: String, secret: String) -> Result<()> {
            self.content.lock().unwrap().insert(id, secret);
            Ok(())
        }

        fn delete(&self, id: String) -> Result<()> {
            self.content.lock().unwrap().remove(&id);
            Ok(())
        }
    }

    /// A keyring that refuses — for the case that really happens in
    /// production: no keyring service, or the user cancels the permission
    /// prompt.
    struct StubbornKeyring;

    impl Keyring for StubbornKeyring {
        fn read(&self, _id: String) -> Result<Option<String>> {
            Ok(None)
        }

        fn write(&self, _id: String, _secret: String) -> Result<()> {
            Err(CoreError::Store {
                reason: "kein Tresor".into(),
            })
        }

        fn delete(&self, _id: String) -> Result<()> {
            Ok(())
        }
    }

    struct Deaf;

    impl EventListener for Deaf {
        fn on_event(&self, _event: Event) {}
    }

    fn draft() -> NewAccount {
        NewAccount {
            sender_name: None,
            label: "Arbeit".into(),
            address: "post@beispiel.example".into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "mail.beispiel.example".into(),
                port: 993,
                username: "post@beispiel.example".into(),
                tls_mode: TlsMode::Tls,
                auth_method: crate::account::AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            secret: "Streng-geheim-42".into(),
        }
    }

    fn core(keyring: Arc<dyn Keyring>) -> (Arc<Core>, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("directory");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            keyring,
            Arc::new(Deaf),
        )
        .expect("core");
        (core, dir)
    }

    #[tokio::test]
    async fn create_list_remove() {
        let keyring = Arc::new(PocketKeyring::default());
        let (core, _dir) = core(keyring.clone());

        assert!(core.accounts().await.expect("empty").is_empty());

        let id = core.create_account(draft()).await.expect("create");

        let accounts = core.accounts().await.expect("list");
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].address, "post@beispiel.example");
        // Never connected yet is not an error.
        assert_eq!(accounts[0].health, Health::Unknown);

        // Both halves come together again.
        let (connection, secret) = core.server_access(&id).expect("server access");
        assert_eq!(connection.host, "mail.beispiel.example");
        assert_eq!(connection.port, 993);
        assert_eq!(secret, "Streng-geheim-42");

        core.remove_account(id.clone()).await.expect("remove");
        assert!(core.accounts().await.expect("empty").is_empty());
        assert!(
            keyring.read(keyring_id(&id)).expect("read").is_none(),
            "keyring entry left behind"
        );
    }

    fn change_from(settings: AccountSettings) -> AccountChange {
        AccountChange {
            label: settings.label,
            address: settings.address,
            sender_name: settings.sender_name,
            protocol: settings.protocol,
            connection: settings.connection,
            secret: None,
        }
    }

    #[tokio::test]
    async fn edit_without_password_keeps_the_stored_one() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");

        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.label = "Büro".into();
        change.sender_name = Some("  Bastian Henneberg ".into());
        change.secret = Some(String::new());
        core.edit_account(id.clone(), change).await.expect("edit");

        let after = core.account_settings(id.clone()).await.expect("read");
        assert_eq!(after.label, "Büro");
        assert_eq!(after.sender_name.as_deref(), Some("Bastian Henneberg"));
        assert_eq!(
            core.server_access(&id).expect("server access").1,
            "Streng-geheim-42"
        );
    }

    #[tokio::test]
    async fn edit_with_password_replaces_it() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.secret = Some("Neu-99".into());
        core.edit_account(id.clone(), change).await.expect("edit");
        assert_eq!(core.server_access(&id).expect("server access").1, "Neu-99");
    }

    #[tokio::test]
    async fn another_server_clears_the_contents_a_new_name_does_not() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        let create_folder = || {
            core.store()
                .expect("store")
                .save_folder(&format!("{id}/INBOX"), &id, "INBOX", '/')
                .expect("folder");
        };
        let folder_count = || -> i64 {
            core.store()
                .expect("store")
                .connection()
                .query_row(
                    "SELECT count(*) FROM folders WHERE account_id = ?1",
                    [&id],
                    |z| z.get(0),
                )
                .expect("count")
        };

        create_folder();
        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.label = "Umbenannt".into();
        core.edit_account(id.clone(), change).await.expect("edit");
        assert_eq!(folder_count(), 1, "a new label throws nothing away");

        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.protocol = MailProtocol::Jmap;
        core.edit_account(id.clone(), change).await.expect("edit");
        assert_eq!(folder_count(), 0, "IMAP ids are not valid with JMAP");
    }

    async fn area_of(core: &Core, id: &str) -> (AccountArea, AccountArea) {
        let settings = core.account_settings(id.to_owned()).await.expect("read");
        let accounts = core.accounts().await.expect("list");
        let info = accounts.iter().find(|account| account.id == id);
        (settings.area, info.expect("account").area)
    }

    #[tokio::test]
    async fn the_area_survives_an_edit_and_a_new_server() {
        use AccountArea::{Business, Private};
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        let other = core.create_account(draft()).await.expect("create");
        assert_eq!(area_of(&core, &id).await, (Private, Private));

        core.set_account_area(id.clone(), Business)
            .await
            .expect("set");
        assert_eq!(area_of(&core, &id).await, (Business, Business));
        assert_eq!(area_of(&core, &other).await, (Private, Private));

        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.label = "Büro".into();
        change.protocol = MailProtocol::Jmap;
        core.edit_account(id.clone(), change).await.expect("edit");
        assert_eq!(area_of(&core, &id).await, (Business, Business));

        core.set_account_area(id.clone(), Private)
            .await
            .expect("set");
        assert_eq!(area_of(&core, &id).await, (Private, Private));
        assert!(matches!(
            core.set_account_area("nobody".into(), Business).await,
            Err(CoreError::NotFound { .. })
        ));
    }

    /// The database was used by a newer version that knows more areas.
    #[tokio::test]
    async fn an_unknown_area_reads_as_private_and_stays_stored() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        let stored = || {
            core.store()
                .expect("store")
                .account_area(&id)
                .expect("read")
        };
        core.store()
            .expect("store")
            .write_account_area(&id, "club")
            .expect("write");
        assert_eq!(
            area_of(&core, &id).await,
            (AccountArea::Private, AccountArea::Private)
        );

        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.label = "Verein".into();
        core.edit_account(id.clone(), change).await.expect("edit");
        assert_eq!(stored().as_deref(), Some("club"));
    }

    #[tokio::test]
    async fn edit_without_address_is_rejected() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        let mut change = change_from(core.account_settings(id.clone()).await.expect("read"));
        change.address = "  ".into();
        assert!(matches!(
            core.edit_account(id, change).await,
            Err(CoreError::InvalidInput { .. })
        ));
    }

    #[tokio::test]
    async fn too_large_attachments_never_reach_the_network() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("create");
        // No server answers for this account. If the check came only after
        // connecting, the error would be one of the network or the login —
        // not of the input.
        let result = core
            .send(OutgoingMail {
                account_id: id,
                kind: ComposeKind::New,
                reference_local_id: None,
                to: "kunde@beispiel.example".into(),
                cc: String::new(),
                bcc: String::new(),
                subject: "Zu groß".into(),
                text: "Anbei".into(),
                files: vec![crate::compose::DraftFile {
                    file_name: "gross.bin".into(),
                    media_type: None,
                    content: vec![0; crate::compose::MAX_ATTACHMENTS as usize + 1],
                }],
            })
            .await;
        assert!(
            matches!(result, Err(CoreError::InvalidInput { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn the_secret_is_not_in_the_database_file() {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        core.create_account(draft()).await.expect("create");

        // Finish the WAL, otherwise the content is still in the side journal
        // and the test checks half a file.
        drop(core);

        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir.path()).expect("read") {
            let path = entry.expect("entry").path();
            let raw_data = std::fs::read(&path).unwrap_or_default();
            if raw_data
                .windows(b"Streng-geheim-42".len())
                .any(|window| window == b"Streng-geheim-42")
            {
                found.push(path);
            }
        }

        assert!(
            found.is_empty(),
            "the password is on disk in plain text: {found:?}"
        );
    }

    #[tokio::test]
    async fn without_a_keyring_no_half_account_is_created() {
        let (core, _dir) = core(Arc::new(StubbornKeyring));

        let error = core.create_account(draft()).await;
        assert!(error.is_err(), "creating must fail");

        assert!(
            core.accounts().await.expect("list").is_empty(),
            "an account is left behind whose secret is stored nowhere"
        );
    }

    #[tokio::test]
    async fn an_account_without_address_is_rejected() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));

        let mut without = draft();
        without.address = "   ".into();
        assert!(core.create_account(without).await.is_err());
    }

    #[tokio::test]
    async fn without_a_label_the_account_carries_its_address() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));

        let mut without = draft();
        without.label = String::new();
        core.create_account(without).await.expect("create");

        let accounts = core.accounts().await.expect("list");
        assert_eq!(accounts[0].label, "post@beispiel.example");
    }

    /// #11523: Stored HTML comes from the sanitizer at the time of fetching.
    /// If that had a bug, opening heals the mail from the raw message.
    #[tokio::test]
    async fn thread_sanitizes_html_fresh_from_the_raw_message() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let mut without_network = draft();
        without_network.connection.host = "127.0.0.1".into();
        without_network.connection.port = 1;
        let account = core.create_account(without_network).await.expect("create");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("store");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("folder");
            let row = mail_store::MessageRow {
                id: format!("{folders}/1"),
                account_id: account.clone(),
                folder_id: folders.clone(),
                server_id: "1".into(),
                message_id: None,
                thread_key: "t".into(),
                subject: "Versand".into(),
                subject_normalized: "versand".into(),
                from_name: None,
                from_address: "a@beispiel.example".into(),
                sent_at: 1,
                received_at: None,
                auto_submitted: None,
                size: 1,
                flags: String::new(),
                seen: false,
                flagged: false,
                has_attachment: false,
                recipients: None,
            };
            store.write_messages(&[row]).expect("write");
            let raw = "From: a@beispiel.example\r\nTo: b@beispiel.example\r\nSubject: Versand\r\n\
                       Content-Type: text/html; charset=utf-8\r\n\r\n\
                       <p>Davor</p><!-- chokes on web fonts --><p>Zustellung morgen</p>\r\n";
            // This is how the old sanitizer stored it: comment without an end.
            let old = "<p>Davor</p><!-- chokes><p>Zustellung morgen</p>";
            store
                .write_body(&format!("{folders}/1"), None, Some(old), raw.as_bytes())
                .expect("body");
        }
        let thread = core
            .thread(folders.clone(), "t".into())
            .await
            .expect("thread");
        let crate::info::Body::Html { html, .. } = &thread[0].body else {
            panic!("HTML expected");
        };
        assert_eq!(html.trim(), "<p>Davor</p><p>Zustellung morgen</p>");
    }

    /// Without network: only the named message becomes seen, and exactly one
    /// job waits for the server.
    #[tokio::test]
    async fn one_message_seen_leaves_the_others_unread() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let mut without_network = draft();
        without_network.connection.host = "127.0.0.1".into();
        without_network.connection.port = 1;
        let account = core.create_account(without_network).await.expect("create");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("store");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("folder");
            let rows: Vec<_> = (0..3)
                .map(|position| mail_store::MessageRow {
                    id: format!("{folders}/{position}"),
                    account_id: account.clone(),
                    folder_id: folders.clone(),
                    server_id: position.to_string(),
                    message_id: None,
                    thread_key: "t".into(),
                    subject: "Angebot".into(),
                    subject_normalized: "angebot".into(),
                    from_name: None,
                    from_address: "a@beispiel.example".into(),
                    sent_at: position,
                    received_at: None,
                    auto_submitted: None,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                })
                .collect();
            store.write_messages(&rows).expect("write");
            for row in &rows {
                store
                    .write_body(&row.id, Some("Text"), None, b"")
                    .expect("body");
            }
        }

        let set = |number: &str| {
            core.set_messages_seen(
                folders.clone(),
                "t".into(),
                vec![format!("{folders}/{number}")],
                true,
            )
        };
        set("1")
            .await
            .expect("locally it applies even without network");

        let unread: Vec<bool> = core
            .thread(folders.clone(), "t".into())
            .await
            .expect("thread")
            .iter()
            .map(|message| message.unread)
            .collect();
        assert_eq!(unread, [true, false, true]);
        assert_eq!(core.pending_jobs(account.clone()).await.expect("open"), 1);
        assert!(
            set("9").await.is_err(),
            "that one does not exist in the thread"
        );
    }

    /// A mailbox with exactly one mail. Counts how often it was fetched, and
    /// records what was sent.
    #[derive(Default)]
    struct OneMailServer {
        fetched: StdMutex<Vec<(String, String)>>,
        sent: StdMutex<Vec<Vec<u8>>>,
    }

    #[async_trait::async_trait]
    impl AccountBackend for OneMailServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(Vec::new())
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, path: &str, id: &str) -> mail_proto::Result<Vec<u8>> {
            self.fetched
                .lock()
                .unwrap()
                .push((path.to_owned(), id.to_owned()));
            Ok(
                b"From: Kunde <kunde@beispiel.example>\r\nTo: post@beispiel.example\r\n\
                Subject: Ziegel\r\nMessage-ID: <ziegel@beispiel.example>\r\nMIME-Version: 1.0\r\n\
                Content-Type: multipart/mixed; boundary=g\r\n\r\n\
                --g\r\nContent-Type: text/plain\r\n\r\nWann kommen sie?\r\n\
                --g\r\nContent-Type: application/pdf; name=plan.pdf\r\n\
                Content-Disposition: attachment; filename=plan.pdf\r\n\r\nPLAN\r\n--g--\r\n"
                    .to_vec(),
            )
        }
        async fn set_flags(
            &self,
            _path: &str,
            _id: &str,
            _set: &[mail_proto::Flag],
            _delete: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(
            &self,
            _path: &str,
            _raw: &[u8],
            _received_at: i64,
            _flags: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(
            &self,
            raw: &[u8],
            _sender: &str,
            _recipients: &[String],
        ) -> mail_proto::Result<()> {
            self.sent.lock().unwrap().push(raw.to_vec());
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _path: &str,
            _message_id: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
        }
        async fn delete_permanently(
            &self,
            _path: &str,
            _location: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
    }

    /// A core that knows a mail only from its headers — synced, never
    /// opened. The folder path deliberately carries a slash.
    async fn unopened() -> (Arc<Core>, Arc<OneMailServer>, String, tempfile::TempDir) {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("create");
        let folders = format!("{account}/Kunden/Nord");
        {
            let mut store = core.store().expect("store");
            store
                .save_folder(&folders, &account, "Kunden/Nord", '/')
                .expect("folder");
            store
                .write_messages(&[mail_store::MessageRow {
                    id: format!("{folders}/7"),
                    account_id: account.clone(),
                    folder_id: folders,
                    server_id: "7".into(),
                    message_id: Some("ziegel@beispiel.example".into()),
                    thread_key: "t".into(),
                    subject: "Ziegel".into(),
                    subject_normalized: "ziegel".into(),
                    from_name: None,
                    from_address: "kunde@beispiel.example".into(),
                    sent_at: 1,
                    received_at: None,
                    auto_submitted: None,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: true,
                    recipients: None,
                }])
                .expect("write");
        }
        let server = Arc::new(OneMailServer::default());
        core.saved_backends()
            .expect("connections")
            .insert(account.clone(), server.clone());
        (core, server, account, dir)
    }

    #[tokio::test]
    async fn reply_fetches_the_body_itself() {
        let (core, server, account, _dir) = unopened().await;

        core.reply(
            format!("{account}/Kunden/Nord"),
            "t".into(),
            "Am Montag.".into(),
        )
        .await
        .expect("reply without opening first");

        assert_eq!(
            *server.fetched.lock().unwrap(),
            [("Kunden/Nord".to_owned(), "7".to_owned())],
            "fetched exactly once — after that it is in the contents"
        );
        let mail = String::from_utf8_lossy(&server.sent.lock().unwrap()[0]).into_owned();
        assert!(
            mail.contains("In-Reply-To: <ziegel@beispiel.example>"),
            "{mail}"
        );
        // Replying is not opening: the core sets nothing to seen while doing it.
        let page = core
            .threads(format!("{account}/Kunden/Nord"), None, 10)
            .await
            .expect("list");
        assert!(page.rows[0].unread);
    }

    #[tokio::test]
    async fn forward_and_attachment_fetch_the_body_themselves() {
        let (core, server, account, _dir) = unopened().await;
        core.send(OutgoingMail {
            account_id: account.clone(),
            kind: ComposeKind::Forward,
            reference_local_id: Some(format!("{account}/Kunden/Nord/7")),
            to: "bau@beispiel.example".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Fwd: Ziegel".into(),
            text: "Zur Kenntnis".into(),
            files: Vec::new(),
        })
        .await
        .expect("forward");
        let mail = String::from_utf8_lossy(&server.sent.lock().unwrap()[0]).into_owned();
        assert!(
            mail.contains("plan.pdf"),
            "the attachment is missing: {mail}"
        );

        let (core, _server, account, _dir) = unopened().await;
        let attachment = core
            .attachment(format!("{account}/Kunden/Nord/7/anhang/0"))
            .await
            .expect("attachment");
        assert_eq!(attachment.content, b"PLAN");
    }

    #[tokio::test]
    async fn a_foreign_message_is_still_not_fetched() {
        let (core, server, account, _dir) = unopened().await;
        let other = core.create_account(draft()).await.expect("create");
        let result = core
            .compose_template(
                other,
                ComposeKind::Forward,
                Some(format!("{account}/Kunden/Nord/7")),
            )
            .await;
        assert!(
            matches!(result, Err(CoreError::NotFound { .. })),
            "{result:?}"
        );
        assert!(server.fetched.lock().unwrap().is_empty());
    }

    /// One message in the inbox, with body; `sent_at` as in the sync
    /// (without `Date:` the server's received date).
    async fn one_message(
        raw: &str,
        sent_at: i64,
    ) -> (Arc<Core>, String, String, tempfile::TempDir) {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("create");
        let folders = format!("{account}/INBOX");
        let id = format!("{folders}/1");
        let mut store = core.store().expect("store");
        store
            .save_folder(&folders, &account, "INBOX", '/')
            .expect("folder");
        store
            .write_messages(&[mail_store::MessageRow {
                id: id.clone(),
                account_id: account.clone(),
                folder_id: folders.clone(),
                server_id: "1".into(),
                message_id: None,
                thread_key: "t1".into(),
                subject: "Angebot".into(),
                subject_normalized: "angebot".into(),
                from_name: None,
                from_address: "kunde@beispiel.example".into(),
                sent_at,
                received_at: None,
                auto_submitted: None,
                size: 1,
                flags: String::new(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("write");
        store
            .write_body(&id, None, None, raw.as_bytes())
            .expect("body");
        drop(store);
        (core, account, id, dir)
    }

    /// #11537: If `Date:` is missing, the quote takes the received date like
    /// the reading view — not 1970-01-01. With `Date:`, `Date:` still applies.
    #[tokio::test]
    async fn quote_without_date_takes_the_received_date() {
        const INBOX: i64 = 1_765_706_400_000;
        let without = "From: kunde@beispiel.example\r\nTo: ich@beispiel.example\r\nSubject: Angebot\r\n\
                    Content-Type: text/plain; charset=utf-8\r\n\r\nHallo\r\n";
        let (core, account, id, _dir) = one_message(without, INBOX).await;
        let template = core
            .compose_template(account, ComposeKind::Reply, Some(id))
            .await
            .expect("template");
        assert_eq!(template.quote.expect("quote").sent_at, INBOX);

        let with = format!("Date: Tue, 14 Nov 2023 22:13:20 +0000\r\n{without}");
        let (core, account, id, _dir) = one_message(&with, INBOX).await;
        let template = core
            .compose_template(account, ComposeKind::Reply, Some(id))
            .await
            .expect("template");
        assert_eq!(template.quote.expect("quote").sent_at, 1_700_000_000_000);
    }

    /// #11537: The quote of a mail with `javascript:`, `on*` and `<script>`
    /// in a table (preserved block) carries none of it — neither in the
    /// template nor in the mail built from it. Ordinary links stay.
    #[tokio::test]
    async fn quote_carries_nothing_executable() {
        let raw = "From: kunde@beispiel.example\r\nTo: ich@beispiel.example\r\nSubject: Angebot\r\n\
                   Content-Type: text/html; charset=utf-8\r\n\r\n\
                   <table><tr><td><a href=\"https://beispiel.example/web\">Web</a> \
                   <a href=\"javascript:alert(1)\" onclick=\"boese()\">J</a> \
                   <a href=\"mailto:k@beispiel.example\">Mail</a>\
                   <img src=\"cid:x\" onerror=\"boese()\"><script>boese()</script></td></tr></table>\r\n";
        let (core, account, id, _dir) = one_message(raw, 1).await;
        for kind in [
            ComposeKind::Reply,
            ComposeKind::ReplyAll,
            ComposeKind::Forward,
        ] {
            let quote = core
                .compose_template(account.clone(), kind, Some(id.clone()))
                .await
                .expect("template")
                .quote
                .expect("quote");
            let Some(crate::compose_document::BlockKind::Preserved { html }) =
                quote.document.blocks.first().map(|block| &block.kind)
            else {
                panic!("table not preserved: {:?}", quote.document);
            };
            let built = crate::compose_document::as_html(&quote.document);
            for html in [html.as_str(), built.as_str()] {
                let lower = html.to_ascii_lowercase();
                for evil in ["javascript:", "onclick", "onerror", "<script"] {
                    assert!(!lower.contains(evil), "{kind:?}: {evil} in {html}");
                }
                for stays in [
                    r#"href="https://beispiel.example/web""#,
                    r#"href="mailto:k@beispiel.example""#,
                ] {
                    assert!(html.contains(stays), "{kind:?}: {stays} missing in {html}");
                }
            }
        }
    }

    /// The rebuild on a device with contents from before the index: in
    /// batches, and an interrupted run (app ended) resumes with the rest
    /// instead of starting from scratch or doing something twice.
    #[tokio::test]
    async fn search_is_filled_in_in_batches_and_resumably() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("create");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("store");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("folder");
            let rows: Vec<_> = (0..3)
                .map(|position| mail_store::MessageRow {
                    id: format!("{folders}/{position}"),
                    account_id: account.clone(),
                    folder_id: folders.clone(),
                    server_id: position.to_string(),
                    message_id: None,
                    thread_key: format!("t{position}"),
                    subject: format!("Mail {position}"),
                    subject_normalized: format!("mail {position}"),
                    from_name: None,
                    from_address: "a@beispiel.example".into(),
                    sent_at: position,
                    received_at: None,
                    auto_submitted: None,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    // Already known: this is about the search index.
                    recipients: Some("[[],[]]".into()),
                })
                .collect();
            store.write_messages(&rows).expect("write");
            for position in 0..3 {
                let raw = format!(
                    "From: a@beispiel.example\r\nTo: Bauleitung <bau@firma.example>\r\n\
                     Subject: Mail {position}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDie Ziegel kommen am Montag.\r\n"
                );
                store
                    .write_body(
                        &format!("{folders}/{position}"),
                        Some("Die Ziegel kommen am Montag."),
                        None,
                        raw.as_bytes(),
                    )
                    .expect("body");
            }
            // This is the state on a device that is just getting version 5.
            store
                .connection()
                .execute("DELETE FROM search_text", [])
                .expect("clear");
        }
        let hits = |word: &str| {
            let core = core.clone();
            let account = account.clone();
            let word = word.to_owned();
            async move {
                core.search(account, word, 10)
                    .await
                    .expect("search")
                    .hits
                    .len()
            }
        };
        assert_eq!(hits("mail").await, 0);

        // Two batches of 2: first headers …
        assert_eq!(core.fill_in_search(2).await.expect("fill in"), 2);
        // … here the app "ends". The next start continues:
        assert_eq!(core.fill_in_search(2).await.expect("fill in"), 1);
        assert_eq!(hits("mail").await, 3, "all headers there");
        assert_eq!(hits("ziegel").await, 0, "texts not yet");

        assert_eq!(core.fill_in_search(2).await.expect("fill in"), 2);
        assert_eq!(hits("ziegel").await, 2);
        assert_eq!(core.fill_in_search(2).await.expect("fill in"), 1);
        assert_eq!(core.fill_in_search(2).await.expect("fill in"), 0, "done");
        assert_eq!(hits("ziegel").await, 3);
        assert_eq!(
            hits("bauleitung").await,
            3,
            "recipients from the raw message"
        );

        let result = core
            .search(account.clone(), "ziegel".into(), 10)
            .await
            .expect("search");
        assert!(result.local_only);
        assert_eq!(result.query, "ziegel");
        assert!(
            result.hits[0]
                .snippet
                .iter()
                .any(|piece| piece.highlighted && piece.text == "Ziegel")
        );
    }

    /// A server whose search yields three different things in three
    /// folders: INBOX meanwhile has a different UIDVALIDITY, "Archiv"
    /// returns a hit, "Kaputt" rejects.
    struct SearchServer;

    #[async_trait::async_trait]
    impl AccountBackend for SearchServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(["INBOX", "Archiv", "Kaputt"]
                .into_iter()
                .map(|path| mail_proto::Folder {
                    path: path.into(),
                    name: path.into(),
                    delimiter: '/',
                    parent: None,
                    total: 0,
                    unread: 0,
                    role: None,
                    uidvalidity: None,
                    highestmodseq: None,
                })
                .collect())
        }
        async fn search(
            &self,
            paths: &[String],
            query: &str,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::ServerSearch> {
            assert_eq!(paths, ["INBOX", "Archiv", "Kaputt"]);
            assert_eq!(query, "Kellerfund");
            let hit = |path: &str, id: &str, uidvalidity| mail_proto::ServerHit {
                path: path.into(),
                headers: mail_proto::Headers {
                    id: id.into(),
                    message_id: Some(format!("{id}@beispiel.example")),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: "Alte Unterlagen".into(),
                    from_name: None,
                    from: "archiv@beispiel.example".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_551_686_400_000,
                    received_at: None,
                    auto_submitted: "no".into(),
                    size: 1,
                    flags: vec![mail_proto::Flag::Seen],
                },
                uidvalidity: Some(uidvalidity),
            };
            Ok(mail_proto::ServerSearch {
                hits: vec![hit("INBOX", "3", 5), hit("Archiv", "8", 9)],
                rejected: vec!["Kaputt".into()],
            })
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, path: &str, id: &str) -> mail_proto::Result<Vec<u8>> {
            assert_eq!((path, id), ("Archiv", "8"), "only the new hit");
            Ok(
                b"From: archiv@beispiel.example\r\nSubject: Alte Unterlagen\r\n\
                 Message-ID: <8@beispiel.example>\r\n\r\nIm Keller lag ein Kellerfund.\r\n"
                    .to_vec(),
            )
        }
        async fn set_flags(
            &self,
            _: &str,
            _: &str,
            _: &[mail_proto::Flag],
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
        }
        async fn delete_permanently(
            &self,
            _: &str,
            _: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
    }

    #[tokio::test]
    async fn server_hits_land_in_the_local_search_except_for_a_foreign_epoch() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("create");
        let inbox = format!("{account}/INBOX");
        let archive = format!("{account}/Archiv");
        {
            // This device knows the INBOX with a different UIDVALIDITY:
            // UID 3 there is a different message than the one at the server.
            let store = core.store().expect("store");
            store
                .save_folder(&inbox, &account, "INBOX", '/')
                .expect("folder");
            store.save_uidvalidity(&inbox, 4).expect("save");
        }

        let result = core
            .search_at(&SearchServer, account.clone(), "Kellerfund".into(), 50)
            .await
            .expect("search");

        assert!(!result.local_only);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.hits[0].folder_id, archive);
        assert!(
            result.hits[0]
                .snippet
                .iter()
                .any(|piece| piece.highlighted && piece.text == "Kellerfund"),
            "body fetched: {:?}",
            result.hits[0].snippet
        );
        let mut not_searched = result.not_searched_folders.clone();
        not_searched.sort();
        assert_eq!(not_searched, [inbox.clone(), format!("{account}/Kaputt")]);

        let store = core.store().expect("store");
        // Nothing written into the INBOX, its UIDVALIDITY not touched; the
        // archive's saved, so that the next sync checks it.
        assert!(store.server_ids(&inbox).expect("INBOX").is_empty());
        assert_eq!(store.uidvalidity(&inbox).expect("INBOX"), Some(4));
        assert_eq!(store.uidvalidity(&archive).expect("archive"), Some(9));
        assert_eq!(store.server_ids(&archive).expect("archive"), ["8"]);
    }
}

#[cfg(test)]
mod sent_tests {
    use super::{find_sent, folder_with_role};

    fn folders(path: &str, role: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.to_owned(),
            name: path.rsplit(['/', '.']).next().unwrap_or(path).to_owned(),
            delimiter: '.',
            parent: None,
            total: 0,
            unread: 0,
            role: role.map(str::to_owned),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn jmap_takes_the_port_only_if_it_differs_from_the_usual() {
        assert_eq!(
            crate::core::jmap_base("mail.beispiel.example", 443),
            "https://mail.beispiel.example"
        );
        assert_eq!(
            crate::core::jmap_base("mail.beispiel.example", 8443),
            "https://mail.beispiel.example:8443"
        );
    }

    #[test]
    fn the_role_beats_the_name() {
        let list = [
            folders("Gesendet", None),
            folders("Archiv/Postausgang", Some("sent")),
        ];
        assert_eq!(find_sent(&list).as_deref(), Some("Archiv/Postausgang"));
    }

    #[test]
    fn without_a_role_the_name_helps() {
        for name in [
            "Sent",
            "Gesendet",
            "Sent Items",
            "Gesendete Elemente",
            "INBOX.Gesendet",
        ] {
            let list = [folders("INBOX", None), folders(name, None)];
            assert_eq!(find_sent(&list).as_deref(), Some(name), "not found: {name}");
        }
    }

    #[test]
    fn a_similar_name_does_not_count() {
        // Otherwise the copy ends up in a customer's filing folder.
        let list = [
            folders("INBOX", None),
            folders("Rechnungen gesendet 2024", None),
        ];
        assert_eq!(find_sent(&list), None);
    }

    #[test]
    fn without_a_hit_no_guess() {
        let list = [folders("INBOX", None), folders("Entwürfe", None)];
        assert_eq!(find_sent(&list), None);
    }

    #[test]
    fn trash_and_archive_by_role_and_name() {
        let by_role = [folders("INBOX", None), folders("Irgendwas", Some("trash"))];
        assert_eq!(
            folder_with_role(&by_role, "trash").as_deref(),
            Some("Irgendwas")
        );

        for (name, role) in [
            ("Papierkorb", "trash"),
            ("Deleted Items", "trash"),
            ("Gelöschte Elemente", "trash"),
            ("Archiv", "archive"),
            ("Archives", "archive"),
            ("Entwürfe", "drafts"),
            ("Spam", "junk"),
        ] {
            let list = [folders("INBOX", None), folders(name, None)];
            assert_eq!(
                folder_with_role(&list, role).as_deref(),
                Some(name),
                "{name} not recognised as {role}"
            );
        }
    }

    #[test]
    fn archive_at_gmail_is_all_mail() {
        let gmail = [
            folders("INBOX", None),
            folders("[Gmail]/Alle Nachrichten", Some("all")),
            folders("[Gmail]/Papierkorb", Some("trash")),
        ];
        assert_eq!(
            folder_with_role(&gmail, "archive").as_deref(),
            Some("[Gmail]/Alle Nachrichten")
        );
        // A real archive takes precedence, and this does not apply to other roles.
        let with_archive = [folders("Alles", Some("all")), folders("Archiv", None)];
        assert_eq!(
            folder_with_role(&with_archive, "archive").as_deref(),
            Some("Archiv")
        );
        assert_eq!(folder_with_role(&gmail, "sent"), None);
    }

    #[test]
    fn connection_settings_from_before_browser_login_stay_readable() {
        let old = r#"{"host":"h","port":993,"benutzer":"b","verschluesselung":"Tls",
            "jmap_sitzung":null,"anmeldeart":"Passwort","smtp_host":null,"smtp_port":null}"#;
        let data: crate::ConnectionSettings = serde_json::from_str(old).expect("readable");
        assert_eq!(data.provider, None);
    }

    #[test]
    fn a_similarly_named_folder_is_not_trash() {
        // "Papierkorb 2024" is a filing folder. Whoever takes it for the
        // trash throws mail to a place where nobody looks for it — and
        // deletes it along with the rest when emptying.
        let list = [folders("INBOX", None), folders("Papierkorb 2024", None)];
        assert_eq!(folder_with_role(&list, "trash"), None);
    }
}

#[cfg(test)]
mod parent_tests {
    use super::listed_parent;

    fn folder(path: &str, delimiter: char, parent: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.to_owned(),
            name: path.rsplit(delimiter).next().unwrap_or(path).to_owned(),
            delimiter,
            parent: parent.map(str::to_owned),
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn the_listed_parent_is_named() {
        let list = [
            folder("Archiv", '/', None),
            folder("Archiv/2025", '/', Some("Archiv")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("Archiv"));
        assert_eq!(listed_parent(&list[0], &list), None);
    }

    /// Dovecot and Courier (and GreenMail) separate with a dot.
    #[test]
    fn a_dot_delimiter_works_the_same() {
        let list = [
            folder("INBOX", '.', None),
            folder("INBOX.Rechnungen", '.', Some("INBOX")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("INBOX"));
    }

    /// IMAP lists no `\Noselect` folder: then the next ancestor up counts,
    /// and with none listed the folder is on the top level.
    #[test]
    fn a_missing_parent_falls_back_to_the_nearest_listed_ancestor() {
        let list = [
            folder("Kunden", '/', None),
            folder("Kunden/Alt/Meier", '/', Some("Kunden/Alt")),
            folder("[Gmail]/Sent Mail", '/', Some("[Gmail]")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("Kunden"));
        assert_eq!(listed_parent(&list[2], &list), None);
    }

    /// JMAP: `parentId` is a Mailbox id. Listed, it counts; not listed, it
    /// holds no delimiter to climb, and the folder is on the top level.
    #[test]
    fn jmap_parent_ids_are_taken_as_they_are() {
        let list = [
            folder("m7", '/', None),
            folder("m9", '/', Some("m7")),
            folder("m3", '/', Some("unbekannt")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("m7"));
        assert_eq!(listed_parent(&list[2], &list), None);
    }
}
