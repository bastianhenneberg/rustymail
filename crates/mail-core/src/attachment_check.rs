//! Determining which messages have an attachment (#11665) — for the paper
//! clip in the list and the "Mit Anhang" filter, without anyone opening the
//! mail.
//!
//! One path for everything: new mail, backfilled and searched mails, and
//! what was already there before this version. Whoever files messages calls
//! `detect_attachments` afterwards; each one is asked about exactly once.
//!
//! The question goes out separately from the headers: a response to
//! `BODYSTRUCTURE` that imap-proto does not understand can break off the
//! whole stream. If it were in the same request, a folder with a single
//! such mail would never get through the sync again. For the same reason an
//! error here is not an error of the sync: the paper clip is then missing
//! until next time.

use mail_proto::AccountBackend;
use mail_store::Store;

use crate::body::{self, Parsed};
use crate::core::{Core, store_error};
use crate::error::Result;

/// This many messages per question.
const BATCH: u32 = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Detected {
    /// This many messages now carry a paper clip for the first time.
    pub with_attachment: usize,
    /// Some are still pending.
    pub more: bool,
}

impl Core {
    /// Determines for the newest messages without a finding whether they
    /// have an attachment, at most `batches` × 200.
    pub(crate) async fn detect_attachments(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        path: &str,
        batches: usize,
    ) -> Detected {
        let mut detected = Detected::default();
        // What the server says nothing about stays pending and must not
        // hold up the rest.
        let mut without_reply = 0;
        for _ in 0..batches {
            let batch = self
                .detect_batch(backend, folder_id, path, &mut without_reply)
                .await;
            match batch {
                Ok(batch) => {
                    detected.with_attachment += batch.with_attachment;
                    detected.more = batch.more;
                }
                Err(error) => {
                    tracing::warn!(%folder_id, %error, "attachments not detected");
                    detected.more = false;
                }
            }
            if !detected.more {
                break;
            }
        }
        detected
    }

    async fn detect_batch(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        path: &str,
        without_reply: &mut u32,
    ) -> Result<Detected> {
        let mut with_attachment = 0;
        let pending = self
            .store()?
            .without_attachment_check(folder_id, BATCH, *without_reply)
            .map_err(store_error)?;
        let more = pending.len() == BATCH as usize;

        let mut queries = Vec::new();
        for message in pending {
            // Locked anew for each message: the list should be able to read
            // in between.
            if message.body_fetched
                && let Some(has_attachment) = from_contents(&mut *self.store()?, &message.local_id)?
            {
                with_attachment += usize::from(has_attachment);
            } else {
                queries.push(message.server_id);
            }
        }
        if !queries.is_empty() {
            let findings = backend.has_attachments(path, &queries).await?;
            *without_reply += queries.len().saturating_sub(findings.len()) as u32;
            with_attachment += self
                .store()?
                .write_attachment_checks(folder_id, &findings)
                .map_err(store_error)?;
        }
        Ok(Detected {
            with_attachment,
            more,
        })
    }
}

/// The finding from the raw message that is already here. `None`: it is
/// missing or cannot be parsed.
fn from_contents(store: &mut Store, local_id: &str) -> Result<Option<bool>> {
    let raw_data = store
        .raw_message(local_id)
        .map_err(store_error)?
        .and_then(|(_, raw_data)| raw_data);
    let Some(parsed) = raw_data.and_then(|raw| body::parse(&raw, local_id)) else {
        return Ok(None);
    };
    save(store, local_id, &parsed)?;
    Ok(Some(parsed.has_attachment))
}

/// Stores the attachments of a loaded mail. From here on its finding holds,
/// whatever the server said about the structure.
pub(crate) fn save(store: &mut Store, local_id: &str, parsed: &Parsed) -> Result<()> {
    let attachments: Vec<_> = parsed
        .attachments
        .iter()
        .map(|attachment| mail_store::AttachmentRow {
            id: attachment.id.clone(),
            filename: attachment.file_name.clone(),
            media_type: attachment.media_type.clone(),
            size: attachment.size as u32,
            content_id: attachment.content_id.clone(),
            inline: attachment.inline,
        })
        .collect();
    store
        .write_attachments(local_id, &attachments, parsed.has_attachment)
        .map_err(store_error)
}
