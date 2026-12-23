//! What a device already handed over, stored at the server (#11714).
//!
//! If another device takes over fetching, it uses this to catch up on exactly
//! what the previous one did not get to: nothing twice, nothing lost.
//!
//! **One entry of its own per claim** (`stand-<id>`), not a field in it.
//! There is no "write only if unchanged": if the old device wrote its state
//! into the claim, it could overwrite the new device's claim with it. This
//! way each one only writes what belongs to nobody else.
//!
//! **Written before the handover, not after.** If the device goes silent in
//! the middle, the mail is listed as `unclear`. Whether nanohive has it then
//! nobody knows, and a person checks.

use std::collections::HashSet;

use mail_proto::{AccountBackend, AccountMetadata};

use crate::claim::{ClaimState, is_valid_id, state as claim_state};
use crate::error::{Error, Result};
use crate::inbox::{InboxMail, InboxPosition};

/// IMAP only: JMAP has no claim, so nobody takes over there either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoverState {
    /// The UIDVALIDITY the UIDs belong to.
    pub uidvalidity: u32,
    /// From this UID on nothing is seen, so nothing is handed over either.
    pub unseen_from: u32,
    /// Below it, not handed over yet, as ranges from-to.
    pub pending: Vec<(u32, u32)>,
    /// Maybe handed over.
    pub unclear: Vec<u32>,
}

/// What a device takes over from the previous one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inheritance {
    /// This many mails are pending again. The unclear ones stay done.
    State {
        pending: usize,
        unclear: Vec<UnclearMail>,
    },
    /// The previous one left nothing usable. The position is unchanged.
    NoState,
}

/// A mail of which nobody knows whether nanohive has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnclearMail {
    pub mail: InboxMail,
    pub subject: Option<String>,
}

impl HandoverState {
    /// `None`: there is no position yet, or its ids are not UIDs.
    pub fn from_position(position: &InboxPosition, unclear: impl Fn(&str) -> bool) -> Option<Self> {
        let uidvalidity = position.uidvalidity?;
        let unseen_from = position.cursor.as_deref()?.parse().ok()?;
        let (mut unclear_uids, mut pending_uids) = (Vec::new(), Vec::new());
        for mail in &position.pending {
            let uid: u32 = mail.id.parse().ok()?;
            if unclear(&mail.id) {
                unclear_uids.push(uid);
            } else {
                pending_uids.push(uid);
            }
        }
        unclear_uids.sort_unstable();
        pending_uids.sort_unstable();
        Some(Self {
            uidvalidity,
            unseen_from,
            pending: ranges(&pending_uids, position),
            unclear: unclear_uids,
        })
    }

    /// The field names are stored at the server and stay German.
    fn to_value(&self) -> String {
        let pending: Vec<String> = self
            .pending
            .iter()
            .map(|(from, to)| format!("{from}:{to}"))
            .collect();
        let unclear: Vec<String> = self.unclear.iter().map(u32::to_string).collect();
        format!(
            "bestand={} bis={} offen={} unklar={}",
            self.uidvalidity,
            self.unseen_from,
            pending.join(","),
            unclear.join(",")
        )
    }

    /// Strict: a half-understood state would pass mails on twice.
    fn from_value(value: &str) -> Option<Self> {
        let field = |name: &str| {
            value
                .split(' ')
                .filter_map(|part| part.split_once('='))
                .find(|(field, _)| *field == name)
                .map(|(_, value)| value)
        };
        let list = |name: &str| Some(field(name)?.split(',').filter(|part| !part.is_empty()));
        Some(Self {
            uidvalidity: field("bestand")?.parse().ok()?,
            unseen_from: field("bis")?.parse().ok()?,
            pending: list("offen")?
                .map(|part| {
                    let (from, to) = part.split_once(':')?;
                    Some((from.parse().ok()?, to.parse().ok()?))
                })
                .collect::<Option<_>>()?,
            unclear: list("unklar")?
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?,
        })
    }

    fn is_pending(&self, uid: u32) -> bool {
        uid >= self.unseen_from
            || self
                .pending
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&uid))
    }
}

/// Merges UIDs with no done mail between them: after a long outage thousands
/// are pending, and the entry should stay small.
fn ranges(pending: &[u32], position: &InboxPosition) -> Vec<(u32, u32)> {
    let Some(first) = pending.first() else {
        return Vec::new();
    };
    let mut done: Vec<u32> = position
        .known
        .keys()
        .filter_map(|id| id.parse().ok())
        .filter(|uid| uid > first)
        .collect();
    done.sort_unstable();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &uid in pending {
        match ranges.last_mut() {
            Some((_, end))
                if done.partition_point(|d| *d < *end) == done.partition_point(|d| *d < uid) =>
            {
                *end = uid;
            }
            _ => ranges.push((uid, uid)),
        }
    }
    ranges
}

/// Makes pending again in `position` what the previous device did not hand
/// over, and names the unclear ones. `None`: the state belongs to other UIDs.
pub fn apply(state: &HandoverState, position: &mut InboxPosition) -> Option<Vec<InboxMail>> {
    if position.uidvalidity != Some(state.uidvalidity) {
        return None;
    }
    let unclear: HashSet<u32> = state.unclear.iter().copied().collect();
    let (mut pending, mut unclear_mails) = (Vec::new(), Vec::new());
    for (id, fingerprint) in &position.known {
        let uid: u32 = id.parse().ok()?;
        let mail = InboxMail {
            id: id.clone(),
            fingerprint: fingerprint.clone(),
        };
        if unclear.contains(&uid) {
            unclear_mails.push((uid, mail));
        } else if state.is_pending(uid) {
            pending.push((uid, mail));
        }
    }
    // The oldest first, and above all before what came since.
    pending.sort_by_key(|(uid, _)| *uid);
    unclear_mails.sort_by_key(|(uid, _)| *uid);
    for (_, mail) in &pending {
        position.known.remove(&mail.id);
    }
    let mut all: Vec<InboxMail> = pending.into_iter().map(|(_, mail)| mail).collect();
    all.append(&mut position.pending);
    position.pending = all;
    Some(unclear_mails.into_iter().map(|(_, mail)| mail).collect())
}

/// The id can come from a foreign claim and becomes part of a command. The
/// key is stored at the server and stays German.
fn key(id: &str) -> Result<String> {
    if !is_valid_id(id) {
        return Err(Error::Unexpected {
            reason: "Die Kennung einer Marke ist unbrauchbar.".into(),
        });
    }
    Ok(format!("stand-{id}"))
}

/// Stores the state under the own claim `id`.
pub async fn store(backend: &dyn AccountBackend, id: &str, state: &HandoverState) -> Result<()> {
    let written = backend
        .set_account_metadata(&key(id)?, Some(&state.to_value()))
        .await?;
    if written {
        Ok(())
    } else {
        Err(Error::Unexpected {
            reason: "Der Mailserver nimmt keinen Übergabestand mehr an.".into(),
        })
    }
}

/// The last word when the own claim is no longer valid: if another device took
/// over, it needs the state. If fetching was only switched off, it goes away.
pub async fn hand_over(
    backend: &dyn AccountBackend,
    id: &str,
    state: Option<&HandoverState>,
) -> Result<()> {
    match (claim_state(backend).await?, state) {
        (ClaimState::Unknown, _) | (ClaimState::On(_), None) => Ok(()),
        (ClaimState::Off, _) => delete(backend, id).await,
        (ClaimState::On(_), Some(state)) => store(backend, id, state).await,
    }
}

pub async fn delete(backend: &dyn AccountBackend, id: &str) -> Result<()> {
    backend.set_account_metadata(&key(id)?, None).await?;
    Ok(())
}

/// Takes over the state of the first in `predecessors` that left one.
/// `position` is the one from [`crate::inbox::initial_position`], made AFTER
/// the claim was set. Only to be called when the previous device is surely
/// done. On an error the position stays as it was.
pub async fn inherit(
    backend: &dyn AccountBackend,
    predecessors: &[String],
    position: &mut InboxPosition,
) -> Result<Inheritance> {
    let mut value = None;
    for id in predecessors {
        // If the last one left nothing, it handed nothing over either: the
        // state is always there before the first handover. Then the one before
        // counts.
        if let AccountMetadata::Value(found) = backend.account_metadata(&key(id)?).await? {
            value = Some(found);
            break;
        }
    }
    let Some(state) = value.as_deref().and_then(HandoverState::from_value) else {
        return Ok(Inheritance::NoState);
    };
    let mut new = position.clone();
    let Some(unclear) = apply(&state, &mut new) else {
        return Ok(Inheritance::NoState);
    };
    let ids: Vec<String> = unclear.iter().map(|mail| mail.id.clone()).collect();
    let mut headers = Vec::new();
    if !ids.is_empty() {
        headers = backend
            .headers_of(&position.path, position.uidvalidity, &ids)
            .await?
            .unwrap_or_default();
    }
    let inheritance = Inheritance::State {
        pending: new.pending.len() - position.pending.len(),
        unclear: unclear
            .into_iter()
            .map(|mail| UnclearMail {
                subject: headers
                    .iter()
                    .find(|header| header.id == mail.id)
                    .map(|header| header.subject.clone()),
                mail,
            })
            .collect(),
    };
    *position = new;
    Ok(inheritance)
}

#[cfg(test)]
#[path = "handover_state_tests.rs"]
mod tests;
