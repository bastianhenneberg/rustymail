//! When a mail may go out.
//!
//! **When in doubt, nothing goes out.** If the claim is missing, the account
//! is off, and stays off until a person switches it on again: this way any
//! device can switch off. If the mail server cannot be reached, nobody knows
//! whether the claim still stands, so even what was already fetched waits. The
//! question is asked immediately before **every** handover, also before every
//! retry (#11714).
//!
//! **Changing devices loses nothing.** Before every handover, what was already
//! handed over is stored at the server ([`crate::handover_state`]). Whoever
//! takes over waits until the previous device's last request must be over,
//! and then catches up on exactly the rest.
//!
//! The course of a round:
//!
//! 1. [`Rules::begin`] asks for the claim and finds new mails.
//! 2. For each mail from [`Round::pending`]: [`Rules::is_current`], then read.
//! 3. Before **every single** attempt [`Rules::may_hand_over`]. Without a
//!    [`Permit`] the mail does not go out, and the round is over.
//! 4. The outcome: arrived or finally rejected means [`Rules::complete`],
//!    otherwise [`Rules::not_delivered`].
//! 5. [`Rules::finish`].
//!
//! **A round may break off at any time**, even in the middle of a question.
//! Whoever discards it loses nothing: the next one reads the position from the
//! store. What is not completed comes again with the same id.

use std::collections::HashSet;
use std::fmt::Display;
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::claim::TAKEOVER_WAIT;
use crate::handover_state::{HandoverState, Inheritance};
use crate::inbox::{InboxMail, InboxPosition, InboxRound};
use crate::mailbox::{Mailbox, MailboxError, TIMEOUT};
use crate::now_ms;

/// At most this long before the handover may the question for the claim have
/// been asked. The question itself breaks off after [`TIMEOUT`], but its clock
/// stands still during suspend; that is why the wall clock counts here.
const CLAIM_MAX_AGE: Duration = Duration::from_secs(TIMEOUT.as_secs() + 5);

/// **An attempt must end sooner than this**, counted from the yes of
/// [`Rules::may_hand_over`], or be cancelled. Whoever takes over relies on
/// it: [`TAKEOVER_WAIT`] after the claim changed, the previous device's last
/// request is over. A service best checks its timeout at build time:
/// `const _: () = assert!(MY_TIMEOUT.as_secs() < …)`.
pub const MAX_HANDOVER: Duration =
    Duration::from_secs(TAKEOVER_WAIT.as_secs() - CLAIM_MAX_AGE.as_secs());

/// Why a mail is no longer pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completion {
    /// The receiver has it, under this id.
    HandedOver(String),
    /// It is no longer in the inbox.
    Gone,
    /// The receiver will never get it. A person must be able to find it.
    SetAside {
        id: Option<String>,
        subject: Option<String>,
        reason: String,
    },
}

/// A switched-on account as it is in the store. To be read anew before every
/// round.
#[derive(Debug, Clone, Copy)]
pub struct FetchAccount<'a> {
    pub id: &'a str,
    /// For the log.
    pub name: &'a str,
    /// A different one on every switch-on.
    pub activation: i64,
    /// The id of the own claim. `None`: switched on without a claim.
    pub claim: Option<&'a str>,
    /// This device does not fetch before then (Unix milliseconds): after a
    /// takeover, the time of then plus [`TAKEOVER_WAIT`].
    pub not_before: Option<i64>,
    /// The claims whose leftovers are still to be caught up on.
    pub inherits: Option<&'a [String]>,
}

/// The service's store for ONE account under ONE activation.
///
/// While a round runs, someone can switch the account off and on again. What
/// returns `bool` therefore checks in the same step whether the account still
/// runs under this activation. If not, it changes nothing in the inbox and
/// answers `false`.
///
/// What is stored has to survive a power cut.
pub trait Store: Send + Sync {
    type Error: Display + Send;

    /// Does the account still run under this activation?
    fn is_current(&self) -> Result<bool, Self::Error>;
    /// `None`: none is stored yet.
    fn position(&self) -> Result<Option<InboxPosition>, Self::Error>;
    /// What `round` changed in `position`, in ONE step: a new cursor without
    /// the new pending mails would lose mail.
    fn save_round(&self, position: &InboxPosition, round: InboxRound) -> Result<bool, Self::Error>;
    /// A request with this mail is about to go out. Holds until it is
    /// completed.
    fn mark_in_flight(&self, id: &str) -> Result<(), Self::Error>;
    /// The pending ones the receiver may already have.
    fn in_flight(&self) -> Result<HashSet<String>, Self::Error>;
    /// This mail is no longer pending. Except with [`Completion::Gone`] it
    /// joins the known ones. That the receiver has it is to be remembered
    /// even if the answer is `false`.
    fn complete(&self, mail: &InboxMail, how: &Completion) -> Result<bool, Self::Error>;
    /// Catching up is settled: pending is what is in `position`, a person must
    /// be able to find the unclear ones, and [`FetchAccount::inherits`] is
    /// empty from now on. In ONE step.
    fn accept_inheritance(
        &self,
        position: &InboxPosition,
        inheritance: &Inheritance,
    ) -> Result<bool, Self::Error>;
    /// Another device is on, or someone switched off: the account is off, the
    /// own claim forgotten.
    fn superseded(&self) -> Result<(), Self::Error>;
}

#[derive(Debug, Error)]
pub enum RulesError<E: Display> {
    #[error(transparent)]
    Mailbox(#[from] MailboxError),
    #[error("{0}")]
    Store(E),
}

/// What stays in memory between two rounds. One per account while the
/// service runs.
#[derive(Default)]
pub struct Memory {
    /// The position and the activation it belongs to. Empty after every round
    /// that did not finish: then what is stored counts.
    position: Option<(i64, InboxPosition)>,
    /// Pending mails the receiver may already have, and the activation they
    /// belong to.
    unclear: Option<(i64, HashSet<String>)>,
    /// What was last stored at the server, and under which activation.
    stored: Option<(i64, HandoverState)>,
}

impl Memory {
    /// After an error while storing and with every switched-off account.
    pub fn discard_position(&mut self) {
        self.position = None;
    }

    fn is_unclear(&self, id: &str) -> bool {
        self.unclear
            .as_ref()
            .is_some_and(|(_, unclear)| unclear.contains(id))
    }

    fn set_unclear(&mut self, id: &str, unclear: bool) {
        if let Some((_, ids)) = &mut self.unclear {
            if unclear {
                ids.insert(id.to_owned());
            } else {
                ids.remove(id);
            }
        }
    }
}

/// A running round.
pub struct Round {
    position: InboxPosition,
    /// The mail last marked as in flight.
    in_flight: Option<String>,
}

impl Round {
    pub fn position(&self) -> &InboxPosition {
        &self.position
    }

    /// The oldest first.
    pub fn pending(&self) -> Vec<InboxMail> {
        self.position.pending.clone()
    }
}

/// How a round starts.
pub enum Start {
    Round(Round),
    /// The account is off or switched on differently by now.
    Off,
    /// Taken over, and the previous device is not surely done yet.
    Waiting(Duration),
    /// What it left pending is pending now. Begin the next round right away.
    Inherited,
}

/// The permission for ONE attempt.
#[must_use = "the attempt must follow"]
#[derive(Debug)]
pub struct Permit {
    id: String,
    /// The receiver may already have it from an earlier attempt.
    already_unclear: bool,
}

pub struct Rules<'a, S> {
    pub mailbox: &'a dyn Mailbox,
    pub store: &'a S,
    pub account: FetchAccount<'a>,
    pub memory: &'a mut Memory,
    /// Learns what is starting. For a watchdog that notices when it hangs.
    pub step: &'a (dyn Fn(&'static str) + Send + Sync),
}

impl<S: Store> Rules<'_, S> {
    pub async fn begin(&mut self) -> Result<Start, RulesError<S::Error>> {
        let activation = self.account.activation;
        if self.memory.unclear.as_ref().map(|(when, _)| *when) != Some(activation) {
            let in_flight = self.store.in_flight().map_err(RulesError::Store)?;
            self.memory.unclear = Some((activation, in_flight));
        }
        (self.step)("ask for the claim");
        if !self.claim_holds().await? {
            self.hand_over(None).await;
            return Ok(Start::Off);
        }
        let wait = self
            .account
            .not_before
            .map_or(0, |not_before| not_before - now_ms());
        if let Ok(wait @ 1..) = u64::try_from(wait) {
            return Ok(Start::Waiting(Duration::from_millis(wait)));
        }
        if let Some(predecessors) = self.account.inherits {
            self.inherit(predecessors).await?;
            return Ok(Start::Inherited);
        }

        let mut position = match self.remembered_position() {
            Some(position) => position,
            None => self.stored_position()?.unwrap_or_default(),
        };
        let before = (
            position.path.clone(),
            position.uidvalidity,
            position.cursor.clone(),
        );
        (self.step)("ask for new mail");
        let found = self
            .mailbox
            .find_new(self.account.id, &mut position)
            .await?;
        // A quiet round does not write: the store waits for the disk every
        // time.
        let quiet = found == InboxRound::default()
            && before
                == (
                    position.path.clone(),
                    position.uidvalidity,
                    position.cursor.clone(),
                );
        if !quiet
            && !self
                .store
                .save_round(&position, found)
                .map_err(RulesError::Store)?
        {
            return Ok(Start::Off);
        }
        if found.renumbered {
            // The old ids now mean other mails.
            self.memory.unclear = Some((activation, HashSet::new()));
        }
        Ok(Start::Round(Round {
            position,
            in_flight: None,
        }))
    }

    /// Does the account still run under this activation? To be asked before
    /// every mail; if not, the round is over.
    pub fn is_current(&self) -> Result<bool, RulesError<S::Error>> {
        self.store.is_current().map_err(RulesError::Store)
    }

    /// May this mail go out now? To be asked immediately before every attempt,
    /// also before every retry; after it only the attempt itself follows, and
    /// it ends after [`MAX_HANDOVER`].
    ///
    /// `None`: it stays pending, and the round is over. What the next device
    /// needs to know is already stored then.
    pub async fn may_hand_over(
        &mut self,
        round: &mut Round,
        mail: &InboxMail,
    ) -> Result<Option<Permit>, RulesError<S::Error>> {
        if round.in_flight.as_ref() != Some(&mail.id) {
            self.store
                .mark_in_flight(&mail.id)
                .map_err(RulesError::Store)?;
            round.in_flight = Some(mail.id.clone());
        }
        if !self.is_current()? {
            return Ok(None);
        }
        self.store_state(&round.position, Some(&mail.id)).await?;
        if !self.claim_still_holds().await? {
            self.hand_over(Some(&round.position)).await;
            return Ok(None);
        }
        let already_unclear = self.memory.is_unclear(&mail.id);
        self.memory.set_unclear(&mail.id, true);
        Ok(Some(Permit {
            id: mail.id.clone(),
            already_unclear,
        }))
    }

    /// The attempt is over, and the mail stays pending. `maybe_there`: the
    /// receiver may have it all the same, e.g. after a timeout without an
    /// answer.
    pub fn not_delivered(&mut self, permit: Permit, maybe_there: bool) {
        self.memory
            .set_unclear(&permit.id, permit.already_unclear || maybe_there);
    }

    /// This mail is no longer pending. `false`: the round is over.
    pub fn complete(
        &mut self,
        round: &mut Round,
        mail: &InboxMail,
        how: &Completion,
    ) -> Result<bool, RulesError<S::Error>> {
        self.memory.set_unclear(&mail.id, false);
        let saved = self.store.complete(mail, how).map_err(RulesError::Store)?;
        if *how == Completion::Gone {
            round.position.gone(mail);
        } else {
            round.position.done(mail);
        }
        Ok(saved)
    }

    /// All pending ones are through. Only call it then.
    pub async fn finish(&mut self, round: Round) -> Result<(), RulesError<S::Error>> {
        self.store_state(&round.position, None).await?;
        self.memory.position = Some((self.account.activation, round.position));
        Ok(())
    }

    fn remembered_position(&mut self) -> Option<InboxPosition> {
        self.memory
            .position
            .take()
            .filter(|(activation, _)| *activation == self.account.activation)
            .map(|(_, position)| position)
    }

    fn stored_position(&self) -> Result<Option<InboxPosition>, RulesError<S::Error>> {
        self.store.position().map_err(RulesError::Store)
    }

    /// Asks for the claim and switches off if it is no longer valid. An error
    /// never means "off".
    async fn claim_holds(&self) -> Result<bool, RulesError<S::Error>> {
        let valid = self
            .mailbox
            .claim_is_valid(self.account.id, self.account.claim)
            .await?;
        if !valid {
            tracing::warn!(
                account = self.account.name,
                "the claim is missing or belongs to another device"
            );
            self.store.superseded().map_err(RulesError::Store)?;
        }
        Ok(valid)
    }

    /// The same immediately before a handover. If the answer only arrived
    /// after a suspend, it says nothing any more and does not count.
    async fn claim_still_holds(&self) -> Result<bool, RulesError<S::Error>> {
        loop {
            let asked = SystemTime::now();
            if !self.claim_holds().await? {
                return Ok(false);
            }
            if asked.elapsed().map_or(true, |age| age <= CLAIM_MAX_AGE) {
                return Ok(true);
            }
        }
    }

    /// Stores at the server what was handed over, if it changed. `next` is
    /// the mail that goes out after it. If that fails, nothing goes out:
    /// whoever takes over would otherwise pass it on once more.
    async fn store_state(
        &mut self,
        position: &InboxPosition,
        next: Option<&str>,
    ) -> Result<(), RulesError<S::Error>> {
        let Some(claim) = self.account.claim else {
            return Ok(());
        };
        let state = HandoverState::from_position(position, |id| {
            next == Some(id) || self.memory.is_unclear(id)
        });
        let Some(state) = state.map(|state| (self.account.activation, state)) else {
            return Ok(());
        };
        if self.memory.stored.as_ref() == Some(&state) || !self.is_current()? {
            return Ok(());
        }
        self.memory.stored = None;
        let written = self
            .mailbox
            .store_handover_state(self.account.id, claim, &state.1)
            .await;
        if let Err(MailboxError::Failed(reason)) = &written {
            // The server does not take it. If no earlier one is there either,
            // it may go on without: whoever takes over then learns that
            // nobody knows. An outdated one, on the other hand, would pass
            // mails on twice.
            self.mailbox
                .delete_handover_state(self.account.id, claim)
                .await?;
            tracing::warn!(
                account = self.account.name,
                reason,
                "the mail server takes no handover state; a device change catches up on nothing"
            );
        } else {
            written?;
        }
        self.memory.stored = Some(state);
        Ok(())
    }

    /// Another device is on: tells it one last time what was left pending. If
    /// that fails, the state from before the last handover counts there.
    async fn hand_over(&mut self, position: Option<&InboxPosition>) {
        // Whoever has not caught up on anything yet has nothing to say either:
        // what the device before it left counts.
        let (Some(claim), None) = (self.account.claim, self.account.inherits) else {
            return;
        };
        (self.step)("store the state for the next device");
        let position = position
            .cloned()
            .or_else(|| self.remembered_position())
            .or_else(|| self.stored_position().ok().flatten());
        let state = position.and_then(|position| {
            HandoverState::from_position(&position, |id| self.memory.is_unclear(id))
        });
        self.memory.stored = None;
        if let Err(error) = self
            .mailbox
            .hand_over_state(self.account.id, claim, state.as_ref())
            .await
        {
            tracing::warn!(account = self.account.name, %error, "the last state is not stored");
        }
    }

    /// The previous device is surely done: catch up on what it left pending.
    async fn inherit(&mut self, predecessors: &[String]) -> Result<(), RulesError<S::Error>> {
        (self.step)("check what the previous device left pending");
        let mut position = self.stored_position()?.unwrap_or_default();
        let inheritance = self
            .mailbox
            .inherit(self.account.id, predecessors, &mut position)
            .await?;
        if !self
            .store
            .accept_inheritance(&position, &inheritance)
            .map_err(RulesError::Store)?
        {
            return Ok(());
        }
        // First the own state, then the old one away: in between another
        // device may take over again.
        self.store_state(&position, None).await?;
        for old in predecessors {
            if let Err(error) = self
                .mailbox
                .delete_handover_state(self.account.id, old)
                .await
            {
                tracing::warn!(account = self.account.name, %error, "an old state stayed at the server");
            }
        }
        Ok(())
    }
}
