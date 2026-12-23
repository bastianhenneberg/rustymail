//! The inbox from a remembered position on, without gaps (#11680).
//!
//! For services without a window that pass every new mail on exactly once.
//! `neue_post` is no good for that: it stays silent on the first sync after
//! the start, and the sync itself only reads the newest window after a long
//! pause.
//!
//! **Seen is not done.** The cursor says how far the server has been asked;
//! so a round without new mail costs almost nothing. What was found but not
//! handed over yet is in `pending`. That way nothing is lost even if one mail
//! gets stuck and later ones get through.
//!
//! **The caller stores.** Nothing here is in a database. The procedure:
//!
//! 1. On switching on, [`initial_position`], store the result.
//! 2. Each round [`find_new`], then store the position, and in ONE step: a
//!    new cursor without the new pending mails loses mail.
//! 3. For each mail in `pending`: [`read`], hand it over,
//!    [`InboxPosition::done`], store.
//!
//! If it breaks off before storing, the mail comes again, with the same
//! [`InboxMessage::id`]. The receiver recognises it by that.
//!
//! Whoever works with [`crate::rules`] gets this procedure ready-made.

use std::collections::{HashMap, HashSet};

use mail_proto::{AccountBackend, Headers, Location, RawLookup, checksum};

use crate::error::{Error, Result};
use crate::mailbox::{Connection, InboxLocation};

/// This many headers per request.
const HEADERS_PER_REQUEST: usize = 200;

/// What of an account's inbox has already been seen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxPosition {
    /// The inbox as the server addresses it.
    pub path: String,
    /// The UIDVALIDITY the ids belong to (IMAP only).
    pub uidvalidity: Option<u32>,
    /// The server is asked from here on next time.
    pub cursor: Option<String>,
    /// Found and not done yet, the oldest first.
    pub pending: Vec<InboxMail>,
    /// For each done id the mail's fingerprint. Empty if the server did not
    /// give out its headers.
    pub known: HashMap<String, String>,
}

impl InboxPosition {
    /// This mail is handed over or set aside.
    pub fn done(&mut self, mail: &InboxMail) {
        self.gone(mail);
        self.known.insert(mail.id.clone(), mail.fingerprint.clone());
    }

    /// This mail is no longer in the inbox ([`InboxRead::Gone`]). If it comes
    /// back, it is new again.
    pub fn gone(&mut self, mail: &InboxMail) {
        self.pending.retain(|pending| pending.id != mail.id);
    }
}

/// A mail in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxMail {
    pub id: String,
    /// How to recognise the mail under a new id.
    pub fingerprint: String,
}

/// What a round through the inbox changed — so that a store writes only that.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InboxRound {
    /// This many were added at the end of `pending`.
    pub new: usize,
    /// The server renumbered all mails: the position is a different one as a
    /// whole, not just `new` longer.
    pub renumbered: bool,
}

/// A mail as it lives at the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxMessage {
    /// SHA-256 of the raw message. Stays the same when the server renumbers.
    /// The Message-ID is no good for that, the sender chooses it.
    pub id: String,
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxRead {
    Message(InboxMessage),
    /// Deleted or moved since the round found it.
    Gone,
    /// The id now means another mail. First the next round ([`find_new`]),
    /// then go on.
    Renumbered,
}

/// The position on switching on: what is in the inbox now counts as done.
pub async fn initial_position(connection: &Connection) -> Result<InboxPosition> {
    let backend = connection.backend.as_ref();
    let path = inbox_path(connection).await?;
    let list = backend.ids(&path).await?;
    let mails = with_fingerprints(backend, &path, list.uidvalidity, list.ids).await?;
    Ok(InboxPosition {
        path,
        uidvalidity: list.uidvalidity,
        cursor: list.cursor,
        pending: Vec::new(),
        known: mails
            .into_iter()
            .map(|mail| (mail.id, mail.fingerprint))
            .collect(),
    })
}

/// Puts into `position.pending` what came since the cursor, however much it
/// is. On an error the position stays as it was.
pub async fn find_new(connection: &Connection, position: &mut InboxPosition) -> Result<InboxRound> {
    let backend = connection.backend.as_ref();
    if let Some(cursor) = &position.cursor
        && let Some(list) = backend
            .new_ids(&position.path, position.uidvalidity, cursor)
            .await?
    {
        let new = unknown_ids(position, list.ids);
        let new = with_fingerprints(backend, &position.path, position.uidvalidity, new).await?;
        return Ok(append_new(position, new, list.cursor));
    }

    // It does not go on from the cursor: compare everything.
    let path = inbox_path(connection).await?;
    let list = backend.ids(&path).await?;
    if !is_renumbered(position, list.uidvalidity, &list.ids) {
        let new = unknown_ids(position, list.ids);
        let new = with_fingerprints(backend, &path, list.uidvalidity, new).await?;
        position.path = path;
        return Ok(append_new(position, new, list.cursor));
    }

    let mails = with_fingerprints(backend, &path, list.uidvalidity, list.ids).await?;
    let (pending, known) = recognize(position, list.uidvalidity, mails);
    let new = pending.len();
    *position = InboxPosition {
        path,
        uidvalidity: list.uidvalidity,
        cursor: list.cursor,
        pending,
        known,
    };
    Ok(InboxRound {
        new,
        renumbered: true,
    })
}

/// How large a mail from `position.pending` is, in bytes, without fetching
/// it. [`read`] has no limit and puts the whole mail into memory; whoever
/// needs one asks first. `None`: the server names no size, mostly because the
/// mail is gone.
pub async fn size(
    backend: &dyn AccountBackend,
    position: &InboxPosition,
    mail: &InboxMail,
) -> Result<Option<u32>> {
    let headers = backend
        .headers_of(
            &position.path,
            position.uidvalidity,
            std::slice::from_ref(&mail.id),
        )
        .await?;
    Ok(headers
        .unwrap_or_default()
        .iter()
        .find(|header| header.id == mail.id)
        .map(|header| header.size))
}

/// Fetches a mail from `position.pending`.
pub async fn read(
    backend: &dyn AccountBackend,
    position: &InboxPosition,
    mail: &InboxMail,
) -> Result<InboxRead> {
    let location = Location {
        id: mail.id.clone(),
        uidvalidity: position.uidvalidity,
    };
    Ok(
        match backend.raw_message_at(&position.path, &location).await? {
            RawLookup::Found(raw) => InboxRead::Message(InboxMessage {
                id: checksum(&raw),
                raw,
            }),
            RawLookup::Gone => InboxRead::Gone,
            RawLookup::UidValidityChanged => InboxRead::Renumbered,
        },
    )
}

async fn inbox_path(connection: &Connection) -> Result<String> {
    match connection.inbox {
        // That is its name on every IMAP server (RFC 9051, section 5.1).
        InboxLocation::Inbox => Ok("INBOX".to_owned()),
        InboxLocation::ByRole => connection
            .backend
            .folders()
            .await?
            .into_iter()
            .find(|folder| folder.role.as_deref() == Some("inbox"))
            .map(|folder| folder.path)
            .ok_or_else(|| Error::NotFound {
                what: "Posteingang".to_owned(),
            }),
    }
}

fn unknown_ids(position: &InboxPosition, mut ids: Vec<String>) -> Vec<String> {
    let pending: HashSet<&str> = position.pending.iter().map(|m| m.id.as_str()).collect();
    ids.retain(|id| !position.known.contains_key(id) && !pending.contains(id.as_str()));
    ids
}

fn append_new(
    position: &mut InboxPosition,
    new: Vec<InboxMail>,
    cursor: Option<String>,
) -> InboxRound {
    let round = InboxRound {
        new: new.len(),
        renumbered: false,
    };
    position.pending.extend(new);
    position.cursor = cursor;
    round
}

/// Whether the ids in `position` no longer mean anything. IMAP says so with
/// the UIDVALIDITY. JMAP does not say it; there it is the case when not a
/// single done one is left — after the server moved, for instance. If someone
/// only emptied the inbox instead, the assumption does no harm: nothing is
/// recognised then.
fn is_renumbered(position: &InboxPosition, uidvalidity: Option<u32>, ids: &[String]) -> bool {
    position.uidvalidity != uidvalidity
        || (uidvalidity.is_none()
            && !position.known.is_empty()
            && !ids.is_empty()
            && !ids.iter().any(|id| position.known.contains_key(id)))
}

/// Splits `mails` into pending ones and those already done under an old id.
/// Counted, not just compared: if one mail was done and now two equal ones
/// are there, the younger one is new.
fn recognize(
    old: &InboxPosition,
    uidvalidity: Option<u32>,
    mails: Vec<InboxMail>,
) -> (Vec<InboxMail>, HashMap<String, String>) {
    let mut done: HashMap<&str, usize> = HashMap::new();
    for fingerprint in old
        .known
        .values()
        .filter(|fingerprint| !fingerprint.is_empty())
    {
        *done.entry(fingerprint).or_default() += 1;
    }
    let mut known = match uidvalidity {
        // Old UIDs now mean other mails.
        Some(_) => HashMap::new(),
        // JMAP ids are not reused, and a done mail can come back into the
        // inbox.
        None => old.known.clone(),
    };
    let mut pending = Vec::new();
    for mail in mails {
        match done.get_mut(mail.fingerprint.as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                known.insert(mail.id, mail.fingerprint);
            }
            _ => pending.push(mail),
        }
    }
    (pending, known)
}

/// Fetches the fingerprint for each id, in the same order. A mail without
/// headers stays in: whether it still exists shows when reading it.
async fn with_fingerprints(
    backend: &dyn AccountBackend,
    path: &str,
    uidvalidity: Option<u32>,
    ids: Vec<String>,
) -> Result<Vec<InboxMail>> {
    let mut fingerprints: HashMap<String, String> = HashMap::new();
    for chunk in ids.chunks(HEADERS_PER_REQUEST) {
        let headers = backend
            .headers_of(path, uidvalidity, chunk)
            .await?
            .ok_or_else(|| Error::Unreachable {
                reason: "Der Server nummeriert den Eingang gerade neu".to_owned(),
            })?;
        fingerprints.extend(
            headers
                .iter()
                .map(|header| (header.id.clone(), fingerprint(header))),
        );
    }
    Ok(ids
        .into_iter()
        .map(|id| InboxMail {
            fingerprint: fingerprints.remove(&id).unwrap_or_default(),
            id,
        })
        .collect())
}

/// Only the checksum is stored: subject and sender do not belong in a
/// service's database.
fn fingerprint(header: &Headers) -> String {
    let parts = [
        header.message_id.as_deref().unwrap_or_default(),
        &header.sent_at.to_string(),
        &header.from,
        &header.subject,
        &header.size.to_string(),
    ];
    checksum(parts.join("\0").as_bytes())
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
