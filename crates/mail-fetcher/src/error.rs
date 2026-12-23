//! Why it did not work. The texts are for people and the same as the core's,
//! so they stay German.

use mail_proto::ProtocolError;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// Can be retried: network gone, timeout.
    #[error("Postfach nicht erreichbar: {reason}")]
    Unreachable { reason: String },
    /// Needs a person.
    #[error("Anmeldung abgelehnt: {reason}")]
    LoginRejected { reason: String },
    /// The server was there and answered in a way it must not.
    #[error("Unerwartete Antwort vom Server: {reason}")]
    Unexpected { reason: String },
    #[error("Nicht gefunden: {what}")]
    NotFound { what: String },
    #[error("Noch nicht gebaut: {what}")]
    NotImplemented { what: String },
    /// The caller's input is not usable.
    #[error("{reason}")]
    InvalidInput { reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<ProtocolError> for Error {
    fn from(error: ProtocolError) -> Self {
        match error {
            ProtocolError::Unreachable(reason) => Self::Unreachable { reason },
            ProtocolError::LoginRejected(reason) => Self::LoginRejected { reason },
            ProtocolError::Unexpected(reason) => Self::Unexpected { reason },
            ProtocolError::NotImplemented(what) => Self::NotImplemented {
                what: what.to_owned(),
            },
        }
    }
}
