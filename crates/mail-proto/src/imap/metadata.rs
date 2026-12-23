//! IMAP METADATA (RFC 5464): kleine private Einträge am Konto, die kein
//! Mailprogramm als Ordner oder Nachricht zeigt.
//!
//! Von Hand geführt statt über `Session::get_metadata`: Das macht aus einem
//! `NO` eine leere Antwort, und „da steht nichts" ist hier etwas anderes als
//! „der Server sagt es gerade nicht".

use async_imap::imap_proto::{MailboxDatum, Response, ResponseCode, Status};

use super::{ServerSession, connection_lost, convert_error};
use crate::{AccountMetadata, ProtocolError, Result};

/// Privat: nur für dieses Konto sichtbar, aber auf jedem seiner Geräte.
fn entry(key: &str) -> String {
    format!("/private/vendor/rustymail/{key}")
}

/// `METADATA` gilt für Ordner und Server, `METADATA-SERVER` nur für den
/// Server. Gebraucht wird nur der (leerer Ordnername).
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

/// `None` löscht. `false`: Der Server kann keine privaten Einträge.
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
        // Nur, was in Anführungszeichen ohne Maskierung auskommt: Die
        // Bibliothek nimmt Maskierungen beim Lesen nicht zurück.
        Some(value)
            if value
                .bytes()
                .all(|b| (b' '..=b'~').contains(&b) && !matches!(b, b'"' | b'\\')) =>
        {
            format!("\"{value}\"")
        }
        Some(_) => {
            return Err(ProtocolError::Unexpected(
                "unzulässige Zeichen in einem METADATA-Wert".to_owned(),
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
    /// `NO [METADATA NOPRIVATE]`: Private Einträge gibt es hier nicht.
    no_private: bool,
}

impl Rejection {
    fn error(self) -> ProtocolError {
        ProtocolError::Unexpected(format!("METADATA abgelehnt: {}", self.reason))
    }
}

/// Schickt einen Befehl und liest bis zu seiner Schlusszeile. Außen ein
/// Verbindungsfehler; innen die Ablehnung, wenn der Server `NO`/`BAD` sagt.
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
