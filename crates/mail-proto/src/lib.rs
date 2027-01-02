//! The protocol layer: one contract, two implementations.
//!
//! IMAP and JMAP deliver the same things in incompatible ways. IMAP is
//! folder-based, counts with UIDs and has no notion of a "thread";
//! JMAP is set-based, has thread ids and a state stamp for everything.
//! A core that talks to both directly gets a branch at every turn. That is
//! why `AccountBackend` sits in front of them.
//!
//! The contract is cut to fit IMAP, because IMAP is the weaker model:
//! whatever IMAP can do, JMAP can emulate — not the other way round.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;

pub mod attachment;
pub mod auto_submitted;
mod connecting;
pub mod image;
pub mod imap;
pub mod jmap;
pub mod logging;
mod mailbox_name;
pub mod oauth;
pub mod reference;
mod refusal;
pub mod role;
pub mod sasl;
mod silence;
#[cfg(feature = "test-support")]
pub mod test_net;
pub mod timestamp;
pub mod tls;

// async-imap logs every line it sends at `trace`, including the login with
// password or token. The feature `max_level_debug` (workspace Cargo.toml)
// strips these calls at build time; should it ever go missing, the build is
// meant to fail rather than someone finding their password in the log.
const _: () = assert!(
    log::STATIC_MAX_LEVEL as usize <= log::LevelFilter::Debug as usize,
    "`log` must be built with `max_level_debug`"
);

#[derive(Debug, Clone)]
pub struct ServerAccess {
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Password or OAuth2 access token. Comes from the platform keyring
    /// and is only passed through here, never stored.
    pub secret: String,
    pub tls_mode: TlsMode,
    /// How to log in. Decides how `secret` is to be read.
    pub auth_method: AuthMethod,
    /// Where mail is sent. A separate setting, because outgoing and incoming
    /// servers live on different hosts at almost every provider
    /// (`imap.example.com` vs. `smtp.example.com`) — and at some on
    /// different ports of the same host.
    pub send: Option<OutgoingServer>,
}

#[derive(Debug, Clone)]
pub struct OutgoingServer {
    pub host: String,
    pub port: u16,
    pub tls_mode: TlsMode,
}

/// Where a backend gets its access token from when `AuthMethod::XOauth2`
/// applies.
///
/// A fixed token in `ServerAccess` is not enough: it expires after about an
/// hour, but the backend lives as long as the app and logs in again and
/// again meanwhile (idle, IDLE, sending). So it asks here before EVERY
/// login; whoever answers refreshes when needed.
#[async_trait]
pub trait TokenSource: Send + Sync {
    /// A token that is still valid for a while.
    async fn token(&self) -> Result<String>;

    /// The server did not accept `rejected`. A new token — or `None` if
    /// another one would change nothing. Then the rejection stands.
    async fn after_rejection(&self, rejected: &str) -> Result<Option<String>>;
}

/// How the client identifies itself.
///
/// The difference is not merely a different command: with `Password` the
/// keyring holds a password that stays valid for years. With `XOauth2` an
/// **access token** is needed, which expires after an hour and has to be
/// refreshed (see `TokenSource`) — whoever overlooks this builds a client
/// that silently stops working after an hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthMethod {
    #[default]
    Password,
    /// SASL XOAUTH2. What Gmail and Outlook require — neither has accepted
    /// an ordinary password for years.
    XOauth2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    /// Implicit TLS, the usual case (993 / 465).
    Tls,
    /// Plain text followed by STARTTLS (143 / 587).
    Starttls,
}

#[derive(Debug, Clone)]
pub struct Folder {
    /// The id under which the server addresses the folder. For IMAP the
    /// path, for JMAP the mailbox id — hence a string and not a
    /// struct.
    pub path: String,
    /// The name to display. For IMAP the last path segment, decoded from
    /// modified UTF-7 (`Kunden/M&APw-ller` → "Müller"), for JMAP the name of
    /// the mailbox.
    pub name: String,
    pub delimiter: char,
    /// The path of the folder this one sits in, as the server names it, or
    /// `None` on the top level. IMAP: the path up to the last delimiter
    /// (`Archiv/2025` → `Archiv`), whether or not that folder is listed;
    /// JMAP: the Mailbox's `parentId`.
    pub parent: Option<String>,
    pub total: u32,
    pub unread: u32,
    /// What the server itself says about the role (SPECIAL-USE for IMAP,
    /// `role` for JMAP). Not guessed from the name: a folder "Archiv"
    /// can be an ordinary folder, and "[Gmail]/All Mail" is not one.
    pub role: Option<String>,
    /// IMAP UIDVALIDITY. If it changes, every stored UID of this folder is
    /// worthless and the folder has to be read again.
    pub uidvalidity: Option<u32>,
    pub highestmodseq: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Headers {
    /// The id of the message at the server.
    ///
    /// A string and not a number: IMAP has UIDs, JMAP has `Email/id` —
    /// and a made-up number for JMAP would be a lie that only surfaces on
    /// the second sync.
    pub id: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    /// The sender's display name, decoded. `None` if it is missing.
    pub from_name: Option<String>,
    /// The sender's address.
    pub from: String,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// From the Date header; without one, `received_at`.
    pub sent_at: i64,
    /// When the server took the message in (INTERNALDATE, `receivedAt`).
    /// `None` if it does not say.
    pub received_at: Option<i64>,
    /// The keyword of `Auto-Submitted`, see [`auto_submitted::keyword`].
    pub auto_submitted: String,
    pub size: u32,
    pub flags: Vec<Flag>,
}

/// A recipient. The name decoded, `None` if it is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub name: Option<String>,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flag {
    Seen,
    Flagged,
    Answered,
    Forwarded,
    Draft,
    Deleted,
    /// Anything the server keeps as a keyword of its own.
    Keyword(String),
}

#[derive(Debug, Clone)]
pub struct Page {
    pub headers: Vec<Headers>,
    /// Cursor for the next page — or `None` once the folder is exhausted.
    pub next_cursor: Option<String>,
    /// The UIDVALIDITY that applied while reading.
    ///
    /// It belongs to the page and not merely to the folder list: between
    /// "list folders" and "fetch headers" it can change, and then the
    /// delivered UIDs describe a different epoch than the one the caller
    /// has stored.
    pub uidvalidity: Option<u32>,
    /// The folder's sync state that belongs to these headers — only on the
    /// first page (without `cursor`), because only from there does the next
    /// sync start. Taken BEFORE reading: whatever happens in between, the
    /// next sync delivers again instead of swallowing it.
    pub sync_state: Option<SyncState>,
}

/// What a folder is measured against at the next sync.
///
/// Without it every sync is a full pass — 200 headers, even when nothing
/// has happened. Every field is optional because each protocol delivers
/// only part of it: IMAP the counters, JMAP the `state`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncState {
    /// IMAP UIDVALIDITY. If it differs, the whole sync state is worthless.
    pub uidvalidity: Option<u32>,
    /// IMAP UIDNEXT: everything from here on is new.
    pub uidnext: Option<u32>,
    /// IMAP EXISTS: how many messages the folder had at the server.
    pub count: Option<u32>,
    /// IMAP HIGHESTMODSEQ (CONDSTORE). Only servers with CONDSTORE deliver it.
    pub highestmodseq: Option<u64>,
    /// JMAP `state` of the Email objects.
    pub state: Option<String>,
}

/// Older messages of a folder that the caller does not have yet.
#[derive(Debug, Clone)]
pub struct Backfill {
    /// Newest first.
    pub headers: Vec<Headers>,
    /// With this the caller has everything: nothing is missing beyond it.
    pub complete: bool,
    /// Which epoch the ids belong to (IMAP only).
    pub uidvalidity: Option<u32>,
}

/// Which ids to fetch next — at most `count`, and whether that is all of
/// them. `descending`: the folder's ids, newest first.
///
/// Whatever comes BEFORE the first known one does not count as missing: it
/// arrived since the last sync and belongs to that. If someone else fetched
/// it, it would be known afterwards and never be reported as new mail.
pub fn missing_ids(
    descending: impl IntoIterator<Item = String>,
    known: &HashSet<String>,
    refetch: &HashSet<String>,
    count: u32,
) -> (Vec<String>, bool) {
    let mut missing: Vec<String> = descending
        .into_iter()
        .skip_while(|id| !known.contains(id))
        .filter(|id| !known.contains(id) || refetch.contains(id))
        .take(count as usize + 1)
        .collect();
    let all = missing.len() <= count as usize;
    missing.truncate(count as usize);
    (missing, all)
}

/// Ids of a folder, oldest mail first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdList {
    pub ids: Vec<String>,
    /// Which epoch they belong to (IMAP only).
    pub uidvalidity: Option<u32>,
    /// `new_ids` continues asking from here. For IMAP the UID after the
    /// highest one SEEN, not UIDNEXT: nothing beyond what was seen is proven.
    /// For JMAP the `state`. `None`: the server does not provide one.
    pub cursor: Option<String>,
}

/// What came of [`AccountBackend::delete_from_trash`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrashDeletion {
    /// No longer in the trash.
    pub gone: Vec<String>,
    /// Why the server kept the others.
    pub refused: Option<String>,
}

/// What came out of fetching one specific mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawLookup {
    Found(Vec<u8>),
    /// The folder no longer has it.
    Gone,
    /// Different UIDVALIDITY: the id now refers to a foreign mail.
    UidValidityChanged,
}

/// SHA-256 as a hex string.
pub fn checksum(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What has happened in a folder since a `SyncState`.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    /// Messages that are new in the folder — or whose headers the server
    /// delivers anyway (JMAP). They are filed as in a full sync.
    pub headers: Vec<Headers>,
    /// Known messages with their CURRENT flag state — complete, not as a
    /// difference. A difference could only be computed against a state
    /// that the queue is changing right now.
    pub flags: Vec<(String, Vec<Flag>)>,
    /// Ids the folder no longer has: deleted or moved.
    pub removed: Vec<String>,
    /// The sync state after these changes.
    pub sync_state: SyncState,
    /// Only a first batch: there was too much for one answer. The caller
    /// saves `sync_state` like any other and asks again from there, at once
    /// or after the next start.
    pub more: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("{}", mail_texts::proto_unreachable(.0))]
    Unreachable(String),
    #[error("{}", mail_texts::error_login_rejected(.0))]
    LoginRejected(String),
    #[error("{}", mail_texts::proto_unexpected(.0))]
    Unexpected(String),
    #[error("{}", mail_texts::proto_not_yet_built(.0))]
    NotImplemented(&'static str),
}

pub type Result<T> = std::result::Result<T, ProtocolError>;

/// What a `Notifier` has to say after waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The server reported something: new mail, changed flags, something
    /// gone. What exactly, the next sync tells — the notifier only
    /// rings.
    Changed,
    /// The waiting time is over without anything arriving. The connection
    /// is still up; whoever wants to keep waiting calls `wait` again (which
    /// for IMAP renews the IDLE before the server drops it after 30 minutes).
    Quiet,
}

/// A way for the server to report on its own that something has happened —
/// IMAP IDLE (RFC 2177) or JMAP push via Server-Sent Events
/// (RFC 8620 §7.3).
///
/// It has its **own** connection. On the backend's saved connection every
/// command would otherwise queue up behind the IDLE, which never ends on
/// its own.
///
/// An error means: the connection is gone. The notifier is no longer usable
/// afterwards; whoever wants to keep listening gets a new one. The same
/// applies when a `wait` is cancelled (dropped) — in the middle of an IDLE
/// nobody knows what state the connection is in.
#[async_trait]
pub trait Notifier: Send {
    async fn wait(&mut self, at_most: std::time::Duration) -> Result<Notice>;
}

/// Where a push service takes messages for this device, and the keys that
/// make them readable only there (Web Push, RFC 8291). Whoever knows the
/// address can wake the device, so it is kept out of `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct PushTarget {
    pub url: String,
    /// The device's public P-256 key, base64url.
    pub p256dh: String,
    /// The shared secret, base64url.
    pub auth: String,
}

impl std::fmt::Debug for PushTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PushTarget(<redacted>)")
    }
}

/// Subscriptions with which the server itself wakes a device through a push
/// service (JMAP `PushSubscription`, RFC 8620 §7.2). Unlike a [`Notifier`]
/// it needs no open connection.
///
/// `device` names this installation; the server keeps it as
/// `deviceClientId`. A device has at most one subscription per login.
#[async_trait]
pub trait PushSubscriptions: Send + Sync {
    /// The server's VAPID key (RFC 9749), if it signs its pushes. Some push
    /// services hand out an address only for a named key.
    async fn vapid_key(&self) -> Result<Option<String>>;

    /// Subscribes `device` to delivered mail and replaces what it had. The
    /// server then sends a verification to `target`; until [`confirm`]
    /// nothing else comes.
    ///
    /// [`confirm`]: PushSubscriptions::confirm
    async fn subscribe(&self, device: &str, target: &PushTarget) -> Result<()>;

    /// Sends the code of a verification back. `false`: this subscription is
    /// gone, usually because a newer one has replaced it meanwhile.
    async fn confirm(&self, subscription_id: &str, code: &str) -> Result<bool>;

    /// Extends the subscription of `device` for as long as the server lets
    /// it. `false`: there is no confirmed one (expired, or removed because
    /// the push service no longer knew the address) — subscribe again.
    async fn renew(&self, device: &str) -> Result<bool>;

    /// Removes every subscription of `device`. None there is no error.
    async fn unsubscribe(&self, device: &str) -> Result<()>;
}

/// Where a message lies in its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub id: String,
    /// Which epoch the id belongs to (IMAP only).
    pub uidvalidity: Option<u32>,
}

/// What the search for a Message-ID in the folder turned up.
///
/// Not found means two different things: whoever has seen the whole folder
/// knows it is not there. Whoever has only seen the newest ones (Stalwart
/// does not search that header, #1964) does not know. Storing something a
/// second time on that basis could mean duplicating it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// Lies there, once or more often. Never empty.
    Found(Vec<Location>),
    /// The whole folder was asked: it is not there.
    Absent,
    /// Not found, but not the whole folder was asked.
    Unclear,
}

impl Lookup {
    /// From the locations of a search that covered the whole folder.
    pub fn from_locations(locations: Vec<Location>) -> Self {
        if locations.is_empty() {
            Self::Absent
        } else {
            Self::Found(locations)
        }
    }

    /// Where it lies; empty for `Absent` and `Unclear`.
    pub fn locations(self) -> Vec<Location> {
        match self {
            Self::Found(locations) => locations,
            Self::Absent | Self::Unclear => Vec::new(),
        }
    }
}

/// A message the search at the server found, with the folder it lies in.
/// If the same Email (JMAP) lies in two mailboxes, those are two hits —
/// locally they are two messages as well.
#[derive(Debug, Clone)]
pub struct ServerHit {
    pub path: String,
    pub headers: Headers,
    /// Which epoch the id belongs to (IMAP only). The caller only stores
    /// the hit if it matches the one it has saved.
    pub uidvalidity: Option<u32>,
}

/// What a search at the server turned up.
#[derive(Debug, Clone, Default)]
pub struct ServerSearch {
    pub hits: Vec<ServerHit>,
    /// Folders that rejected the search command (IMAP `NO`/`BAD`, e.g. a
    /// folder the server does not want to open right now, or a charset it
    /// does not know). The others are searched nonetheless.
    pub rejected: Vec<String>,
}

/// What is stored under a metadata entry on the account
/// (`AccountBackend::account_metadata`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountMetadata {
    /// This server does not support such entries.
    Unsupported,
    Empty,
    Value(String),
}

/// What the core needs from a mailbox — and no more.
#[async_trait]
pub trait AccountBackend: Send + Sync {
    async fn folders(&self) -> Result<Vec<Folder>>;

    /// The server's own count of unread messages in these folders, in one
    /// round trip. A folder the server says nothing about is missing.
    /// Separate from `folders`, because with IMAP it costs a STATUS per
    /// folder, and most callers of `folders` only look for a role.
    async fn unread(&self, _paths: &[String]) -> Result<HashMap<String, u32>> {
        Ok(HashMap::new())
    }

    /// Headers from `cursor` descending, at most `count`. Descending,
    /// because every UI starts with the newest message.
    async fn headers(&self, path: &str, cursor: Option<&str>, count: u32) -> Result<Page>;

    /// What has changed since `sync_state` — instead of fetching everything
    /// again.
    ///
    /// `known` are the ids the caller has stored for this folder. Only
    /// through them can a server without a change log (IMAP without
    /// CONDSTORE/QRESYNC) tell what has disappeared.
    ///
    /// After a long absence it comes in batches, the oldest first (`more`).
    ///
    /// `None` means: that cannot be told — no sync state, a different
    /// folder (UIDVALIDITY), or the server cannot compute it. Then the caller
    /// does a full sync. The default does exactly that,
    /// so that an implementation without a change path stays correct.
    async fn changes(
        &self,
        _path: &str,
        _sync_state: &SyncState,
        _known: &[String],
    ) -> Result<Option<Changes>> {
        Ok(None)
    }

    /// The newest messages of the folder that are not in `known`, at most
    /// `count` — for backfilling older mail. Whatever is in `refetch` is
    /// fetched anyway (see `missing_ids`).
    ///
    /// The question is what is missing, not from which point on: the
    /// caller's contents can have gaps.
    async fn backfill(
        &self,
        _path: &str,
        _known: &HashSet<String>,
        _refetch: &HashSet<String>,
        _count: u32,
    ) -> Result<Backfill> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_older_mails(),
        ))
    }

    /// All ids of the folder. Unlike `headers` never just a window, and a
    /// rejection is an error, never an empty folder: whoever decides by it
    /// what is old would otherwise take everything for new.
    async fn ids(&self, _path: &str) -> Result<IdList> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_all_ids(),
        ))
    }

    /// What has come into the folder since `cursor`, including messages
    /// moved in. May name known ones again. `None`: that cannot be told from
    /// there, then only `ids` helps.
    async fn new_ids(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        _cursor: &str,
    ) -> Result<Option<IdList>> {
        Ok(None)
    }

    /// The headers of specific messages, in any order. Whatever no longer
    /// exists is missing. `None`: the folder has a different epoch than
    /// `uidvalidity`.
    async fn headers_of(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        _ids: &[String],
    ) -> Result<Option<Vec<Headers>>> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_headers_by_id(),
        ))
    }

    /// Like `raw_message`, but only if the message still lies there.
    async fn raw_message_at(&self, _path: &str, _location: &Location) -> Result<RawLookup> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_raw_at_location(),
        ))
    }

    /// Which of these messages have an attachment (rule: `attachment`),
    /// without fetching their content. Whatever the server says nothing
    /// about is missing from the response; the default says nothing about
    /// anything.
    async fn has_attachments(&self, _path: &str, _ids: &[String]) -> Result<Vec<(String, bool)>> {
        Ok(Vec::new())
    }

    /// A notifier for the folder `path` — or `None` if the server reports
    /// nothing on its own (no IDLE, no `eventSourceUrl`). Then the caller can
    /// only poll at intervals; the default says exactly that. For JMAP it
    /// applies to the whole account, `path` is irrelevant
    /// there.
    async fn notifier(&self, _path: &str) -> Result<Option<Box<dyn Notifier>>> {
        Ok(None)
    }

    /// The network may be back, because the app is on screen again: whoever
    /// is still waiting for a connection begins it anew instead of sitting
    /// out the pause of a lost packet. Commands already sent are not touched.
    fn restart_connecting(&self) {}

    /// Push subscriptions, if the protocol has them: JMAP does, IMAP does
    /// not.
    fn push_subscriptions(&self) -> Option<&dyn PushSubscriptions> {
        None
    }

    /// The complete message as a raw RFC 5322 message. It is parsed once,
    /// in the core, with `mail-parser` — not twice in different ways.
    async fn raw_message(&self, path: &str, id: &str) -> Result<Vec<u8>>;

    async fn set_flags(&self, path: &str, id: &str, add: &[Flag], remove: &[Flag]) -> Result<()>;

    async fn move_message(&self, from: &str, id: &str, destination: &str) -> Result<()>;

    /// Like `move_message`, but only while the id still means the same message.
    /// `false`: the folder has a different UIDVALIDITY by now, and nothing was
    /// moved. A move can wait for the network for days, and a foreign message
    /// must not end up in the trash. JMAP ids do not change; the default is
    /// enough there.
    async fn move_located(&self, from: &str, location: &Location, to: &str) -> Result<bool> {
        self.move_message(from, &location.id, to).await?;
        Ok(true)
    }

    /// Put a message into a folder (IMAP APPEND).
    ///
    /// `received_at` MUST be passed: without an internaldate the server sets
    /// the time of the append, and every copied message then carries the
    /// date of the moving day instead of its own.
    ///
    /// Returns NO id: without the UIDPLUS extension the server does not
    /// reveal the UID of the appended message, and a made-up one would be
    /// worse than none.
    async fn append(&self, path: &str, raw: &[u8], received_at: i64, flags: &[Flag]) -> Result<()>;

    /// Like `append`, and tells where the message now lies. For drafts:
    /// their next version has to clear the previous one away again.
    ///
    /// `message_id` (without angle brackets) must be unique per call and be
    /// in `raw`; it is found again by it. `None` means: it lies there, but
    /// the server does not reveal where. That is not an error — whoever took
    /// it for one would append it a second time.
    async fn append_and_locate(
        &self,
        path: &str,
        raw: &[u8],
        received_at: i64,
        flags: &[Flag],
        message_id: &str,
    ) -> Result<Option<Location>> {
        self.append(path, raw, received_at, flags).await?;
        Ok(self
            .find_by_message_id(path, message_id)
            .await
            .map(Lookup::locations)
            .unwrap_or_default()
            .into_iter()
            .next())
    }

    /// All messages of the folder with exactly this Message-Id (without
    /// angle brackets). `Unclear` if the server did not let the whole folder
    /// be searched.
    async fn find_by_message_id(&self, path: &str, message_id: &str) -> Result<Lookup>;

    /// Deletes ONE message permanently, bypassing the trash. If the server
    /// cannot delete selectively (IMAP without UIDPLUS), it is only marked
    /// as deleted — a bare EXPUNGE would take foreign messages along. Only
    /// for outdated versions of own drafts — everything else is moved.
    ///
    /// With Gmail (X-GM-EXT-1) "permanently" goes through the trash: an
    /// EXPUNGE in the drafts folder would only remove the label there.
    ///
    /// `false` means: not deleted, because the folder now has a different
    /// epoch and the id would hit a foreign message. If the message no
    /// longer exists, that counts as success.
    async fn delete_permanently(&self, path: &str, location: &Location) -> Result<bool>;

    /// Deletes these messages of the trash permanently, and nothing else in
    /// it. `path` MUST be the trash: nothing here checks that.
    ///
    /// Whatever has left the folder in the meantime stays untouched and
    /// counts as gone. With JMAP a message can lie in further folders; there
    /// it only leaves the trash.
    ///
    /// `None`: the folder has a different epoch than `uidvalidity`, and
    /// nothing was deleted. After an error some of them may be gone.
    async fn delete_from_trash(
        &self,
        _path: &str,
        _uidvalidity: Option<u32>,
        _ids: &[String],
    ) -> Result<Option<TrashDeletion>> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_empty_trash(),
        ))
    }

    /// Creates the drafts folder and returns its id. Only call this if the
    /// server has none.
    async fn create_drafts_folder(&self) -> Result<String>;

    /// Creates the sent folder and returns its id. Only call this if the
    /// server has none. Without it no copy of sent mail lies at the server —
    /// and after a crash while sending there is no way to tell whether the
    /// mail went out (bug #1851).
    async fn create_sent_folder(&self) -> Result<String> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_create_sent_folder(),
        ))
    }

    /// Creates an ordinary top-level folder (without a role) and returns its
    /// id — the path for IMAP, the id for JMAP. If it already exists, that
    /// is not an error. ASCII names only: anything else would need modified
    /// UTF-7 for IMAP.
    async fn ensure_folder(&self, _name: &str) -> Result<String> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_create_folder(),
        ))
    }

    /// Creates a folder right below `parent`, one from `folders`. A no from
    /// the server is an error, also if the folder exists already: whoever
    /// calls this looks at `folders` afterwards. `name` is the readable one,
    /// as in `Folder::name`.
    async fn create_folder_below(&self, _parent: &Folder, _name: &str) -> Result<()> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_create_folder(),
        ))
    }

    /// Does the folder keep keywords of its own like `$schlummer-…`? For IMAP
    /// only if PERMANENTFLAGS contains `\*` — Exchange, for one, mostly does
    /// not allow it. No answer: no. Whoever does not know whether a keyword
    /// sticks does not rely on it.
    async fn supports_own_keywords(&self, _path: &str) -> Result<bool> {
        Ok(false)
    }

    /// A small note on the account that every device sees but no mail
    /// program shows (IMAP METADATA, RFC 5464, private entry). An error
    /// never means "empty".
    ///
    /// The default "unsupported" also applies to JMAP: the counterpart there
    /// (`urn:ietf:params:jmap:metadata`) is still a draft.
    async fn account_metadata(&self, _key: &str) -> Result<AccountMetadata> {
        Ok(AccountMetadata::Unsupported)
    }

    /// Writes the note, `None` deletes it. There is no condition like
    /// "only if empty": whoever writes last, their value stands.
    /// `false`: the server cannot do it, nothing is written. `value`
    /// may only contain printable ASCII without `"` and `\`.
    async fn set_account_metadata(&self, _key: &str, _value: Option<&str>) -> Result<bool> {
        Ok(false)
    }

    /// Searches the server's folders `paths` for `query` — for mails that
    /// are not stored locally. At most `count` hits per folder (IMAP) or in
    /// total (JMAP), newest first.
    ///
    /// The input goes out as it was typed: the server does not fold umlauts
    /// like the local search does. If we sent the search form ("grusse"),
    /// it would not find the mail that says "Grüße". Several words must all
    /// occur, no matter where. A folder that rejects the command ends up in
    /// `rejected` and does not abort the search.
    async fn search(&self, _paths: &[String], _query: &str, _count: u32) -> Result<ServerSearch> {
        Err(ProtocolError::NotImplemented(
            mail_texts::proto_what_server_search(),
        ))
    }

    /// Sends a finished message.
    ///
    /// `sender` is the envelope sender (SMTP `MAIL FROM`), not the `From:`
    /// header. The two may differ — with mailing lists and forwarding they
    /// regularly do — and a server that checks, checks the envelope.
    async fn send(&self, raw: &[u8], sender: &str, recipients: &[String]) -> Result<()>;

    /// Log in without changing anything — for "check connection". Checks
    /// both directions: an account that can read but not send would
    /// otherwise only show up at the first send, with a finished mail in
    /// hand.
    async fn check_connection(&self) -> Result<()> {
        self.folders().await.map(|_| ())
    }
}
