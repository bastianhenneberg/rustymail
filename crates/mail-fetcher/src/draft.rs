//! Save an approved reply as a draft at the server — exactly once.
//!
//! An agent suggests a reply, a person approves it, and it should be in the
//! "Drafts" folder, where every device finds it. Nothing is sent here.
//!
//! Try once, find it again by its name, **never retry**. Better a reply is
//! missing than there twice. That is why the action is in the Message-ID:
//! after a crash, [`presence`] tells whether the draft still arrived.
//!
//! [`Reply::build`] only writes text. Whoever wants more builds it themselves
//! and saves it with [`save`], under the name from [`message_id`].

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as HeaderAddress;
use mail_proto::reference::{clean_id, is_reply};
use mail_proto::role::folder_with_role;
use mail_proto::{AccountBackend, Address, Flag, Lookup, ProtocolError};

use crate::error::{Error, Result};

/// This many of the newest drafts are looked through if the server's search
/// gives no reliable no.
const CHECK_NEWEST: u32 = 200;

/// What is certain about a draft in "Drafts".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// It is there: the server found it, or it is among the newest headers.
    Present,
    /// It is surely not there: the whole folder was asked, or there is no
    /// "Drafts" folder.
    Absent,
    /// Not found, but not everything was asked: the server's search says
    /// nothing reliable, and the folder is larger than what was looked
    /// through.
    Unclear,
}

/// What is to be saved. The caller stored recipient and reference when it
/// handed the mail over: the person approved exactly this recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply<'a> {
    /// The id of the action. The Message-ID is made from it.
    pub action_id: &'a str,
    pub from_name: Option<&'a str>,
    pub from_address: &'a str,
    pub to: &'a [Address],
    /// The subject of the mail replied to. "Re:" goes in front.
    pub subject: &'a str,
    /// The text without signature.
    pub text: &'a str,
    /// A signature as text, with or without "-- " in front.
    pub signature: Option<&'a str>,
    /// The Message-ID of the mail replied to.
    pub in_reply_to: Option<&'a str>,
    /// Its `References`.
    pub references: &'a [String],
    /// Unix milliseconds.
    pub date: i64,
}

/// A finished message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The same as in `raw`, without angle brackets.
    pub message_id: String,
    pub raw: Vec<u8>,
    /// Unix milliseconds.
    pub date: i64,
}

/// How saving went. An `Err` next to it always means: surely nothing
/// happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    /// Something went wrong while saving, and the draft cannot be found. Or
    /// already before, it could not be checked reliably whether it is there
    /// from an earlier attempt. It may be there all the same. A person checks;
    /// saving it once more is not allowed.
    Unclear {
        reason: String,
    },
}

impl Reply<'_> {
    /// Whether a draft can be made from it, and what its name is.
    pub fn validate(&self) -> Result<String> {
        let message_id = message_id(self.action_id)?;
        let invalid = |reason: String| Err(Error::InvalidInput { reason });
        if self.to.is_empty() {
            return invalid("Die Antwort hat keinen Empfänger.".into());
        }
        if let Some(bad) = self.to.iter().find(|to| !is_valid_address(&to.address)) {
            return invalid(format!(
                "„{}“ ist keine E-Mail-Adresse.",
                single_line(&bad.address)
            ));
        }
        if self.text.trim().is_empty() {
            return invalid("Die Antwort hat keinen Text.".into());
        }
        Ok(message_id)
    }

    /// The message as plain text.
    pub fn build(&self) -> Result<Draft> {
        let message_id = self.validate()?;
        let mut text = clean_text(self.text);
        if let Some(block) = self.signature.and_then(signature_block) {
            text = format!("{text}\n\n{block}");
        }
        let in_reply_to = self.in_reply_to.and_then(clean_reference);
        let mut references: Vec<String> = self
            .references
            .iter()
            .filter_map(|id| clean_reference(id))
            .collect();
        if let Some(in_reply_to) = &in_reply_to
            && !references.contains(in_reply_to)
        {
            references.push(in_reply_to.clone());
        }

        // Without a name only the address — not `"post@x.example" <post@x.example>`.
        let from_name = self
            .from_name
            .map(single_line)
            .filter(|name| !name.is_empty());
        let to = self
            .to
            .iter()
            .map(|to| HeaderAddress::new_address(to.name.as_deref().map(single_line), &*to.address))
            .collect();
        let mut builder = MessageBuilder::new()
            .from(HeaderAddress::new_address(from_name, self.from_address))
            .subject(reply_subject(self.subject))
            .message_id(message_id.clone())
            .date(self.date / 1000)
            .text_body(text)
            .to(HeaderAddress::new_list(to));
        if let Some(in_reply_to) = in_reply_to {
            builder = builder.in_reply_to(in_reply_to);
        }
        if !references.is_empty() {
            builder = builder.references(references);
        }
        let raw = builder.write_to_vec().map_err(|error| Error::Unexpected {
            reason: format!("Der Entwurf lässt sich nicht schreiben: {error}"),
        })?;
        Ok(Draft {
            message_id,
            raw,
            date: self.date,
        })
    }
}

/// Saves the draft in "Drafts". If it is already there under this name,
/// nothing happens, and the answer is `Saved`.
///
/// To be called once per action, never twice at the same time. Whoever does
/// not know how an earlier call went asks [`presence`]: a second call would
/// save anew a draft that someone has sent or deleted in the meantime.
pub async fn save(backend: &dyn AccountBackend, draft: &Draft) -> Result<SaveOutcome> {
    let path = match folder_with_role(&backend.folders().await?, "drafts") {
        Some(path) => path,
        None => backend.create_drafts_folder().await?,
    };
    save_in(backend, &path, draft).await
}

/// Is the draft `message_id` in "Drafts"? For cleaning up after a crash:
/// [`Presence::Present`] means done. [`Presence::Absent`] only means that it
/// is not there now — it may also have been changed, sent or deleted
/// already. [`Presence::Unclear`] means it could not be checked reliably.
pub async fn presence(backend: &dyn AccountBackend, message_id: &str) -> Result<Presence> {
    match folder_with_role(&backend.folders().await?, "drafts") {
        Some(path) => Ok(presence_in(backend, &path, message_id).await?),
        None => Ok(Presence::Absent),
    }
}

async fn save_in(backend: &dyn AccountBackend, path: &str, draft: &Draft) -> Result<SaveOutcome> {
    let message_id = &draft.message_id;
    match presence_in(backend, path, message_id).await? {
        Presence::Present => return Ok(SaveOutcome::Saved),
        Presence::Absent => {}
        // It may already be there from an earlier attempt, behind what the
        // server let us search. Saving a second time might mean twice.
        Presence::Unclear => {
            tracing::warn!(%message_id, "cannot check reliably whether the reply is already there");
            return Ok(SaveOutcome::Unclear {
                reason: "Im Ordner „Entwürfe“ lässt sich nicht sicher nachsehen, ob die \
                        Antwort schon liegt."
                    .to_owned(),
            });
        }
    }
    let error = match backend
        .append(path, &draft.raw, draft.date, &[Flag::Draft, Flag::Seen])
        .await
    {
        Ok(()) => return Ok(SaveOutcome::Saved),
        // Without a login the command never reached the server.
        Err(error @ ProtocolError::LoginRejected(_)) => return Err(error.into()),
        Err(error) => error,
    };
    // The connection may have broken after the server already had the
    // message.
    match presence_in(backend, path, message_id).await {
        Ok(Presence::Present) => Ok(SaveOutcome::Saved),
        Ok(Presence::Absent | Presence::Unclear) | Err(_) => {
            tracing::warn!(%message_id, %error, "unclear whether the reply is saved");
            Ok(SaveOutcome::Unclear {
                reason: error.to_string(),
            })
        }
    }
}

/// First the server's search. If it can only say "unclear", the newest
/// headers: if the folder has no more, the no is certain.
async fn presence_in(
    backend: &dyn AccountBackend,
    path: &str,
    message_id: &str,
) -> mail_proto::Result<Presence> {
    match backend.find_by_message_id(path, message_id).await? {
        Lookup::Found(_) => return Ok(Presence::Present),
        Lookup::Absent => return Ok(Presence::Absent),
        Lookup::Unclear => {}
    }
    let page = backend.headers(path, None, CHECK_NEWEST).await?;
    Ok(
        if page
            .headers
            .iter()
            .any(|header| header.message_id.as_deref() == Some(message_id))
        {
            Presence::Present
        } else if page.next_cursor.is_none() {
            Presence::Absent
        } else {
            Presence::Unclear
        },
    )
}

/// Without angle brackets. An id with other characters is rejected instead
/// of cleaned: two actions could otherwise get the same name.
///
/// The name is fixed. Another one would not find, after a change of service,
/// what the previous one saved.
pub fn message_id(action_id: &str) -> Result<String> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    if action_id.is_empty() || action_id.len() > 128 || !action_id.bytes().all(allowed) {
        return Err(Error::InvalidInput {
            reason: format!("„{action_id}“ taugt nicht als Id einer Aktion."),
        });
    }
    Ok(format!("nanohive-{action_id}@rustymail"))
}

/// With "Re:" in front if the subject does not carry one yet.
pub fn reply_subject(subject: &str) -> String {
    let subject = single_line(subject);
    if subject.is_empty() {
        "Re:".to_owned()
    } else if is_reply(&subject) {
        subject
    } else {
        format!("Re: {subject}")
    }
}

pub fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

/// Subject and recipient come from a foreign mail. A line break in them would
/// be a header line of its own in the new one.
pub fn single_line(text: &str) -> String {
    text.replace(char::is_control, " ").trim().to_owned()
}

/// Like [`single_line`], for Message-IDs: what is not one is dropped.
pub fn clean_reference(id: &str) -> Option<String> {
    let id = clean_id(id);
    (!id.is_empty()
        && id
            .chars()
            .all(|c| !c.is_whitespace() && !c.is_control() && !matches!(c, '<' | '>')))
    .then_some(id)
}

fn is_valid_address(address: &str) -> bool {
    address
        .split_once('@')
        .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty())
        && !address
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';'))
}

/// The signature with its separator. "-- " with a trailing space is the mark
/// (RFC 3676 §4.3) by which other programs recognise it and leave it out when
/// replying. Whoever already typed it in does not get it twice.
pub fn signature_block(signature: &str) -> Option<String> {
    let text = signature.trim_matches(['\n', '\r']).trim_end();
    let text = match text.split_once('\n') {
        Some((first, rest)) if first.trim_end() == "--" => rest,
        None if text == "--" => "",
        _ => text,
    };
    (!text.trim().is_empty()).then(|| format!("-- \n{text}"))
}

#[cfg(test)]
#[path = "draft_tests.rs"]
pub(crate) mod tests;
