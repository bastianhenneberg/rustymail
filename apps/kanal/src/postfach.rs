//! Der Mailserver, wie der Dienst ihn braucht.
//!
//! Als Vertrag, damit der Ablauf ohne Server zu prüfen ist. Die eine echte
//! Erfüllung ist [`Kernpostfach`]: RustyMails Kern mit eigenem
//! Datenverzeichnis.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use mail_core::eingang::{Eingangslesung, Eingangsmail, Eingangsrunde, Eingangsstelle};
use mail_core::uebergabestand::{Erbe, Uebergabestand};
use mail_core::{
    Antwortablage, Antwortauftrag, Einrichtung, Ereignis, EreignisHoerer, Fehler, Kern, Tresor,
};
use thiserror::Error;

use crate::tresor::Dateitresor;

/// Warum es mit dem Mailserver nicht ging. Der Grund ist frei vom Passwort.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Postfachfehler {
    #[error("{0}")]
    Anmeldung(String),
    #[error("{0}")]
    Unerreichbar(String),
    /// Der Server ist da, aber das geht nicht. Noch einmal hilft kaum.
    #[error("{0}")]
    GehtNicht(String),
}

pub type Ergebnis<T> = Result<T, Postfachfehler>;

#[async_trait]
pub trait Postfach: Send + Sync {
    /// Alle Konten: Id und Adresse.
    async fn konten(&self) -> Ergebnis<Vec<(String, String)>>;
    /// Meldet sich an und liest nichts.
    async fn pruefen(&self, konto_id: &str) -> Ergebnis<()>;
    async fn marke_gilt(&self, konto_id: &str, marke: Option<&str>) -> Ergebnis<bool>;
    /// Hinterlegt beim Server, was unter der eigenen Marke weitergereicht ist.
    async fn stand_hinterlegen(
        &self,
        konto_id: &str,
        marke: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()>;
    /// Dasselbe zum letzten Mal: Die eigene Marke gilt nicht mehr.
    async fn stand_abgeben(
        &self,
        konto_id: &str,
        marke: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()>;
    async fn stand_loeschen(&self, konto_id: &str, marke: &str) -> Ergebnis<()>;
    /// Macht in `stelle` wieder offen, was die vorigen Marken offen ließen.
    async fn erben(
        &self,
        konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe>;
    async fn neue(&self, konto_id: &str, stelle: &mut Eingangsstelle) -> Ergebnis<Eingangsrunde>;
    async fn groesse(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>>;
    async fn lesen(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung>;
    /// Je Aktion einmal zu rufen. Ein Fehler heißt: Es ist nichts geschehen.
    async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage>;
    async fn antwort_liegt(&self, konto_id: &str, aktion_id: &str) -> Ergebnis<bool>;
}

/// Eine kurze Frage. Der Kern selbst hat für IMAP keine Frist: Verstummt der
/// Server, wartete er für immer.
pub const FRIST: Duration = Duration::from_secs(90);
/// Viel zu lesen: ein großer Anhang, oder der ganze Eingang nach einer neuen
/// Nummerierung.
const LANGE_FRIST: Duration = Duration::from_secs(15 * 60);

pub struct Kernpostfach {
    datenverzeichnis: PathBuf,
    tresor: Arc<Dateitresor>,
    /// Je Konto ein Kern, damit eine abgebrochene Verbindung oder ein neues
    /// Passwort nur dieses Konto betrifft: Der Kern wird dann verworfen.
    kerne: Mutex<HashMap<String, Arc<Kern>>>,
}

impl Kernpostfach {
    pub fn oeffnen(datenverzeichnis: &Path) -> mail_core::Ergebnis<Self> {
        crate::tresor::verzeichnis_sicherstellen(datenverzeichnis)?;
        Ok(Self {
            datenverzeichnis: datenverzeichnis.to_owned(),
            tresor: Arc::new(Dateitresor::oeffnen(datenverzeichnis)?),
            kerne: Mutex::default(),
        })
    }

    /// Ein frischer Kern ohne offene Verbindung.
    pub fn kern(&self) -> mail_core::Ergebnis<Arc<Kern>> {
        Kern::neu(
            Einrichtung {
                datenverzeichnis: self.datenverzeichnis.to_string_lossy().into_owned(),
            },
            self.tresor.clone(),
            Arc::new(Taub),
        )
    }

    fn kerne(&self) -> MutexGuard<'_, HashMap<String, Arc<Kern>>> {
        self.kerne.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lässt `arbeit` am Kern des Kontos laufen. Nach jedem Fehler beginnt
    /// das Konto mit einer neuen Verbindung. Nach Ablauf der Frist MUSS es
    /// das: Auf der alten kann noch eine halbe Antwort liegen. Ebenso, wenn
    /// der Aufrufer mittendrin aufgibt; deshalb ist der Kern solange nicht
    /// unter den gemerkten.
    async fn mit_kern<T, F>(
        &self,
        konto_id: &str,
        frist: Duration,
        arbeit: impl FnOnce(Arc<Kern>) -> F,
    ) -> Ergebnis<T>
    where
        F: Future<Output = mail_core::Ergebnis<T>>,
    {
        let gemerkt = self.kerne().remove(konto_id);
        let kern = match gemerkt {
            Some(kern) => kern,
            None => self
                .kern()
                .map_err(|fehler| self.sauber(konto_id, fehler))?,
        };
        let ergebnis = befristet(frist, arbeit(kern.clone()))
            .await
            .map_err(|fehler| self.sauber(konto_id, fehler))?;
        self.kerne().insert(konto_id.to_owned(), kern);
        Ok(ergebnis)
    }

    /// Ein Server darf in seiner Absage wiederholen, was man ihm schickte,
    /// und die Absage geht ins Protokoll und an nanohive.
    fn sauber(&self, konto_id: &str, fehler: Fehler) -> Postfachfehler {
        let geheimnis = self
            .tresor
            .lies(format!("konto:{konto_id}:zugang"))
            .ok()
            .flatten();
        let grund = ohne_geheimnis(&fehler.to_string(), geheimnis.as_deref());
        match fehler {
            Fehler::AnmeldungAbgelehnt { .. } => Postfachfehler::Anmeldung(grund),
            Fehler::NichtErreichbar { .. } => Postfachfehler::Unerreichbar(grund),
            _ => Postfachfehler::GehtNicht(grund),
        }
    }
}

#[async_trait]
impl Postfach for Kernpostfach {
    async fn konten(&self) -> Ergebnis<Vec<(String, String)>> {
        let kern = self.mit_kern("", FRIST, |kern| async move { kern.konten().await });
        Ok(kern
            .await?
            .into_iter()
            .map(|konto| (konto.id, konto.adresse))
            .collect())
    }

    async fn pruefen(&self, konto_id: &str) -> Ergebnis<()> {
        let konto = konto_id.to_owned();
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.ordner(konto).await.map(|_| ())
        })
        .await
    }

    async fn marke_gilt(&self, konto_id: &str, marke: Option<&str>) -> Ergebnis<bool> {
        let (konto, marke) = (konto_id.to_owned(), marke.map(str::to_owned));
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.marke_gilt(konto, marke).await
        })
        .await
    }

    async fn stand_hinterlegen(
        &self,
        konto_id: &str,
        marke: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()> {
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.stand_hinterlegen(konto_id, marke, stand).await
        })
        .await
    }

    async fn stand_abgeben(
        &self,
        konto_id: &str,
        marke: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()> {
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.stand_abgeben(konto_id, marke, stand).await
        })
        .await
    }

    async fn stand_loeschen(&self, konto_id: &str, marke: &str) -> Ergebnis<()> {
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.stand_loeschen(konto_id, marke).await
        })
        .await
    }

    async fn erben(
        &self,
        konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe> {
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.eingang_erben(konto_id, vorgaenger, stelle).await
        })
        .await
    }

    async fn neue(&self, konto_id: &str, stelle: &mut Eingangsstelle) -> Ergebnis<Eingangsrunde> {
        self.mit_kern(konto_id, LANGE_FRIST, |kern| async move {
            kern.eingang_neue(konto_id, stelle).await
        })
        .await
    }

    async fn groesse(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>> {
        self.mit_kern(konto_id, FRIST, |kern| async move {
            kern.eingang_groesse(konto_id, stelle, mail).await
        })
        .await
    }

    async fn lesen(
        &self,
        konto_id: &str,
        stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung> {
        self.mit_kern(konto_id, LANGE_FRIST, |kern| async move {
            kern.eingang_lesen(konto_id, stelle, mail).await
        })
        .await
    }

    /// Auf einem eigenen Kern: Die Antwort soll nicht warten, bis der Eingang
    /// einen großen Anhang geladen hat.
    async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage> {
        let (konto_id, aktion_id) = (auftrag.konto_id.clone(), auftrag.aktion_id.clone());
        let kern = self
            .kern()
            .map_err(|fehler| self.sauber(&konto_id, fehler))?;
        match tokio::time::timeout(FRIST, kern.antwort_ablegen(auftrag)).await {
            Ok(Ok(Antwortablage::Unklar { grund })) => Ok(Antwortablage::Unklar {
                grund: self
                    .sauber(&konto_id, Fehler::Unerwartet { grund })
                    .to_string(),
            }),
            Ok(ergebnis) => ergebnis.map_err(|fehler| self.sauber(&konto_id, fehler)),
            // Mitten im Ablegen verstummt: Nur Nachsehen sagt, ob es ankam.
            Err(_) => Ok(match self.antwort_liegt(&konto_id, &aktion_id).await {
                Ok(true) => Antwortablage::Abgelegt,
                Ok(false) | Err(_) => Antwortablage::Unklar {
                    grund: "Der Mailserver antwortete beim Ablegen nicht.".into(),
                },
            }),
        }
    }

    async fn antwort_liegt(&self, konto_id: &str, aktion_id: &str) -> Ergebnis<bool> {
        let kern = self
            .kern()
            .map_err(|fehler| self.sauber(konto_id, fehler))?;
        befristet(
            FRIST,
            kern.antwort_liegt(konto_id.to_owned(), aktion_id.to_owned()),
        )
        .await
        .map_err(|fehler| self.sauber(konto_id, fehler))
    }
}

async fn befristet<T>(
    frist: Duration,
    arbeit: impl Future<Output = mail_core::Ergebnis<T>>,
) -> mail_core::Ergebnis<T> {
    tokio::time::timeout(frist, arbeit)
        .await
        .unwrap_or_else(|_| {
            Err(Fehler::NichtErreichbar {
                grund: "Der Mailserver antwortet nicht.".into(),
            })
        })
}

pub fn ohne_geheimnis(text: &str, geheimnis: Option<&str>) -> String {
    match geheimnis {
        Some(geheimnis) if !geheimnis.is_empty() => text.replace(geheimnis, "•••"),
        _ => text.to_owned(),
    }
}

/// Der Dienst hört nicht auf die Ereignisse der App.
struct Taub;

impl EreignisHoerer for Taub {
    fn hoere(&self, _ereignis: Ereignis) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nach_einem_abbruch_beginnt_das_konto_mit_neuer_verbindung() {
        let ort = tempfile::tempdir().unwrap();
        let postfach = Kernpostfach::oeffnen(&ort.path().join("daten")).unwrap();
        let gemerkt = || postfach.kerne().get("a").cloned();

        let gut = postfach.mit_kern("a", FRIST, |_| async { Ok(()) });
        gut.await.unwrap();
        let erster = gemerkt().expect("ein heiler Kern bleibt");

        let stumm = postfach.mit_kern("a", FRIST, |kern| async move {
            assert!(Arc::ptr_eq(&kern, &erster));
            std::future::pending::<mail_core::Ergebnis<()>>().await
        });
        let abbruch = tokio::time::timeout(Duration::from_millis(50), stumm).await;
        assert!(abbruch.is_err());
        assert!(gemerkt().is_none());
    }
}
