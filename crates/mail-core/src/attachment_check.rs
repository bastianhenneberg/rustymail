//! Feststellen, welche Nachrichten einen Anhang haben (#11665) — für die
//! Büroklammer in der Liste und den Filter „Mit Anhang", ohne dass jemand die
//! Mail öffnet.
//!
//! Ein Weg für alles: neue Post, nachgeholte und gesuchte Mails und was vor
//! dieser Fassung schon dalag. Wer Nachrichten einordnet, ruft danach
//! `anhaenge_erkennen`; gefragt wird jede genau einmal.
//!
//! Die Frage geht getrennt von den Kopfzeilen hinaus: Eine Antwort auf
//! `BODYSTRUCTURE`, die imap-proto nicht versteht, kann den ganzen Strom
//! abbrechen. Stünde sie in derselben Anfrage, käme ein Ordner mit einer einzigen
//! solchen Mail nie mehr durch den Abgleich. Aus demselben Grund ist ein
//! Fehler hier keiner des Abgleichs: Dann fehlt die Büroklammer bis zum
//! nächsten Mal.

use mail_proto::AccountBackend;
use mail_store::Store;

use crate::body::{self, Parsed};
use crate::core::{Core, store_error};
use crate::error::Result;

/// So viele Nachrichten je Frage.
const BATCH: u32 = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Detected {
    /// So viele Nachrichten tragen jetzt neu eine Büroklammer.
    pub with_attachment: usize,
    /// Es sind noch welche offen.
    pub more: bool,
}

impl Core {
    /// Stellt für die neuesten Nachrichten ohne Befund fest, ob sie einen
    /// Anhang haben, höchstens `schuebe` × 200.
    pub(crate) async fn detect_attachments(
        &self,
        backend: &dyn AccountBackend,
        folder_id: &str,
        path: &str,
        batches: usize,
    ) -> Detected {
        let mut detected = Detected::default();
        // Worauf der Server nichts sagt, bleibt offen und darf den Rest
        // nicht aufhalten.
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
                    tracing::warn!(%folder_id, %error, "Anhänge nicht erkannt");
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
            // Je Nachricht neu gesperrt: Die Liste soll dazwischen lesen
            // können.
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

/// Der Befund aus der Rohfassung, die schon hier liegt. `None`: Sie fehlt
/// oder lässt sich nicht zerlegen.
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

/// Legt die Anhänge einer geladenen Mail ab. Ab hier gilt ihr Befund, gleich
/// was der Server über den Aufbau gesagt hat.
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
