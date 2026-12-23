//! Die Fehler, die über die FFI-Grenze gehen.
//!
//! Sie sind absichtlich grobkörnig: Eine Oberfläche muss unterscheiden
//! können, ob sie einen Wiederholen-Knopf, eine Anmeldemaske oder eine
//! Entschuldigung zeigt. Mehr Fälle helfen ihr nicht, kosten aber in jeder
//! der drei Oberflächen eine Verzweigung.

use thiserror::Error;

#[derive(Debug, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum CoreError {
    /// Server nicht erreichbar, Zeitüberschreitung, Netz weg. Wiederholbar.
    #[error("Postfach nicht erreichbar: {reason}")]
    Unreachable { reason: String },

    /// Zugangsdaten abgelehnt oder Token abgelaufen. Braucht einen Menschen.
    #[error("Anmeldung abgelehnt: {reason}")]
    LoginRejected { reason: String },

    /// Der Server war erreichbar, hat aber geantwortet, wie es nicht sein
    /// darf — kein STARTTLS, ein Sitzungsdokument ohne Konto, eine Antwort
    /// ohne Inhalt. Nochmal versuchen ändert daran nichts; die Person
    /// braucht den Grund, um die Einstellung oder den Anbieter zu prüfen.
    #[error("Unerwartete Antwort vom Server: {reason}")]
    Unexpected { reason: String },

    /// Die Mitte (AI Brain) antwortet nicht. Der letzte gute Stand gilt weiter,
    /// aber Schreibvorgänge dorthin müssen warten.
    #[error("Die Mitte antwortet nicht: {reason}")]
    HubUnresponsive { reason: String },

    /// Lokaler Speicher kaputt oder nicht beschreibbar.
    #[error("Lokaler Speicher: {reason}")]
    Store { reason: String },

    /// Angefragt wurde etwas, das es nicht (mehr) gibt — gelöschte Nachricht,
    /// umbenannter Ordner, abgelaufene Kennung.
    #[error("Nicht gefunden: {what}")]
    NotFound { what: String },

    /// Noch nicht gebaut. Steht hier, damit das Gerüst ehrlich ist, statt mit
    /// `todo!()` zu panikken — eine Panik über die FFI-Grenze ist
    /// undefiniertes Verhalten und auf dem Gerät ein Absturz ohne Ursache.
    #[error("Noch nicht gebaut: {what}")]
    NotYetBuilt { what: String },

    /// Die Eingabe taugt nicht — eine Adresse ohne @, eine Mail ohne
    /// Empfänger. Der Text ist für die Person bestimmt, die sie gemacht hat.
    #[error("{reason}")]
    InvalidInput { reason: String },

    /// Ein früherer Versand dieses Entwurfs brach ab (die App starb dabei),
    /// und die Mail liegt nicht in „Gesendet". Ob sie draussen ist, weiss
    /// niemand: Die Person entscheidet (`entwurf_versand_klaeren`). `seit`:
    /// Zeitpunkt des Versuchs in Millisekunden.
    #[error(
        "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. Beim letzten \
         Versuch brach das Senden ab. Bitte „Trotzdem senden“ oder „Als gesendet behandeln“ wählen."
    )]
    SendingUnclear { since: i64 },
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

impl From<mail_proto::ProtocolError> for CoreError {
    fn from(error: mail_proto::ProtocolError) -> Self {
        use mail_proto::ProtocolError as P;
        match error {
            P::Unreachable(reason) => Self::Unreachable { reason },
            P::LoginRejected(reason) => Self::LoginRejected { reason },
            P::Unexpected(reason) => Self::Unexpected { reason },
            P::NotImplemented(what) => Self::NotYetBuilt {
                what: what.to_owned(),
            },
        }
    }
}

impl CoreError {
    pub(crate) fn pending(what: &str) -> Self {
        Self::NotYetBuilt {
            what: what.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CoreError;
    use mail_proto::ProtocolError;

    /// Bug #1860: Eine Antwort, die nicht passt, ist kein Netzaussetzer.
    #[test]
    fn an_unexpected_response_is_not_unreachable() {
        let error = CoreError::from(ProtocolError::Unexpected(
            "localhost:3143 bietet kein STARTTLS an".to_owned(),
        ));
        assert!(matches!(error, CoreError::Unexpected { .. }), "{error:?}");
        assert_eq!(
            error.to_string(),
            "Unerwartete Antwort vom Server: localhost:3143 bietet kein STARTTLS an"
        );
        // Gegenprobe: Ein echter Netzfehler bleibt, was er war.
        let gone = CoreError::from(ProtocolError::Unreachable("Zeitüberschreitung".to_owned()));
        assert_eq!(
            gone.to_string(),
            "Postfach nicht erreichbar: Zeitüberschreitung"
        );
    }
}
