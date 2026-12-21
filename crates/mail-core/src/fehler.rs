//! Die Fehler, die über die FFI-Grenze gehen.
//!
//! Sie sind absichtlich grobkörnig: Eine Oberfläche muss unterscheiden
//! können, ob sie einen Wiederholen-Knopf, eine Anmeldemaske oder eine
//! Entschuldigung zeigt. Mehr Fälle helfen ihr nicht, kosten aber in jeder
//! der drei Oberflächen eine Verzweigung.

use thiserror::Error;

#[derive(Debug, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum Fehler {
    /// Server nicht erreichbar, Zeitüberschreitung, Netz weg. Wiederholbar.
    #[error("Postfach nicht erreichbar: {grund}")]
    NichtErreichbar { grund: String },

    /// Zugangsdaten abgelehnt oder Token abgelaufen. Braucht einen Menschen.
    #[error("Anmeldung abgelehnt: {grund}")]
    AnmeldungAbgelehnt { grund: String },

    /// Der Server war erreichbar, hat aber geantwortet, wie es nicht sein
    /// darf — kein STARTTLS, ein Sitzungsdokument ohne Konto, eine Antwort
    /// ohne Inhalt. Nochmal versuchen ändert daran nichts; die Person
    /// braucht den Grund, um die Einstellung oder den Anbieter zu prüfen.
    #[error("Unerwartete Antwort vom Server: {grund}")]
    Unerwartet { grund: String },

    /// Die Mitte (AI Brain) antwortet nicht. Der letzte gute Stand gilt weiter,
    /// aber Schreibvorgänge dorthin müssen warten.
    #[error("Die Mitte antwortet nicht: {grund}")]
    MitteStumm { grund: String },

    /// Lokaler Speicher kaputt oder nicht beschreibbar.
    #[error("Lokaler Speicher: {grund}")]
    Speicher { grund: String },

    /// Angefragt wurde etwas, das es nicht (mehr) gibt — gelöschte Nachricht,
    /// umbenannter Ordner, abgelaufene Kennung.
    #[error("Nicht gefunden: {was}")]
    NichtGefunden { was: String },

    /// Noch nicht gebaut. Steht hier, damit das Gerüst ehrlich ist, statt mit
    /// `todo!()` zu panikken — eine Panik über die FFI-Grenze ist
    /// undefiniertes Verhalten und auf dem Gerät ein Absturz ohne Ursache.
    #[error("Noch nicht gebaut: {was}")]
    NochNichtGebaut { was: String },

    /// Die Eingabe taugt nicht — eine Adresse ohne @, eine Mail ohne
    /// Empfänger. Der Text ist für die Person bestimmt, die sie gemacht hat.
    #[error("{grund}")]
    Eingabe { grund: String },

    /// Ein früherer Versand dieses Entwurfs brach ab (die App starb dabei),
    /// und die Mail liegt nicht in „Gesendet". Ob sie draussen ist, weiss
    /// niemand: Die Person entscheidet (`entwurf_versand_klaeren`). `seit`:
    /// Zeitpunkt des Versuchs in Millisekunden.
    #[error(
        "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim letzten \
         Versuch brach das Senden ab. Bitte „Trotzdem senden“ oder „Als gesendet behandeln“ wählen."
    )]
    VersandUnklar { seit: i64 },
}

pub type Ergebnis<T> = Result<T, Fehler>;

impl From<mail_proto::Protokollfehler> for Fehler {
    fn from(fehler: mail_proto::Protokollfehler) -> Self {
        use mail_proto::Protokollfehler as P;
        match fehler {
            P::NichtErreichbar(grund) => Self::NichtErreichbar { grund },
            P::AnmeldungAbgelehnt(grund) => Self::AnmeldungAbgelehnt { grund },
            P::Unerwartet(grund) => Self::Unerwartet { grund },
            P::NochNichtGebaut(was) => Self::NochNichtGebaut {
                was: was.to_owned(),
            },
        }
    }
}

impl From<mail_abholer::Fehler> for Fehler {
    fn from(fehler: mail_abholer::Fehler) -> Self {
        use mail_abholer::Fehler as A;
        match fehler {
            A::NichtErreichbar { grund } => Self::NichtErreichbar { grund },
            A::AnmeldungAbgelehnt { grund } => Self::AnmeldungAbgelehnt { grund },
            A::Unerwartet { grund } => Self::Unerwartet { grund },
            A::NichtGefunden { was } => Self::NichtGefunden { was },
            A::NochNichtGebaut { was } => Self::NochNichtGebaut { was },
            A::Eingabe { grund } => Self::Eingabe { grund },
        }
    }
}

impl Fehler {
    pub(crate) fn offen(was: &str) -> Self {
        Self::NochNichtGebaut {
            was: was.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Fehler;
    use mail_proto::Protokollfehler;

    /// Bug #1860: Eine Antwort, die nicht passt, ist kein Netzaussetzer.
    #[test]
    fn eine_unerwartete_antwort_ist_nicht_unerreichbar() {
        let fehler = Fehler::from(Protokollfehler::Unerwartet(
            "localhost:3143 bietet kein STARTTLS an".to_owned(),
        ));
        assert!(matches!(fehler, Fehler::Unerwartet { .. }), "{fehler:?}");
        assert_eq!(
            fehler.to_string(),
            "Unerwartete Antwort vom Server: localhost:3143 bietet kein STARTTLS an"
        );
        // Gegenprobe: Ein echter Netzfehler bleibt, was er war.
        let weg = Fehler::from(Protokollfehler::NichtErreichbar(
            "Zeitüberschreitung".to_owned(),
        ));
        assert_eq!(
            weg.to_string(),
            "Postfach nicht erreichbar: Zeitüberschreitung"
        );
    }
}
