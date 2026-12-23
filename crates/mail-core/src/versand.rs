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

use crate::entwurf::{EIGENER, als_beilagen, kette_lesen, nicht_da};
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms, folder_with_role, speicherfehler};
use crate::schreiben;

/// Die Stellen des Sendewegs, an denen ein Test die App „sterben" lässt
/// (`absturz_vormerken`, nur mit `test-support`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sendestelle {
    /// Der Versuch ist vermerkt, eingeliefert ist noch nichts.
    Vorgemerkt,
    /// Der Server hat die Mail angenommen; „Gesendet" kennt sie noch nicht.
    Eingeliefert,
    /// Sie liegt in „Gesendet"; der Entwurf steht noch.
    Abgelegt,
}

#[cfg(feature = "test-support")]
static ABSTURZ: std::sync::Mutex<Vec<(String, Sendestelle)>> = std::sync::Mutex::new(Vec::new());

/// Nur für Tests: Beim nächsten Senden dieses Entwurfs bricht der Kern an
/// `stelle` ab, ohne irgendetwas aufzuräumen — wie ein Absturz. Danach gilt
/// der Haken nicht mehr.
#[cfg(feature = "test-support")]
pub fn absturz_vormerken(entwurf_id: &str, stelle: Sendestelle) {
    ABSTURZ
        .lock()
        .expect("Absturzhaken")
        .push((entwurf_id.to_owned(), stelle));
}

/// Gibt `Err` zurück, wenn ein Test an dieser Stelle einen Absturz verlangt.
/// Ohne `test-support` tut es nichts.
#[allow(unused_variables)]
pub(crate) fn haken(kennung: &str, stelle: Sendestelle) -> Ergebnis<()> {
    #[cfg(feature = "test-support")]
    {
        let mut vorgemerkt = ABSTURZ.lock().expect("Absturzhaken");
        if let Some(stelle_im_haken) = vorgemerkt
            .iter()
            .position(|(id, wo)| *wo == stelle && kennung.starts_with(&format!("versand.{id}.")))
        {
            vorgemerkt.remove(stelle_im_haken);
            return Err(Fehler::Speicher {
                grund: format!("Absturz nachgestellt: {stelle:?}"),
            });
        }
    }
    Ok(())
}

/// Die Message-Id eines Sendeversuchs, ohne spitze Klammern. Je Versuch
/// einmalig; der Entwurf steckt darin, damit ein Test seinen Haken findet.
fn kennung(entwurf_id: &str, am: i64) -> String {
    format!("versand.{entwurf_id}.{am}@rustymail")
}

fn sperre_fuer(entwurf_id: &str) -> String {
    format!("versand:{entwurf_id}")
}

/// Was die Suche in „Gesendet" ergab.
enum Befund {
    Gesendet,
    Unklar,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Schickt einen gespeicherten Entwurf ab. Danach gibt es ihn nicht mehr;
    /// scheitert der Versand, bleibt er, wie er war. Die Kopie beim Server
    /// räumt das nächste `entwuerfe_abgleichen` weg.
    ///
    /// Steht von einem früheren Versuch noch offen, ob die Mail draussen ist
    /// (die App starb dabei), sendet er NICHT: Liegt sie in „Gesendet", wird
    /// der Entwurf still beendet und `Ok` zurückgegeben; sonst kommt
    /// `Fehler::VersandUnklar`, und die Person entscheidet über
    /// `entwurf_versand_klaeren`.
    pub async fn entwurf_senden(&self, entwurf_id: String) -> Ergebnis<()> {
        let sperre = self.abgleich_sperre(&sperre_fuer(&entwurf_id))?;
        let Ok(_sendet) = sperre.try_lock() else {
            return Err(Fehler::Eingabe {
                grund: "Diese Mail wird gerade gesendet.".into(),
            });
        };

        self.bezug_uebernehmen(&entwurf_id, true).await?;
        let entwurf = self.entwurf_zeile(&entwurf_id)?;
        if let Some(versand) = &entwurf.submission {
            return match self.nachsehen(&entwurf.account_id, versand).await? {
                Befund::Gesendet => self.als_gesendet_beenden(&entwurf_id),
                Befund::Unklar => Err(Fehler::VersandUnklar { seit: versand.at }),
            };
        }

        let an = schreiben::adressen_lesen(&entwurf.fields.to)?;
        let kopie = schreiben::adressen_lesen(&entwurf.fields.cc)?;
        let blindkopie = schreiben::adressen_lesen(&entwurf.fields.bcc)?;
        if an.is_empty() && kopie.is_empty() && blindkopie.is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Die Mail hat noch keinen Empfänger.".into(),
            });
        }
        let beilagen = als_beilagen(
            self.speicher()?
                .draft_file_contents(&entwurf_id)
                .map_err(speicherfehler)?,
        );
        schreiben::groesse_pruefen(&beilagen)?;
        let konto = self.konto_zeile(&entwurf.account_id)?;
        let kette = kette_lesen(&entwurf.chain_json);
        let signatur = self.signaturteil(&entwurf.account_id, entwurf.fields.with_signature)?;
        let (dokument, bilder) = self.dokument_und_bilder(&entwurf)?;

        let am = jetzt_ms();
        let kennung = kennung(&entwurf_id, am);
        if !self
            .speicher()?
            .schedule_draft_submission(&entwurf_id, &kennung, am)
            .map_err(speicherfehler)?
        {
            return Err(nicht_da(&entwurf_id));
        }
        haken(&kennung, Sendestelle::Vorgemerkt)?;

        let eingeliefert = self
            .einliefern_als(
                &konto,
                &schreiben::Ausgang {
                    von_name: konto.sender_name.as_deref(),
                    von_adresse: &konto.address,
                    an: &an,
                    kopie: &kopie,
                    blindkopie: &blindkopie,
                    betreff: &entwurf.fields.subject,
                    text: &entwurf.fields.text,
                    bezug: entwurf.in_reply_to.as_deref(),
                    references: &kette,
                    beilagen: &beilagen,
                    gesendet_am: am,
                    signatur: signatur.as_ref(),
                    dokument: dokument.as_ref(),
                    bilder: &bilder,
                },
                &kennung,
            )
            .await;
        if let Err(fehler) = eingeliefert {
            // Nachgestellter Absturz: nichts aufräumen, wie im echten Fall.
            #[cfg(feature = "test-support")]
            if matches!(&fehler, Fehler::Speicher { grund } if grund.starts_with("Absturz nachgestellt"))
            {
                return Err(fehler);
            }
            // Der Server hat abgelehnt oder war nicht da: Die Person sieht
            // den Fehler und sendet, wenn sie will, selbst noch einmal.
            self.speicher()?
                .forget_draft_submission(&entwurf_id)
                .map_err(speicherfehler)?;
            return Err(fehler);
        }
        haken(&kennung, Sendestelle::Abgelegt)?;
        self.als_gesendet_beenden(&entwurf_id)
    }

    /// Die Antwort der Person auf `Fehler::VersandUnklar`. `gesendet`: Die
    /// Mail ist angekommen — der Entwurf wird beendet. Sonst wird er wieder
    /// ein gewöhnlicher Entwurf und kann gesendet werden.
    pub async fn entwurf_versand_klaeren(
        &self,
        entwurf_id: String,
        gesendet: bool,
    ) -> Ergebnis<()> {
        let sperre = self.abgleich_sperre(&sperre_fuer(&entwurf_id))?;
        let Ok(_frei) = sperre.try_lock() else {
            return Err(Fehler::Eingabe {
                grund: "Diese Mail wird gerade gesendet.".into(),
            });
        };
        if gesendet {
            self.als_gesendet_beenden(&entwurf_id)
        } else {
            self.speicher()?
                .forget_draft_submission(&entwurf_id)
                .map_err(speicherfehler)
        }
    }
}

impl Kern {
    /// `abgebrochene_versuche_klaeren`, und die Oberfläche erfährt, welche
    /// Entwürfe damit aus der Liste gehen.
    pub(crate) async fn abgebrochene_versuche_melden(&self, konto_id: &str) -> Ergebnis<()> {
        let beendet = self.abgebrochene_versuche_klaeren(konto_id).await?;
        if beendet.is_empty() {
            return Ok(());
        }
        let ordner = self.backend(konto_id)?.folders().await?;
        if let Some(pfad) = folder_with_role(&ordner, "drafts") {
            self.hoerer.hoere(crate::ereignis::Ereignis::ZeilenWeg {
                ordner_id: format!("{konto_id}/{pfad}"),
                thread_ids: beendet
                    .into_iter()
                    .map(|id| format!("{EIGENER}{id}"))
                    .collect(),
            });
        }
        Ok(())
    }

    /// Für jeden Abgleich: Versuche, die ein früherer Lauf der App nicht zu
    /// Ende brachte. Liegt die Mail in „Gesendet", ist der Entwurf fertig;
    /// sonst bleibt er mit seinem Hinweis stehen. Gibt die beendeten zurück.
    pub(crate) async fn abgebrochene_versuche_klaeren(
        &self,
        konto_id: &str,
    ) -> Ergebnis<Vec<String>> {
        let offen = self
            .speicher()?
            .drafts_in_submission(konto_id)
            .map_err(speicherfehler)?;
        let mut beendet = Vec::new();
        for (id, versand) in offen {
            let sperre = self.abgleich_sperre(&sperre_fuer(&id))?;
            // Läuft gerade: kein abgebrochener Versuch.
            let Ok(_frei) = sperre.try_lock() else {
                continue;
            };
            // Nachsehen, ob der Versuch noch steht: Zwischen Liste und Sperre
            // kann er zu Ende gegangen sein.
            let noch = self
                .speicher()?
                .draft(&id)
                .map_err(speicherfehler)?
                .and_then(|zeile| zeile.submission);
            if noch.as_ref() != Some(&versand) {
                continue;
            }
            if let Befund::Gesendet = self.nachsehen(konto_id, &versand).await? {
                tracing::info!(entwurf = %id, "abgebrochener Versand war angekommen");
                self.als_gesendet_beenden(&id)?;
                beendet.push(id);
            }
        }
        Ok(beendet)
    }

    /// Liegt die Mail dieses Versuchs in „Gesendet"? Gmail und Microsoft
    /// legen selbst ab, alle anderen tut es der Kern — in beiden Fällen
    /// unter der Message-Id des Versuchs.
    async fn nachsehen(&self, konto_id: &str, versand: &Submission) -> Ergebnis<Befund> {
        let backend = self.backend(konto_id)?;
        let ordner = backend.folders().await?;
        let Some(gesendet) = gesendet_ordner(&ordner) else {
            return Ok(Befund::Unklar);
        };
        let gefunden = gefunden_in(backend.as_ref(), &gesendet, &versand.message_id).await?;
        Ok(if gefunden {
            Befund::Gesendet
        } else {
            Befund::Unklar
        })
    }

    fn als_gesendet_beenden(&self, entwurf_id: &str) -> Ergebnis<()> {
        // Ab hier ist die Mail weg. Ein Fehler beim Aufräumen darf daraus
        // keinen gescheiterten Versand machen — sonst sendet jemand zweimal.
        // Der Vermerk bleibt dann stehen, und der nächste Abgleich findet
        // die Mail in „Gesendet".
        let beendet = self.speicher().and_then(|mut speicher| {
            speicher
                .finish_draft(entwurf_id, jetzt_ms())
                .map_err(speicherfehler)
        });
        if let Err(fehler) = beendet {
            tracing::error!(%entwurf_id, %fehler, "Gesendeter Entwurf blieb stehen");
            self.hoerer.hoere(crate::ereignis::Ereignis::Stoerung {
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
fn gesendet_ordner(ordner: &[mail_proto::Folder]) -> Option<String> {
    folder_with_role(ordner, "sent")
}

/// Nur ein Fund zählt. „Nicht da" sagt hier nichts: Die Kopie kann noch
/// fehlen, obwohl die Mail hinaus ist.
async fn gefunden_in(backend: &dyn AccountBackend, pfad: &str, message_id: &str) -> Ergebnis<bool> {
    Ok(matches!(
        backend.find_by_message_id(pfad, message_id).await?,
        mail_proto::Lookup::Found(_)
    ))
}

#[cfg(test)]
mod tests {
    use super::gesendet_ordner;

    fn ordner(pfad: &str, rolle: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: pfad.into(),
            name: pfad.rsplit('/').next().unwrap_or(pfad).into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: rolle.map(str::to_owned),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn bei_gmail_wird_in_sent_mail_gesucht_nicht_in_all_mail() {
        // So listet Gmail (englisch); ein eigenes Label „Sent“ ohne Rolle
        // darf nicht gewinnen.
        let liste = [
            ordner("INBOX", None),
            ordner("Sent", None),
            ordner("[Gmail]/All Mail", Some("all")),
            ordner("[Gmail]/Drafts", Some("drafts")),
            ordner("[Gmail]/Sent Mail", Some("sent")),
        ];
        assert_eq!(
            gesendet_ordner(&liste).as_deref(),
            Some("[Gmail]/Sent Mail")
        );
        // Deutsch eingestellt.
        let liste = [
            ordner("INBOX", None),
            ordner("[Gmail]/Alle Nachrichten", Some("all")),
            ordner("[Gmail]/Gesendet", Some("sent")),
        ];
        assert_eq!(gesendet_ordner(&liste).as_deref(), Some("[Gmail]/Gesendet"));
    }

    #[test]
    fn bei_outlook_wird_in_gesendete_elemente_gesucht() {
        let liste = [
            ordner("INBOX", None),
            ordner("Archive", Some("archive")),
            ordner("Sent Items", Some("sent")),
        ];
        assert_eq!(gesendet_ordner(&liste).as_deref(), Some("Sent Items"));
        // Ein Exchange ohne SPECIAL-USE, deutsch.
        let liste = [
            ordner("INBOX", None),
            ordner("Entwürfe", None),
            ordner("Gesendete Elemente", None),
        ];
        assert_eq!(
            gesendet_ordner(&liste).as_deref(),
            Some("Gesendete Elemente")
        );
    }

    #[test]
    fn ohne_gesendet_ordner_bleibt_es_unklar() {
        let liste = [ordner("INBOX", None), ordner("Drafts", None)];
        assert_eq!(gesendet_ordner(&liste), None);
    }
}
