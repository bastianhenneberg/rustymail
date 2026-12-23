//! The errors that cross the FFI boundary.
//!
//! They are deliberately coarse: a UI has to be able to tell whether it shows
//! a retry button, a login form or an apology. More cases do not help it, but
//! cost a branch in each of the three UIs.

use thiserror::Error;

#[derive(Debug, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum CoreError {
    /// Server unreachable, timeout, network gone. Retryable.
    #[error("Postfach nicht erreichbar: {reason}")]
    Unreachable { reason: String },

    /// Credentials rejected or token expired. Needs a human.
    #[error("Anmeldung abgelehnt: {reason}")]
    LoginRejected { reason: String },

    /// The server was reachable but answered in a way it must not — no
    /// STARTTLS, a session document without an account, a response without
    /// content. Trying again changes nothing; the person needs the reason to
    /// check the setting or the provider.
    #[error("Unerwartete Antwort vom Server: {reason}")]
    Unexpected { reason: String },

    /// The hub (AI Brain) does not respond. The last good state still holds,
    /// but writes to it have to wait.
    #[error("Die Mitte antwortet nicht: {reason}")]
    HubUnresponsive { reason: String },

    /// Local store broken or not writable.
    #[error("Lokaler Speicher: {reason}")]
    Store { reason: String },

    /// Something was requested that does not exist (any more) — a deleted
    /// message, a renamed folder, an expired id.
    #[error("Nicht gefunden: {what}")]
    NotFound { what: String },

    /// Not built yet. It is here so the scaffold is honest instead of
    /// panicking with `todo!()` — a panic across the FFI boundary is
    /// undefined behaviour and on the device a crash without a cause.
    #[error("Noch nicht gebaut: {what}")]
    NotYetBuilt { what: String },

    /// The input is no good — an address without @, a mail without
    /// recipients. The text is meant for the person who entered it.
    #[error("{reason}")]
    InvalidInput { reason: String },

    /// An earlier sending of this draft broke off (the app died during it),
    /// and the mail is not in "Gesendet". Nobody knows whether it went out:
    /// the person decides (`resolve_draft_submission`). `since`: timestamp
    /// of the attempt in milliseconds.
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

    /// Bug #1860: a response that does not fit is not a network dropout.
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
        // Counter-check: a real network error stays what it was.
        let gone = CoreError::from(ProtocolError::Unreachable("Zeitüberschreitung".to_owned()));
        assert_eq!(
            gone.to_string(),
            "Postfach nicht erreichbar: Zeitüberschreitung"
        );
    }
}
