//! Der Mailserver, wie der Dienst ihn braucht.
//!
//! Fristen, Marke und Eingang kommen aus `mail_abholer::postfach`. Hier steht,
//! was am Kern hängt: welche Konten es gibt, ihr Passwort, ihre Signatur.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use mail_abholer::entwurf::Antwortablage;
use mail_abholer::postfach::{Anschluss, Postfach as Eingangspostfach, Serverpostfach, Verbinder};
pub use mail_abholer::postfach::{Ergebnis, Postfachfehler, ohne_geheimnis};
use mail_core::{Antwortauftrag, Einrichtung, Ereignis, EreignisHoerer, Fehler, Kern, Tresor};

use crate::tresor::Dateitresor;

#[async_trait]
pub trait Postfach: Eingangspostfach {
    /// Alle Konten: Id und Adresse.
    async fn konten(&self) -> Ergebnis<Vec<(String, String)>>;
    /// Meldet sich an und liest nichts.
    async fn pruefen(&self, konto_id: &str) -> Ergebnis<()>;
    /// Je Aktion einmal zu rufen. Ein Fehler heißt: Es ist nichts geschehen.
    async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage>;
    async fn antwort_liegt(&self, konto_id: &str, aktion_id: &str) -> Ergebnis<bool>;
}

/// Die eine echte Erfüllung: RustyMails Kern mit eigenem Datenverzeichnis.
pub type Kernpostfach = Serverpostfach<Kernzugang>;

pub struct Kernzugang {
    datenverzeichnis: PathBuf,
    tresor: Arc<Dateitresor>,
    /// Nur für die Liste der Konten, nach der der Dienst alle paar Sekunden
    /// fragt.
    liste: Mutex<Option<Arc<Kern>>>,
}

impl Kernzugang {
    pub fn oeffnen(datenverzeichnis: &Path) -> mail_core::Ergebnis<Self> {
        crate::tresor::verzeichnis_sicherstellen(datenverzeichnis)?;
        Ok(Self {
            datenverzeichnis: datenverzeichnis.to_owned(),
            tresor: Arc::new(Dateitresor::oeffnen(datenverzeichnis)?),
            liste: Mutex::default(),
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

    fn gemerkter_kern(&self) -> mail_core::Ergebnis<Arc<Kern>> {
        let mut liste = self.liste.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kern) = &*liste {
            return Ok(kern.clone());
        }
        Ok(liste.insert(self.kern()?).clone())
    }

    fn sauber(&self, konto_id: &str, fehler: Fehler) -> Postfachfehler {
        let grund = ohne_geheimnis(&fehler.to_string(), self.geheimnis(konto_id).as_deref());
        match fehler {
            Fehler::AnmeldungAbgelehnt { .. } => Postfachfehler::Anmeldung(grund),
            Fehler::NichtErreichbar { .. } => Postfachfehler::Unerreichbar(grund),
            _ => Postfachfehler::GehtNicht(grund),
        }
    }
}

impl Verbinder for Kernzugang {
    fn verbinden(&self, konto_id: &str) -> Ergebnis<Anschluss> {
        self.kern()
            .and_then(|kern| kern.anschluss(konto_id))
            .map_err(|fehler| self.sauber(konto_id, fehler))
    }

    fn geheimnis(&self, konto_id: &str) -> Option<String> {
        self.tresor
            .lies(format!("konto:{konto_id}:zugang"))
            .ok()
            .flatten()
    }
}

#[async_trait]
impl Postfach for Kernpostfach {
    async fn konten(&self) -> Ergebnis<Vec<(String, String)>> {
        let zugang = &self.verbinder;
        let konten = match zugang.gemerkter_kern() {
            Ok(kern) => kern.konten().await,
            Err(fehler) => Err(fehler),
        };
        let konten = konten.map_err(|fehler| {
            *zugang.liste.lock().unwrap_or_else(PoisonError::into_inner) = None;
            zugang.sauber("", fehler)
        })?;
        Ok(konten
            .into_iter()
            .map(|konto| (konto.id, konto.adresse))
            .collect())
    }

    async fn pruefen(&self, konto_id: &str) -> Ergebnis<()> {
        Serverpostfach::pruefen(self, konto_id).await
    }

    async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage> {
        let entwurf = self
            .verbinder
            .kern()
            .and_then(|kern| kern.antwort_bauen(&auftrag))
            .map_err(|fehler| self.verbinder.sauber(&auftrag.konto_id, fehler))?;
        self.entwurf_ablegen(&auftrag.konto_id, &entwurf).await
    }

    async fn antwort_liegt(&self, konto_id: &str, aktion_id: &str) -> Ergebnis<bool> {
        self.entwurf_liegt(konto_id, aktion_id).await
    }
}

/// Der Dienst hört nicht auf die Ereignisse der App.
struct Taub;

impl EreignisHoerer for Taub {
    fn hoere(&self, _ereignis: Ereignis) {}
}
