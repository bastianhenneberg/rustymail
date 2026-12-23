//! IMAP METADATA (RFC 5464): small private entries on the account that no
//! mail program shows as a folder or a message.
//!
//! Driven by hand instead of via `Session::get_metadata`: that turns a
//! `NO` into an empty answer, and "nothing is stored there" is something else here than
//! "the server is not saying right now".

use async_imap::imap_proto::{MailboxDatum, Response, ResponseCode, Status};

use super::{ServerSession, connection_lost, convert_error};
use crate::{AccountMetadata, ProtocolError, Result};

/// Private: visible only to this account, but on every one of its devices.
fn entry(key: &str) -> String {
    format!("/private/vendor/rustymail/{key}")
}

/// `METADATA` covers folders and the server, `METADATA-SERVER` only the
/// server. Only the server one is needed (empty folder name).
async fn supported(session: &mut ServerSession) -> Result<bool> {
    let capabilities = session.capabilities().await.map_err(convert_error)?;
    Ok(capabilities.has_str("METADATA") || capabilities.has_str("METADATA-SERVER"))
}

pub(super) async fn read(session: &mut ServerSession, key: &str) -> Result<AccountMetadata> {
    if !supported(session).await? {
        return Ok(AccountMetadata::Unsupported);
    }
    let entry = entry(key);
    let mut value = None;
    let rejected = execute(session, &format!("GETMETADATA \"\" {entry}"), |response| {
        if let Response::MailboxData(MailboxDatum::MetadataSolicited { values, .. }) = response {
            for fetched in values {
                if fetched.entry.eq_ignore_ascii_case(&entry) {
                    value = fetched.value.clone();
                }
            }
        }
    })
    .await?;
    match rejected {
        Some(rejection) => Err(rejection.error()),
        None => Ok(value
            .filter(|value| !value.is_empty())
            .map_or(AccountMetadata::Empty, AccountMetadata::Value)),
    }
}

/// `None` deletes. `false`: the server cannot store private entries.
pub(super) async fn write(
    session: &mut ServerSession,
    key: &str,
    value: Option<&str>,
) -> Result<bool> {
    if !supported(session).await? {
        return Ok(false);
    }
    let value = match value {
        None => "NIL".to_owned(),
        // Only what fits in quotes without escaping: the library does
        // not undo escapes when reading.
        Some(value)
            if value
                .bytes()
                .all(|b| (b' '..=b'~').contains(&b) && !matches!(b, b'"' | b'\\')) =>
        {
            format!("\"{value}\"")
        }
        Some(_) => {
            return Err(ProtocolError::Unexpected(
                mail_texts::proto_metadata_bad_characters().to_owned(),
            ));
        }
    };
    let command = format!("SETMETADATA \"\" ({} {value})", entry(key));
    match execute(session, &command, |_| {}).await? {
        None => Ok(true),
        Some(rejection) if rejection.no_private => Ok(false),
        Some(rejection) => Err(rejection.error()),
    }
}

struct Rejection {
    reason: String,
    /// `NO [METADATA NOPRIVATE]`: there are no private entries here.
    no_private: bool,
}

impl Rejection {
    fn error(self) -> ProtocolError {
        ProtocolError::Unexpected(mail_texts::proto_metadata_rejected(&self.reason))
    }
}

/// Sends a command and reads up to its tagged completion line. Outer: a
/// connection error; inner: the rejection when the server says `NO`/`BAD`.
async fn execute(
    session: &mut ServerSession,
    command: &str,
    mut on_response: impl FnMut(&Response<'_>),
) -> Result<Option<Rejection>> {
    let cursor = session.run_command(command).await.map_err(convert_error)?;
    loop {
        let response = session
            .read_response()
            .await
            .map_err(|error| ProtocolError::Unreachable(error.to_string()))?
            .ok_or_else(connection_lost)?;
        match response.parsed() {
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == cursor => {
                return Ok((*status != Status::Ok).then(|| Rejection {
                    reason: outcome
                        .information
                        .as_deref()
                        .unwrap_or_default()
                        .to_owned(),
                    no_private: matches!(outcome.code, Some(ResponseCode::MetadataNoPrivate)),
                }));
            }
            other => on_response(other),
        }
    }
}
