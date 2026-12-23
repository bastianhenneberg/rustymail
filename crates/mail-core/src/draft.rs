//! Entwürfe: Wer schreibt, verliert nichts.
//!
//! Die maßgebliche Fassung liegt in der Datenbank dieses Geräts.
//! `entwurf_speichern` schreibt sie sofort und ohne Netz — nach jeder Pause
//! im Tippen, beim Schließen. Beim Server liegt eine Kopie im Ordner
//! „Entwürfe", damit andere Geräte und Programme ihn sehen; die überträgt
//! `entwuerfe_abgleichen`, und jeder Abgleich holt nach, was liegen blieb.
//!
//! **Ersetzen heisst: erst die neue Fassung einlegen, dann die alte
//! löschen.** IMAP kann eine Nachricht nicht ändern. Bricht es dazwischen
//! ab, liegen kurz zwei da — in der anderen Reihenfolge läge keine da.
//!
//! **Gelöscht wird nur, was beweisbar die eigene Kopie ist:** über UID und
//! UIDVALIDITY oder über eine Message-Id, die dieses Gerät für genau diese
//! Fassung vergeben hat.
//!
//! Was ein Entwurf von der beantworteten Mail braucht (Bezug, Kette,
//! weitergeleitete Anhänge), übernimmt er beim ersten Speichern. Wer eine
//! Woche später weiterschreibt, hat das Original vielleicht längst
//! archiviert — und damit hat es eine andere Kennung.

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

/// So steht ein eigener Entwurf in der Liste (`ThreadZeile::thread_id`).
/// Nachrichten- und Gesprächskennungen beginnen nie so.
pub(crate) const OWN: &str = "entwurf:";

/// Die Vorschau eines Entwurfs, dessen Versand abbrach.
pub const SENDING_UNCLEAR: &str = "Vielleicht schon gesendet — beim Senden abgebrochen";

/// So lange bleibt die leere Zeile eines gesendeten oder verworfenen
/// Entwurfs stehen (siehe `006_entwuerfe.sql`).
pub(crate) const TOMBSTONE_KEEP_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Ab so viel Anhang bekommt die Übertragung eine eigene Verbindung. Auf der
/// gemerkten liefe bei IMAP sonst jedes Öffnen einer Mail dahinter an.
const OWN_CONNECTION_FROM: u64 = 1024 * 1024;

/// Was in der Schreibmaske steht, ohne die Anhänge. Die Empfängerfelder
/// kommen als Text, so wie sie dastehen — ein Entwurf darf halb fertig sein.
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
    /// Die HTML-Signatur des Kontos geht mit. Sie steht nicht in `text`,
    /// sondern wird beim Bauen über dem Zitat eingesetzt. Vorbelegt aus
    /// `Schreibvorlage::html_signatur`; die Maske kann sie je Mail abschalten.
    /// Bei einer Klartext-Signatur `false` — die steht im Text.
    pub with_signature: bool,
    /// Formatiert geschrieben: das Dokument. Dann gilt es und nicht `text`
    /// (den die Oberfläche trotzdem mitgeben darf, etwa für die Prüfung auf
    /// eigenen Inhalt). `None` heißt „Nur Text“ — die Mail geht als
    /// `text/plain`.
    pub document: Option<ComposeDocument>,
}

/// Ein Entwurf zum Weiterschreiben.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Draft {
    pub id: String,
    /// Die nächste Speicherung muss eine höhere Zahl mitgeben.
    pub state: i64,
    pub content: DraftContent,
    pub attachments: Vec<AttachmentInfo>,
    /// Die Bilder im Text des Dokuments, zum Zeichnen.
    pub images: Vec<ComposeImage>,
    /// Er kam mit Formatierung, die hier verloren geht. Seit es den
    /// formatierten Editor gibt (#11452), bleibt sie erhalten — was der
    /// Editor nicht kann, steht als bewahrter Block da. Bleibt für die
    /// Oberflächen im Vertrag und ist `false`.
    pub loses_formatting: bool,
    /// Ein früherer Versand brach ab (die App starb dabei), und ob die Mail
    /// draussen ist, steht nicht fest: Zeitpunkt des Versuchs. Die
    /// Oberfläche fragt die Person und ruft `entwurf_versand_klaeren`.
    pub sending_unclear_since: Option<i64>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Setzt die Signatur eines Kontos (Klartext). Leer oder `None`: keine.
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
                what: format!("Konto {account_id}"),
            });
        }
        Ok(())
    }

    /// Speichert den Entwurf auf diesem Gerät. Ohne Netz.
    ///
    /// `stand` zählt die Oberfläche bei jedem Aufruf hoch: Überholen sich
    /// zwei Speicherungen, gilt die höhere Zahl. Ist der Entwurf schon
    /// gesendet oder verworfen, geschieht nichts. Gibt seine Anhänge zurück —
    /// beim ersten Mal einer Weiterleitung sind das die des Originals.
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
        // Der Text ist sicher. Fehlt das Original, bleibt der Bezug offen;
        // spätestens beim Senden wird er noch einmal verlangt. Hier ohne
        // Netz: Die Oberfläche wartet beim Schliessen auf diesen Aufruf.
        if saved == Saved::New
            && let Err(error) = self.adopt_reference(&draft_id, false).await
        {
            tracing::warn!(%draft_id, %error, "Bezug des Entwurfs nicht übernommen");
        }
        self.draft_attachments(&draft_id)
    }

    /// Hängt Dateien an einen gespeicherten Entwurf und gibt alle Anhänge
    /// zurück. Über der Grenze wird nichts angehängt.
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

    /// Legt Bilder für den Text eines gespeicherten Entwurfs ab — vor der
    /// Speicherung des Dokuments, das auf sie zeigt. Ein Bild, das es unter
    /// seiner Content-ID schon gibt, bleibt. Mit geht beim Senden nur, worauf
    /// das Dokument dann zeigt.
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

    /// Die Liste für den Ordner „Entwürfe", neueste zuerst. Ohne Netz.
    ///
    /// Eine Zeile je Entwurf und nicht je Gespräch: Zwei Antworten auf
    /// dieselbe Mail sind zwei Entwürfe. `thread_id` ist hier der Schlüssel
    /// für `entwurf_oeffnen`, `beteiligte` sind die Empfänger. Entwürfe, die
    /// noch nicht beim Server sind, stehen mit darin.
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
                        "(ohne Betreff)".to_owned()
                    } else {
                        subject
                    },
                    participants,
                    preview,
                    last_message_at: at,
                    count: 1,
                    unread: false,
                    flagged: false,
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
                        SENDING_UNCLEAR.to_owned()
                    } else {
                        String::new()
                    },
                    image(&compose::valid_addresses(&draft.fields.to)),
                )
            })
            .collect();
        for foreign in store.server_drafts(&folder_id).map_err(store_error)? {
            // Die Empfänger stehen nur in der Rohfassung. Bis sie geholt ist,
            // bleibt die Zeile ohne — der Absender ist man selbst.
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

    /// Öffnet einen Entwurf zum Weiterschreiben.
    ///
    /// `schluessel` ist die `thread_id` aus `entwuerfe` — oder die eines
    /// Suchtreffers in diesem Ordner. Einer von einem anderen Gerät wird
    /// dabei zu einem eigenen; beim Server ändert das nichts, solange
    /// niemand etwas ändert.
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
            reason: format!("Entwurf {local_id} ist nicht zerlegbar"),
        })?;

        let id = uuid::Uuid::new_v4().to_string();
        let mut store = self.store()?;
        // Ein zweiter Klick, während der Text noch unterwegs war.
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

    /// Verwirft einen Entwurf, auch einen nie gespeicherten. Hier ist er
    /// sofort weg, beim Server nach dem nächsten `entwuerfe_abgleichen`.
    pub async fn discard_draft(&self, draft_id: String) -> Result<()> {
        self.store()?
            .finish_draft(&draft_id, now_ms())
            .map_err(store_error)
    }

    /// Bringt die Entwürfe eines Kontos zum Server: neue Fassungen ablegen,
    /// überholte löschen. Jeder `abgleichen` tut das mit; eigens zu rufen
    /// nach längerer Pause im Schreiben, beim Schließen, nach dem Senden und
    /// nach dem Verwerfen.
    pub async fn sync_drafts(&self, account_id: String) -> Result<()> {
        self.upload_drafts(&account_id, true).await
    }
}

impl Core {
    /// `warten: false` gibt auf, wenn schon eine Übertragung läuft: Ein
    /// Abgleich soll nicht hinter 25 MB Anhang stehen.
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
            tracing::warn!(%error, "abgebrochene Sendeversuche nicht geprüft");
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
                    tracing::info!(%path, "Entwürfe-Ordner angelegt");
                    path
                }
            };
            for id in to_upload {
                if let Err(error) = self
                    .upload_draft(backend.as_ref(), account_id, &path, &id)
                    .await
                {
                    tracing::warn!(draft = %id, %error, "Entwurf nicht abgelegt");
                    first_error.get_or_insert(error);
                }
            }
        }

        // Erst hier lesen: Das Hochladen hat gerade welche überholt.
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
                        tracing::warn!(cc = cc.id, %error, "Alte Fassung nicht gelöscht");
                        // Ohne Verbindung ist es kein Fehlversuch: Wer einen
                        // Tag offline ist, soll danach keine Reste behalten.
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
            tracing::debug!(draft = id, %error, "Bezug weiter offen");
        }
        // Zeile und Dateien unter EINER Sperre: Sie gehören zur selben
        // Fassung, und deren Nummer wird danach als hochgeladen gemerkt.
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
                // Dieselbe Form wie beim Versand: Wer den Entwurf in einem
                // anderen Programm öffnet, sieht die Signatur mit Logo.
                signature: signature.as_ref(),
                document: document.as_ref(),
                images: &images,
            },
            // Die Blindkopie gehört in den Entwurf: Er geht an niemanden,
            // und ohne sie fehlte sie auf dem anderen Gerät.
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
        tracing::info!(draft = id, revision = draft.revision, "Entwurf abgelegt");
        Ok(())
    }

    /// Holt aus der Bezugsnachricht, was der Entwurf zum Senden braucht.
    /// Ist das schon geschehen oder gibt es keinen Bezug, geschieht nichts.
    /// `netz: false` nimmt nur, was schon auf dem Gerät liegt.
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

    /// Ein Entwurf, der noch lebt. `verschwunden` zählt dazu: Seine Maske
    /// kann hier noch offen sein.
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

    /// Das Dokument eines formatierten Entwurfs und die Bilder, auf die es
    /// zeigt. Bei „Nur Text“ nichts.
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
    // Wir wissen nicht (mehr), wo sie liegt. Eine eigene findet sich über
    // ihre Message-Id. Eine fremde bleibt liegen: lieber ein alter Entwurf
    // zu viel als eine gelöschte fremde Mail.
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

/// Was aus der Rohfassung eines fremden Entwurfs wird.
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
    // Die eigene HTML-Signatur macht einen Entwurf nicht zu einem
    // formatierten: Ihr HTML kommt beim nächsten Bauen wieder dazu, der
    // Rest ist Text. Ihre Textfassung fällt aus dem Text, sonst stünde sie
    // nach dem nächsten Speichern zweimal da.
    let with_signature = html
        .as_deref()
        .is_some_and(|html| html.contains(crate::signature::MARKER));
    // Formatiert ist er, wenn sein HTML mehr ist als der Text in `<p>` plus
    // die eigene Signatur — also alles, was nicht aus `html_mit_signatur`
    // (Klartext mit HTML-Signatur, vor #11452) stammt. Das Dokument liest
    // die Signatur nicht mit (`aus_html` lässt die Marke aus).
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
        // Alle, auch eingebettete Bilder: Was hier fehlte, fehlte nach dem
        // ersten Speichern auch beim Server. Ausser den Bildern der eigenen
        // Signatur — die setzt das nächste Bauen wieder ein.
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

/// Stammt dieses HTML aus `signatur::html_mit_signatur`, also aus Klartext
/// mit eingesetzter HTML-Signatur (vor #11452 oder „Nur Text“)? Dann ist es
/// kein formatierter Entwurf. Formatiert gebaute Mails tragen die Marke am
/// `<body>` (`schreibdokument::html_rahmen`).
fn built_from_plain_text(html: &str) -> bool {
    !html.contains(compose_document::FORMATTED_MARKER)
}

pub(crate) fn absent(id: &str) -> CoreError {
    CoreError::NotFound {
        what: format!("Entwurf {id}"),
    }
}

/// „Max Muster, Eva" statt der ganzen Adressen.
fn recipients_short(field: &str) -> String {
    let names: Vec<String> = compose::valid_addresses(field)
        .into_iter()
        .map(|address| address.name.unwrap_or(address.address))
        .collect();
    if !names.is_empty() {
        return format!("An: {}", names.join(", "));
    }
    match field.trim() {
        "" => "(ohne Empfänger)".to_owned(),
        half_done => format!("An: {half_done}"),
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
        ComposeKind::New => "neu",
        ComposeKind::Reply => "antworten",
        ComposeKind::ReplyAll => "allen_antworten",
        ComposeKind::Forward => "weiterleiten",
    }
}

fn kind_from_text(text: &str) -> ComposeKind {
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
        .expect("Kern")
    }

    async fn account(core: &Core) -> String {
        core.create_account(NewAccount {
            label: "Test".into(),
            address: "ich@beispiel.de".into(),
            sender_name: None,
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                // Antwortet niemand: Diese Tests laufen ohne Netz.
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
        .expect("Konto")
    }

    fn content(account_id: &str, text: &str) -> DraftContent {
        DraftContent {
            account_id: account_id.into(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: "Max Muster <max@beispiel.de>, Ev".into(),
            cc: String::new(),
            bcc: "geheim@beispiel.de".into(),
            subject: "Angebot".into(),
            text: text.into(),
            with_signature: false,
            document: None,
        }
    }

    /// Legt eine Nachricht samt Rohfassung in einen Ordner, wie Abgleich und
    /// Öffnen es täten.
    fn store_message(core: &Core, account_id: &str, path: &str, uid: &str, raw: &str) -> String {
        let folder_id = format!("{account_id}/{path}");
        let id = format!("{folder_id}/{uid}");
        let mut store = core.store().expect("Speicher");
        store
            .save_folder(&folder_id, account_id, path, '/')
            .expect("Ordner");
        store
            .write_messages(&[mail_store::MessageRow {
                id: id.clone(),
                account_id: account_id.into(),
                folder_id,
                server_id: uid.into(),
                message_id: Some(format!("m{uid}@beispiel.de")),
                thread_key: format!("t{uid}"),
                subject: "Frage".into(),
                subject_normalized: "frage".into(),
                from_name: None,
                from_address: "kunde@beispiel.de".into(),
                sent_at: 1_797_000_000_000,
                size: 1,
                flags: String::new(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("Nachricht");
        store
            .write_body(&id, None, None, raw.replace('\n', "\r\n").as_bytes())
            .expect("Körper");
        id
    }

    const WITH_ATTACHMENT: &str = "From: kunde@beispiel.de\nTo: ich@beispiel.de\nSubject: Frage\n\
        Message-ID: <m1@beispiel.de>\nReferences: <m0@beispiel.de>\nMIME-Version: 1.0\n\
        Content-Type: multipart/mixed; boundary=x\n\n--x\nContent-Type: text/plain\n\nHallo\n\
        --x\nContent-Type: application/pdf; name=a.pdf\n\
        Content-Disposition: attachment; filename=a.pdf\n\nPDF\n--x--\n";

    #[tokio::test]
    async fn a_draft_survives_a_restart_without_network() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let written = content(&account_id, "Guten Tag,\n\nhalber Satz");
        core.save_draft("e1".into(), 1, written.clone())
            .await
            .expect("speichern");
        core.attach_to_draft(
            "e1".into(),
            vec![DraftFile {
                file_name: "plan.txt".into(),
                media_type: None,
                content: b"Plan".to_vec(),
            }],
        )
        .await
        .expect("anhängen");
        // Der Server ist nicht da — das darf den Entwurf nicht kosten.
        assert!(core.sync_drafts(account_id.clone()).await.is_err());
        drop(core);

        let core = core_in(dir.path());
        let folder_id = format!("{account_id}/Drafts");
        let list = core.drafts(folder_id.clone()).await.expect("Liste");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].participants, ["An: Max Muster"]);
        let image = list[0].sender_avatar.as_ref().expect("Bild des Empfängers");
        assert_eq!(image.initials, "MM");
        assert!(list[0].has_attachment);
        let pending = core
            .open_draft(folder_id, list[0].thread_id.clone())
            .await
            .expect("öffnen");
        assert_eq!(pending.content, written, "auch das halb fertige An-Feld");
        assert_eq!(pending.state, 1);
        assert_eq!(pending.attachments[0].file_name, "plan.txt");
    }

    #[tokio::test]
    async fn discarded_is_gone_and_stays_gone() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.save_draft("e1".into(), 1, content(&account_id, "eins"))
            .await
            .expect("speichern");
        core.discard_draft("e1".into()).await.expect("verwerfen");
        core.save_draft("e1".into(), 2, content(&account_id, "Nachzügler"))
            .await
            .expect("kein Fehler");
        assert!(
            core.drafts(format!("{account_id}/Drafts"))
                .await
                .expect("Liste")
                .is_empty()
        );
        assert!(core.send_draft("e1".into()).await.is_err());
    }

    #[tokio::test]
    async fn the_reference_holds_even_when_the_original_is_gone() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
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
            .expect("speichern");
        }
        core.store()
            .expect("Speicher")
            .forget_message(&original)
            .expect("archiviert");

        let response = core.draft_row("a").expect("Antwort");
        assert_eq!(response.in_reply_to.as_deref(), Some("m1@beispiel.de"));
        assert_eq!(read_chain(&response.chain_json), ["m0@beispiel.de"]);
        assert!(
            !response.has_attachment,
            "wer antwortet, schickt nichts zurück"
        );
        // Die Anhänge des Originals, einmal — auch nach einem zweiten Versuch.
        core.adopt_reference("w", true).await.expect("zweites Mal");
        let attachments = core.draft_attachments("w").expect("Anhänge");
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].file_name, "a.pdf");
    }

    #[tokio::test]
    async fn without_the_original_the_text_is_still_safe() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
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
        .expect("speichern");
        assert_eq!(core.draft_row("a").expect("da").fields.text, "Antwort");
        // Gesendet wird so nicht: Beim Empfänger wäre es ein neues Gespräch.
        assert!(matches!(
            core.send_draft("a".into()).await,
            Err(CoreError::NotFound { .. })
        ));
    }

    #[tokio::test]
    async fn a_draft_from_another_device_becomes_our_own() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let local_id = store_message(
            &core,
            &account_id,
            "Drafts",
            "5",
            "From: ich@beispiel.de\nTo: \"Muster, Max\" <max@beispiel.de>\n\
             Bcc: chef@beispiel.de\nSubject: Re: Frage\nIn-Reply-To: <m1@beispiel.de>\n\
             References: <m0@beispiel.de> <m1@beispiel.de>\nMIME-Version: 1.0\n\
             Content-Type: text/html; charset=utf-8\n\n<p>Guten <b>Tag</b></p>\n",
        );
        let folder_id = format!("{account_id}/Drafts");
        let list = core.drafts(folder_id.clone()).await.expect("Liste");
        assert_eq!(list[0].thread_id, local_id);
        assert_eq!(list[0].participants, ["An: Muster, Max"]);

        // Auch über die Gesprächskennung, wie ein Suchtreffer sie trägt.
        let pending = core
            .open_draft(folder_id.clone(), "t5".into())
            .await
            .expect("öffnen");
        assert_eq!(pending.content.to, "\"Muster, Max\" <max@beispiel.de>");
        assert_eq!(pending.content.bcc, "chef@beispiel.de");
        assert_eq!(pending.content.kind, ComposeKind::Reply);
        assert!(pending.content.text.contains("Guten Tag"));
        // Seit #11452 bleibt die Formatierung erhalten (vorher: verloren).
        assert!(!pending.loses_formatting);
        let document = pending.content.document.clone().expect("formatiert");
        assert!(
            document.blocks[0]
                .runs
                .iter()
                .any(|run| run.bold && run.text == "Tag")
        );
        let row = core.draft_row(&pending.id).expect("Zeile");
        assert_eq!(row.in_reply_to.as_deref(), Some("m1@beispiel.de"));

        // Öffnen allein ändert nichts, und ein zweites Mal ist derselbe.
        assert!(
            core.store()
                .expect("Speicher")
                .drafts_to_upload(&account_id)
                .expect("offene")
                .is_empty()
        );
        let list = core.drafts(folder_id.clone()).await.expect("Liste");
        assert_eq!(list.len(), 1);
        let again = core.open_draft(folder_id, local_id).await.expect("wieder");
        assert_eq!(again.id, pending.id);
    }

    #[tokio::test]
    async fn the_server_copy_comes_back_unchanged() {
        let text = "Grüße,\n  eingerückt  \n\n.\nFrom hier\n-- \nBastian\n\n> Zitat";
        let to = compose::valid_addresses("Max <max@beispiel.de>, halb");
        let blind = compose::valid_addresses("chef@beispiel.de");
        let raw = compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.de",
                to: &to,
                cc: &[],
                bcc: &blind,
                subject: "Übersicht",
                text,
                reference: Some("m1@beispiel.de"),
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
        let read = read_draft(&raw).expect("lesen");
        assert_eq!(read.fields.text, text);
        assert_eq!(read.fields.subject, "Übersicht");
        assert_eq!(read.fields.to, "Max <max@beispiel.de>");
        assert_eq!(read.fields.bcc, "chef@beispiel.de");
        assert_eq!(read.reply_to_id.as_deref(), Some("m1@beispiel.de"));
        assert!(read.fields.html.is_none());
    }

    #[tokio::test]
    async fn too_large_attachments_never_enter_the_draft() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.save_draft("e".into(), 1, content(&account_id, "x"))
            .await
            .expect("speichern");
        let partial = || DraftFile {
            file_name: "halb.bin".into(),
            media_type: None,
            content: vec![0; 15 * 1024 * 1024],
        };
        let attachments = core
            .attach_to_draft("e".into(), vec![partial()])
            .await
            .expect("eine passt");
        assert!(
            core.attach_to_draft("e".into(), vec![partial()])
                .await
                .is_err()
        );
        assert_eq!(core.draft_attachments("e").expect("Anhänge").len(), 1);
        let rest = core
            .remove_draft_attachment("e".into(), attachments[0].id.clone())
            .await
            .expect("entfernen");
        assert!(rest.is_empty());
    }

    #[tokio::test]
    async fn the_signature_is_in_every_template() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let original = store_message(&core, &account_id, "INBOX", "1", WITH_ATTACHMENT);
        let template =
            |kind| core.compose_template(account_id.clone(), kind, Some(original.clone()));
        assert_eq!(
            template(ComposeKind::New).await.expect("leer").signature,
            None
        );

        core.set_signature(
            account_id.clone(),
            Some("Viele Grüße\r\nBastian\n\n".into()),
        )
        .await
        .expect("setzen");
        for kind in [ComposeKind::New, ComposeKind::Reply, ComposeKind::Forward] {
            assert_eq!(
                template(kind).await.expect("Vorlage").signature.as_deref(),
                Some("-- \nViele Grüße\nBastian")
            );
        }
        assert_eq!(
            core.account_settings(account_id.clone())
                .await
                .expect("Einstellungen")
                .signature
                .as_deref(),
            Some("Viele Grüße\nBastian")
        );
        core.set_signature(account_id.clone(), Some("  \n".into()))
            .await
            .expect("leeren");
        assert_eq!(
            template(ComposeKind::New).await.expect("leer").signature,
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

    /// Eine HTML-Signatur mit Logo: bereinigt gespeichert, nicht im Text der
    /// Vorlage, beim Bauen als alternative + related mit passender cid, und
    /// beim Wiederöffnen des Entwurfs nicht doppelt.
    #[tokio::test]
    async fn an_html_signature_goes_out_with_logo_and_does_not_come_back_twice() {
        use crate::signature::SignatureKind;

        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_signature(account_id.clone(), Some("Alter Text".into()))
            .await
            .expect("Text");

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
        assert_eq!(signature.text.as_deref(), Some("Alter Text"), "Text bleibt");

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
            .expect("Bild");
        assert_eq!(signature.images.len(), 1);
        let cid = signature.images[0].content_id.clone();
        let html = signature.html.clone().expect("HTML");
        assert!(html.contains(&format!("src=\"cid:{cid}\"")), "{html}");
        assert!(
            html.contains("width=\"600\" height=\"200\""),
            "Retina halbiert: {html}"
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
            .expect_err("zu groß");
        assert!(too_large.to_string().contains("4000 × 3000"), "{too_large}");

        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("Vorlage");
        assert!(template.html_signature);
        assert_eq!(template.signature, None, "nicht im Text");

        // Gebaut wie beim Versand: mit Anhang, mit Zitat.
        let part = core
            .signature_part(&account_id, true)
            .expect("lesen")
            .expect("da");
        assert!(
            core.signature_part(&account_id, false)
                .expect("lesen")
                .is_none()
        );
        let text = "Danke!\n\nAm 13.12.2026 um 10:00 schrieb k@beispiel.de:\n> Hallo";
        let to = compose::valid_addresses("max@beispiel.de");
        let attachments = vec![Attachment {
            file_name: "angebot.pdf".into(),
            media_type: "application/pdf".into(),
            content: b"%PDF-1.4".to_vec(),
        }];
        let raw = compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.de",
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
                .unwrap_or_else(|| panic!("{what} fehlt:\n{source}"))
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
            "Aufbau stimmt nicht: {order:?}\n{source}"
        );
        assert!(source.contains(&format!("Content-ID: <{cid}>")), "{source}");

        let message = MessageParser::default().parse(&raw).expect("zerlegbar");
        let html_part = message.body_html(0).expect("HTML-Teil");
        assert!(html_part.contains(&format!("cid:{cid}")), "{html_part}");
        let sig = html_part
            .find("Bastian Henneberg")
            .expect("Signatur im HTML");
        assert!(html_part.find("Danke!").expect("Text") < sig);
        assert!(sig < html_part.find("<blockquote").expect("Zitat"));
        let plain_text = message.body_text(0).expect("Textteil");
        assert!(
            plain_text.contains("Danke!\n\n-- \nBastian Henneberg\nPeppermint Digital\n\nAm 13.12.2026")
                || plain_text.contains(
                    "Danke!\r\n\r\n-- \r\nBastian Henneberg\r\nPeppermint Digital\r\n\r\nAm 13.12.2026"
                ),
            "{plain_text:?}"
        );
        // Beim Lesen ist das Logo kein Anhang, die PDF schon.
        let parsed = body::parse(&raw, "n").expect("zerlegt");
        let visible: Vec<_> = parsed.attachments.iter().filter(|a| !a.inline).collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].file_name, "angebot.pdf");

        // Wiederöffnen (Entwurf vom Server): Text ohne Signatur, Signatur an,
        // das Logo kein Anhang.
        let read = read_draft(&raw).expect("lesen");
        assert_eq!(read.fields.text, text);
        assert!(read.fields.with_signature);
        assert!(
            read.fields.html.is_none(),
            "die eigene Signatur ist keine Formatierung"
        );
        assert_eq!(read.attachments.len(), 1);
        assert_eq!(read.attachments[0].file_name, "angebot.pdf");

        // Zurück auf Text: Die Vorlage hat wieder die Klartext-Signatur.
        core.set_signature_kind(account_id.clone(), SignatureKind::Text)
            .await
            .expect("Text");
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("Vorlage");
        assert!(!template.html_signature);
        assert_eq!(template.signature.as_deref(), Some("-- \nAlter Text"));
        assert!(
            core.signature_part(&account_id, true)
                .expect("lesen")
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

    /// Ein formatiertes Dokument mit Liste, Verweis und Bild im Text.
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
                        link: Some("https://peppermint.de".into()),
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
            to: "max@beispiel.de".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Formatiert".into(),
            text: String::new(),
            with_signature,
            document: Some(document),
        }
    }

    /// Baut einen gespeicherten Entwurf so, wie Versand und Server-Kopie es
    /// tun.
    async fn built(core: &Core, draft_id: &str) -> Vec<u8> {
        let row = core.draft_row(draft_id).expect("Zeile");
        let (document, images) = core.document_and_images_for_test(&row);
        let signature = core
            .signature_part(&row.account_id, row.fields.with_signature)
            .expect("Signatur");
        let attachments = as_attachments(
            core.store()
                .expect("Speicher")
                .draft_file_contents(draft_id)
                .expect("Dateien"),
        );
        let to = compose::valid_addresses(&row.fields.to);
        compose::build_with_id(
            &compose::Outcome {
                from_name: None,
                from_address: "ich@beispiel.de",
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
            self.document_and_images(row).expect("Dokument")
        }
    }

    /// Formatiert geschrieben, mit Bild im Text, Signatur mit Logo und
    /// Anhang: der Aufbau der Mail, die Content-IDs, die Textfassung — und
    /// der Entwurf kommt lokal wie vom Server als dasselbe Dokument zurück,
    /// ohne doppelte Signatur.
    #[tokio::test]
    async fn formatted_with_image_signature_logo_and_attachment() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_html_signature(
            account_id.clone(),
            "<p><b>Bastian</b> · Peppermint</p>".into(),
        )
        .await
        .expect("Signatur");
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
            .expect("Logo");
        let logo_cid = signature.images[0].content_id.clone();
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("Vorlage");
        assert!(template.formatted && template.html_signature);

        let embedded = compose_document::prepare_image(DraftFile {
            file_name: "diagramm.png".into(),
            media_type: None,
            content: png(800, 400),
        })
        .expect("Bild");
        let image_cid = embedded.image.content_id.clone();
        let document = formatted_document(&embedded.inline);
        // Erst speichern, dann das Bild ablegen, dann das Dokument mit Bild.
        core.save_draft(
            "f".into(),
            1,
            formatted(&account_id, ComposeDocument::default(), true),
        )
        .await
        .expect("anlegen");
        core.save_draft_images("f".into(), vec![embedded.image.clone()])
            .await
            .expect("Bild ablegen");
        core.save_draft(
            "f".into(),
            2,
            formatted(&account_id, document.clone(), true),
        )
        .await
        .expect("speichern");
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
            .expect("Anhang");
        assert_eq!(attachments.len(), 1, "Das Bild im Text ist kein Anhang");

        let raw = built(&core, "f").await;
        let source = String::from_utf8_lossy(&raw).into_owned();
        let position = |what: &str| {
            source
                .find(what)
                .unwrap_or_else(|| panic!("{what} fehlt:\n{source}"))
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
            "Aufbau stimmt nicht: {order:?}\n{source}"
        );
        let message = MessageParser::default().parse(&raw).expect("zerlegbar");
        let html = message.body_html(0).expect("HTML-Teil");
        for part in [
            "<b>Welt</b>",
            "<li>erstens",
            "<a href=\"https://peppermint.de\">unsere Seite</a>",
            &format!("src=\"cid:{image_cid}\""),
            &format!("cid:{logo_cid}"),
        ] {
            assert!(html.contains(part), "{part} fehlt:\n{html}");
        }
        let text = message
            .body_text(0)
            .expect("Textteil")
            .replace("\r\n", "\n");
        assert!(
            text.contains(
                "Hallo Welt\n- erstens\n- zweitens\nunsere Seite <https://peppermint.de> [diagramm]\n\n-- \nBastian · Peppermint"
            ),
            "{text:?}"
        );
        // Beim Empfänger: ein Anhang, zwei eingebettete Bilder.
        let parsed = body::parse(&raw, "n").expect("zerlegt");
        let visible: Vec<_> = parsed.attachments.iter().filter(|a| !a.inline).collect();
        assert_eq!(visible.len(), 1, "{:?}", parsed.attachments);

        // Lokal wieder öffnen: dasselbe Dokument, das Bild zum Zeichnen.
        let pending = core
            .open_draft(format!("{account_id}/Drafts"), format!("{OWN}f"))
            .await
            .expect("öffnen");
        assert_eq!(pending.content.document.as_ref(), Some(&document));
        assert_eq!(pending.images.len(), 1);
        assert_eq!(pending.images[0].content_id, image_cid);
        assert!(pending.content.with_signature);

        // Vom Server wieder öffnen: dasselbe Dokument, ohne Signatur darin,
        // das Bild als Bild, das Logo gar nicht, die PDF als Anhang.
        let read = read_draft(&raw).expect("lesen");
        assert!(read.fields.with_signature);
        let html = read.fields.html.as_deref().expect("formatiert");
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

        // Noch einmal gebaut steht die Signatur genau einmal darin.
        let local_id = store_message(
            &core,
            &account_id,
            "Drafts",
            "9",
            &source
                .replace("\r\n", "\n")
                .replace("entwurf.f.1@rustymail", "fremd.1@beispiel.de"),
        );
        let again = core
            .open_draft(format!("{account_id}/Drafts"), local_id)
            .await
            .expect("vom Server");
        assert_eq!(again.content.document.as_ref(), Some(&document));
        let raw2 = built(&core, &again.id).await;
        let html2 = MessageParser::default()
            .parse(&raw2)
            .expect("zerlegbar")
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

    /// Eine Antwort zitiert das HTML-Original formatiert: Fettes bleibt
    /// fett, eine Liste eine Liste, eine Tabelle bewahrt — und Skripte
    /// kommen nicht mit.
    #[tokio::test]
    async fn a_reply_quotes_the_html_original() {
        use compose_document::BlockKind;
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        let original = store_message(
            &core,
            &account_id,
            "INBOX",
            "3",
            "From: kunde@beispiel.de\nTo: ich@beispiel.de\nSubject: Angebot\n\
             Message-ID: <h1@beispiel.de>\nMIME-Version: 1.0\n\
             Content-Type: text/html; charset=utf-8\n\n\
             <p>Bitte <b>bis Freitag</b>:</p><ul><li>Preis</li><li>Termin</li></ul>\
             <table><tr><td>Zeile</td></tr></table><script>alert(1)</script>\
             <img src=\"cid:fremd@x\" alt=\"Logo\">\n",
        );
        let template = core
            .compose_template(account_id.clone(), ComposeKind::Reply, Some(original))
            .await
            .expect("Vorlage");
        let quote = template.quote.expect("Zitat");
        let document = compose_document::quote_document(
            true,
            template.signature.clone(),
            "Am 15.12.2026 um 10:00 schrieb kunde@beispiel.de:".into(),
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
            "Bilder des Originals gehen nicht mit"
        );

        let mut content = formatted(&account_id, document, template.html_signature);
        content.kind = ComposeKind::Reply;
        core.save_draft("z".into(), 1, content)
            .await
            .expect("speichern");
        let raw = built(&core, "z").await;
        let message = MessageParser::default().parse(&raw).expect("zerlegbar");
        let html = message.body_html(0).expect("HTML");
        assert!(html.contains("<blockquote type=\"cite\""), "{html}");
        assert!(html.contains("<b>bis Freitag</b>"), "{html}");
        assert!(html.contains("<table>"), "{html}");
        assert!(!html.contains("alert"), "{html}");
        let text = message.body_text(0).expect("Text").replace("\r\n", "\n");
        assert!(
            text.contains("> Bitte bis Freitag:\n>\n> - Preis\n> - Termin\n> Zeile\n> [Logo]"),
            "{text}"
        );
    }

    /// „Nur Text“ als Grundeinstellung: Die Vorlage trägt die HTML-Signatur
    /// als Text, und die Mail geht als reiner `text/plain`.
    #[tokio::test]
    async fn text_only_goes_as_plain_text() {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = core_in(dir.path());
        let account_id = account(&core).await;
        core.set_html_signature(account_id.clone(), "<p><b>Bastian</b></p>".into())
            .await
            .expect("Signatur");
        assert!(
            core.compose_format(account_id.clone())
                .await
                .expect("lesen")
        );
        core.set_compose_format(account_id.clone(), false)
            .await
            .expect("Nur Text");
        let template = core
            .compose_template(account_id.clone(), ComposeKind::New, None)
            .await
            .expect("Vorlage");
        assert!(!template.formatted);
        assert!(!template.html_signature);
        assert_eq!(template.signature.as_deref(), Some("-- \nBastian"));
        let mut content = formatted(&account_id, ComposeDocument::default(), false);
        content.document = None;
        content.text = format!("Hallo\n\n{}", template.signature.unwrap_or_default());
        core.save_draft("t".into(), 1, content)
            .await
            .expect("speichern");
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
