//! The sync engine.
//!
//! This is the part that cannot be bolted on later. A client that simply
//! fetches "the last 50 messages" on startup works in the demo and falls
//! over in real use:
//!
//! - A folder with 40,000 messages is read again on every start.
//! - A flag set on the phone never arrives on the computer.
//! - The server is switched, UIDVALIDITY changes, and from then on the app
//!   shows messages that do not exist.
//!
//! Three things guard against this, and they belong in from the start:
//! `uidvalidity` per folder, `highestmodseq` for the flags (CONDSTORE), and
//! a queue for everything that happened locally.

use serde::{Deserialize, Serialize};

pub mod threading;

/// What we know about the sync state of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderState {
    pub folder_id: String,
    /// If this value changes, EVERY stored UID of this folder is worthless.
    /// That is no corner case: server migrations, restores from a backup and
    /// some providers on a plan change trigger it.
    pub uidvalidity: Option<u32>,
    /// With CONDSTORE we can ask for "everything that changed since X"
    /// instead of counting through the folder.
    pub highestmodseq: Option<u64>,
    pub highest_uid: Option<u32>,
    pub synced_at: Option<i64>,
}

/// What the sync decided to do. A type of its own, so the decision can be
/// tested without needing a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncPlan {
    /// Nothing to do.
    Nothing,
    /// Fetch only the new ones, starting at this UID.
    FromUid(u32),
    /// Fetch only the changes (CHANGEDSINCE).
    SinceModseq(u64),
    /// Discard everything and read again. UIDVALIDITY has changed — the only
    /// answer to that which leaves no ghosts behind.
    FromScratch { reason: String },
}

pub fn determine_sync_plan(local: &FolderState, server: &mail_proto::Folder) -> SyncPlan {
    match (local.uidvalidity, server.uidvalidity) {
        (Some(old_value), Some(new_value)) if old_value != new_value => SyncPlan::FromScratch {
            reason: format!("UIDVALIDITY {old_value} → {new_value}"),
        },
        (None, _) => SyncPlan::FromScratch {
            reason: "never synced".to_owned(),
        },
        _ => match (local.highestmodseq, server.highestmodseq) {
            (Some(old_value), Some(new_value)) if new_value > old_value => {
                SyncPlan::SinceModseq(old_value)
            }
            (Some(old_value), Some(new_value)) if new_value == old_value => SyncPlan::Nothing,
            _ => match local.highest_uid {
                Some(uid) => SyncPlan::FromUid(uid + 1),
                None => SyncPlan::FromScratch {
                    reason: "no sync state".to_owned(),
                },
            },
        },
    }
}

/// A local change that still has to reach the server.
///
/// Every kind must be **idempotently repeatable**. The network drops in the
/// middle of sending, and on the next start nobody knows whether the server
/// saw the operation. "Mark as read" twice is harmless; "move" twice is not
/// — that is why `Move` carries the target id and not "one folder further".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum PendingOperation {
    #[serde(rename = "FlaggeSetzen")]
    SetFlag {
        #[serde(rename = "nachricht_id")]
        local_id: String,
        #[serde(rename = "flagge")]
        flag: String,
        #[serde(rename = "gesetzt")]
        set: bool,
    },
    #[serde(rename = "Verschieben")] // i18n: keep — a stored name
    Move {
        #[serde(rename = "nachricht_id")]
        local_id: String,
        #[serde(rename = "nach_ordner_id")]
        to_folder_id: String,
        /// The target is the archive, and the message goes into the folder
        /// of this year below it. Missing in jobs stored by older versions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        year: Option<i32>,
    },
    #[serde(rename = "Senden")] // i18n: keep — a stored name
    Send {
        #[serde(rename = "entwurf_id")]
        draft_id: String,
    },
    /// File the copy in "Sent". An operation of its own, because it has to be
    /// caught up even when sending succeeded long ago — otherwise the copy
    /// is silently missing.
    #[serde(rename = "InGesendetAblegen")]
    CopyToSent {
        #[serde(rename = "entwurf_id")]
        draft_id: String,
    },
    /// Bring a message back from a folder where it sits under an unknown id:
    /// after a move (IMAP assigns a new UID in the target, which async-imap
    /// does not hand out) or from "Snoozed". It is found by its Message-ID.
    /// Repeatable: if nothing is found any more, it is already back — or
    /// another device fetched it.
    #[serde(rename = "Zurueckholen")]
    MoveBack {
        message_id: String,
        #[serde(rename = "von_ordner_id")] // i18n: keep — stored serde name
        from_folder_id: String,
        #[serde(rename = "nach_ordner_id")]
        to_folder_id: String,
        /// Remove \Seen — when waking, so that it stands out.
        #[serde(rename = "ungelesen", default)]
        unread: bool,
        /// The keyword to remove (`$schlummer-…`).
        #[serde(rename = "schluesselwort_weg", default)]
        remove_keyword: Option<String>,
        /// The keyword to set instead: undoing a new wake time brings back
        /// the one before. Missing in jobs stored by older versions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set_keyword: Option<String>,
        /// It was filed under this year below `from_folder_id`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        year: Option<i32>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_folder(uidvalidity: Option<u32>, modseq: Option<u64>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: "INBOX".into(),
            name: "INBOX".into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: None,
            uidvalidity,
            highestmodseq: modseq,
        }
    }

    fn local(uidvalidity: Option<u32>, modseq: Option<u64>, uid: Option<u32>) -> FolderState {
        FolderState {
            folder_id: "o1".into(),
            uidvalidity,
            highestmodseq: modseq,
            highest_uid: uid,
            synced_at: Some(0),
        }
    }

    #[test]
    fn changed_uidvalidity_forces_full_reread() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), Some(10), Some(500)),
            &server_folder(Some(2), Some(10)),
        );
        assert!(matches!(sync_plan, SyncPlan::FromScratch { .. }));
    }

    #[test]
    fn same_modseq_means_nothing_to_do() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), Some(10), Some(500)),
            &server_folder(Some(1), Some(10)),
        );
        assert_eq!(sync_plan, SyncPlan::Nothing);
    }

    #[test]
    fn without_condstore_fetches_from_last_uid() {
        let sync_plan = determine_sync_plan(
            &local(Some(1), None, Some(500)),
            &server_folder(Some(1), None),
        );
        assert_eq!(sync_plan, SyncPlan::FromUid(501));
    }
}
