//! The path from the core to the UI.
//!
//! The UI does not ask for changes, it is told about them. That is the
//! difference between a list that refreshes when pulled down and one that
//! grows by itself when a mail arrives — and between a core that is quiet
//! and one that is asked three times a second.

use crate::info::{Health, ThreadSummary};
use crate::year_folder::MessageYear;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    /// A sync is running. The UI shows a strip, not a lock.
    SyncRunning {
        account_id: String,
        folder_id: String,
    },
    /// `new_ones`: how many headers the server delivered. `changed`: whether
    /// anything happened in the contents (new, flags, removed) — only then
    /// does a list have to be read again. The watcher syncs on a schedule,
    /// and most of the time nothing has happened.
    SyncFinished {
        account_id: String,
        folder_id: String,
        new_ones: u32,
        changed: bool,
    },
    /// Rows have changed — new mail, seen, flagged, moved.
    /// The UI replaces exactly these rows, not the list.
    RowsChanged {
        folder_id: String,
        rows: Vec<ThreadSummary>,
    },
    RowsGone {
        folder_id: String,
        thread_ids: Vec<String>,
    },
    AccountHealth {
        account_id: String,
        health: Health,
    },
    /// Truly new, unread mail in the inbox — what a system notification is
    /// meant for. Comes AFTER the `SyncFinished` of the same sync.
    ///
    /// `SyncFinished` is no good for this: `new_ones` counts what the server
    /// delivered, and JMAP delivers changed messages along with it — it
    /// would ring on every "seen" from the phone. Here is only what was not
    /// in the contents before. The core stays quiet on the first sync of a
    /// folder since startup (existing mail, new account), after a new
    /// UIDVALIDITY, for drafts, for what is already seen, and for what was
    /// moved into the inbox here (undo) or already lies in another folder of
    /// the account (moved by another device). Whether and how it rings is
    /// up to the platform.
    NewMail {
        account_id: String,
        folder_id: String,
        messages: Vec<NewMessage>,
    },
    /// `Core::empty_trash` has got so far: `done` of `total` mails.
    TrashProgress {
        folder_id: String,
        done: u32,
        total: u32,
    },
    /// Something went wrong, but not in response to a command — a sync in
    /// the background, for example. Belongs in a quiet bar, not in a
    /// dialog.
    Failure {
        text: String,
    },
    /// There is a folder the UI has not seen, e.g. the first one of a new year
    /// in the archive (`year_folder.rs`). `folders` has it.
    FoldersChanged {
        account_id: String,
    },
    /// The server refuses to move or delete these messages. They are back in
    /// their folder; `text` says so. "Erneut versuchen" is `retry_move`.
    MoveRefused {
        text: String,
        refused: RefusedMoves,
    },
}

/// What [`Core::retry_move`](crate::Core::retry_move) needs. Opaque to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RefusedMoves {
    pub from_folder_id: String,
    pub to_folder_id: String,
    pub local_ids: Vec<String>,
    /// Which epoch of the folder the ids belong to (IMAP only).
    pub uidvalidity: Option<u32>,
    /// Into which year of the archive they were to go.
    #[cfg_attr(feature = "ffi", uniffi(default = []))]
    pub years: Vec<MessageYear>,
}

/// A new message, as far as a notification needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct NewMessage {
    pub local_id: String,
    /// The thread that a click on the notification opens.
    pub thread_id: String,
    /// Who sent it, for display: the name from the headers, or the address
    /// where there is none.
    pub from: String,
    pub subject: String,
    pub sent_at: i64,
}

/// Implemented by the platform: a Swift class, a Kotlin object, or on the
/// desktop a channel into the GPUI loop.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}
