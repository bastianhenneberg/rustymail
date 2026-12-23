//! The claim: which device passes this account on to nanohive?
//!
//! It lives at the server, so every device sees the same and every device can
//! switch it off — but **none of it shows up in the mailbox** (Bastian,
//! 20.12.2026): no folder, no message. It is a private note on the account
//! (IMAP METADATA, `AccountBackend::account_metadata`).
//!
//! **Servers that cannot do this have no claim.** Then the state is
//! `Unknown`: a person has to make sure that only one device fetches, and
//! whoever switches on confirms it explicitly. This also holds for JMAP
//! accounts.
//!
//! **If two devices switch on at the same time**, the last writer wins: there
//! is only one slot, so in the end exactly one claim is there. The other one
//! learns it when reading back, or at the latest when it asks [`is_valid`]
//! before its next handover. It must therefore ask before **every** handover;
//! [`crate::rules`] does that.
//!
//! **Whoever takes over waits** [`TAKEOVER_WAIT`] until the previous device
//! has surely stopped, and then catches up on what it left pending
//! (`handover_state.rs`).
//!
//! A claim is never written again after it is set: by then another device's
//! claim may be there.

use mail_proto::{AccountBackend, AccountMetadata};

use crate::error::{Error, Result};
use crate::now_ms;

/// Under `/private/vendor/rustymail/`. Stored at the server: never change it,
/// or a device no longer sees the other devices' claims.
const KEY: &str = "abholer";

const MAX_NAME_LEN: usize = 64;

/// For this long a device does not fetch after taking over. The previous one
/// asks for the claim before every handover, but the answer and the handover
/// itself take time: [`crate::rules::MAX_HANDOVER`].
pub const TAKEOVER_WAIT: std::time::Duration = std::time::Duration::from_secs(180);

/// This many predecessors a claim names. More than one only counts if it is
/// taken over several times before anyone fetches.
const MAX_PREDECESSORS: usize = 4;

/// A claim as it lives at the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// Unique per switch-on. A device recognises its claim by it, not by the
    /// name: two devices can have the same name.
    pub id: String,
    pub device: String,
    pub channel: String,
    /// Unix milliseconds by the device's clock.
    pub since: i64,
    /// The ids of the claims this one replaced, the latest first. Empty in
    /// claims from the time before.
    pub predecessors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimState {
    /// The server cannot keep a claim.
    Unknown,
    /// No device fetches.
    Off,
    On(Claim),
}

/// What switching on came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimAttempt {
    /// The own claim is there.
    Claimed(Claim),
    /// Another device fetches; the own claim is not there.
    Taken(Claim),
    /// The server cannot keep a claim. Fetching works, but nobody notices
    /// when a second device does it too.
    Unsupported,
}

/// Who fetches this account. Changes nothing.
pub async fn state(backend: &dyn AccountBackend) -> Result<ClaimState> {
    Ok(match backend.account_metadata(KEY).await? {
        AccountMetadata::Unsupported => ClaimState::Unknown,
        AccountMetadata::Empty => ClaimState::Off,
        AccountMetadata::Value(value) => ClaimState::On(from_value(&value)),
    })
}

/// Switches fetching on for `device`. If a claim is already there, the answer
/// is `Taken` — even if it carries the same device name. `take_over`
/// replaces it.
///
/// An error means: not switched on.
pub async fn switch_on(
    backend: &dyn AccountBackend,
    device: &str,
    channel: &str,
    take_over: bool,
) -> Result<ClaimAttempt> {
    let new = Claim {
        id: uuid::Uuid::new_v4().simple().to_string(),
        device: validate_name("Gerät", device)?,
        channel: validate_name("Kanal", channel)?,
        since: now_ms(),
        predecessors: Vec::new(),
    };
    set(backend, new, take_over).await
}

/// Switches fetching off, whichever device it runs on. `false`: the server
/// cannot keep a claim; switching off only works on the device itself.
pub async fn remove(backend: &dyn AccountBackend) -> Result<bool> {
    Ok(backend.set_account_metadata(KEY, None).await?)
}

async fn set(
    backend: &dyn AccountBackend,
    mut new: Claim,
    take_over: bool,
) -> Result<ClaimAttempt> {
    match state(backend).await? {
        ClaimState::Unknown => return Ok(ClaimAttempt::Unsupported),
        ClaimState::On(foreign) if !take_over => return Ok(ClaimAttempt::Taken(foreign)),
        ClaimState::On(previous) => {
            new.predecessors = std::iter::once(previous.id)
                .chain(previous.predecessors)
                .filter(|id| is_valid_id(id))
                .take(MAX_PREDECESSORS)
                .collect();
        }
        ClaimState::Off => {}
    }
    let read_back = match backend
        .set_account_metadata(KEY, Some(&to_value(&new)))
        .await
    {
        Ok(false) => return Ok(ClaimAttempt::Unsupported),
        Ok(true) => state(backend).await,
        Err(error) => Err(error.into()),
    };
    match read_back {
        Ok(ClaimState::On(claim)) if claim.id == new.id => Ok(ClaimAttempt::Claimed(claim)),
        // Another device wrote after this one. Its claim stays.
        Ok(ClaimState::On(foreign)) => Ok(ClaimAttempt::Taken(foreign)),
        Ok(ClaimState::Off | ClaimState::Unknown) => Err(Error::Unexpected {
            reason: "Die Marke steht nach dem Schreiben nicht beim Server.".into(),
        }),
        Err(error) => {
            // Maybe it is there anyway and then claims that this device
            // fetches. If cleaning up fails, every device switches it off
            // like any other. If it replaces another one, it stays: only it
            // still knows whose mail has to be caught up on.
            if new.predecessors.is_empty()
                && let Err(rest) = withdraw(backend, &new.id).await
            {
                tracing::warn!(%rest, "half-written claim not withdrawn");
            }
            Err(error)
        }
    }
}

async fn withdraw(backend: &dyn AccountBackend, id: &str) -> Result<()> {
    if let ClaimState::On(claim) = state(backend).await?
        && claim.id == id
    {
        backend.set_account_metadata(KEY, None).await?;
    }
    Ok(())
}

/// May this device go on fetching? To be asked before every handover. With
/// `false` and with every error nothing is passed on, and the claim is not
/// written again: this way any device can switch off.
///
/// `id` is the one of the own claim, `None` after `Unsupported`. If the
/// server cannot keep a claim, the answer without an id is yes. With an id it
/// is an error: the server could still do it when switching on.
pub async fn is_valid(backend: &dyn AccountBackend, id: Option<&str>) -> Result<bool> {
    Ok(match state(backend).await? {
        ClaimState::Unknown if id.is_none() => true,
        ClaimState::Unknown => {
            return Err(Error::Unexpected {
                reason: "Der Mailserver kennt keine Marke mehr, beim Einschalten kannte er sie. \
                        Ob ein anderes Gerät abholt, ist nicht zu sehen."
                    .into(),
            });
        }
        // Whoever got none when switching on does not miss one either.
        ClaimState::Off => id.is_none(),
        ClaimState::On(claim) => id == Some(claim.id.as_str()),
    })
}

/// An id from a foreign claim that may go into commands.
pub(crate) fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `kennung=… geraet=… kanal=… seit=…`, special characters as `%XX`. This way
/// the value needs no escaping on any path. `vorgaenger=…,…` is only there if
/// there are predecessors. The field names are stored at the server and stay
/// German.
fn to_value(claim: &Claim) -> String {
    let mut value = format!(
        "kennung={} geraet={} kanal={} seit={}",
        encode(&claim.id),
        encode(&claim.device),
        encode(&claim.channel),
        claim.since
    );
    if !claim.predecessors.is_empty() {
        value.push_str(" vorgaenger=");
        value.push_str(&claim.predecessors.join(","));
    }
    value
}

/// What is missing or unreadable stays empty. It is a claim all the same:
/// maybe a newer version wrote it, and "off" would be wrong.
fn from_value(value: &str) -> Claim {
    let field = |name: &str| {
        value
            .split(' ')
            .filter_map(|part| part.split_once('='))
            .find(|(field, _)| *field == name)
            .map(|(_, value)| decode(value))
            .unwrap_or_default()
    };
    Claim {
        id: field("kennung"),
        device: field("geraet"),
        channel: field("kanal"),
        since: field("seit").parse().unwrap_or(0),
        predecessors: field("vorgaenger")
            .split(',')
            .filter(|id| is_valid_id(id))
            .map(str::to_owned)
            .collect(),
    }
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(b).into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, remaining)) = rest.split_first() {
        let decoded = remaining
            .get(..2)
            .filter(|_| first == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(decoded.unwrap_or(first));
        rest = if decoded.is_some() {
            &remaining[2..]
        } else {
            remaining
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn validate_name(what: &str, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LEN || name.chars().any(char::is_control)
    {
        return Err(Error::InvalidInput {
            reason: format!(
                "{what}: ein Name mit höchstens {MAX_NAME_LEN} Zeichen, ohne Zeilenumbruch."
            ),
        });
    }
    Ok(name.to_owned())
}

#[cfg(test)]
#[path = "claim_tests.rs"]
mod tests;
