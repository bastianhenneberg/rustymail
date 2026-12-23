//! The mailbox assistant on this device.
//!
//! [`Source`] is the interface: an action and a thread go in, a validated
//! [`Suggestion`] comes out. Behind it there are two implementations here,
//! both of which ask the model themselves:
//!
//! - [`Anthropic`]: the Messages API with the user's own API key, directly
//!   over reqwest. Default model [`Anthropic::DEFAULT_MODEL`].
//! - [`Ollama`]: an **already running** Ollama at an address the person
//!   enters. The app starts nothing, installs nothing and downloads no
//!   model.
//!
//! - [`ClaudeSubscription`] (desktop only): the installed `claude` with the
//!   person's subscription, without any tools (`subscription.rs`).
//!
//! A server source (nanohive via Hive Mind) comes later and only has to
//! implement the same trait. Shape, instructions and validation come from
//! `mail-assistant` for all of them; no source may bypass validation.
//!
//! Nothing is retried: an error goes to the UI with its reason (for 429 with
//! the wait time), and the person presses again.

mod anthropic;
mod client;
mod error;
mod ollama;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod subscription;

use async_trait::async_trait;
use mail_assistant::{Action, MailContent, Request, Suggestion};

pub use anthropic::Anthropic;
pub use error::AssistantError;
pub use ollama::{AddressHint, Ollama, OllamaAddress, validate_ollama_address};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use subscription::{
    ClaudeSubscription, FIXED_ENV, LoginStatus, PASSED_THROUGH, SubscriptionCli, check_login,
    find_program, foreign_launcher_script, search_program, search_program_in,
};

/// Where the assistant thinks. Every implementation gets the same input and
/// must return a suggestion validated by `mail_assistant::validate`.
#[async_trait]
pub trait Source: Send + Sync {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError>;
}

/// The request with a fresh, random id for the markers.
/// Also checks whether the thread is too long — before any network access.
pub(crate) fn prepare(action: &Action, mail: &MailContent) -> Result<Request, AssistantError> {
    let marker_id = uuid::Uuid::new_v4().simple().to_string();
    Ok(mail_assistant::request(action, mail, &marker_id)?)
}
