//! Switching fetching on and off: everything that happens on the mail account
//! while doing so.
//!
//! The claim is there before the service stores anything, and goes away again
//! if that fails. Only after a takeover does it stay: it names the
//! predecessors, and without it nobody would know any more what to catch up
//! on.
//!
//! There is no text for people here. The service writes it.

use std::fmt::Display;

use mail_proto::AccountBackend;

use crate::claim::{self, Claim, ClaimAttempt, ClaimState, TAKEOVER_WAIT};
use crate::error::{Error, Result};
use crate::handover_state::{self, HandoverState};
use crate::inbox::{self, InboxPosition};
use crate::mailbox::Connection;
use crate::now_ms;

#[derive(Debug, Clone, Copy)]
pub struct SwitchOnRequest<'a> {
    pub device: &'a str,
    pub channel: &'a str,
    /// The id of the own claim, if this device was on before. It can still be
    /// there from switching off without a network.
    pub own_claim: Option<&'a str>,
    /// Replace a foreign claim.
    pub take_over: bool,
    /// A person confirmed that no other device fetches. Only then does it work
    /// on a server that cannot keep a claim.
    pub without_claim: bool,
    /// Also hand over what is already in the inbox. After a takeover also what
    /// the other device already handed over.
    pub include_existing: bool,
}

/// What the service has to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchedOn {
    /// The id of the own claim. `None`: switched on without a claim.
    pub claim: Option<String>,
    pub position: InboxPosition,
    /// Only if another device fetched until just now.
    pub takeover: Option<Takeover>,
}

/// Another device fetched until just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Takeover {
    /// This device does not fetch before then (Unix milliseconds).
    pub not_before: i64,
    /// Its name, made printable.
    pub device: String,
    /// The claims whose leftovers are to be caught up on. `None`: nothing to
    /// catch up on, because everything goes out again anyway.
    pub inherits: Option<Vec<String>>,
}

/// Why it is not switched on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchOnError {
    /// Another device fetches. Nothing changed.
    Taken(Claim),
    /// The server cannot keep a claim, and nobody confirmed that. Nothing
    /// changed.
    NoClaim,
    /// The claim could not be read or set.
    Claim(Error),
    /// In the middle of a takeover. The foreign claim may already be
    /// replaced, then the other device stops. Take over once more; then what
    /// it left pending is caught up on as well.
    Incomplete { reason: String },
    /// The claim was already there and is gone again, unless `cleanup_error`
    /// says why not.
    RolledBack {
        reason: String,
        cleanup_error: Option<Error>,
    },
}

/// Switches fetching on. `store` saves it at the service and only runs once
/// everything is in place at the server.
pub async fn switch_on<F: Display>(
    connection: &Connection,
    request: SwitchOnRequest<'_>,
    store: impl FnOnce(&SwitchedOn) -> std::result::Result<(), F>,
) -> std::result::Result<SwitchedOn, SwitchOnError> {
    let backend = connection.backend.as_ref();
    let (own, previous_device) = match claim::state(backend).await.map_err(SwitchOnError::Claim)? {
        ClaimState::On(claim) if Some(claim.id.as_str()) == request.own_claim => (true, None),
        ClaimState::On(claim) => (false, Some(printable(&claim.device))),
        ClaimState::Off | ClaimState::Unknown => (false, None),
    };
    let attempt = claim::switch_on(
        backend,
        request.device,
        request.channel,
        request.take_over || own,
    )
    .await
    .map_err(|error| {
        if previous_device.is_some() && request.take_over {
            SwitchOnError::Incomplete {
                reason: error.to_string(),
            }
        } else {
            SwitchOnError::Claim(error)
        }
    })?;
    let claim = match attempt {
        ClaimAttempt::Claimed(claim) => Some(claim),
        ClaimAttempt::Unsupported if request.without_claim => None,
        ClaimAttempt::Unsupported => return Err(SwitchOnError::NoClaim),
        ClaimAttempt::Taken(foreign) => return Err(SwitchOnError::Taken(foreign)),
    };

    // Whoever replaces a foreign claim waits and catches up. Also if it only
    // appeared after the check above.
    let takeover = claim
        .as_ref()
        .filter(|claim| !own && (previous_device.is_some() || !claim.predecessors.is_empty()))
        .map(|claim| Takeover {
            not_before: now_ms() + TAKEOVER_WAIT.as_millis() as i64,
            // Shown to people: stays German.
            device: previous_device.unwrap_or_else(|| "unbekannt".into()),
            inherits: (!request.include_existing).then(|| claim.predecessors.clone()),
        });
    let claim = claim.map(|claim| claim.id);
    let taken_over = takeover.is_some();

    let reason = match initial_position(
        connection,
        claim.as_deref(),
        taken_over,
        request.include_existing,
    )
    .await
    {
        Ok(position) => {
            let switched_on = SwitchedOn {
                claim: claim.clone(),
                position,
                takeover,
            };
            match store(&switched_on) {
                Ok(()) => return Ok(switched_on),
                Err(error) => error.to_string(),
            }
        }
        Err(error) => error.to_string(),
    };
    if taken_over {
        return Err(SwitchOnError::Incomplete { reason });
    }
    // Otherwise the claim would say that this device fetches.
    let cleanup_error = match claim {
        Some(_) => claim::remove(backend).await.err(),
        None => None,
    };
    Err(SwitchOnError::RolledBack {
        reason,
        cleanup_error,
    })
}

/// Takes the own claim and its handover state off the account. The service
/// must have switched off on its side before: then nothing goes out any more,
/// even without a network. After an error the claim may still be there; then
/// call again.
///
/// If another device has taken over in the meantime, its claim stays.
pub async fn switch_off(backend: &dyn AccountBackend, own_claim: &str) -> Result<()> {
    if let ClaimState::On(claim) = claim::state(backend).await?
        && claim.id == own_claim
    {
        claim::remove(backend).await?;
        // If it stayed behind it would do no harm: only the state belonging to
        // a claim is read.
        if let Err(rest) = handover_state::delete(backend, own_claim).await {
            tracing::warn!(%rest, "the handover state stayed at the server");
        }
    }
    Ok(())
}

/// Anyone who gets at the mailbox can have written what is in a claim. This
/// way it may go on a screen.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect()
}

/// What counts as seen from now on. On a fresh switch-on it is stored at the
/// server right away as well: if someone takes over before the service runs,
/// everything that counts as done here would otherwise count there.
async fn initial_position(
    connection: &Connection,
    claim: Option<&str>,
    taken_over: bool,
    include_existing: bool,
) -> Result<InboxPosition> {
    if include_existing {
        // An empty position knows no mail, so all are new.
        return Ok(InboxPosition::default());
    }
    let position = inbox::initial_position(connection).await?;
    if let (Some(claim), false) = (claim, taken_over)
        && let Some(state) = HandoverState::from_position(&position, |_| false)
    {
        handover_state::store(connection.backend.as_ref(), claim, &state).await?;
    }
    Ok(position)
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
