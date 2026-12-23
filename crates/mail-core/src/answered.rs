//! "Answered": which threads of the list already have an own reply (#11834).
//!
//! **Setting.** Once a reply is really out, the message it replies to gets
//! `\Answered` (JMAP `$answered`), a forwarded one `$Forwarded` — here at once
//! and at the server through the same queue as "seen". That way every device
//! and every other mail program knows. Nothing is set before: a reply that is
//! only written, refused or of unclear fate has answered nobody.
//!
//! **Showing.** Not every program sets the flag. That is why a thread also
//! counts as answered when an own message follows the last one from somebody
//! else. "Forwarded" is set for other programs and not shown.

use mail_store::ThreadMessage;

use crate::compose::ComposeKind;
use crate::core::{Core, parse, store_error};
use crate::error::Result;
use crate::event::Event;

/// This is how the flags are stored in `messages.flags` and in the queue
/// (`sync::flag_as_text`). Never rename.
pub(crate) const ANSWERED: &str = "beantwortet";
pub(crate) const FORWARDED: &str = "weitergeleitet";
const DRAFT: &str = "entwurf";

impl Core {
    /// After a successful sending: flags the message it refers to. An error
    /// here must not turn the sending into a failure, so it is only logged.
    ///
    /// `in_reply_to` is the way to the message when `reference_local_id` does
    /// not lead there: the draft came from another device, or the message was
    /// moved while the reply was being written.
    pub(crate) async fn mark_reference(
        &self,
        account_id: &str,
        kind: ComposeKind,
        reference_local_id: Option<&str>,
        in_reply_to: Option<&str>,
    ) {
        let flag = match kind {
            ComposeKind::Reply | ComposeKind::ReplyAll => ANSWERED,
            ComposeKind::Forward => FORWARDED,
            ComposeKind::New => return,
        };
        let message_id = in_reply_to.map(mail_sync::threading::clean_id);
        let found = self.store().and_then(|store| {
            store
                .locate_reference(account_id, reference_local_id, message_id.as_deref())
                .map_err(store_error)
        });
        let places = match found {
            Ok(places) => places,
            Err(error) => {
                tracing::warn!(%error, flag, "referenced message not readable");
                return;
            }
        };
        if places.is_empty() {
            tracing::debug!(flag, "referenced message is not here");
        }
        for place in places {
            let only = [place.local_id];
            if let Err(error) = self
                .set_flag(&place.folder_id, &place.thread_key, Some(&only), flag, true)
                .await
            {
                tracing::warn!(%error, flag, "referenced message not flagged");
                continue;
            }
            // The phones return from the compose form to a list that was read
            // before the sending.
            if flag == ANSWERED {
                self.listener.on_event(Event::SyncFinished {
                    account_id: account_id.to_owned(),
                    folder_id: place.folder_id,
                    new_ones: 0,
                    changed: true,
                });
            }
        }
    }

    /// Whether the row of this thread shows "answered". Looks at the messages
    /// that the reading view shows: those of the folder and the own ones from
    /// "Gesendet".
    pub(crate) fn is_answered(&self, folder_id: &str, thread_id: &str) -> Result<bool> {
        let (account_id, _) = parse(folder_id)?;
        let sent = self.new_mail_ledger.sent(&account_id);
        let store = self.store()?;
        let own_address = store
            .account(&account_id)
            .map_err(store_error)?
            .map(|account| account.address)
            .unwrap_or_default();
        let messages = store
            .thread_messages(folder_id, sent.as_deref(), thread_id)
            .map_err(store_error)?;
        Ok(answered(&messages, sent.as_deref(), &own_address))
    }
}

fn answered(messages: &[ThreadMessage], sent: Option<&str>, own_address: &str) -> bool {
    // What lies in "Gesendet" is one's own under any alias.
    let is_own = |message: &ThreadMessage| {
        sent == Some(message.folder_id.as_str())
            || message
                .from_address
                .trim()
                .eq_ignore_ascii_case(own_address.trim())
    };
    let Some(last) = messages
        .iter()
        .filter(|message| !is_own(message))
        .max_by_key(|message| message.sent_at)
    else {
        return false;
    };
    has_flag(last, ANSWERED)
        || messages.iter().any(|message| {
            is_own(message)
                && message.sent_at > last.sent_at
                // Passed on is not replied, and written is not sent.
                && !crate::thread::is_forward(&message.subject)
                && !has_flag(message, DRAFT)
        })
}

fn has_flag(message: &ThreadMessage, flag: &str) -> bool {
    message.flags.split(',').any(|word| word == flag)
}

#[cfg(test)]
#[path = "answered_tests.rs"]
mod tests;
