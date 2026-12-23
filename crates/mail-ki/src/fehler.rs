//! Was beim Fragen eines Modells schiefgehen kann, mit deutschem Text für
//! die Oberfläche.
//!
//! Kein Text hier enthält je den API-Schlüssel, die Mail oder die Antwort
//! des Modells. Die Varianten tragen nur, was die Oberfläche braucht
//! (Status, Wartezeit, Modellname, Adresse).

use mail_assistant::ShapeError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Assistentfehler {
    #[error("Für Anthropic ist kein API-Schlüssel hinterlegt.")]
    KeinSchluessel,
    #[error("Anthropic hat den API-Schlüssel abgelehnt.")]
    SchluesselAbgelehnt,
    #[error("Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.")]
    KeinGuthaben,
    /// 429. `erneut_in_s` aus `retry-after`, falls der Dienst es sagt.
    #[error("Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.")]
    ZuVieleAnfragen { erneut_in_s: Option<u64> },
    #[error("Das Modell „{modell}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).")]
    ModellNichtGefunden { modell: String },
    /// `stop_reason: "refusal"`.
    #[error("Das Modell hat abgelehnt.")]
    Abgelehnt,
    /// `max_tokens` bei Anthropic, `length` bei Ollama: Die Antwort ist
    /// nicht zu Ende geschrieben. Ein Abbruch, kein Ergebnis.
    #[error("Das Modell hat seine Antwort nicht zu Ende geschrieben.")]
    Abgebrochen,
    #[error("Die Antwort des Modells ist unbrauchbar: {grund}")]
    Unbrauchbar { grund: String },
    #[error(
        "Das Gespräch ist zu lang für den Assistenten ({zeichen} Zeichen, höchstens {grenze})."
    )]
    ZuLang { zeichen: usize, grenze: usize },
    #[error("Ollama läuft nicht unter {adresse}.")]
    OllamaNichtErreichbar { adresse: String },
    #[error("Modell {modell} ist nicht geladen.")]
    ModellNichtGeladen { modell: String },
    /// Keine Adresse, unter der Ollama stehen kann (kein http/https, mit
    /// Pfad, Anmeldedaten …). Jeder Rechner ist erlaubt.
    #[error("„{adresse}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).")]
    AdresseUngueltig { adresse: String },
    #[error("Keine Verbindung zum Modell: {grund}")]
    Netz { grund: String },
    #[error("Das Modell hat nicht innerhalb von {sekunden} Sekunden geantwortet.")]
    Zeitueberschreitung { sekunden: u64 },
    /// Ein anderer Fehlerstatus des Dienstes (500, 529 …).
    #[error("Der Dienst hat mit Fehler {status} geantwortet.")]
    Dienst { status: u16 },
    /// Das installierte Programm (Abo-Quelle) liegt nicht dort, wo es
    /// gesucht wurde.
    #[error("{programm} nicht gefunden.")]
    ProgrammNichtGefunden { programm: String },
    #[error(
        "{programm} ist nicht angemeldet – bitte im Terminal `{programm}` starten und anmelden."
    )]
    NichtAngemeldet { programm: String },
    #[error("Abo-Grenze erreicht. Bitte später noch einmal.")]
    AboGrenze,
    /// Das Programm ist mit einem Fehler beendet, den es nicht näher nennt.
    /// Was es dazu schreibt, kann Mailtext zitieren und steht deshalb nicht
    /// hier.
    #[error("{programm} ist mit einem Fehler beendet.")]
    ProgrammFehler { programm: String },
    #[error("Der Assistent ist nicht einrichtbar: {grund}")]
    Einrichtung { grund: String },
}

impl From<ShapeError> for Assistentfehler {
    fn from(fehler: ShapeError) -> Self {
        match fehler {
            ShapeError::TooLong { char_count: zeichen, limit: grenze } => Self::ZuLang { zeichen, grenze },
            ShapeError::Unusable { reason: grund } => Self::Unbrauchbar { grund },
            ShapeError::Empty | ShapeError::InvalidId => Self::Unbrauchbar {
                grund: fehler.to_string(),
            },
        }
    }
}
