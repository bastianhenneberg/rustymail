//! Pass new mail of a mailbox on exactly once, from exactly one device, and
//! save approved replies exactly once as a draft.
//!
//! For services without a window. The crate **decides** whether a mail may go
//! out ([`rules`]); whoever uses it **stores** ([`rules::Store`]) and delivers
//! the mail. It knows neither the destination nor a database, nor the app's
//! core: `mail-core` uses it, not the other way round.
//!
//! | Part | What for |
//! |---|---|
//! | [`inbox`] | every new mail from a remembered position on |
//! | [`claim`] | which device fetches, as a note on the mail account |
//! | [`handover_state`] | what it already handed over, for the next device |
//! | [`switch`] | switch on and off, take over from another device |
//! | [`rules`] | when a mail may go out |
//! | [`mailbox`] | the mail server, with timeouts and a new connection after errors |
//! | [`draft`] | build a reply as text and save it |

pub mod claim;
pub mod draft;
pub mod error;
pub mod handover_state;
pub mod inbox;
pub mod mailbox;
pub mod rules;
pub mod switch;
#[cfg(test)]
mod test_mailbox;

pub use error::{Error, Result};

/// The account's name at nanohive, e.g. `info_example.org-3fa1c2d0`. Made
/// from the address, not from the id in the core: that one is new with every
/// setup, and nanohive would take it for another account.
///
/// The service reports the account there under this name, and the apps use it
/// to find their own account for a suggestion.
pub fn account_name(address: &str) -> String {
    let address = address.trim().to_lowercase();
    let readable: String = address
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(55)
        .collect();
    format!(
        "{readable}-{}",
        &mail_proto::checksum(address.as_bytes())[..8]
    )
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
