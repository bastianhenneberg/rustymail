//! Warum es nicht ging. Die Texte sind für Menschen und gleich denen des Kerns.

use mail_proto::Protokollfehler;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Fehler {
    /// Wiederholbar: Netz weg, Zeitüberschreitung.
    #[error("Postfach nicht erreichbar: {grund}")]
    NichtErreichbar { grund: String },
    /// Braucht einen Menschen.
    #[error("Anmeldung abgelehnt: {grund}")]
    AnmeldungAbgelehnt { grund: String },
    /// Der Server war da und antwortete, wie es nicht sein darf.
    #[error("Unerwartete Antwort vom Server: {grund}")]
    Unerwartet { grund: String },
    #[error("Nicht gefunden: {was}")]
    NichtGefunden { was: String },
    #[error("Noch nicht gebaut: {was}")]
    NochNichtGebaut { was: String },
    /// Die Angaben des Aufrufers taugen nicht.
    #[error("{grund}")]
    Eingabe { grund: String },
}

pub type Ergebnis<T> = Result<T, Fehler>;

impl From<Protokollfehler> for Fehler {
    fn from(fehler: Protokollfehler) -> Self {
        match fehler {
            Protokollfehler::NichtErreichbar(grund) => Self::NichtErreichbar { grund },
            Protokollfehler::AnmeldungAbgelehnt(grund) => Self::AnmeldungAbgelehnt { grund },
            Protokollfehler::Unerwartet(grund) => Self::Unerwartet { grund },
            Protokollfehler::NochNichtGebaut(was) => Self::NochNichtGebaut {
                was: was.to_owned(),
            },
        }
    }
}
