//! Was beim Fragen eines Modells schiefgehen kann, mit deutschem Text für
//! die Oberfläche.
//!
//! Kein Text hier enthält je den API-Schlüssel, die Mail oder die Antwort
//! des Modells. Die Varianten tragen nur, was die Oberfläche braucht
//! (Status, Wartezeit, Modellname, Adresse).

use mail_assistant::ShapeError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssistantError {
    #[error("Für Anthropic ist kein API-Schlüssel hinterlegt.")]
    MissingKey,
    #[error("Anthropic hat den API-Schlüssel abgelehnt.")]
    KeyRejected,
    #[error("Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.")]
    NoCredit,
    /// 429. `erneut_in_s` aus `retry-after`, falls der Dienst es sagt.
    #[error("Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.")]
    TooManyRequests { retry_after_s: Option<u64> },
    #[error("Das Modell „{model}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).")]
    ModelNotFound { model: String },
    /// `stop_reason: "refusal"`.
    #[error("Das Modell hat abgelehnt.")]
    Refused,
    /// `max_tokens` bei Anthropic, `length` bei Ollama: Die Antwort ist
    /// nicht zu Ende geschrieben. Ein Abbruch, kein Ergebnis.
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
    /// Keine Adresse, unter der Ollama stehen kann (kein http/https, mit
    /// Pfad, Anmeldedaten …). Jeder Rechner ist erlaubt.
    #[error("„{address}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).")]
    InvalidAddress { address: String },
    #[error("Keine Verbindung zum Modell: {reason}")]
    Network { reason: String },
    #[error("Das Modell hat nicht innerhalb von {seconds} Sekunden geantwortet.")]
    Timeout { seconds: u64 },
    /// Ein anderer Fehlerstatus des Dienstes (500, 529 …).
    #[error("Der Dienst hat mit Fehler {status} geantwortet.")]
    Service { status: u16 },
    /// Das installierte Programm (Abo-Quelle) liegt nicht dort, wo es
    /// gesucht wurde.
    #[error("{program} nicht gefunden.")]
    ProgramNotFound { program: String },
    #[error("{program} ist nicht angemeldet – bitte im Terminal `{program}` starten und anmelden.")]
    NotLoggedIn { program: String },
    #[error("Abo-Grenze erreicht. Bitte später noch einmal.")]
    SubscriptionLimit,
    /// Das Programm ist mit einem Fehler beendet, den es nicht näher nennt.
    /// Was es dazu schreibt, kann Mailtext zitieren und steht deshalb nicht
    /// hier.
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
