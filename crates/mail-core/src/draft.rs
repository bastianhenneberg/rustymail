//! Drafts: whoever writes loses nothing.
//!
//! The authoritative version is in this device's database. `save_draft`
//! writes it at once and without network — after every pause in typing, on
//! closing. At the server there is a copy in the "Entwürfe" folder, so that
//! other devices and programs see it; `sync_drafts` transfers it, and every
//! sync catches up on what was left behind.
//!
//! **Replacing means: first put in the new version, then delete the old
//! one.** IMAP cannot change a message. If it breaks off in between, there
//! are briefly two — in the other order there would be none.
//!
//! **Only what is provably the own copy is deleted:** via UID and
//! UIDVALIDITY or via a Message-Id that this device assigned to exactly this
//! version.
//!
//! What a draft needs from the replied-to mail (reference, chain, forwarded
//! attachments) it adopts on the first save. Whoever continues writing a
//! week later may long since have archived the original — and with that it
//! has a different id.

use mail_parser::MessageParser;
use mail_proto::{AccountBackend, Flag, Location, ProtocolError};
use mail_store::{
    DraftCopy, DraftFields, DraftFileContent, DraftHeader, DraftImage, DraftRow, Saved,
};

use crate::body;
use crate::compose::{self, Attachment, ComposeKind, DraftFile};
use crate::compose_document::{self, ComposeDocument, ComposeImage};
use crate::core::{Core, folder_with_role, now_ms, parse, split_id, store_error};
use crate::error::{CoreError, Result};
use crate::info::{Address, AttachmentInfo, ThreadSummary};
use crate::sender_avatar::SenderAvatar;

/// This is how an own draft appears in the list (`ThreadSummary::thread_id`).
/// Message and thread ids never begin like this.
pub(crate) const OWN: &str = "entwurf:";

/// The preview of a draft whose sending broke off.
pub fn sending_unclear() -> &'static str {
    mail_texts::sending_unclear_preview()
}

/// This long the empty row of a sent or discarded draft stays (see
/// `006_entwuerfe.sql`).
pub(crate) const TOMBSTONE_KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// From this much attachment on, the transfer gets a connection of its own.
/// On the remembered one, with IMAP every opening of a mail would otherwise
/// queue up behind it.
const OWN_CONNECTION_FROM: u64 = 1024 * 1024;

/// What is in the compose form, without the attachments. The recipient
/// fields come as text, just as they stand — a draft may be half finished.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DraftContent {
    pub account_id: String,
    pub kind: ComposeKind,
    pub reference_local_id: Option<String>,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The account's HTML signature goes along. It is not in `text`, but is
    /// inserted above the quote when building. Preset from
    /// `ComposeTemplate::html_signature`; the form can switch it off per mail.
    /// With a plain-text signature `false` — that one is in the text.
    pub with_signature: bool,
    /// Written formatted: the document. Then it applies and not `text`
    /// (which the UI may still pass along, for example for the check for own
    /// content). `None` means "Nur Text" — the mail goes out as
    /// `text/plain`.
    pub document: Option<ComposeDocument>,
}

/// A draft to continue writing.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Draft {
    pub id: String,
    /// The next save must pass a higher number.
    pub state: i64,
    pub content: DraftContent,
    pub attachments: Vec<AttachmentInfo>,
    /// The images in the text of the document, for painting.
    pub images: Vec<ComposeImage>,
    /// It came with formatting that is lost here. Since the formatted editor
    /// exists (#11452) it is kept — what the editor cannot do is there as a
    /// preserved block. Stays in the contract for the UIs and is `false`.
    pub loses_formatting: bool,
    /// An earlier sending broke off (the app died during it), and whether the
    /// mail is out is not certain: time of the attempt. The UI asks the
    /// person and calls `resolve_draft_submission`.
    pub sending_unclear_since: Option<i64>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Sets an account's signature (plain text). Empty or `None`: none.
    pub async fn set_signature(&self, account_id: String, signature: Option<String>) -> Result<()> {
        let signature = signature
            .map(|text| text.replace("\r\n", "\n").trim_end().to_owned())
            .filter(|text| !text.trim().is_empty());
        let present = self
            .store()?
            .write_signature(&account_id, signature.as_deref())
            .map_err(store_error)?;
        if !present {
            return Err(CoreError::NotFound {
                what: mail_texts::what_account(&account_id),
            });
        }
        Ok(())
    }

    /// Saves the draft on this device. Without network.
    ///
    /// The UI counts `state` up on every call: if two saves overtake each
    /// other, the higher number applies. If the draft is already sent or
    /// discarded, nothing happens. Returns its attachments — the first time
    /// for a forward these are the original's.
    pub async fn save_draft(
        &self,
        draft_id: String,
        state: i64,
        content: DraftContent,
    ) -> Result<Vec<AttachmentInfo>> {
        let saved = self
            .store()?
            .write_draft(
                &DraftHeader {
                    id: &draft_id,
                    account_id: &content.account_id,
                    kind: kind_as_text(content.kind),
                    reference_id: content
                        .reference_local_id
                        .as_deref()
                        .filter(|_| content.kind != ComposeKind::New),
                },
                &DraftFields {
                    to: content.to,
                    cc: content.cc,
                    bcc: content.bcc,
                    subject: content.subject,
                    text: match &content.document {
                        Some(document) => document.as_text(),
                        None => content.text,
                    },
                    with_signature: content.with_signature,
                    html: content
                        .document
                        .as_ref()
                        .map(compose_document::as_html_body),
                },
                state,
                now_ms(),
            )
            .map_err(store_error)?;
        // The text is safe. If the original is missing, the reference stays
        // open; at the latest when sending it is asked for again. Here
        // without network: the UI waits for this call when closing.
        if saved == Saved::New
            && let Err(error) = self.adopt_reference(&draft_id, false).await
        {
            tracing::warn!(%draft_id, %error, "draft reference not adopted");
        }
        self.draft_attachments(&draft_id)
    }

    /// Attaches files to a saved draft and returns all attachments. Over the
    /// limit nothing is attached.
    pub async fn attach_to_draft(
        &self,
        draft_id: String,
        files: Vec<DraftFile>,
    ) -> Result<Vec<AttachmentInfo>> {
        let mut attachments = compose::attachments_from_files(files);
        let new_ones = attachments.len();
        let mut store = self.store()?;
        attachments.extend(as_attachments(
            store.draft_file_contents(&draft_id).map_err(store_error)?,
        ));
        compose::check_size(&attachments)?;
        attachments.truncate(new_ones);
        let present = store
            .add_draft_files(&draft_id, &as_files(attachments), now_ms())
            .map_err(store_error)?;
        drop(store);
        if !present {
            return Err(absent(&draft_id));
        }
        self.draft_attachments(&draft_id)
    }

    /// Stores images for the text of a saved draft — before saving the
    /// document that points to them. An image that already exists under its
    /// content ID stays. When sending, only what the document then points to
    /// goes along.
    pub async fn save_draft_images(
        &self,
        draft_id: String,
        images: Vec<ComposeImage>,
    ) -> Result<()> {
        let rows: Vec<DraftImage> = images
            .into_iter()
            .map(|image| DraftImage {
                content_id: image.content_id,
                filename: crate::attachment::safe_file_name(&image.file_name),
                media_type: image.media_type,
                content: image.content,
            })
            .collect();
        let present = self
            .store()?
            .add_draft_images(&draft_id, &rows)
            .map_err(store_error)?;
        if !present {
            return Err(absent(&draft_id));
        }
        Ok(())
    }

    pub async fn remove_draft_attachment(
        &self,
        draft_id: String,
        attachment_id: String,
    ) -> Result<Vec<AttachmentInfo>> {
        self.store()?
            .remove_draft_file(&draft_id, &attachment_id, now_ms())
            .map_err(store_error)?;
        self.draft_attachments(&draft_id)
    }

    /// The list for the "Entwürfe" folder, newest first. Without network.
    ///
    /// One row per draft and not per thread: two replies to the same mail
    /// are two drafts. `thread_id` here is the key for `open_draft`,
    /// `participants` are the recipients. Drafts that are not at the server
    /// yet are included.
    pub async fn drafts(&self, folder_id: String) -> Result<Vec<ThreadSummary>> {
        let (account_id, _path) = parse(&folder_id)?;
        let store = self.store()?;
        let own = store
            .account(&account_id)
            .map_err(store_error)?
            .map(|account| account.address)
            .unwrap_or_default();
        let image = |to: &[Address]| SenderAvatar::for_recipients(to, &own);
        let row =
            |key, subject: String, participants, at, has_attachment, preview, sender_avatar| {
                ThreadSummary {
                    thread_id: key,
                    subject: if subject.trim().is_empty() {
                        mail_texts::no_subject().to_owned()
                    } else {
                        subject
                    },
                    participants,
                    preview,
                    last_message_at: at,
                    count: 1,
                    unread: false,
                    flagged: false,
                    answered: false,
                    has_attachment,
                    snoozed_until: None,
                    sender_avatar,
                }
            };
        let mut rows: Vec<ThreadSummary> = store
            .pending_drafts(&account_id)
            .map_err(store_error)?
            .into_iter()
            .map(|draft| {
                row(
                    format!("{OWN}{}", draft.id),
                    draft.fields.subject,
                    vec![recipients_short(&draft.fields.to)],
                    draft.changed_at,
                    draft.has_attachment,
                    if draft.submission.is_some() {
                        sending_unclear().to_owned()
                    } else {
                        String::new()
                    },
                    image(&compose::valid_addresses(&draft.fields.to)),
                )
            })
            .collect();
        for foreign in store.server_drafts(&folder_id).map_err(store_error)? {
            // The recipients are only in the raw message. Until it is fetched
            // the row stays without — the sender is oneself.
            let to = store
                .raw_message(&foreign.local_id)
                .map_err(store_error)?
                .and_then(|(_, raw)| raw)
                .and_then(|raw| compose::participants(&raw))
                .map(|(_, to, _)| to);
            rows.push(row(
                foreign.local_id,
                foreign.subject,
                to.iter()
                    .map(|to| recipients_short(&compose::addresses_as_field(to)))
                    .collect(),
                foreign.sent_at,
                foreign.has_attachment,
                String::new(),
                image(to.as_deref().unwrap_or_default()),
            ));
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.last_message_at));
        Ok(rows)
    }

    /// Opens a draft to continue writing.
    ///
    /// `key` is the `thread_id` from `drafts` — or that of a search hit in
    /// this folder. One from another device becomes an own draft in the
    /// process; at the server that changes nothing as long as nobody changes
    /// anything.
    pub async fn open_draft(&self, folder_id: String, key: String) -> Result<Draft> {
        if let Some(id) = key.strip_prefix(OWN) {
            return self.draft_info(id, false);
        }
        let (account_id, path) = parse(&folder_id)?;
        let local_id = {
            let store = self.store()?;
            if store.raw_message(&key).map_err(store_error)?.is_some() {
                key
            } else {
                store
                    .messages_in_thread(&folder_id, &key)
                    .map_err(store_error)?
                    .pop()
                    .map(|message| message.id)
                    .ok_or_else(|| absent(&key))?
            }
        };
        let (message_folder, server_id) = split_id(&local_id)?;
        if message_folder != folder_id {
            return Err(absent(&local_id));
        }
        let own = self
            .store()?
            .draft_for_copy(&folder_id, &server_id)
            .map_err(store_error)?;
        if let Some(id) = own {
            return self.draft_info(&id, false);
        }

        let missing = self
            .store()?
            .raw_message(&local_id)
            .map_err(store_error)?
            .is_none_or(|(_, raw)| raw.is_none());
        if missing {
            let backend = self.backend(&account_id)?;
            self.fetch_body(
                backend.as_ref(),
                &path,
                vec![(local_id.clone(), server_id.clone())],
            )
            .await?;
        }
        let raw = self.read_raw_message(&account_id, &local_id).await?;
        let read = read_draft(&raw).ok_or_else(|| CoreError::Store {
            reason: mail_texts::reason_draft_unparsable(local_id),
        })?;

        let id = uuid::Uuid::new_v4().to_string();
        let mut store = self.store()?;
        // A second click while the text was still on its way.
        let existing = store
            .draft_for_copy(&folder_id, &server_id)
            .map_err(store_error)?;
        let id = match existing {
            Some(existing) => existing,
            None => {
                store
                    .adopt_draft(
                        &DraftHeader {
                            id: &id,
                            account_id: &account_id,
                            kind: kind_as_text(read.kind),
                            reference_id: None,
                        },
                        &read.fields,
                        read.reply_to_id.as_deref(),
                        &write_chain(&read.chain),
                        &as_files(read.attachments),
                        &read.images,
                        &folder_id,
                        &server_id,
                        read.sent_at,
                    )
                    .map_err(store_error)?;
                id
            }
        };
        drop(store);
        self.draft_info(&id, false)
    }

    /// Discards a draft, even one never saved. Here it is gone at once, at
    /// the server after the next `sync_drafts`.
    pub async fn discard_draft(&self, draft_id: String) -> Result<()> {
        self.store()?
            .finish_draft(&draft_id, now_ms())
            .map_err(store_error)
    }

    /// Brings an account's drafts to the server: store new versions, delete
    /// outdated ones. Every `sync` does this too; to be called separately
    /// after a longer pause in writing, on closing, after sending and after
    /// discarding.
    pub async fn sync_drafts(&self, account_id: String) -> Result<()> {
        self.upload_drafts(&account_id, true).await
    }
}

/// Not exported: the phones ask before they discard and have no way back.
impl Core {
    /// Deletes rows of the "Entwürfe" folder, here and at the server, with a
    /// way back ([`Self::restore_drafts`]). `keys` are the `thread_id`s from
    /// `drafts`; the result has one entry per key, the id of the draft. One
    /// that fails does not stop the others.
    ///
    /// Not `move_threads`: a row here is a draft, not a thread, and one that
    /// only exists on this device has no message that could be moved. One from
    /// another program is taken over first, as when opening it.
    pub async fn discard_drafts(
        &self,
        folder_id: String,
        keys: Vec<String>,
    ) -> Vec<Result<String>> {
        let mut results = Vec::with_capacity(keys.len());
        for key in keys {
            results.push(self.set_draft_aside(&folder_id, key).await);
        }
        if results.iter().any(Result::is_ok) {
            self.drafts_to_server(&folder_id).await;
        }
        results
    }

    async fn set_draft_aside(&self, folder_id: &str, key: String) -> Result<String> {
        let id = match key.strip_prefix(OWN) {
            Some(id) => id.to_owned(),
            None => self.open_draft(folder_id.to_owned(), key).await?.id,
        };
        if self.store()?.set_draft_aside(&id).map_err(store_error)? {
            Ok(id)
        } else {
            Err(absent(&id))
        }
    }

    /// Brings back what [`Self::discard_drafts`] deleted. The server gets a
    /// new copy.
    pub async fn restore_drafts(&self, folder_id: String, draft_ids: Vec<String>) -> Result<()> {
        let mut outcome = Ok(());
        for id in draft_ids {
            if !self.store()?.bring_draft_back(&id).map_err(store_error)? {
                outcome = outcome.and(Err(absent(&id)));
            }
        }
        self.drafts_to_server(&folder_id).await;
        outcome
    }

    /// Right away if possible. If it fails, that is no error: here everything
    /// is right, and the next sync takes it along.
    async fn drafts_to_server(&self, folder_id: &str) {
        let sent = match parse(folder_id) {
            Ok((account_id, _)) => self.upload_drafts(&account_id, true).await,
            Err(error) => Err(error),
        };
        if let Err(error) = sent {
            tracing::debug!(%error, "drafts not at the server yet");
        }
    }

    /// `wait: false` gives up if a transfer is already running: a sync
    /// should not wait behind 25 MB of attachment.
    pub(crate) async fn upload_drafts(&self, account_id: &str, wait: bool) -> Result<()> {
        let lock = self.sync_lock(&format!("{OWN}{account_id}"))?;
        let _locked = if wait {
            lock.lock().await
        } else {
            match lock.try_lock() {
                Ok(locked) => locked,
                Err(_) => return Ok(()),
            }
        };
        let mut first_error = None;
        if let Err(error) = self.report_interrupted_attempts(account_id).await {
            tracing::warn!(%error, "interrupted send attempts not checked");
            first_error = Some(error);
        }
        let to_upload = self
            .store()?
            .drafts_to_upload(account_id)
            .map_err(store_error)?;

        if !to_upload.is_empty() {
            let backend = self.backend(account_id)?;
            let folder = backend.folders().await?;
            let path = match folder_with_role(&folder, "drafts") {
                Some(path) => path,
                None => {
                    let path = backend.create_drafts_folder().await?;
                    tracing::info!(%path, "drafts folder created");
                    path
                }
            };
            for id in to_upload {
                if let Err(error) = self
                    .upload_draft(backend.as_ref(), account_id, &path, &id)
                    .await
                {
                    tracing::warn!(draft = %id, %error, "draft not stored");
                    first_error.get_or_insert(error);
                }
            }
        }

        // Read only here: the upload has just superseded some.
        let superseded = self
            .store()?
            .outdated_draft_copies(account_id)
            .map_err(store_error)?;
        if !superseded.is_empty() {
            let backend = self.backend(account_id)?;
            for cc in superseded {
                let (_account, path) = parse(&cc.folder_id)?;
                let deleted = delete_copy(backend.as_ref(), &path, &cc).await;
                let mut store = self.store()?;
                match deleted {
                    Ok(()) => store.draft_copy_gone(cc.id).map_err(store_error)?,
                    Err(error) => {
                        tracing::warn!(cc = cc.id, %error, "old version not deleted");
                        // Without a connection it is not a failed attempt:
                        // whoever is offline for a day should keep no
                        // leftovers afterwards.
                        if !matches!(error, ProtocolError::Unreachable(_)) {
                            store.draft_copy_failed(cc.id).map_err(store_error)?;
                        }
                        first_error.get_or_insert(error.into());
                    }
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    async fn upload_draft(
        &self,
        saved_backend: &dyn AccountBackend,
        account_id: &str,
        path: &str,
        id: &str,
    ) -> Result<()> {
        if let Err(error) = self.adopt_reference(id, true).await {
            tracing::debug!(draft = id, %error, "reference still pending");
        }
        // Row and files under ONE lock: they belong to the same version,
        // and its number is then remembered as uploaded.
        let (draft, attachments) = {
            let store = self.store()?;
            let Some(draft) = store
                .draft(id)
                .map_err(store_error)?
                .filter(|draft| draft.state == "offen")
            else {
                return Ok(());
            };
            let files = store.draft_file_contents(id).map_err(store_error)?;
            (draft, as_attachments(files))
        };
        let account = self.account_row(account_id)?;
        let signature = self.signature_part(account_id, draft.fields.with_signature)?;
        let (document, images) = self.document_and_images(&draft)?;
        let now = now_ms();
        let message_id = format!("entwurf.{id}.{}@rustymail", uuid::Uuid::new_v4().simple());
        let chain = read_chain(&draft.chain_json);
        let raw = compose::build_with_id(
            &compose::Outcome {
                from_name: account.sender_name.as_deref(),
                from_address: &account.address,
                to: &compose::valid_addresses(&draft.fields.to),
                cc: &compose::valid_addresses(&draft.fields.cc),
                bcc: &compose::valid_addresses(&draft.fields.bcc),
                subject: &draft.fields.subject,
                text: &draft.fields.text,
                reference: draft.in_reply_to.as_deref(),
                references: &chain,
                attachments: &attachments,
                sent_at: draft.changed_at,
                // The same form as when sending: whoever opens the draft in
                // another program sees the signature with its logo.
                signature: signature.as_ref(),
                document: document.as_ref(),
                images: &images,
            },
            // The bcc belongs in the draft: it goes to nobody, and without
            // it the bcc would be missing on the other device.
            true,
            &message_id,
        );

        let own;
        let large = attachments
            .iter()
            .map(|b| b.content.len() as u64)
            .sum::<u64>();
        let backend = if large >= OWN_CONNECTION_FROM {
            own = self.new_backend(account_id)?;
            own.as_ref()
        } else {
            saved_backend
        };
        let cc = self
            .store()?
            .schedule_draft_copy(id, &format!("{account_id}/{path}"), &message_id)
            .map_err(store_error)?;
        let location = backend
            .append_and_locate(path, &raw, now, &[Flag::Draft, Flag::Seen], &message_id)
            .await?;
        self.store()?
            .draft_copy_stored(
                cc,
                draft.revision,
                location.as_ref().map(|location| location.id.as_str()),
                location.as_ref().and_then(|location| location.uidvalidity),
            )
            .map_err(store_error)?;
        tracing::info!(draft = id, revision = draft.revision, "draft stored");
        Ok(())
    }

    /// Fetches from the referenced message what the draft needs for
    /// sending. If that already happened or there is no reference, nothing
    /// happens. `network: false` takes only what is already on the device.
    pub(crate) async fn adopt_reference(&self, id: &str, network: bool) -> Result<()> {
        let draft = self.draft_row(id)?;
        let Some(local_id) = draft
            .reference_id
            .as_deref()
            .filter(|_| draft.reference_pending)
        else {
            return Ok(());
        };
        let is_here = || -> Result<bool> {
            Ok(self
                .store()?
                .raw_message(local_id)
                .map_err(store_error)?
                .is_some_and(|(_, raw)| raw.is_some()))
        };
        if !network && !is_here()? {
            return Ok(());
        }
        let (reply_to_id, chain, attachments) = match kind_from_text(&draft.kind) {
            ComposeKind::Forward => {
                let raw = self.read_raw_message(&draft.account_id, local_id).await?;
                (None, Vec::new(), compose::attachments(&raw))
            }
            _ => {
                let header = self.read_reference(&draft.account_id, local_id).await?;
                (header.message_id, header.references, Vec::new())
            }
        };
        self.store()?
            .write_draft_reference(
                id,
                reply_to_id.as_deref(),
                &write_chain(&chain),
                &as_files(attachments),
            )
            .map_err(store_error)
    }

    /// A draft that is still alive. `verschwunden` counts as such: its
    /// compose form may still be open here.
    pub(crate) fn draft_row(&self, id: &str) -> Result<DraftRow> {
        self.store()?
            .draft(id)
            .map_err(store_error)?
            .filter(|draft| draft.state != "beendet")
            .ok_or_else(|| absent(id))
    }

    fn draft_attachments(&self, id: &str) -> Result<Vec<AttachmentInfo>> {
        Ok(self
            .store()?
            .draft_files(id)
            .map_err(store_error)?
            .into_iter()
            .map(|file| AttachmentInfo {
                id: file.id,
                file_name: file.filename,
                media_type: file.media_type,
                size: file.size,
                inline: false,
                content_id: None,
            })
            .collect())
    }

    /// The document of a formatted draft and the images it points to. For
    /// "Nur Text" nothing.
    pub(crate) fn document_and_images(
        &self,
        draft: &DraftRow,
    ) -> Result<(Option<ComposeDocument>, Vec<ComposeImage>)> {
        let Some(html) = draft.fields.html.as_deref() else {
            return Ok((None, Vec::new()));
        };
        let document = compose_document::from_html(html);
        let used: std::collections::HashSet<&str> = document
            .images()
            .into_iter()
            .map(|image| image.content_id.as_str())
            .collect();
        let images = self
            .store()?
            .draft_images(&draft.id)
            .map_err(store_error)?
            .into_iter()
            .filter(|image| used.contains(image.content_id.as_str()))
            .map(|image| ComposeImage {
                content_id: image.content_id,
                file_name: image.filename,
                media_type: image.media_type,
                content: image.content,
            })
            .collect();
        Ok((Some(document), images))
    }

    fn draft_info(&self, id: &str, loses_formatting: bool) -> Result<Draft> {
        let draft = self.draft_row(id)?;
        let (document, images) = self.document_and_images(&draft)?;
        Ok(Draft {
            id: draft.id,
            state: draft.version,
            content: DraftContent {
                account_id: draft.account_id,
                kind: kind_from_text(&draft.kind),
                reference_local_id: draft.reference_id,
                to: draft.fields.to,
                cc: draft.fields.cc,
                bcc: draft.fields.bcc,
                subject: draft.fields.subject,
                text: draft.fields.text,
                with_signature: draft.fields.with_signature,
                document,
            },
            attachments: self.draft_attachments(id)?,
            images,
            loses_formatting,
            sending_unclear_since: draft.submission.map(|sending| sending.at),
        })
    }
}

async fn delete_copy(
    backend: &dyn AccountBackend,
    path: &str,
    cc: &DraftCopy,
) -> Result<(), ProtocolError> {
    if let Some(server_id) = &cc.remote_id {
        let location = Location {
            id: server_id.clone(),
            uidvalidity: cc.uidvalidity,
        };
        if backend.delete_permanently(path, &location).await? {
            return Ok(());
        }
    }
    // We do not know (any more) where it is. An own one is found via its
    // Message-Id. A foreign one stays: better one old draft too many than a
    // deleted foreign mail.
    if let Some(message_id) = &cc.own_message_id {
        for location in backend
            .find_by_message_id(path, message_id)
            .await?
            .locations()
        {
            backend.delete_permanently(path, &location).await?;
        }
    }
    Ok(())
}

/// What becomes of the raw message of a foreign draft.
struct ParsedMessage {
    kind: ComposeKind,
    fields: DraftFields,
    reply_to_id: Option<String>,
    chain: Vec<String>,
    attachments: Vec<Attachment>,
    images: Vec<DraftImage>,
    sent_at: i64,
}

fn read_draft(raw: &[u8]) -> Option<ParsedMessage> {
    let message = MessageParser::default().parse(raw)?;
    let header = compose::read_header(raw, "")?;
    let html = body::parse(raw, "")?.html;
    // The own HTML signature does not make a draft a formatted one: its
    // HTML is added again on the next build, the rest is text. Its text
    // version is taken out of the text, otherwise it would be there twice
    // after the next save.
    let with_signature = html
        .as_deref()
        .is_some_and(|html| html.contains(crate::signature::MARKER));
    // It is formatted if its HTML is more than the text in `<p>` plus the
    // own signature — that is, everything that does not come from
    // `html_with_signature` (plain text with HTML signature, before #11452).
    // The document does not read the signature (`from_html` leaves out the
    // marker).
    let document = html
        .as_deref()
        .filter(|html| !(with_signature && built_from_plain_text(html)))
        .map(compose_document::from_html);
    let text = header.text.replace("\r\n", "\n");
    let text = match &document {
        Some(document) => document.as_text(),
        None if with_signature => crate::signature::take_signature_out_of_text(&text),
        None => text,
    };
    let cids: std::collections::HashSet<String> = document
        .as_ref()
        .map(|document| {
            document
                .images()
                .into_iter()
                .map(|image| image.content_id.clone())
                .collect()
        })
        .unwrap_or_default();
    let reply_to_id = message
        .in_reply_to()
        .and_then(|list| list.iter().next().map(|id| id.to_string()));
    Some(ParsedMessage {
        kind: if reply_to_id.is_some() {
            ComposeKind::Reply
        } else {
            ComposeKind::New
        },
        fields: DraftFields {
            to: compose::addresses_as_field(&header.to),
            cc: compose::addresses_as_field(&header.cc),
            bcc: compose::addresses_as_field(&body::addresses(message.bcc())),
            subject: header.subject,
            text,
            with_signature,
            html: document.as_ref().map(compose_document::as_html_body),
        },
        reply_to_id,
        chain: header.references,
        // All of them, inline images too: what was missing here would also
        // be missing at the server after the first save. Except the images
        // of the own signature — the next build puts those back in.
        attachments: compose::attachments_except(raw, &cids),
        images: compose::inline_images(raw, &cids)
            .into_iter()
            .map(|image| DraftImage {
                content_id: image.content_id,
                filename: image.file_name,
                media_type: image.media_type,
                content: image.content,
            })
            .collect(),
        sent_at: if header.sent_at > 0 {
            header.sent_at
        } else {
            now_ms()
        },
    })
}

/// Does this HTML come from `signature::html_with_signature`, that is, from
/// plain text with an inserted HTML signature (before #11452 or "Nur Text")?
/// Then it is not a formatted draft. Mails built formatted carry the marker
/// on the `<body>` (`compose_document::html_frame`).
fn built_from_plain_text(html: &str) -> bool {
    !html.contains(compose_document::FORMATTED_MARKER)
}

pub(crate) fn absent(id: &str) -> CoreError {
    CoreError::NotFound {
        what: mail_texts::what_draft(id),
    }
}

/// "Max Muster, Eva" instead of the full addresses.
fn recipients_short(field: &str) -> String {
    let names: Vec<String> = compose::valid_addresses(field)
        .into_iter()
        .map(|address| address.name.unwrap_or(address.address))
        .collect();
    if !names.is_empty() {
        return format!("{}{}", mail_texts::to_prefix(), names.join(", "));
    }
    match field.trim() {
        "" => mail_texts::no_recipient().to_owned(),
        half_done => format!("{}{half_done}", mail_texts::to_prefix()),
    }
}

fn as_files(attachments: Vec<Attachment>) -> Vec<(String, DraftFileContent)> {
    attachments
        .into_iter()
        .map(|attachment| {
            (
                uuid::Uuid::new_v4().to_string(),
                DraftFileContent {
                    filename: attachment.file_name,
                    media_type: attachment.media_type,
                    content: attachment.content,
                },
            )
        })
        .collect()
}

pub(crate) fn as_attachments(files: Vec<DraftFileContent>) -> Vec<Attachment> {
    files
        .into_iter()
        .map(|file| Attachment {
            file_name: file.filename,
            media_type: file.media_type,
            content: file.content,
        })
        .collect()
}

fn write_chain(chain: &[String]) -> String {
    serde_json::to_string(chain).unwrap_or_else(|_| "[]".to_owned())
}

pub(crate) fn read_chain(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

fn kind_as_text(kind: ComposeKind) -> &'static str {
    match kind {
        ComposeKind::New => "neu", // i18n: keep — stored value
        ComposeKind::Reply => "antworten",
        ComposeKind::ReplyAll => "allen_antworten",
        ComposeKind::Forward => "weiterleiten",
    }
}

pub(crate) fn kind_from_text(text: &str) -> ComposeKind {
    match text {
        "antworten" => ComposeKind::Reply,
        "allen_antworten" => ComposeKind::ReplyAll,
        "weiterleiten" => ComposeKind::Forward,
        _ => ComposeKind::New,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AuthMethod, ConnectionSettings, CoreConfig, Event, EventListener, Keyring, MailProtocol,
        NewAccount, TlsMode,
    };
    use std::sync::Arc;

    struct Fake;

    impl Keyring for Fake {
        fn read(&self, _id: String) -> Result<Option<String>> {
            Ok(Some("geheim".into()))
        }
        fn write(&self, _id: String, _secret: String) -> Result<()> {
            Ok(())
        }
        fn delete(&self, _id: String) -> Result<()> {
            Ok(())
        }
    }

    impl EventListener for Fake {
        fn on_event(&self, _event: Event) {}
    }

    fn core_in(dir: &std::path::Path) -> Arc<Core> {
        Core::new(
            CoreConfig {
                data_dir: dir.to_string_lossy().into_owned(),
            },
            Arc::new(Fake),
            Arc::new(Fake),
        )
        .expect("core")
    }

    async fn account(core: &Core) -> String {
        core.create_account(NewAccount {
            label: "Test".into(),
            address: "ich@beispiel.example".into(),
            sender_name: None,
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                // Nobody answers: these tests run without network.
                host: "127.0.0.1".into(),
                port: 1,
                username: "ich".into(),
                tls_mode: TlsMode::Tls,
                jmap_session: None,
                auth_method: AuthMethod::Password,
                provider: None,
                smtp_host: None,
                smtp_port: None,
            },
            secret: "geheim".into(),
        })
        .await
        .expect("account")
    }

    fn content(account_id: &str, text: &str) -> DraftContent {
        DraftContent {
            account_id: account_id.into(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: "Max Muster <max@beispiel.example>, Ev".into(),
            cc: String::new(),
            bcc: "geheim@beispiel.example".into(),
            subject: "Angebot".into(),
            text: text.into(),
            with_signature: false,
            document: None,
        }
    }

    /// Puts a message with its raw message into a folder, as sync and
    /// opening would.
    fn store_message(core: &Core, account_id: &str, path: &str, uid: &str, raw: &str) -> String {
        let folder_id = format!("{account_id}/{path}");
        let id = format!("{folder_id}/{uid}");
        let mut store = core.store().expect("store");
        store
            .save_folder(&folder_id, account_id, path, '/')
            .expect("folder");
        store
            .write_messages(&[mail_store::MessageRow {
                id: id.clone(),
                account_id: account_id.into(),
                folder_id,
                server_id: uid.into(),
                message_id: Some(format!("m{uid}@beispiel.example")),
                thread_key: format!("t{uid}"),
                subject: "Frage".into(),
                subject_normalized: "frage".into(),
                from_name: None,
                from_address: "kunde@beispiel.example".into(),
                sent_at: 1_797_000_000_000,
                size: 1,
                flags: String::new(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("message");
        store
            .write_body(&id, None, None, raw.replace('\n', "\r\n").as_bytes())
            .expect("body");
        id
    }

    const WITH_ATTACHMENT: &str = "From: kunde@beispiel.example\nTo: ich@beispiel.example\nSubject: Frage\n\
        Message-ID: <m1@beispiel.example>\nReferences: <m0@beispiel.example>\nMIME-Version: 1.0\n\
        Content-Type: multipart/mixed; boundary=x\n\n--x\nContent-Type: text/plain\n\nHallo\n\
        --x\nContent-Type: application/pdf; name=a.pdf\n\
        Content-Disposition: attachment; filename=a.pdf\n\nPDF\n--x--\n";

    #[tokio::test]
    async fn a_draft_survives_a_restart_without_network() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let written = content(&account_id, "Guten Tag,\n\nhalber Satz");
        core.save_draft("e1".into(), 1, written.clone())
            .await
            .expect("save");
        core.attach_to_draft(
            "e1".into(),
            vec![DraftFile {
                file_name: "plan.txt".into(),
                media_type: None,
                content: b"Plan".to_vec(),
            }],
        )
        .await
        .expect("attach");
        // The server is not there — that must not cost the draft.
        assert!(core.sync_drafts(account_id.clone()).await.is_err());
        drop(core);

        let core = core_in(dir.path());
        let folder_id = format!("{account_id}/Drafts");
        let list = core.drafts(folder_id.clone()).await.expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].participants, ["An: Max Muster"]);
        let image = list[0].sender_avatar.as_ref().expect("recipient's avatar");
        assert_eq!(image.initials, "MM");
        assert!(list[0].has_attachment);
        let pending = core
            .open_draft(folder_id, list[0].thread_id.clone())
            .await
            .expect("open");
        assert_eq!(pending.content, written, "the half-finished To field too");
        assert_eq!(pending.state, 1);
        assert_eq!(pending.attachments[0].file_name, "plan.txt");
    }

    #[tokio::test]
    async fn discarded_is_gone_and_stays_gone() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.save_draft("e1".into(), 1, content(&account_id, "eins"))
            .await
            .expect("save");
        core.discard_draft("e1".into()).await.expect("discard");
        core.save_draft("e1".into(), 2, content(&account_id, "Nachzügler"))
            .await
            .expect("no error");
        assert!(
            core.drafts(format!("{account_id}/Drafts"))
                .await
                .expect("list")
                .is_empty()
        );
        assert!(core.send_draft("e1".into()).await.is_err());
    }

    #[tokio::test]
    async fn the_reference_holds_even_when_the_original_is_gone() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let original = store_message(&core, &account_id, "INBOX", "1", WITH_ATTACHMENT);
        for (id, kind) in [("a", ComposeKind::Reply), ("w", ComposeKind::Forward)] {
            core.save_draft(
                id.into(),
                1,
                DraftContent {
                    kind,
                    reference_local_id: Some(original.clone()),
                    ..content(&account_id, "Antwort")
                },
            )
            .await
            .expect("save");
        }
        core.store()
            .expect("store")
            .forget_message(&original)
            .expect("archived");

        let response = core.draft_row("a").expect("reply");
        assert_eq!(response.in_reply_to.as_deref(), Some("m1@beispiel.example"));
        assert_eq!(read_chain(&response.chain_json), ["m0@beispiel.example"]);
        assert!(
            !response.has_attachment,
            "whoever replies sends nothing back"
        );
        // The original's attachments, once — even after a second attempt.
        core.adopt_reference("w", true).await.expect("second time");
        let attachments = core.draft_attachments("w").expect("attachments");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].file_name, "a.pdf");
    }

    #[tokio::test]
    async fn without_the_original_the_text_is_still_safe() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.save_draft(
            "a".into(),
            1,
            DraftContent {
                kind: ComposeKind::Reply,
                reference_local_id: Some(format!("{account_id}/INBOX/99")),
                ..content(&account_id, "Antwort")
            },
        )
        .await
        .expect("save");
        assert_eq!(core.draft_row("a").expect("present").fields.text, "Antwort");
        // It is not sent like this: at the recipient it would be a new thread.
        assert!(matches!(
            core.send_draft("a".into()).await,
            Err(CoreError::NotFound { .. })
        ));
    }

    #[tokio::test]
    async fn a_draft_from_another_device_becomes_our_own() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let local_id = store_message(
            &core,
            &account_id,
            "Drafts",
            "5",
            "From: ich@beispiel.example\nTo: \"Muster, Max\" <max@beispiel.example>\n\
             Bcc: chef@beispiel.example\nSubject: Re: Frage\nIn-Reply-To: <m1@beispiel.example>\n\
             References: <m0@beispiel.example> <m1@beispiel.example>\nMIME-Version: 1.0\n\
             Content-Type: text/html; charset=utf-8\n\n<p>Guten <b>Tag</b></p>\n",
        );
        let folder_id = format!("{account_id}/Drafts");
        let list = core.drafts(folder_id.clone()).await.expect("list");
        assert_eq!(list[0].thread_id, local_id);
        assert_eq!(list[0].participants, ["An: Muster, Max"]);

        // Also via the thread id, as a search hit carries it.
        let pending = core
            .open_draft(folder_id.clone(), "t5".into())
            .await
            .expect("open");
        assert_eq!(pending.content.to, "\"Muster, Max\" <max@beispiel.example>");
        assert_eq!(pending.content.bcc, "chef@beispiel.example");
        assert_eq!(pending.content.kind, ComposeKind::Reply);
        assert!(pending.content.text.contains("Guten Tag"));
        // Since #11452 the formatting is kept (before: lost).
        assert!(!pending.loses_formatting);
        let document = pending.content.document.clone().expect("formatted");
        assert!(
            document.blocks[0]
                .runs
                .iter()
                .any(|run| run.bold && run.text == "Tag")
        );
        let row = core.draft_row(&pending.id).expect("row");
        assert_eq!(row.in_reply_to.as_deref(), Some("m1@beispiel.example"));

        // Opening alone changes nothing, and a second time it is the same one.
        assert!(
            core.store()
                .expect("store")
                .drafts_to_upload(&account_id)
                .expect("pending")
                .is_empty()
        );
        let list = core.drafts(folder_id.clone()).await.expect("list");
        assert_eq!(list.len(), 1);
        let again = core.open_draft(folder_id, local_id).await.expect("again");
        assert_eq!(again.id, pending.id);
    }

    /// #2003: a row of "Entwürfe" is deleted by the key the list gives it, an
    /// own draft as well as one from another program. A key that is none does
    /// not stop the others, and the way back brings the content.
    #[tokio::test]
    async fn rows_of_the_drafts_folder_are_deleted_and_come_back() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let folder_id = format!("{account_id}/Drafts");
        store_message(&core, &account_id, "Drafts", "7", WITH_ATTACHMENT);
        core.save_draft("a".into(), 1, content(&account_id, "Eigener"))
            .await
            .expect("save");
        let list = async || core.drafts(folder_id.clone()).await.expect("list");
        let mut keys: Vec<String> = list().await.into_iter().map(|row| row.thread_id).collect();
        assert_eq!(keys.len(), 2);
        keys.insert(1, format!("{OWN}weg"));

        let results = core.discard_drafts(folder_id.clone(), keys).await;
        assert!(matches!(results[1], Err(CoreError::NotFound { .. })));
        let ids: Vec<String> = results.into_iter().flatten().collect();
        assert_eq!(ids.len(), 2);
        assert!(list().await.is_empty());
        // The server's copy has to go, nothing goes up again.
        {
            let store = core.store().expect("store");
            let gone = store.outdated_draft_copies(&account_id).expect("copies");
            assert_eq!(gone.len(), 1);
            assert_eq!(gone[0].remote_id.as_deref(), Some("7"));
            assert!(
                store
                    .drafts_to_upload(&account_id)
                    .expect("none")
                    .is_empty()
            );
        }

        core.restore_drafts(folder_id.clone(), ids.clone())
            .await
            .expect("back");
        let back = list().await;
        assert_eq!(back.len(), 2);
        assert!(back.iter().any(|row| row.has_attachment));
        let own = core.draft_row("a").expect("own");
        assert_eq!(own.fields.text, "Eigener");
        assert_eq!(own.fields.bcc, "geheim@beispiel.example");
        assert_eq!(
            core.store()
                .expect("store")
                .drafts_to_upload(&account_id)
                .expect("both")
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn the_server_copy_comes_back_unchanged() {
        let text = "Grüße,\n  eingerückt  \n\n.\nFrom hier\n-- \nBastian\n\n> Zitat";
        let to = compose::valid_addresses("Max <max@beispiel.example>, halb");
        let blind = compose::valid_addresses("chef@beispiel.example");
        let raw = compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.example",
                to: &to,
                cc: &[],
                bcc: &blind,
                subject: "Übersicht",
                text,
                reference: Some("m1@beispiel.example"),
                references: &[],
                attachments: &[],
                sent_at: 1_797_000_000_000,
                signature: None,
                document: None,
                images: &[],
            },
            true,
            "entwurf.e.1@rustymail",
        );
        assert!(String::from_utf8_lossy(&raw).contains("Message-ID: <entwurf.e.1@rustymail>"));
        let read = read_draft(&raw).expect("read");
        assert_eq!(read.fields.text, text);
        assert_eq!(read.fields.subject, "Übersicht");
        assert_eq!(read.fields.to, "Max <max@beispiel.example>");
        assert_eq!(read.fields.bcc, "chef@beispiel.example");
        assert_eq!(read.reply_to_id.as_deref(), Some("m1@beispiel.example"));
        assert!(read.fields.html.is_none());
    }

    #[tokio::test]
    async fn too_large_attachments_never_enter_the_draft() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.save_draft("e".into(), 1, content(&account_id, "x"))
            .await
            .expect("save");
        let partial = || DraftFile {
            file_name: "halb.bin".into(),
            media_type: None,
            content: vec![0; 15 * 1024 * 1024],
        };
        let attachments = core
            .attach_to_draft("e".into(), vec![partial()])
            .await
            .expect("one fits");
        assert!(
            core.attach_to_draft("e".into(), vec![partial()])
                .await
                .is_err()
        );
        assert_eq!(core.draft_attachments("e").expect("attachments").len(), 1);
        let rest = core
            .remove_draft_attachment("e".into(), attachments[0].id.clone())
            .await
            .expect("remove");
        assert!(rest.is_empty());
    }

    #[tokio::test]
    async fn the_signature_is_in_every_template() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let original = store_message(&core, &account_id, "INBOX", "1", WITH_ATTACHMENT);
        let template =
            |kind| core.compose_template(account_id.clone(), kind, Some(original.clone()));
        assert_eq!(
            template(ComposeKind::New).await.expect("empty").signature,
            None
        );

        core.set_signature(
            account_id.clone(),
            Some("Viele Grüße\r\nBastian\n\n".into()),
        )
        .await
        .expect("set");
        for kind in [ComposeKind::New, ComposeKind::Reply, ComposeKind::Forward] {
            assert_eq!(
                template(kind).await.expect("template").signature.as_deref(),
                Some("-- \nViele Grüße\nBastian")
            );
        }
        assert_eq!(
            core.account_settings(account_id.clone())
                .await
                .expect("settings")
                .signature
                .as_deref(),
            Some("Viele Grüße\nBastian")
        );
        core.set_signature(account_id.clone(), Some("  \n".into()))
            .await
            .expect("clear");
        assert_eq!(
            template(ComposeKind::New).await.expect("empty").signature,
            None
        );
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        data.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        data
    }

    /// An HTML signature with logo: stored sanitized, not in the text of the
    /// template, built as alternative + related with a matching cid, and not
    /// doubled when the draft is reopened.
    #[tokio::test]
    async fn an_html_signature_goes_out_with_logo_and_does_not_come_back_twice() {
        use crate::signature::SignatureKind;

        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_signature(account_id.clone(), Some("Alter Text".into()))
            .await
            .expect("text");

        let signature = core
            .set_html_signature(
                account_id.clone(),
                r#"<p><b>Bastian Henneberg</b><br>Peppermint Digital</p><script>alert(1)</script><img src="x.png" onerror="stehlen()">"#.into(),
            )
            .await
            .expect("HTML");
        assert_eq!(signature.kind, SignatureKind::Html);
        let html = signature.html.clone().expect("HTML");
        for gone in ["<script", "alert", "onerror", "x.png"] {
            assert!(!html.contains(gone), "{gone}: {html}");
        }
        assert!(!signature.hints.is_empty());
        assert_eq!(signature.text.as_deref(), Some("Alter Text"), "text stays");

        let signature = core
            .insert_signature_image(
                account_id.clone(),
                DraftFile {
                    file_name: "logo.png".into(),
                    media_type: None,
                    content: png(1200, 400),
                },
            )
            .await
            .expect("image");
        assert_eq!(signature.images.len(), 1);
        let cid = signature.images[0].content_id.clone();
        let html = signature.html.clone().expect("HTML");
        assert!(html.contains(&format!("src=\"cid:{cid}\"")), "{html}");
        assert!(
            html.contains("width=\"600\" height=\"200\""),
            "halved for Retina: {html}"
        );
        assert_eq!(
            signature.text_version,
            "Bastian Henneberg\nPeppermint Digital"
        );
        let too_large = core
            .insert_signature_image(
                account_id.clone(),
                DraftFile {
                    file_name: "foto.png".into(),
                    media_type: None,
                    content: png(4000, 3000),
                },
            )
            .await
            .expect_err("too large");
        assert!(too_large.to_string().contains("4000 × 3000"), "{too_large}");

        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("template");
        assert!(template.html_signature);
        assert_eq!(template.signature, None, "not in the text");

        // Built as when sending: with attachment, with quote.
        let part = core
            .signature_part(&account_id, true)
            .expect("read")
            .expect("present");
        assert!(
            core.signature_part(&account_id, false)
                .expect("read")
                .is_none()
        );
        let text = "Danke!\n\nAm 13.12.2026 um 10:00 schrieb k@beispiel.example:\n> Hallo";
        let to = compose::valid_addresses("max@beispiel.example");
        let attachments = vec![Attachment {
            file_name: "angebot.pdf".into(),
            media_type: "application/pdf".into(),
            content: b"%PDF-1.4".to_vec(),
        }];
        let raw = compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.example",
                to: &to,
                cc: &[],
                bcc: &[],
                subject: "Angebot",
                text,
                reference: None,
                references: &[],
                attachments: &attachments,
                sent_at: 1_797_000_000_000,
                signature: Some(&part),
                document: None,
                images: &[],
            },
            true,
            "entwurf.e.2@rustymail",
        );
        let source = String::from_utf8_lossy(&raw).into_owned();
        let position = |what: &str| {
            source
                .find(what)
                .unwrap_or_else(|| panic!("{what} missing:\n{source}"))
        };
        let order = [
            position("Content-Type: multipart/mixed"),
            position("Content-Type: multipart/alternative"),
            position("Content-Type: text/plain"),
            position("Content-Type: multipart/related"),
            position("Content-Type: text/html"),
            position("Content-Type: image/png"),
            position("Content-Type: application/pdf"),
        ];
        assert!(
            order.windows(2).all(|pair| pair[0] < pair[1]),
            "structure is wrong: {order:?}\n{source}"
        );
        assert!(source.contains(&format!("Content-ID: <{cid}>")), "{source}");

        let message = MessageParser::default().parse(&raw).expect("parsable");
        let html_part = message.body_html(0).expect("HTML part");
        assert!(html_part.contains(&format!("cid:{cid}")), "{html_part}");
        let sig = html_part
            .find("Bastian Henneberg")
            .expect("signature in the HTML");
        assert!(html_part.find("Danke!").expect("text") < sig);
        assert!(sig < html_part.find("<blockquote").expect("quote"));
        let plain_text = message.body_text(0).expect("text part");
        assert!(
            plain_text.contains("Danke!\n\n-- \nBastian Henneberg\nPeppermint Digital\n\nAm 13.12.2026")
                || plain_text.contains(
                    "Danke!\r\n\r\n-- \r\nBastian Henneberg\r\nPeppermint Digital\r\n\r\nAm 13.12.2026"
                ),
            "{plain_text:?}"
        );
        // When reading, the logo is not an attachment, the PDF is.
        let parsed = body::parse(&raw, "n").expect("parsed");
        let visible: Vec<_> = parsed.attachments.iter().filter(|a| !a.inline).collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].file_name, "angebot.pdf");

        // Reopening (draft from the server): text without signature,
        // signature on, the logo not an attachment.
        let read = read_draft(&raw).expect("read");
        assert_eq!(read.fields.text, text);
        assert!(read.fields.with_signature);
        assert!(
            read.fields.html.is_none(),
            "the own signature is not formatting"
        );
        assert_eq!(read.attachments.len(), 1);
        assert_eq!(read.attachments[0].file_name, "angebot.pdf");

        // Back to text: the template has the plain-text signature again.
        core.set_signature_kind(account_id.clone(), SignatureKind::Text)
            .await
            .expect("text");
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("template");
        assert!(!template.html_signature);
        assert_eq!(template.signature.as_deref(), Some("-- \nAlter Text"));
        assert!(
            core.signature_part(&account_id, true)
                .expect("read")
                .is_none()
        );
    }

    #[test]
    fn a_typed_delimiter_is_not_doubled() {
        assert_eq!(
            compose::signature_block("--\nBastian").as_deref(),
            Some("-- \nBastian")
        );
        assert_eq!(compose::signature_block("-- "), None);
    }

    /// A formatted document with a list, a link and an image in the text.
    fn formatted_document(image: &compose_document::InlineImage) -> ComposeDocument {
        use compose_document::{BlockKind, ComposeBlock, Run};
        let item = |text: &str| ComposeBlock {
            kind: BlockKind::Bullet { depth: 0 },
            ..ComposeBlock::paragraph(vec![Run::text(text)])
        };
        ComposeDocument {
            blocks: vec![
                ComposeBlock::paragraph(vec![
                    Run::text("Hallo "),
                    Run {
                        bold: true,
                        ..Run::text("Welt")
                    },
                ]),
                item("erstens"),
                item("zweitens"),
                ComposeBlock::paragraph(vec![
                    Run {
                        link: Some("https://peppermint.example".into()),
                        ..Run::text("unsere Seite")
                    },
                    Run::text(" "),
                    Run::image(image.clone()),
                ]),
            ],
        }
    }

    fn formatted(
        account_id: &str,
        document: ComposeDocument,
        with_signature: bool,
    ) -> DraftContent {
        DraftContent {
            account_id: account_id.into(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: "max@beispiel.example".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Formatiert".into(),
            text: String::new(),
            with_signature,
            document: Some(document),
        }
    }

    /// Builds a saved draft the way sending and the server copy do.
    async fn built(core: &Core, draft_id: &str) -> Vec<u8> {
        let row = core.draft_row(draft_id).expect("row");
        let (document, images) = core.document_and_images_for_test(&row);
        let signature = core
            .signature_part(&row.account_id, row.fields.with_signature)
            .expect("signature");
        let attachments = as_attachments(
            core.store()
                .expect("store")
                .draft_file_contents(draft_id)
                .expect("files"),
        );
        let to = compose::valid_addresses(&row.fields.to);
        compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.example",
                to: &to,
                cc: &[],
                bcc: &[],
                subject: &row.fields.subject,
                text: &row.fields.text,
                reference: None,
                references: &[],
                attachments: &attachments,
                sent_at: 1_797_000_000_000,
                signature: signature.as_ref(),
                document: document.as_ref(),
                images: &images,
            },
            true,
            &format!("entwurf.{draft_id}.1@rustymail"),
        )
    }

    impl Core {
        fn document_and_images_for_test(
            &self,
            row: &DraftRow,
        ) -> (Option<ComposeDocument>, Vec<ComposeImage>) {
            self.document_and_images(row).expect("document")
        }
    }

    /// Written formatted, with an image in the text, a signature with logo
    /// and an attachment: the structure of the mail, the content IDs, the
    /// text version — and the draft comes back locally as from the server as
    /// the same document, without a doubled signature.
    #[tokio::test]
    async fn formatted_with_image_signature_logo_and_attachment() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_html_signature(
            account_id.clone(),
            "<p><b>Bastian</b> · Peppermint</p>".into(),
        )
        .await
        .expect("signature");
        let signature = core
            .insert_signature_image(
                account_id.clone(),
                DraftFile {
                    file_name: "logo.png".into(),
                    media_type: None,
                    content: png(120, 40),
                },
            )
            .await
            .expect("logo");
        let logo_cid = signature.images[0].content_id.clone();
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("template");
        assert!(template.formatted && template.html_signature);

        let embedded = compose_document::prepare_image(DraftFile {
            file_name: "diagramm.png".into(),
            media_type: None,
            content: png(800, 400),
        })
        .expect("image");
        let image_cid = embedded.image.content_id.clone();
        let document = formatted_document(&embedded.inline);
        // First save, then store the image, then the document with the image.
        core.save_draft(
            "f".into(),
            1,
            formatted(&account_id, ComposeDocument::default(), true),
        )
        .await
        .expect("create");
        core.save_draft_images("f".into(), vec![embedded.image.clone()])
            .await
            .expect("store image");
        core.save_draft(
            "f".into(),
            2,
            formatted(&account_id, document.clone(), true),
        )
        .await
        .expect("save");
        let attachments = core
            .attach_to_draft(
                "f".into(),
                vec![DraftFile {
                    file_name: "angebot.pdf".into(),
                    media_type: None,
                    content: b"%PDF-1.4".to_vec(),
                }],
            )
            .await
            .expect("attachment");
        assert_eq!(
            attachments.len(),
            1,
            "the image in the text is not an attachment"
        );

        let raw = built(&core, "f").await;
        let source = String::from_utf8_lossy(&raw).into_owned();
        let position = |what: &str| {
            source
                .find(what)
                .unwrap_or_else(|| panic!("{what} missing:\n{source}"))
        };
        let order = [
            position("Content-Type: multipart/mixed"),
            position("Content-Type: multipart/alternative"),
            position("Content-Type: text/plain"),
            position("Content-Type: multipart/related"),
            position("Content-Type: text/html"),
            position(&format!("Content-ID: <{image_cid}>")),
            position(&format!("Content-ID: <{logo_cid}>")),
            position("Content-Type: application/pdf"),
        ];
        assert!(
            order.windows(2).all(|pair| pair[0] < pair[1]),
            "structure is wrong: {order:?}\n{source}"
        );
        let message = MessageParser::default().parse(&raw).expect("parsable");
        let html = message.body_html(0).expect("HTML part");
        for part in [
            "<b>Welt</b>",
            "<li>erstens",
            "<a href=\"https://peppermint.example\">unsere Seite</a>",
            &format!("src=\"cid:{image_cid}\""),
            &format!("cid:{logo_cid}"),
        ] {
            assert!(html.contains(part), "{part} missing:\n{html}");
        }
        let text = message
            .body_text(0)
            .expect("text part")
            .replace("\r\n", "\n");
        assert!(
            text.contains(
                "Hallo Welt\n- erstens\n- zweitens\nunsere Seite <https://peppermint.example> [diagramm]\n\n-- \nBastian · Peppermint"
            ),
            "{text:?}"
        );
        // At the recipient: one attachment, two inline images.
        let parsed = body::parse(&raw, "n").expect("parsed");
        let visible: Vec<_> = parsed.attachments.iter().filter(|a| !a.inline).collect();
        assert_eq!(visible.len(), 1, "{:?}", parsed.attachments);

        // Reopen locally: the same document, the image for painting.
        let pending = core
            .open_draft(format!("{account_id}/Drafts"), format!("{OWN}f"))
            .await
            .expect("open");
        assert_eq!(pending.content.document.as_ref(), Some(&document));
        assert_eq!(pending.images.len(), 1);
        assert_eq!(pending.images[0].content_id, image_cid);
        assert!(pending.content.with_signature);

        // Reopen from the server: the same document, without signature in
        // it, the image as an image, the logo not at all, the PDF as an
        // attachment.
        let read = read_draft(&raw).expect("read");
        assert!(read.fields.with_signature);
        let html = read.fields.html.as_deref().expect("formatted");
        assert_eq!(compose_document::from_html(html), document);
        assert!(
            !read.fields.text.contains("Bastian"),
            "{}",
            read.fields.text
        );
        assert_eq!(read.images.len(), 1);
        assert_eq!(read.images[0].content_id, image_cid);
        assert_eq!(read.attachments.len(), 1);
        assert_eq!(read.attachments[0].file_name, "angebot.pdf");

        // Built once more, the signature is in it exactly once.
        let local_id = store_message(
            &core,
            &account_id,
            "Drafts",
            "9",
            &source
                .replace("\r\n", "\n")
                .replace("entwurf.f.1@rustymail", "fremd.1@beispiel.example"),
        );
        let again = core
            .open_draft(format!("{account_id}/Drafts"), local_id)
            .await
            .expect("from the server");
        assert_eq!(again.content.document.as_ref(), Some(&document));
        let raw2 = built(&core, &again.id).await;
        let html2 = MessageParser::default()
            .parse(&raw2)
            .expect("parsable")
            .body_html(0)
            .expect("HTML")
            .into_owned();
        assert_eq!(
            html2.matches(crate::signature::MARKER).count(),
            1,
            "{html2}"
        );
        assert_eq!(html2.matches("Bastian").count(), 1, "{html2}");
    }

    /// A reply quotes the HTML original formatted: bold stays bold, a list a
    /// list, a table preserved — and scripts do not come along.
    #[tokio::test]
    async fn a_reply_quotes_the_html_original() {
        use compose_document::BlockKind;
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let original = store_message(
            &core,
            &account_id,
            "INBOX",
            "3",
            "From: kunde@beispiel.example\nTo: ich@beispiel.example\nSubject: Angebot\n\
             Message-ID: <h1@beispiel.example>\nMIME-Version: 1.0\n\
             Content-Type: text/html; charset=utf-8\n\n\
             <p>Bitte <b>bis Freitag</b>:</p><ul><li>Preis</li><li>Termin</li></ul>\
             <table><tr><td>Zeile</td></tr></table><script>alert(1)</script>\
             <img src=\"cid:fremd@x\" alt=\"Logo\">\n",
        );
        let template = core
            .compose_template(account_id.clone(), ComposeKind::Reply, Some(original))
            .await
            .expect("template");
        let quote = template.quote.expect("quote");
        let document = compose_document::quote_document(
            true,
            template.signature.clone(),
            "Am 15.12.2026 um 10:00 schrieb kunde@beispiel.example:".into(),
            quote.document.clone(),
        );
        let start = document.quote_start();
        assert!(document.blocks[start].text().ends_with(':'));
        let quoted = &document.blocks[start + 1..];
        assert!(quoted.iter().all(|block| block.quote == 1), "{quoted:#?}");
        assert!(
            quoted
                .iter()
                .any(|b| b.runs.iter().any(|l| l.bold && l.text == "bis Freitag"))
        );
        assert!(
            quoted
                .iter()
                .any(|b| b.kind == BlockKind::Bullet { depth: 0 })
        );
        assert!(quoted.iter().any(|b| b.is_preserved()));
        assert!(
            quoted
                .iter()
                .all(|b| b.runs.iter().all(|l| l.image.is_none())),
            "the original's images do not come along"
        );

        let mut content = formatted(&account_id, document, template.html_signature);
        content.kind = ComposeKind::Reply;
        core.save_draft("z".into(), 1, content).await.expect("save");
        let raw = built(&core, "z").await;
        let message = MessageParser::default().parse(&raw).expect("parsable");
        let html = message.body_html(0).expect("HTML");
        assert!(html.contains("<blockquote type=\"cite\""), "{html}");
        assert!(html.contains("<b>bis Freitag</b>"), "{html}");
        assert!(html.contains("<table>"), "{html}");
        assert!(!html.contains("alert"), "{html}");
        let text = message.body_text(0).expect("text").replace("\r\n", "\n");
        assert!(
            text.contains("> Bitte bis Freitag:\n>\n> - Preis\n> - Termin\n> Zeile\n> [Logo]"),
            "{text}"
        );
    }

    /// "Nur Text" as the default setting: the template carries the HTML
    /// signature as text, and the mail goes out as pure `text/plain`.
    #[tokio::test]
    async fn text_only_goes_as_plain_text() {
        let dir = tempfile::tempdir().expect("directory");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_html_signature(account_id.clone(), "<p><b>Bastian</b></p>".into())
            .await
            .expect("signature");
        assert!(core.compose_format(account_id.clone()).await.expect("read"));
        core.set_compose_format(account_id.clone(), false)
            .await
            .expect("text only");
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("template");
        assert!(!template.formatted);
        assert!(!template.html_signature);
        assert_eq!(template.signature.as_deref(), Some("-- \nBastian"));
        let mut content = formatted(&account_id, ComposeDocument::default(), false);
        content.document = None;
        content.text = format!("Hallo\n\n{}", template.signature.unwrap_or_default());
        core.save_draft("t".into(), 1, content).await.expect("save");
        let source = String::from_utf8_lossy(&built(&core, "t").await).into_owned();
        assert!(source.contains("Content-Type: text/plain"), "{source}");
        assert!(!source.contains("multipart"), "{source}");
        assert!(!source.contains("text/html"), "{source}");
        assert!(
            core.set_compose_format("gibt-es-nicht".into(), true)
                .await
                .is_err()
        );
    }
}
