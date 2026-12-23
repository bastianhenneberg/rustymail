//! What can go wrong when asking a model, with the text for the UI from
//! mail-texts (the same sentences as the core's `AssistantError`).
//!
//! No text here ever contains the API key, the mail or the model's
//! response. The variants carry only what the UI needs (status, wait time,
//! model name, address).

use mail_assistant::ShapeError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssistantError {
    #[error("{}", mail_texts::assistant_missing_key())]
    MissingKey,
    #[error("{}", mail_texts::assistant_key_rejected())]
    KeyRejected,
    #[error("{}", mail_texts::assistant_no_credit())]
    NoCredit,
    /// 429. `retry_after_s` from `retry-after`, if the service says so.
    #[error("{}", mail_texts::assistant_too_many_requests())]
    TooManyRequests { retry_after_s: Option<u64> },
    #[error("{}", mail_texts::assistant_model_not_found(.model))]
    ModelNotFound { model: String },
    /// `stop_reason: "refusal"`.
    #[error("{}", mail_texts::assistant_rejected())]
    Refused,
    /// `max_tokens` at Anthropic, `length` at Ollama: the response was not
    /// written to the end. An abort, not a result.
    #[error("{}", mail_texts::assistant_truncated())]
    Truncated,
    #[error("{}", mail_texts::assistant_unusable(.reason))]
    Unusable { reason: String },
    #[error("{}", mail_texts::assistant_too_long(*.char_count as u64, *.limit as u64))]
    TooLong { char_count: usize, limit: usize },
    #[error("{}", mail_texts::assistant_ollama_unreachable(.address))]
    OllamaUnreachable { address: String },
    #[error("{}", mail_texts::assistant_model_not_loaded(.model))]
    ModelNotLoaded { model: String },
    /// Not an address Ollama can be at (no http/https, with a path,
    /// credentials …). Any host is allowed.
    #[error("{}", mail_texts::assistant_invalid_address(.address))]
    InvalidAddress { address: String },
    #[error("{}", mail_texts::assistant_network(.reason))]
    Network { reason: String },
    #[error("{}", mail_texts::assistant_timeout(*.seconds))]
    Timeout { seconds: u64 },
    /// Any other error status of the service (500, 529 …).
    #[error("{}", mail_texts::assistant_service(u64::from(*.status)))]
    Service { status: u16 },
    /// The installed program (subscription source) is not where it was
    /// looked for.
    #[error("{}", mail_texts::assistant_program_not_found(.program))]
    ProgramNotFound { program: String },
    #[error("{}", mail_texts::assistant_not_logged_in(.program))]
    NotLoggedIn { program: String },
    #[error("{}", mail_texts::assistant_subscription_limit())]
    SubscriptionLimit,
    /// The program exited with an error it does not name further.
    /// What it writes about it may quote mail text and is therefore not
    /// included here.
    #[error("{}", mail_texts::assistant_program_failed(.program))]
    ProgramFailed { program: String },
    #[error("{}", mail_texts::assistant_core_config(.reason))]
    Setup { reason: String },
}

impl From<ShapeError> for AssistantError {
    fn from(error: ShapeError) -> Self {
        match error {
            ShapeError::TooLong { char_count, limit } => Self::TooLong { char_count, limit },
            ShapeError::Unusable { reason } => Self::Unusable { reason },
            ShapeError::Empty | ShapeError::InvalidId => Self::Unusable {
                reason: error.to_string(),
            },
        }
    }
}
