//! Loading a sender's remote images without asking (#11657).
//!
//! Fetching a remote image tells the sender that and when the mail was
//! read. Whoever accepts that for a sender should have to say so once and
//! not for every mail.
//!
//! **A sender address is easily forged.** Without a check, the permission
//! for `shop@beispiel.example` would also load the tracking pixels of anyone who
//! writes this address into the "Von". That is why the core decides per
//! message what applies — the UI only asks:
//!
//! | `Authentication-Results` of the receiving server | Allowed sender         |
//! |--------------------------------------------------|------------------------|
//! | `dkim=pass` or `dmarc=pass` for its domain       | loads at once          |
//! | present, but none of that (`fail`, `none`, foreign) | stays off, with a hint |
//! | `dmarc=fail`, even beside a `pass`               | stays off, with a hint |
//! | missing entirely                                 | loads at once          |
//!
//! The last case is a deliberate gap: some servers do not check or do not
//! write it down, and there the permission would otherwise have no effect.
//!
//! The header is read from the stored raw message. It is always there where
//! there are images to show — no extra header during sync, and existing
//! mail needs no filling in.
//!
//! Loading goes the same way as after a click (`Core::remote_image`).

use mail_parser::{HeaderName, MessageParser};

use crate::body;
use crate::core::{Core, store_error};
use crate::error::{CoreError, Result};

/// What applies to the remote images of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum RemoteContentPermission {
    /// The sender is not allowed: ask.
    NotAllowed,
    /// Allowed: load without asking.
    Allowed,
    /// Allowed, but the receiving server has not confirmed that the mail
    /// really comes from them. Images stay off; the UI says why.
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RemoteContentState {
    pub local_id: String,
    /// The address a permission would apply to, in lower case. Empty if
    /// there is no unambiguous one — then there is nothing to allow either.
    pub sender: String,
    pub permission: RemoteContentPermission,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// What applies to the remote images of these messages, in the same
    /// order. Ask again after every change to a permission.
    pub async fn remote_content_state(
        &self,
        local_ids: Vec<String>,
    ) -> Result<Vec<RemoteContentState>> {
        let store = self.store()?;
        let allowed = store.remote_content().map_err(store_error)?;
        local_ids
            .into_iter()
            .map(|local_id| {
                let raw_data = store
                    .raw_message(&local_id)
                    .map_err(store_error)?
                    .and_then(|(_, raw_data)| raw_data)
                    .unwrap_or_default();
                let (sender, real) = check_sender(&raw_data).unwrap_or_default();
                Ok(RemoteContentState {
                    permission: match (allowed.contains(&sender), real) {
                        (false, _) => RemoteContentPermission::NotAllowed,
                        (true, true) => RemoteContentPermission::Allowed,
                        (true, false) => RemoteContentPermission::Unverified,
                    },
                    local_id,
                    sender,
                })
            })
            .collect()
    }

    /// Load this sender's remote images without asking from now on.
    pub async fn set_remote_content(&self, sender: String) -> Result<()> {
        let sender = normalized_address(&sender);
        if !sender
            .split_once('@')
            .is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty())
        {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::not_a_sender_address(sender),
            });
        }
        self.store()?
            .set_remote_content(&sender)
            .map_err(store_error)
    }

    /// Ask for every mail again.
    pub async fn remove_remote_content(&self, sender: String) -> Result<()> {
        self.store()?
            .remove_remote_content(&normalized_address(&sender))
            .map_err(store_error)
    }

    /// All allowed senders, alphabetically — for the settings.
    pub async fn remote_content_permissions(&self) -> Result<Vec<String>> {
        self.store()?.remote_content().map_err(store_error)
    }
}

/// This is how an address is kept in the permission: "Shop@Beispiel.EXAMPLE" and
/// "shop@beispiel.example" are the same sender.
fn normalized_address(address: &str) -> String {
    address.trim().to_lowercase()
}

/// The sender of a message and whether the permission may apply to them.
///
/// `None` without an unambiguous sender. Two addresses in the "Von" are
/// allowed, but rare, and the server checked only one of them: then none
/// applies.
fn check_sender(raw_data: &[u8]) -> Option<(String, bool)> {
    let message = MessageParser::default().parse_headers(raw_data)?;
    let headers = message.headers();
    let mut from = headers
        .all(HeaderName::From)
        .flat_map(|header| body::addresses(header.value().as_address()));
    let (Some(sender), None) = (from.next(), from.next()) else {
        return None;
    };
    let sender = normalized_address(&sender.address);
    let (_, domain) = sender.rsplit_once('@')?;

    // Only the TOPMOST one counts: every server puts its header above the
    // ones already there. What is below came with the mail, and anyone can
    // write `dkim=pass` there. That is also why not `headers.get(…)` — that
    // returns the last one.
    let real = headers
        .all(HeaderName::AuthenticationResults)
        .next()
        .is_none_or(|header| confirmed(&String::from_utf8_lossy(header.raw_value()), domain));
    Some((sender, real))
}

/// Whether an `Authentication-Results` (RFC 8601) confirms the domain of the
/// "Von".
fn confirmed(header: &str, domain: &str) -> bool {
    let mut passed = false;
    for check in checks(header) {
        let info = |name: &str| {
            check
                .iter()
                .skip(1)
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        // The first entry is method and result. The server name before it
        // is not an entry and is dropped; Microsoft leaves it out.
        let Some((method, result)) = check.first() else {
            continue;
        };
        match (method.as_str(), result.as_str()) {
            // DMARC always checks the domain of the "Von". If it is given,
            // it must be this one too.
            ("dmarc", "pass") => {
                passed |= info("header.from").is_none_or(|from| covers(from, domain));
            }
            ("dmarc", "fail") => return false,
            // A valid signature only says WHO signed. Without the
            // comparison every forgery would get through that the forger
            // signs with their own domain.
            ("dkim", "pass") => {
                passed |= info("header.d")
                    .or_else(|| info("header.i").and_then(|who| who.rsplit('@').next()))
                    .is_some_and(|who| covers(who, domain));
            }
            _ => {}
        }
    }
    passed
}

/// Whether `checked` may speak for `domain`: the same one or one above it.
/// Not the other way round — whoever owns a subdomain is not the domain.
/// DMARC's relaxed alignment knows this direction too; the server then
/// reports it itself with `dmarc=pass`.
fn covers(checked: &str, domain: &str) -> bool {
    let checked = checked.trim_end_matches('.');
    checked == domain
        || (checked.contains('.')
            && domain
                .strip_suffix(checked)
                .is_some_and(|before| before.ends_with('.')))
}

/// Splits the header into its checks, each a sequence of `name=value`, all
/// in lower case.
///
/// Comments and quotes are parsed, not skipped over: both also contain text
/// the sender determines (their envelope address, their HELO), and a
/// `; dkim=pass` in there must have no effect.
fn checks(header: &str) -> Vec<Vec<(String, String)>> {
    let mut all = vec![vec![String::new()]];
    let mut chars = header.chars();
    let mut depth = 0_u32;
    let mut in_quotes = false;
    while let Some(one) = chars.next() {
        let words = all.last_mut().expect("never empty");
        let word = words.last_mut().expect("never empty");
        match one {
            '\\' if depth > 0 || in_quotes => {
                let next_item = chars.next();
                if depth == 0 {
                    word.extend(next_item);
                }
            }
            '"' if depth == 0 => in_quotes = !in_quotes,
            _ if in_quotes => word.push(one),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            ';' => all.push(vec![String::new()]),
            _ if one.is_whitespace() => {
                if !word.is_empty() {
                    words.push(String::new());
                }
            }
            _ => word.push(one),
        }
    }

    all.into_iter()
        .map(|words| {
            // There may be space around the equals sign: "dkim = pass".
            let mut details: Vec<String> = Vec::new();
            for word in words.into_iter().filter(|word| !word.is_empty()) {
                match details.last_mut() {
                    Some(before)
                        if (word.starts_with('=') && !before.contains('='))
                            || before.find('=') == Some(before.len() - 1) =>
                    {
                        before.push_str(&word);
                    }
                    _ => details.push(word),
                }
            }
            details
                .iter()
                .filter_map(|info| info.split_once('='))
                .map(|(name, value)| {
                    // "dkim/1=pass": the version of the method does not count.
                    let name = name.split('/').next().unwrap_or_default();
                    (name.to_lowercase(), value.to_lowercase())
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests;
