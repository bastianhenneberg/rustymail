//! Sending without sending twice (bug #1851).
//!
//! Sending a draft means: submit it, file it in "Gesendet", finish the
//! draft. If the app dies in the middle of that, nobody knows how far it got
//! — and a second send may deliver the mail twice.
//!
//! That is why, BEFORE submitting, the database records under which
//! Message-Id the draft goes out (`submission_message_id`). The copy in
//! "Gesendet" carries the same id. Whoever comes across such a draft again
//! — the next sync or another press of "Senden" — looks there:
//!
//! - **It is in "Gesendet":** the mail is out. The draft is finished as if
//!   nothing had happened.
//! - **It is not there:** either the app never got to submitting, or it died
//!   between submitting and filing. The two cannot be told apart. The draft
//!   stays, carries a hint, and the person decides
//!   (`resolve_draft_submission`). It is never silently sent again.
//!
//! While sending is going on in THIS process, `send_draft` holds a lock per
//! draft. A sync that comes by in the meantime leaves the attempt alone — it
//! is not an interrupted one but a running one.

use mail_proto::AccountBackend;
use mail_store::Submission;

use crate::compose;
use crate::core::{Core, folder_with_role, now_ms, store_error};
use crate::draft::{OWN, absent, as_attachments, kind_from_text, read_chain};
use crate::error::{CoreError, Result};

/// The points on the sending path where a test lets the app "die"
/// (`schedule_crash`, only with `test-support`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendStage {
    /// The attempt is recorded, nothing is submitted yet.
    Scheduled,
    /// The server has accepted the mail; "Gesendet" does not know it yet.
    Submitted,
    /// It is in "Gesendet"; the draft still exists.
    Filed,
}

#[cfg(feature = "test-support")]
static CRASH: std::sync::Mutex<Vec<(String, SendStage)>> = std::sync::Mutex::new(Vec::new());

/// Tests only: on the next send of this draft the core stops at `stage`
/// without cleaning up anything — like a crash. After that the hook no
/// longer applies.
#[cfg(feature = "test-support")]
pub fn schedule_crash(draft_id: &str, stage: SendStage) {
    CRASH
        .lock()
        .expect("crash hook")
        .push((draft_id.to_owned(), stage));
}

/// Returns `Err` when a test asks for a crash at this point. Without
/// `test-support` it does nothing.
#[allow(unused_variables)]
pub(crate) fn checkpoint(submission_id: &str, stage: SendStage) -> Result<()> {
    #[cfg(feature = "test-support")]
    {
        let mut scheduled = CRASH.lock().expect("crash hook");
        if let Some(position_in_hook) = scheduled.iter().position(|(id, entry_stage)| {
            *entry_stage == stage && submission_id.starts_with(&format!("versand.{id}."))
        }) {
            scheduled.remove(position_in_hook);
            return Err(CoreError::Store {
                reason: format!("Absturz nachgestellt: {stage:?}"),
            });
        }
    }
    Ok(())
}

/// The Message-Id of a send attempt, without angle brackets. Unique per
/// attempt; the draft is part of it so that a test finds its hook.
fn submission_id(draft_id: &str, at: i64) -> String {
    format!("versand.{draft_id}.{at}@rustymail")
}

fn lock_for(draft_id: &str) -> String {
    format!("versand:{draft_id}")
}

/// What the search in "Gesendet" found.
enum Finding {
    Sent,
    Unclear,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Sends a saved draft. Afterwards it no longer exists; if sending fails,
    /// it stays as it was. The next `sync_drafts` clears away the copy at the
    /// server.
    ///
    /// If an earlier attempt left open whether the mail is out (the app died
    /// during it), it does NOT send: if the mail is in "Gesendet", the draft
    /// is silently finished and `Ok` is returned; otherwise
    /// `CoreError::SendingUnclear` comes back, and the person decides via
    /// `resolve_draft_submission`.
    pub async fn send_draft(&self, draft_id: String) -> Result<()> {
        let lock = self.sync_lock(&lock_for(&draft_id))?;
        let Ok(_sending) = lock.try_lock() else {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::mail_being_sent().into(),
            });
        };

        self.adopt_reference(&draft_id, true).await?;
        let draft = self.draft_row(&draft_id)?;
        if let Some(sending) = &draft.submission {
            return match self.check_server(&draft.account_id, sending).await? {
                Finding::Sent => self.finish_as_sent(&draft_id).await,
                Finding::Unclear => Err(CoreError::SendingUnclear { since: sending.at }),
            };
        }

        let to = compose::read_addresses(&draft.fields.to)?;
        let cc = compose::read_addresses(&draft.fields.cc)?;
        let bcc = compose::read_addresses(&draft.fields.bcc)?;
        if to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::mail_no_recipient().into(),
            });
        }
        let attachments = as_attachments(
            self.store()?
                .draft_file_contents(&draft_id)
                .map_err(store_error)?,
        );
        compose::check_size(&attachments)?;
        let account = self.account_row(&draft.account_id)?;
        let chain = read_chain(&draft.chain_json);
        let signature = self.signature_part(&draft.account_id, draft.fields.with_signature)?;
        let (document, images) = self.document_and_images(&draft)?;

        let at = now_ms();
        let submission_id = submission_id(&draft_id, at);
        if !self
            .store()?
            .schedule_draft_submission(&draft_id, &submission_id, at)
            .map_err(store_error)?
        {
            return Err(absent(&draft_id));
        }
        checkpoint(&submission_id, SendStage::Scheduled)?;

        let submitted = self
            .submit_as(
                &account,
                &compose::Outcome {
                    from_name: account.sender_name.as_deref(),
                    from_address: &account.address,
                    to: &to,
                    cc: &cc,
                    bcc: &bcc,
                    subject: &draft.fields.subject,
                    text: &draft.fields.text,
                    reference: draft.in_reply_to.as_deref(),
                    references: &chain,
                    attachments: &attachments,
                    sent_at: at,
                    signature: signature.as_ref(),
                    document: document.as_ref(),
                    images: &images,
                },
                &submission_id,
            )
            .await;
        if let Err(error) = submitted {
            // Simulated crash: clean up nothing, as in the real case.
            #[cfg(feature = "test-support")]
            if matches!(&error, CoreError::Store { reason } if reason.starts_with("Absturz nachgestellt"))
            {
                return Err(error);
            }
            // The server refused or was not there: the person sees the
            // error and, if they want, sends again themselves.
            self.store()?
                .forget_draft_submission(&draft_id)
                .map_err(store_error)?;
            return Err(error);
        }
        checkpoint(&submission_id, SendStage::Filed)?;
        self.finish_as_sent(&draft_id).await
    }

    /// The person's answer to `CoreError::SendingUnclear`. `sent`: the mail
    /// has arrived — the draft is finished. Otherwise it becomes an ordinary
    /// draft again and can be sent.
    pub async fn resolve_draft_submission(&self, draft_id: String, sent: bool) -> Result<()> {
        let lock = self.sync_lock(&lock_for(&draft_id))?;
        let Ok(_free) = lock.try_lock() else {
            return Err(CoreError::InvalidInput {
                reason: mail_texts::mail_being_sent().into(),
            });
        };
        if sent {
            self.finish_as_sent(&draft_id).await
        } else {
            self.store()?
                .forget_draft_submission(&draft_id)
                .map_err(store_error)
        }
    }
}

impl Core {
    /// `resolve_interrupted_attempts`, and the UI learns which drafts leave
    /// the list because of it.
    pub(crate) async fn report_interrupted_attempts(&self, account_id: &str) -> Result<()> {
        let finished = self.resolve_interrupted_attempts(account_id).await?;
        if finished.is_empty() {
            return Ok(());
        }
        let folder = self.backend(account_id)?.folders().await?;
        if let Some(path) = folder_with_role(&folder, "drafts") {
            self.listener.on_event(crate::event::Event::RowsGone {
                folder_id: format!("{account_id}/{path}"),
                thread_ids: finished
                    .into_iter()
                    .map(|id| format!("{OWN}{id}"))
                    .collect(),
            });
        }
        Ok(())
    }

    /// For every sync: attempts that an earlier run of the app did not
    /// complete. If the mail is in "Gesendet", the draft is done; otherwise
    /// it stays with its hint. Returns the finished ones.
    pub(crate) async fn resolve_interrupted_attempts(
        &self,
        account_id: &str,
    ) -> Result<Vec<String>> {
        let pending = self
            .store()?
            .drafts_in_submission(account_id)
            .map_err(store_error)?;
        let mut finished = Vec::new();
        for (id, sending) in pending {
            let lock = self.sync_lock(&lock_for(&id))?;
            // Running right now: not an interrupted attempt.
            let Ok(_free) = lock.try_lock() else {
                continue;
            };
            // Check whether the attempt still stands: between the list and
            // the lock it may have completed.
            let still = self
                .store()?
                .draft(&id)
                .map_err(store_error)?
                .and_then(|row| row.submission);
            if still.as_ref() != Some(&sending) {
                continue;
            }
            if let Finding::Sent = self.check_server(account_id, &sending).await? {
                tracing::info!(draft = %id, "interrupted sending had arrived");
                self.finish_as_sent(&id).await?;
                finished.push(id);
            }
        }
        Ok(finished)
    }

    /// Is this attempt's mail in "Gesendet"? Gmail and Microsoft file it
    /// themselves, for all others the core does — in both cases under the
    /// attempt's Message-Id.
    async fn check_server(&self, account_id: &str, sending: &Submission) -> Result<Finding> {
        let backend = self.backend(account_id)?;
        let folder = backend.folders().await?;
        let Some(sent) = sent_folder(&folder) else {
            return Ok(Finding::Unclear);
        };
        let found = found_in(backend.as_ref(), &sent, &sending.message_id).await?;
        Ok(if found {
            Finding::Sent
        } else {
            Finding::Unclear
        })
    }

    async fn finish_as_sent(&self, draft_id: &str) -> Result<()> {
        // First the flag at the replied-to message, then the draft: if the
        // app dies in between, the draft is still there and the next sync
        // comes by here again. Setting it twice changes nothing.
        let draft = self
            .store()
            .and_then(|store| store.draft(draft_id).map_err(store_error));
        if let Ok(Some(draft)) = draft
            && draft.state != "beendet"
        {
            self.mark_reference(
                &draft.account_id,
                kind_from_text(&draft.kind),
                draft.reference_id.as_deref(),
                draft.in_reply_to.as_deref(),
            )
            .await;
        }

        // From here on the mail is gone. An error while cleaning up must not
        // turn this into a failed send — otherwise someone sends twice.
        // The record then stays, and the next sync finds the mail in
        // "Gesendet".
        let finished = self
            .store()
            .and_then(|mut store| store.finish_draft(draft_id, now_ms()).map_err(store_error));
        if let Err(error) = finished {
            tracing::error!(%draft_id, %error, "sent draft was left behind");
            self.listener.on_event(crate::event::Event::Failure {
                text: mail_texts::sent_draft_not_removed().into(),
            });
        }
        Ok(())
    }
}

/// Where the copy is — also at Gmail and Microsoft, which file it
/// themselves: first via SPECIAL-USE `\Sent` ("[Gmail]/Sent Mail",
/// "[Gmail]/Gesendet", "Sent Items"), then by name. NOT "[Gmail]/All Mail":
/// it would be there too, but so would every draft with the same id.
fn sent_folder(folder: &[mail_proto::Folder]) -> Option<String> {
    folder_with_role(folder, "sent")
}

/// Only a hit counts. "Not there" says nothing here: the copy may still be
/// missing although the mail is out.
async fn found_in(backend: &dyn AccountBackend, path: &str, message_id: &str) -> Result<bool> {
    Ok(matches!(
        backend.find_by_message_id(path, message_id).await?,
        mail_proto::Lookup::Found(_)
    ))
}

#[cfg(test)]
mod tests {
    use super::sent_folder;

    fn folder(path: &str, role: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: role.map(str::to_owned),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn at_gmail_sent_mail_is_searched_not_all_mail() {
        // This is how Gmail lists them (in English); an own label "Sent"
        // without a role must not win.
        let list = [
            folder("INBOX", None),
            folder("Sent", None),
            folder("[Gmail]/All Mail", Some("all")),
            folder("[Gmail]/Drafts", Some("drafts")),
            folder("[Gmail]/Sent Mail", Some("sent")),
        ];
        assert_eq!(sent_folder(&list).as_deref(), Some("[Gmail]/Sent Mail"));
        // Set to German.
        let list = [
            folder("INBOX", None),
            folder("[Gmail]/Alle Nachrichten", Some("all")),
            folder("[Gmail]/Gesendet", Some("sent")),
        ];
        assert_eq!(sent_folder(&list).as_deref(), Some("[Gmail]/Gesendet"));
    }

    #[test]
    fn at_outlook_sent_items_is_searched() {
        let list = [
            folder("INBOX", None),
            folder("Archive", Some("archive")),
            folder("Sent Items", Some("sent")),
        ];
        assert_eq!(sent_folder(&list).as_deref(), Some("Sent Items"));
        // An Exchange without SPECIAL-USE, in German.
        let list = [
            folder("INBOX", None),
            folder("Entwürfe", None),
            folder("Gesendete Elemente", None),
        ];
        assert_eq!(sent_folder(&list).as_deref(), Some("Gesendete Elemente"));
    }

    #[test]
    fn without_a_sent_folder_it_stays_unclear() {
        let list = [folder("INBOX", None), folder("Drafts", None)];
        assert_eq!(sent_folder(&list), None);
    }
}
