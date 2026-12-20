//! Eine freigegebene Antwort als Entwurf beim Server ablegen — genau einmal.
//!
//! Für den Anschluss an nanohive: Ein Agent schlägt eine Antwort vor, ein
//! Mensch gibt sie frei, und sie soll im Ordner „Entwürfe" liegen, wo jedes
//! Gerät sie findet. Gesendet wird hier nichts.
//!
//! `entwurf_speichern` passt dafür nicht. Es schreibt nur auf dieses Gerät,
//! und das spätere Hochladen wiederholt sich von selbst, jedes Mal unter
//! neuer Message-Id. nanohive verlangt das Gegenteil: einmal versuchen, am
//! Namen wiederfinden, **nie wiederholen**. Lieber fehlt eine Antwort, als
//! dass sie zweimal daliegt.
//!
//! Deshalb steht die Aktion in der Message-Id. Nach einem Absturz sagt
//! `antwort_liegt`, ob der Entwurf noch ankam.

use mail_proto::{Flagge, Kontobackend, Protokollfehler};
use mail_sync::threading;

use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms, ordner_mit_rolle, speicherfehler};
use crate::schreiben;

/// So viele der neuesten Entwürfe werden zusätzlich zur Suche des Servers
/// durchgesehen.
const NACHSEHEN_IN: u32 = 200;

/// Was abzulegen ist. Empfänger und Bezug hat der Aufrufer gespeichert, als
/// er die Mail übergab: Genau diesen Empfänger hat der Mensch freigegeben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Antwortauftrag {
    pub konto_id: String,
    /// Die Id der Aktion bei nanohive. Aus ihr wird die Message-Id.
    pub aktion_id: String,
    /// Wie im Empfängerfeld: `Name <a@b>`, mehrere durch Komma getrennt.
    pub an: String,
    /// Der Betreff der beantworteten Mail. Das „Re:" setzt der Kern davor.
    pub betreff: String,
    /// Der Text ohne Signatur; die des Kontos kommt dazu.
    pub text: String,
    /// Die Message-Id der beantworteten Mail.
    pub antwort_auf: Option<String>,
    /// Deren `References`.
    pub kette: Vec<String>,
}

/// Wie das Ablegen ausging. Ein `Err` daneben heißt immer: Es ist sicher
/// nichts geschehen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Antwortablage {
    Abgelegt,
    /// Beim Ablegen ging etwas schief, und der Entwurf ist nicht zu finden.
    /// Er kann trotzdem daliegen. Ein Mensch sieht nach; noch einmal
    /// ablegen darf man ihn nicht.
    Unklar {
        grund: String,
    },
}

impl Kern {
    /// Legt die Antwort in „Entwürfe" ab. Liegt sie unter dieser Aktion schon
    /// da, geschieht nichts, und die Antwort ist `Abgelegt`.
    ///
    /// Je Aktion einmal zu rufen. Wer nicht weiß, wie ein früherer Aufruf
    /// ausging, fragt `antwort_liegt`: Einen Entwurf, den inzwischen jemand
    /// gesendet oder gelöscht hat, legte ein zweiter Aufruf neu an.
    pub async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage> {
        let message_id = message_id(&auftrag.aktion_id)?;
        let an = schreiben::adressen_lesen(&einzeilig(&auftrag.an))?;
        if an.is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Die Antwort hat keinen Empfänger.".into(),
            });
        }
        if auftrag.text.trim().is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Die Antwort hat keinen Text.".into(),
            });
        }
        let sperre = self.abgleich_sperre(&format!("antwort:{message_id}"))?;
        let _gesperrt = sperre.lock().await;

        let konto = self.konto_zeile(&auftrag.konto_id)?;
        let (text, signatur) = self.text_und_signatur(&auftrag.konto_id, &auftrag.text)?;
        let jetzt = jetzt_ms();
        let roh = schreiben::bauen_mit_kennung(
            &schreiben::Ausgang {
                von_name: konto.absendername.as_deref(),
                von_adresse: &konto.adresse,
                an: &an,
                kopie: &[],
                blindkopie: &[],
                betreff: &schreiben::mit_praefix(
                    &einzeilig(&auftrag.betreff),
                    "Re:",
                    threading::ist_antwort,
                ),
                text: &text,
                bezug: auftrag
                    .antwort_auf
                    .as_deref()
                    .and_then(bezug_sauber)
                    .as_deref(),
                references: &auftrag
                    .kette
                    .iter()
                    .filter_map(|id| bezug_sauber(id))
                    .collect::<Vec<_>>(),
                beilagen: &[],
                gesendet_am: jetzt,
                signatur: signatur.as_ref(),
                dokument: None,
                bilder: &[],
            },
            false,
            &message_id,
        );

        let backend = self.backend(&auftrag.konto_id)?;
        let pfad = match ordner_mit_rolle(&backend.ordner().await?, "drafts") {
            Some(pfad) => pfad,
            None => backend.entwuerfe_ordner_anlegen().await?,
        };
        ablegen(backend.as_ref(), &pfad, &roh, jetzt, &message_id).await
    }

    /// Liegt die Antwort dieser Aktion in „Entwürfe"? Für das Aufräumen nach
    /// einem Absturz: ja heißt erledigt, nein heißt unklar — sie kann auch
    /// schon geändert, gesendet oder gelöscht sein.
    pub async fn antwort_liegt(&self, konto_id: String, aktion_id: String) -> Ergebnis<bool> {
        let message_id = message_id(&aktion_id)?;
        let backend = self.backend(&konto_id)?;
        match ordner_mit_rolle(&backend.ordner().await?, "drafts") {
            Some(pfad) => Ok(liegt(backend.as_ref(), &pfad, &message_id).await?),
            None => Ok(false),
        }
    }

    /// Die Signatur so, wie die Schreibmaske sie vorbelegt: als HTML-Teil mit
    /// Marke, damit ein öffnendes Gerät sie erkennt und seine eigene nimmt,
    /// oder — Klartext-Signatur, „Nur Text" — unter dem Text.
    fn text_und_signatur(
        &self,
        konto_id: &str,
        text: &str,
    ) -> Ergebnis<(String, Option<crate::signatur::Signaturteil>)> {
        let text = text.replace("\r\n", "\n").trim_end().to_owned();
        let html = self.signaturteil(konto_id, true)?;
        let block = match html {
            Some(teil) if self.schreibweise_lesen(konto_id)? => return Ok((text, Some(teil))),
            Some(teil) => schreiben::signaturblock(&teil.textfassung),
            None => self
                .speicher()?
                .signatur(konto_id)
                .map_err(speicherfehler)?
                .and_then(|signatur| schreiben::signaturblock(&signatur)),
        };
        Ok(match block {
            Some(block) => (format!("{text}\n\n{block}"), None),
            None => (text, None),
        })
    }
}

async fn ablegen(
    backend: &dyn Kontobackend,
    pfad: &str,
    roh: &[u8],
    jetzt: i64,
    message_id: &str,
) -> Ergebnis<Antwortablage> {
    if liegt(backend, pfad, message_id).await? {
        return Ok(Antwortablage::Abgelegt);
    }
    let fehler = match backend
        .anhaengen(pfad, roh, jetzt, &[Flagge::Entwurf, Flagge::Gelesen])
        .await
    {
        Ok(()) => return Ok(Antwortablage::Abgelegt),
        // Ohne Anmeldung kam der Befehl nie beim Server an.
        Err(fehler @ Protokollfehler::AnmeldungAbgelehnt(_)) => return Err(fehler.into()),
        Err(fehler) => fehler,
    };
    // Die Verbindung kann gerissen sein, nachdem der Server die Nachricht
    // schon hatte.
    match liegt(backend, pfad, message_id).await {
        Ok(true) => Ok(Antwortablage::Abgelegt),
        Ok(false) | Err(_) => {
            tracing::warn!(%message_id, %fehler, "unklar, ob die Antwort abgelegt ist");
            Ok(Antwortablage::Unklar {
                grund: fehler.to_string(),
            })
        }
    }
}

/// Erst die Suche des Servers, dann die neuesten Kopfzeilen: Das
/// Suchverzeichnis kann nachhinken, und ein falsches Nein machte aus einer
/// abgelegten Antwort eine unklare.
async fn liegt(
    backend: &dyn Kontobackend,
    pfad: &str,
    message_id: &str,
) -> mail_proto::Ergebnis<bool> {
    if !backend.nach_message_id(pfad, message_id).await?.is_empty() {
        return Ok(true);
    }
    Ok(backend
        .kopfzeilen(pfad, None, NACHSEHEN_IN)
        .await?
        .kopfzeilen
        .iter()
        .any(|kopf| kopf.message_id.as_deref() == Some(message_id)))
}

/// Ohne spitze Klammern. Eine Id mit anderen Zeichen wird abgelehnt statt
/// bereinigt: Zwei Aktionen könnten sonst denselben Namen bekommen.
fn message_id(aktion_id: &str) -> Ergebnis<String> {
    let erlaubt = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    if aktion_id.is_empty() || aktion_id.len() > 128 || !aktion_id.bytes().all(erlaubt) {
        return Err(Fehler::Eingabe {
            grund: format!("„{aktion_id}“ taugt nicht als Id einer Aktion."),
        });
    }
    Ok(format!("nanohive-{aktion_id}@rustymail"))
}

/// Betreff und Empfänger stammen aus einer fremden Mail. Ein Zeilenumbruch
/// darin wäre in der neuen eine eigene Kopfzeile.
fn einzeilig(text: &str) -> String {
    text.replace(char::is_control, " ").trim().to_owned()
}

/// Wie `einzeilig`, für Message-Ids: Was keine ist, fällt weg.
fn bezug_sauber(id: &str) -> Option<String> {
    let id = threading::saeubere_id(id);
    (!id.is_empty()
        && id
            .chars()
            .all(|z| !z.is_whitespace() && !z.is_control() && !matches!(z, '<' | '>')))
    .then_some(id)
}

#[cfg(test)]
#[path = "antwort_tests.rs"]
mod tests;
