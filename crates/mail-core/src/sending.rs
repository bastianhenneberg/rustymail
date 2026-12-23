//! Senden ohne Doppelversand (Bug #1851).
//!
//! Einen Entwurf senden heisst: einliefern, in „Gesendet" ablegen, den
//! Entwurf beenden. Stirbt die App mitten darin, weiss niemand, wie weit sie
//! kam — und ein zweites Senden verschickt die Mail womöglich zweimal.
//!
//! Deshalb steht VOR dem Einliefern in der Datenbank, unter welcher
//! Message-Id der Entwurf hinausgeht (`versand_message_id`). Diese Kennung
//! trägt auch die Kopie in „Gesendet". Wer einen solchen Entwurf wiederfindet
//! — der nächste Abgleich oder ein neuer Druck auf „Senden" —, sieht dort
//! nach:
//!
//! - **Liegt sie in „Gesendet":** Die Mail ist draussen. Der Entwurf wird
//!   beendet, als wäre nichts gewesen.
//! - **Liegt sie dort nicht:** Entweder kam die App nie zum Einliefern, oder
//!   sie starb zwischen Einliefern und Ablegen. Unterscheiden lässt sich das
//!   nicht. Der Entwurf bleibt, trägt einen Hinweis, und die Person
//!   entscheidet (`entwurf_versand_klaeren`). Still noch einmal gesendet wird
//!   nie.
//!
//! Solange in DIESEM Prozess gesendet wird, hält `entwurf_senden` eine
//! Sperre je Entwurf. Ein Abgleich, der währenddessen vorbeikommt, lässt den
//! Versuch in Ruhe — er ist kein abgebrochener, sondern ein laufender.

use mail_proto::AccountBackend;
use mail_store::Submission;

use crate::compose;
use crate::core::{Core, folder_with_role, now_ms, store_error};
use crate::draft::{OWN, absent, as_attachments, read_chain};
use crate::error::{CoreError, Result};

/// Die Stellen des Sendewegs, an denen ein Test die App „sterben" lässt
/// (`absturz_vormerken`, nur mit `test-support`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendStage {
    /// Der Versuch ist vermerkt, eingeliefert ist noch nichts.
    Scheduled,
    /// Der Server hat die Mail angenommen; „Gesendet" kennt sie noch nicht.
    Submitted,
    /// Sie liegt in „Gesendet"; der Entwurf steht noch.
    Filed,
}

#[cfg(feature = "test-support")]
static CRASH: std::sync::Mutex<Vec<(String, SendStage)>> = std::sync::Mutex::new(Vec::new());

/// Nur für Tests: Beim nächsten Senden dieses Entwurfs bricht der Kern an
/// `stelle` ab, ohne irgendetwas aufzuräumen — wie ein Absturz. Danach gilt
/// der Haken nicht mehr.
#[cfg(feature = "test-support")]
pub fn schedule_crash(draft_id: &str, stage: SendStage) {
    CRASH
        .lock()
        .expect("Absturzhaken")
        .push((draft_id.to_owned(), stage));
}

/// Gibt `Err` zurück, wenn ein Test an dieser Stelle einen Absturz verlangt.
/// Ohne `test-support` tut es nichts.
#[allow(unused_variables)]
pub(crate) fn checkpoint(submission_id: &str, stage: SendStage) -> Result<()> {
    #[cfg(feature = "test-support")]
    {
        let mut scheduled = CRASH.lock().expect("Absturzhaken");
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

/// Die Message-Id eines Sendeversuchs, ohne spitze Klammern. Je Versuch
/// einmalig; der Entwurf steckt darin, damit ein Test seinen Haken findet.
fn submission_id(draft_id: &str, at: i64) -> String {
    format!("versand.{draft_id}.{at}@rustymail")
}

fn lock_for(draft_id: &str) -> String {
    format!("versand:{draft_id}")
}

/// Was die Suche in „Gesendet" ergab.
enum Finding {
    Sent,
    Unclear,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Schickt einen gespeicherten Entwurf ab. Danach gibt es ihn nicht mehr;
    /// scheitert der Versand, bleibt er, wie er war. Die Kopie beim Server
    /// räumt das nächste `entwuerfe_abgleichen` weg.
    ///
    /// Steht von einem früheren Versuch noch offen, ob die Mail draussen ist
    /// (die App starb dabei), sendet er NICHT: Liegt sie in „Gesendet", wird
    /// der Entwurf still beendet und `Ok` zurückgegeben; sonst kommt
    /// `Fehler::VersandUnklar`, und die Person entscheidet über
    /// `entwurf_versand_klaeren`.
    pub async fn send_draft(&self, draft_id: String) -> Result<()> {
        let lock = self.sync_lock(&lock_for(&draft_id))?;
        let Ok(_sending) = lock.try_lock() else {
            return Err(CoreError::InvalidInput {
                reason: "Diese Mail wird gerade gesendet.".into(),
            });
        };

        self.adopt_reference(&draft_id, true).await?;
        let draft = self.draft_row(&draft_id)?;
        if let Some(sending) = &draft.submission {
            return match self.check_server(&draft.account_id, sending).await? {
                Finding::Sent => self.finish_as_sent(&draft_id),
                Finding::Unclear => Err(CoreError::SendingUnclear { since: sending.at }),
            };
        }

        let to = compose::read_addresses(&draft.fields.to)?;
        let cc = compose::read_addresses(&draft.fields.cc)?;
        let bcc = compose::read_addresses(&draft.fields.bcc)?;
        if to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: "Die Mail hat noch keinen Empfänger.".into(),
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
            // Nachgestellter Absturz: nichts aufräumen, wie im echten Fall.
            #[cfg(feature = "test-support")]
            if matches!(&error, CoreError::Store { reason } if reason.starts_with("Absturz nachgestellt"))
            {
                return Err(error);
            }
            // Der Server hat abgelehnt oder war nicht da: Die Person sieht
            // den Fehler und sendet, wenn sie will, selbst noch einmal.
            self.store()?
                .forget_draft_submission(&draft_id)
                .map_err(store_error)?;
            return Err(error);
        }
        checkpoint(&submission_id, SendStage::Filed)?;
        self.finish_as_sent(&draft_id)
    }

    /// Die Antwort der Person auf `Fehler::VersandUnklar`. `gesendet`: Die
    /// Mail ist angekommen — der Entwurf wird beendet. Sonst wird er wieder
    /// ein gewöhnlicher Entwurf und kann gesendet werden.
    pub async fn resolve_draft_submission(&self, draft_id: String, sent: bool) -> Result<()> {
        let lock = self.sync_lock(&lock_for(&draft_id))?;
        let Ok(_free) = lock.try_lock() else {
            return Err(CoreError::InvalidInput {
                reason: "Diese Mail wird gerade gesendet.".into(),
            });
        };
        if sent {
            self.finish_as_sent(&draft_id)
        } else {
            self.store()?
                .forget_draft_submission(&draft_id)
                .map_err(store_error)
        }
    }
}

impl Core {
    /// `abgebrochene_versuche_klaeren`, und die Oberfläche erfährt, welche
    /// Entwürfe damit aus der Liste gehen.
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

    /// Für jeden Abgleich: Versuche, die ein früherer Lauf der App nicht zu
    /// Ende brachte. Liegt die Mail in „Gesendet", ist der Entwurf fertig;
    /// sonst bleibt er mit seinem Hinweis stehen. Gibt die beendeten zurück.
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
            // Läuft gerade: kein abgebrochener Versuch.
            let Ok(_free) = lock.try_lock() else {
                continue;
            };
            // Nachsehen, ob der Versuch noch steht: Zwischen Liste und Sperre
            // kann er zu Ende gegangen sein.
            let still = self
                .store()?
                .draft(&id)
                .map_err(store_error)?
                .and_then(|row| row.submission);
            if still.as_ref() != Some(&sending) {
                continue;
            }
            if let Finding::Sent = self.check_server(account_id, &sending).await? {
                tracing::info!(draft = %id, "abgebrochener Versand war angekommen");
                self.finish_as_sent(&id)?;
                finished.push(id);
            }
        }
        Ok(finished)
    }

    /// Liegt die Mail dieses Versuchs in „Gesendet"? Gmail und Microsoft
    /// legen selbst ab, alle anderen tut es der Kern — in beiden Fällen
    /// unter der Message-Id des Versuchs.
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

    fn finish_as_sent(&self, draft_id: &str) -> Result<()> {
        // Ab hier ist die Mail weg. Ein Fehler beim Aufräumen darf daraus
        // keinen gescheiterten Versand machen — sonst sendet jemand zweimal.
        // Der Vermerk bleibt dann stehen, und der nächste Abgleich findet
        // die Mail in „Gesendet".
        let finished = self
            .store()
            .and_then(|mut store| store.finish_draft(draft_id, now_ms()).map_err(store_error));
        if let Err(error) = finished {
            tracing::error!(%draft_id, %error, "Gesendeter Entwurf blieb stehen");
            self.listener.on_event(crate::event::Event::Failure {
                text: "Die Mail ist gesendet, ihr Entwurf ließ sich aber nicht entfernen. \
                       Bitte nicht noch einmal senden."
                    .into(),
            });
        }
        Ok(())
    }
}

/// Wo die Kopie liegt — auch bei Gmail und Microsoft, die selbst ablegen:
/// Erst über SPECIAL-USE `\Sent` („[Gmail]/Sent Mail“, „[Gmail]/Gesendet“,
/// „Sent Items“), dann über den Namen. NICHT „[Gmail]/All Mail“: Dort läge
/// sie zwar auch, aber auch jeder Entwurf mit derselben Kennung.
fn sent_folder(folder: &[mail_proto::Folder]) -> Option<String> {
    folder_with_role(folder, "sent")
}

/// Nur ein Fund zählt. „Nicht da" sagt hier nichts: Die Kopie kann noch
/// fehlen, obwohl die Mail hinaus ist.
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
        // So listet Gmail (englisch); ein eigenes Label „Sent“ ohne Rolle
        // darf nicht gewinnen.
        let list = [
            folder("INBOX", None),
            folder("Sent", None),
            folder("[Gmail]/All Mail", Some("all")),
            folder("[Gmail]/Drafts", Some("drafts")),
            folder("[Gmail]/Sent Mail", Some("sent")),
        ];
        assert_eq!(sent_folder(&list).as_deref(), Some("[Gmail]/Sent Mail"));
        // Deutsch eingestellt.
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
        // Ein Exchange ohne SPECIAL-USE, deutsch.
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
