//! Ältere Kopfzeilen vom Server nachholen (#11666).
//!
//! Der erste Abgleich holt die neuesten 200 Kopfzeilen eines Ordners, jeder
//! weitere nur Änderungen. Was älter ist, kommt erst, wenn jemand danach
//! fragt: am Ende der Liste oder auf Knopfdruck. Nie von selbst — ein ganzes
//! Postfach gehört nicht ungefragt auf ein Telefon.
//!
//! **Verglichen wird, was fehlt, nicht ab wo.** Eine gemerkte Stelle („bis
//! UID 4711 habe ich alles") stimmt nicht: Die Serversuche legt einzelne alte
//! Mails ab, und nach einem langen Urlaub holt der volle Abgleich wieder nur
//! die neuesten 200 und lässt dahinter eine Lücke. Das Nachholen nimmt immer
//! die neuesten, die beim Server liegen und hier nicht, und schliesst damit
//! auch solche Lücken.
//!
//! Danach sind nachgeholte Mails gewöhnliche Mails: Der Abgleich fragt nach
//! allen bekannten Kennungen, also kommen Flaggen und Löschungen mit.

use std::collections::HashSet;

use crate::abgleich;
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{ERSTES_FENSTER, Kern, jetzt_ms, speicherfehler, zerlege};

/// Was ein Nachholen gebracht hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Nachgeholt {
    /// So viele Mails sind dazugekommen.
    pub neue: u32,
    /// Es liegen noch ältere beim Server.
    pub weitere_beim_server: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Holt die nächsten älteren Kopfzeilen eines Ordners vom Server, bis zu
    /// 200. Die Liste liest man danach neu (`gespraechsliste`): Eine ältere
    /// Mail kann auch zu einem Gespräch gehören, das schon dasteht.
    ///
    /// Meldet kein Ereignis und keine neue Post — wer gefragt hat, bekommt
    /// die Antwort hier.
    pub async fn aeltere_nachholen(&self, ordner_id: String) -> Ergebnis<Nachgeholt> {
        let vorher = self.bestand(&ordner_id)?;
        let geholt = {
            let sperre = self.abgleich_sperre(&ordner_id)?;
            let _gesperrt = sperre.lock().await;
            let geholt = self.fehlende_einordnen(&ordner_id).await?;
            if geholt.is_some_and(|neue| neue > 0) {
                let (konto_id, pfad) = zerlege(&ordner_id)?;
                let backend = self.backend(&konto_id)?;
                self.anhaenge_erkennen(&*backend, &ordner_id, &pfad, 1)
                    .await;
            }
            geholt
        };
        let neue = match geholt {
            Some(neue) => neue,
            // Nie abgeglichen, oder der Ordner ist beim Server ein anderer
            // geworden: Dann gehören zuerst die neuesten her.
            None => {
                self.abgleichen(ordner_id.clone()).await?;
                self.bestand(&ordner_id)?.saturating_sub(vorher)
            }
        };
        let weitere_beim_server = self
            .speicher()?
            .aeltere_moeglich(&ordner_id, ERSTES_FENSTER)
            .map_err(speicherfehler)?;
        tracing::info!(%ordner_id, neue, weitere_beim_server, "Ältere nachgeholt");
        Ok(Nachgeholt {
            neue,
            weitere_beim_server,
        })
    }
}

impl Kern {
    fn bestand(&self, ordner_id: &str) -> Ergebnis<u32> {
        Ok(self
            .speicher()?
            .server_kennungen(ordner_id)
            .map_err(speicherfehler)?
            .len() as u32)
    }

    /// `None`: Hier fehlt die Grundlage, der Ordner muss erst abgeglichen
    /// werden. Nur unter der Abgleichsperre des Ordners rufen.
    async fn fehlende_einordnen(&self, ordner_id: &str) -> Ergebnis<Option<u32>> {
        let (konto_id, pfad) = zerlege(ordner_id)?;
        let (mut bekannte, mut ohne_bezuege, uidvalidity) = {
            let speicher = self.speicher()?;
            let stand = speicher.ordnerstand(ordner_id).map_err(speicherfehler)?;
            let Some(stand) = stand.filter(abgleich::stand_traegt) else {
                return Ok(None);
            };
            let bekannte: HashSet<String> = speicher
                .server_kennungen(ordner_id)
                .map_err(speicherfehler)?
                .into_iter()
                .collect();
            let ohne_bezuege: HashSet<String> = speicher
                .ohne_bezuege(ordner_id)
                .map_err(speicherfehler)?
                .into_iter()
                .collect();
            (bekannte, ohne_bezuege, stand.uidvalidity)
        };
        if bekannte.is_empty() {
            return Ok(None);
        }
        // Hier schon weggeräumt, beim Server noch da: Sie kämen sonst zurück.
        let wartend = self.wartende_umzuege(&konto_id, ordner_id)?;
        let alles_erledigt = wartend.is_empty();
        bekannte.extend(wartend);

        let backend = self.backend(&konto_id)?;
        loop {
            let schub = backend
                .fehlende(&pfad, &bekannte, &ohne_bezuege, ERSTES_FENSTER)
                .await?;
            // Andere UIDVALIDITY: Jede Kennung meint dann eine andere Mail.
            if schub.uidvalidity != uidvalidity {
                return Ok(None);
            }
            if schub.kopfzeilen.is_empty() && !schub.vollstaendig {
                return Err(Fehler::Unerwartet {
                    grund: format!("{pfad}: keine Kopfzeilen zu Mails, die der Server nennt"),
                });
            }
            let (nochmal, neue): (Vec<_>, Vec<_>) = schub
                .kopfzeilen
                .into_iter()
                .partition(|kopf| bekannte.contains(&kopf.kennung));
            let anzahl = neue.len() as u32;

            let mut speicher = self.speicher()?;
            // Zuerst: Die neuen finden darüber zu ihren Antworten.
            abgleich::bezuege_merken(&mut speicher, ordner_id, &nochmal).map_err(speicherfehler)?;
            abgleich::einordnen(&mut speicher, &konto_id, ordner_id, neue, jetzt_ms())
                .map_err(speicherfehler)?;
            speicher
                .vollstaendig_merken(ordner_id, schub.vollstaendig && alles_erledigt)
                .map_err(speicherfehler)?;
            // Auf einem Gerät von vor #11666 bringt die erste Runde nur die
            // Bezüge der neuesten Mails — danach weiter, bis etwas Älteres
            // kommt.
            if anzahl > 0 || schub.vollstaendig {
                return Ok(Some(anzahl));
            }
            for kopf in &nochmal {
                ohne_bezuege.remove(&kopf.kennung);
            }
        }
    }

    /// Kennungen aus diesem Ordner, deren Umzug noch in der Warteschlange
    /// steht.
    fn wartende_umzuege(&self, konto_id: &str, ordner_id: &str) -> Ergebnis<Vec<String>> {
        let auftraege = self
            .speicher()?
            .auftraege(konto_id, u32::MAX)
            .map_err(speicherfehler)?;
        Ok(auftraege
            .iter()
            .filter_map(|auftrag| serde_json::from_str(&auftrag.nutzlast_json).ok())
            .filter_map(|operation| match operation {
                mail_sync::AusstehendeOperation::Verschieben { nachricht_id, .. } => nachricht_id
                    .strip_prefix(ordner_id)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .map(str::to_owned),
                _ => None,
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "nachholen_tests.rs"]
mod tests;
