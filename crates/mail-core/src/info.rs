//! The view models — what goes out across the boundary.
//!
//! Coarse on purpose. A core that offers `subject(id)` and `sender(id)`
//! separately gets called three times per row by the UI; with 200 rows that
//! is 600 boundary crossings for one screen. Here the finished row goes out
//! instead.
//!
//! Timestamps are Unix milliseconds (`i64`), not date types: Swift and Kotlin
//! have their own, and a time zone travelling across the boundary is a source
//! of errors with nothing in return.

use crate::account::AccountArea;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AccountInfo {
    pub id: String,
    pub label: String,
    pub address: String,
    /// The name in the "From" of outgoing mails, if set.
    pub sender_name: Option<String>,
    pub health: Health,
    pub unread: u32,
    /// What a task made from a mail of this account should suggest.
    pub area: AccountArea,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Health {
    Good,
    /// Reachable, but with a caveat — say a token that expires soon.
    Degraded {
        reason: String,
    },
    Broken {
        reason: String,
    },
    /// Access was revoked or has lapsed (only with login in the browser).
    /// Waiting does not help: the UI offers "Neu anmelden".
    LoginRequired {
        reason: String,
    },
    /// Never connected yet.
    Unknown,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FolderInfo {
    pub id: String,
    pub path: String,
    pub label: String,
    /// Inbox, Sent, Trash … — the UI should not have to guess system folders
    /// from German names.
    pub role: FolderRole,
    pub total: u32,
    pub unread: u32,
    /// What the server itself says about the role (SPECIAL-USE without the
    /// backslash, JMAP `role`), raw — including roles that `role` does not
    /// know. Gmail has no archive, only "All Mail" (`all`): that is where the
    /// core archives to, and a UI has to be able to see it
    /// (`folder_for_role`). `None`: the server names none.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub server_role: Option<String>,
    /// The `id` of the folder this one sits in — always one in the same
    /// list, the nearest listed ancestor if the direct parent is missing
    /// (IMAP lists no `\Noselect` folder). `None` on the top level. From
    /// JMAP `parentId`, for IMAP from path and delimiter.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FolderRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Spam,
    Archive,
    /// The "Schlummern" folder this app creates for snoozed threads. Not a
    /// server role — recognised by its name.
    Snoozed,
    Other,
}

/// What a folder is called in the UI. System folders are named differently
/// at every provider ("INBOX", "Sent Items", "Gesendete Objekte",
/// "[Gmail]/Sent Mail"); the app names them uniformly by their role. Only
/// own folders keep their label.
///
/// In the core, so that desktop, Android and iOS show the same names, in the
/// language set with [`set_language`](crate::set_language).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn folder_display_name(role: FolderRole, label: String) -> String {
    match role {
        FolderRole::Inbox => mail_texts::folder_inbox(),
        FolderRole::Drafts => mail_texts::folder_drafts(),
        FolderRole::Sent => mail_texts::folder_sent(),
        FolderRole::Archive => mail_texts::folder_archive(),
        FolderRole::Spam => mail_texts::folder_spam(),
        FolderRole::Trash => mail_texts::folder_trash(),
        FolderRole::Snoozed => mail_texts::folder_snoozed(),
        FolderRole::Other => return label,
    }
    .to_owned()
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadSummary {
    pub thread_id: String,
    pub subject: String,
    /// Who the thread is with, ready to display: names, otherwise addresses,
    /// the latest first and never oneself. Where one is the sender, an entry
    /// "An: …".
    pub participants: Vec<String>,
    pub preview: String,
    pub last_message_at: i64,
    pub count: u32,
    pub unread: bool,
    pub flagged: bool,
    /// The last message from somebody else already has a reply, from here or
    /// from any other mail program (`answered.rs`).
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub answered: bool,
    pub has_attachment: bool,
    /// Snoozed until when, if snoozed.
    pub snoozed_until: Option<i64>,
    /// The circle in front of the row: who the thread is with. `None` as
    /// long as that is not known — the UI then shows a circle without
    /// initials, so that the rows start aligned below each other.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub sender_avatar: Option<crate::sender_avatar::SenderAvatar>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MessageInfo {
    pub id: String,
    pub thread_id: String,
    pub subject: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub sent_at: i64,
    /// Not read yet — per message, not per thread: if a new one arrives in
    /// an open thread, only it is unread.
    pub unread: bool,
    /// The text body, already prepared: inline images are rewritten by
    /// `cid:` replacement to local ids, not to foreign addresses. Whatever
    /// points outside only points outside once the person allows it.
    pub body: Body,
    pub attachments: Vec<AttachmentInfo>,
    /// Sent by the account itself — an own reply from "Gesendet" or a copy
    /// to oneself.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub from_me: bool,
    /// The id (`id`) of the message in the same thread that this one replies
    /// to (In-Reply-To). `None` if it is not there or the header is missing.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub reply_to_id: Option<String>,
    /// What can be folded away without hiding anything — see `thread.rs`.
    /// `None` as long as nobody has folded.
    #[cfg_attr(feature = "ffi", uniffi(default = None))]
    pub quote_fold: Option<crate::thread::QuoteFold>,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Address {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Body {
    /// Plain text. Always present, if need be derived from the HTML.
    Text { content: String },
    /// A parsed HTML document: a flat sequence of blocks that each platform
    /// paints with its own means. No HTML any more, no WebView — see
    /// `document.rs`.
    Html {
        document: crate::document::MailDocument,
        /// Plain text of the same message, for preview and search.
        text_fallback: String,
        /// The **sanitized** HTML for the original view (the way the sender
        /// meant the mail). Without scripts, event attributes, forms and
        /// embedded frames; foreign addresses are still in it, they are
        /// loaded only once the person allows it — the UI decides that, not
        /// this field.
        html: String,
    },
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AttachmentInfo {
    pub id: String,
    pub file_name: String,
    pub media_type: String,
    pub size: u64,
    /// Inline images are in the text body and do not belong in the
    /// attachment list below it.
    pub inline: bool,
    /// The Content-Id the text body refers to with `cid:`.
    pub content_id: Option<String>,
}

impl MessageInfo {
    /// The displayable text, whichever part is present.
    ///
    /// It is here and not in the UI: otherwise each of the three platforms
    /// rebuilds the case distinction, and one of them forgets the HTML case
    /// — for newsletters the display there would stay empty.
    pub fn body_text(&self) -> String {
        self.body.text()
    }
}

impl Body {
    /// Plain text, whichever variant it is.
    pub(crate) fn text(&self) -> String {
        match self {
            Body::Text { content } => content.clone(),
            Body::Html { text_fallback, .. } => text_fallback.clone(),
        }
    }
}

/// One page of thread rows together with the cursor for the next. No page
/// numbers: IMAP folders change underhand, a cursor survives that.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ThreadPage {
    pub rows: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
    /// The server may hold older mails that are not on this device.
    /// "Älteste zuerst" and every filter do not know them — the UI says so.
    #[cfg_attr(feature = "ffi", uniffi(default = false))]
    pub older_at_server: bool,
}

/// A piece of text, highlighted or not. A line with hits is a sequence of
/// such pieces — no character positions, because Rust, Swift and Kotlin
/// count characters differently.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextPiece {
    pub text: String,
    pub highlighted: bool,
}

/// A thread the search found, in the folder it sits in.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchHit {
    /// This opens the thread (`Core::thread`).
    pub folder_id: String,
    /// For the folder hint on the row. The UI knows the label from its
    /// folder list.
    pub folder_path: String,
    /// The row as in the thread list; `subject` is the subject of the newest
    /// MATCHING message, `preview` the snippet as text.
    pub row: ThreadSummary,
    /// The same subject with highlighting.
    pub subject: Vec<TextPiece>,
    /// A snippet of the text around the first hit, with highlighting. Empty
    /// as long as the body of the message has not been fetched.
    pub snippet: Vec<TextPiece>,
}

/// The result of a search.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchResult {
    /// The input this answers. A UI that searches on every keystroke gets
    /// answers back in any order and discards those that no longer match
    /// the input.
    pub query: String,
    pub hits: Vec<SearchHit>,
    /// Only the own contents were searched (`Core::search`). Mails that were
    /// never synced are missing; `Core::search_on_server` finds those, and
    /// its result carries `false` here.
    pub local_only: bool,
    /// Folders (ids as in the folder list) where the search at the server
    /// did not work — the server refused, or the folder has to be synced
    /// first. Empty for the local search.
    pub not_searched_folders: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_are_named_by_role_own_ones_by_label() {
        assert_eq!(
            folder_display_name(FolderRole::Inbox, "INBOX".into()),
            "Posteingang"
        );
        assert_eq!(
            folder_display_name(FolderRole::Sent, "[Gmail]/Sent Mail".into()),
            "Gesendet"
        );
        assert_eq!(
            folder_display_name(FolderRole::Drafts, "Drafts".into()),
            "Entwürfe"
        );
        assert_eq!(
            folder_display_name(FolderRole::Trash, "Trash".into()),
            "Papierkorb"
        );
        assert_eq!(
            folder_display_name(FolderRole::Other, "Rechnungen 2026".into()),
            "Rechnungen 2026"
        );
    }
}
