//! Freigegebene Aktionen abholen und ausführen, jede höchstens einmal.
//!
//! Es gibt nur eine: `draft` legt eine Antwort in „Entwürfe“ ab. Die
//! Reihenfolge trägt alles: erst `started` melden, dann ablegen, dann melden,
//! wie es ausging. Stirbt der Dienst dazwischen, sieht er beim nächsten Start
//! nach, ob der Entwurf daliegt. Ja heißt `done`, nein heißt `unknown`, und
//! ein Mensch sieht nach: Er kann schon gesendet oder gelöscht sein. Noch
//! einmal abgelegt wird nie. Lieber fehlt eine Antwort, als dass sie zweimal
//! daliegt.

use std::sync::Arc;
use std::time::Duration;

use mail_abholer::entwurf::Antwortablage;
use mail_core::Antwortauftrag;
use serde_json::Value;

use crate::ablage::Ablage;
use crate::nanohive::{Aktion, Fortschritt, Nanohive};
use crate::postfach::{Postfach, Postfachfehler};

const ENTWURF: &str = "draft";

/// Pause, wenn eine Runde nichts weiterbrachte: nanohive reicht eine Aktion
/// so lange herum, bis jemand sie beginnt, und antwortet dann sofort.
const LEERLAUF: Duration = Duration::from_secs(1);

const NOCHMAL_NACHSEHEN: Duration = Duration::from_secs(30);
const NACH_ABLEHNUNG: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Aktionen {
    pub ablage: Arc<Ablage>,
    pub postfach: Arc<dyn Postfach>,
    pub nanohive: Arc<Nanohive>,
}

impl Aktionen {
    /// `begonnene` sind die, in denen der Dienst zuletzt starb.
    pub async fn laufen(self, begonnene: Vec<Aktion>) {
        for aktion in begonnene {
            let selbst = self.clone();
            // Nebeneinander: Ein Konto soll nicht auf den Server eines
            // anderen warten.
            tokio::spawn(async move { selbst.klaeren(&aktion).await });
        }
        loop {
            let mut begonnen = false;
            for aktion in self.nanohive.aktionen().await {
                begonnen |= self.annehmen(aktion).await;
            }
            if !begonnen {
                tokio::time::sleep(LEERLAUF).await;
            }
        }
    }

    async fn annehmen(&self, aktion: Aktion) -> bool {
        // Die Id wird Teil einer Adresse. nanohive vergibt nur solche.
        if !taugt(&aktion.id) {
            tracing::error!("nanohive nennt eine Aktion mit einer unbrauchbaren Id");
            return false;
        }
        let konto_id = match (aktion.action.as_str(), self.konto_id(&aktion.account)) {
            (ENTWURF, Ok(Some(konto_id))) => konto_id,
            (ENTWURF, Ok(None)) => {
                return self
                    .ablehnen(&aktion, "Dieses Konto gibt es hier nicht.")
                    .await;
            }
            (ENTWURF, Err(fehler)) => {
                tracing::error!(%fehler, "kanal.sqlite3");
                return false;
            }
            _ => {
                return self
                    .ablehnen(&aktion, "Diese Aktion kennt der Kanal nicht.")
                    .await;
            }
        };
        if !self.nanohive.beginnen(&aktion).await {
            tracing::warn!(aktion = aktion.id, "schon früher begonnen, bleibt liegen");
            return false;
        }
        let selbst = self.clone();
        tokio::spawn(async move { selbst.ausfuehren(&aktion, konto_id).await });
        true
    }

    async fn ablehnen(&self, aktion: &Aktion, grund: &str) -> bool {
        self.nanohive
            .beenden(aktion, Fortschritt::Gescheitert, Some(grund))
            .await;
        true
    }

    fn konto_id(&self, name: &str) -> rusqlite::Result<Option<String>> {
        Ok(self
            .ablage
            .konten()?
            .into_iter()
            .find(|konto| konto.name == name)
            .map(|konto| konto.konto_id))
    }

    /// Nur nach einem angenommenen `started`, und je Aktion nur einmal.
    async fn ausfuehren(&self, aktion: &Aktion, konto_id: String) {
        let (wie, grund) = match self.auftrag(aktion, konto_id) {
            Err(grund) => (Fortschritt::Gescheitert, Some(grund)),
            Ok(auftrag) => match self.postfach.antwort_ablegen(auftrag).await {
                Ok(Antwortablage::Abgelegt) => (Fortschritt::Erledigt, None),
                Ok(Antwortablage::Unklar { grund }) => (Fortschritt::Unklar, Some(grund)),
                Err(fehler) => (Fortschritt::Gescheitert, Some(fehler.to_string())),
            },
        };
        tracing::info!(aktion = aktion.id, ?wie, grund, "Antwort");
        self.nanohive.beenden(aktion, wie, grund.as_deref()).await;
    }

    fn auftrag(&self, aktion: &Aktion, konto_id: String) -> Result<Antwortauftrag, String> {
        let ziel = self
            .ablage
            .antwortziel(&konto_id, &aktion.message)
            .map_err(|fehler| format!("kanal.sqlite3: {fehler}"))?
            .ok_or("Die Mail dazu ist hier nicht mehr bekannt.")?;
        if ziel.an.is_empty() {
            return Err("Die Mail nennt keine Adresse für eine Antwort.".into());
        }
        let text = aktion
            .fields
            .get("text")
            .and_then(Value::as_str)
            .ok_or("Die Aktion hat keinen Text.")?;
        Ok(Antwortauftrag {
            konto_id,
            aktion_id: aktion.id.clone(),
            an: ziel.an,
            betreff: ziel.betreff,
            text: text.to_owned(),
            antwort_auf: ziel.message_id,
            kette: ziel.kette,
        })
    }

    /// Sagt, wie eine Aktion ausging, in der der Dienst starb. Fragt, bis der
    /// Mailserver antwortet.
    async fn klaeren(&self, aktion: &Aktion) {
        let (wie, grund) = match self.konto_id(&aktion.account) {
            Ok(Some(konto_id)) if self.liegt(&konto_id, aktion).await => {
                (Fortschritt::Erledigt, None)
            }
            Ok(Some(_)) => (
                Fortschritt::Unklar,
                Some(
                    "Der Dienst endete beim Ablegen, und der Entwurf liegt nicht in „Entwürfe“. \
                     Vielleicht ist er schon gesendet oder gelöscht.",
                ),
            ),
            Ok(None) => (
                Fortschritt::Unklar,
                Some("Der Dienst endete beim Ablegen, und das Konto gibt es hier nicht mehr."),
            ),
            // Bleibt begonnen. Der nächste Start fragt wieder.
            Err(fehler) => {
                tracing::error!(aktion = aktion.id, %fehler, "kanal.sqlite3");
                return;
            }
        };
        tracing::info!(aktion = aktion.id, ?wie, "nach einem Abbruch geklärt");
        self.nanohive.beenden(aktion, wie, grund).await;
    }

    async fn liegt(&self, konto_id: &str, aktion: &Aktion) -> bool {
        loop {
            match self.postfach.antwort_liegt(konto_id, &aktion.id).await {
                Ok(liegt) => return liegt,
                Err(fehler) => {
                    tracing::warn!(aktion = aktion.id, %fehler, "kann nicht in „Entwürfe“ sehen");
                    tokio::time::sleep(match fehler {
                        Postfachfehler::Anmeldung(_) => NACH_ABLEHNUNG,
                        _ => NOCHMAL_NACHSEHEN,
                    })
                    .await;
                }
            }
        }
    }
}

fn taugt(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
