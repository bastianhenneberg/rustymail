//! What can go wrong when asking a model, with German text for the UI.
//!
//! No text here ever contains the API key, the mail or the model's
//! response. The variants carry only what the UI needs (status, wait time,
//! model name, address).

use mail_assistant::ShapeError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssistantError {
    #[error("Für Anthropic ist kein API-Schlüssel hinterlegt.")]
    MissingKey,
    #[error("Anthropic hat den API-Schlüssel abgelehnt.")]
    KeyRejected,
    #[error("Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.")]
    NoCredit,
    /// 429. `retry_after_s` from `retry-after`, if the service says so.
    #[error("Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.")]
    TooManyRequests { retry_after_s: Option<u64> },
    #[error("Das Modell „{model}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).")]
    ModelNotFound { model: String },
    /// `stop_reason: "refusal"`.
    #[error("Das Modell hat abgelehnt.")]
    Refused,
    /// `max_tokens` at Anthropic, `length` at Ollama: the response was not
    /// written to the end. An abort, not a result.
    #[error("Das Modell hat seine Antwort nicht zu Ende geschrieben.")]
    Truncated,
    #[error("Die Antwort des Modells ist unbrauchbar: {reason}")]
    Unusable { reason: String },
    #[error(
        "Das Gespräch ist zu lang für den Assistenten ({char_count} Zeichen, höchstens {limit})."
    )]
    TooLong { char_count: usize, limit: usize },
    #[error("Ollama läuft nicht unter {address}.")]
    OllamaUnreachable { address: String },
    #[error("Modell {model} ist nicht geladen.")]
    ModelNotLoaded { model: String },
    /// Not an address Ollama can be at (no http/https, with a path,
    /// credentials …). Any host is allowed.
    #[error("„{address}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).")]
    InvalidAddress { address: String },
    #[error("Keine Verbindung zum Modell: {reason}")]
    Network { reason: String },
    #[error("Das Modell hat nicht innerhalb von {seconds} Sekunden geantwortet.")]
    Timeout { seconds: u64 },
    /// Any other error status of the service (500, 529 …).
    #[error("Der Dienst hat mit Fehler {status} geantwortet.")]
    Service { status: u16 },
    /// The installed program (subscription source) is not where it was
    /// looked for.
    #[error("{program} nicht gefunden.")]
    ProgramNotFound { program: String },
    #[error("{program} ist nicht angemeldet – bitte im Terminal `{program}` starten und anmelden.")]
    NotLoggedIn { program: String },
    #[error("Abo-Grenze erreicht. Bitte später noch einmal.")]
    SubscriptionLimit,
    /// The program exited with an error it does not name further.
    /// What it writes about it may quote mail text and is therefore not
    /// included here.
    #[error("{program} ist mit einem Fehler beendet.")]
    ProgramFailed { program: String },
    #[error("Der Assistent ist nicht einrichtbar: {reason}")]
    Setup { reason: String },
}

impl From<ShapeError> for AssistantError {
    fn from(error: ShapeError) -> Self {
        match error {
            ShapeError::TooLong {
                char_count: char_count,
                limit: limit,
            } => Self::TooLong { char_count, limit },
            ShapeError::Unusable { reason: reason } => Self::Unusable { reason },
            ShapeError::Empty | ShapeError::InvalidId => Self::Unusable {
                reason: error.to_string(),
            },
        }
    }
}
