//! Auf- und Zuklappen der Konten in der Seitenleiste (#11696).
//!
//! Jedes Konto klappt über den Pfeil an seinem Kopf, gleich welches gewählt
//! ist; mehrere können zugleich offen sein. Ein Klick auf den Kopf wählt das
//! Konto und klappt es auf, zu geht es nur über den Pfeil.
//!
//! Der Zustand ist Sache des Geräts und der Oberfläche und steht deshalb wie
//! Hell/Dunkel in einer Datei neben der Datenbank ([`Klappzustand::datei`]),
//! je Konto eine Zeile `auf <Kennung>` oder `zu <Kennung>`. Beides steht da,
//! nicht nur das Offene: Wählt die App ein Konto von selbst (beim Start das
//! einzige), klappt sie eines auf, das noch nie angefasst wurde, aber keines,
//! das jemand zugeklappt hat.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::*;
use mail_core::{KontoAnsicht, OrdnerAnsicht, Ordnerrolle};

use crate::{Postfach, Symbol, datenverzeichnis};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Klappzustand {
    je_konto: BTreeMap<String, bool>,
}

impl Klappzustand {
    pub(crate) fn datei(verzeichnis: &str) -> PathBuf {
        Path::new(verzeichnis).join("seitenleiste")
    }

    /// Keine Datei heisst: noch nichts geklappt. Zeilen, die keiner versteht,
    /// werden übergangen.
    pub(crate) fn lesen_aus(ziel: &Path) -> Self {
        let inhalt = std::fs::read_to_string(ziel).unwrap_or_default();
        let je_konto = inhalt
            .lines()
            .filter_map(|zeile| {
                let (wort, konto_id) = zeile.trim().split_once(' ')?;
                let offen = match wort {
                    "auf" => true,
                    "zu" => false,
                    _ => return None,
                };
                Some((konto_id.trim().to_owned(), offen))
            })
            .collect();
        Self { je_konto }
    }

    /// Über eine Zwischendatei, wie `Farbmodus::speichern_in`.
    pub(crate) fn speichern_in(&self, ziel: &Path) -> std::io::Result<()> {
        if let Some(ordner) = ziel.parent() {
            std::fs::create_dir_all(ordner)?;
        }
        let inhalt: String = self
            .je_konto
            .iter()
            .map(|(konto_id, offen)| format!("{} {konto_id}\n", if *offen { "auf" } else { "zu" }))
            .collect();
        let zwischen = ziel.with_extension("neu");
        std::fs::write(&zwischen, inhalt)?;
        std::fs::rename(zwischen, ziel)
    }

    /// Nie angefasst ist zu.
    pub(crate) fn offen(&self, konto_id: &str) -> bool {
        self.je_konto.get(konto_id).copied().unwrap_or(false)
    }

    /// `true`, wenn sich etwas geändert hat und gespeichert werden will.
    fn setzen(&mut self, konto_id: &str, offen: bool) -> bool {
        self.je_konto.insert(konto_id.to_owned(), offen) != Some(offen)
    }

    /// Die App hat das Konto gewählt, nicht der Mensch.
    fn vorgabe_offen(&mut self, konto_id: &str) -> bool {
        !self.je_konto.contains_key(konto_id) && self.setzen(konto_id, true)
    }

    /// Entfernte Konten vergessen.
    fn nur(&mut self, konten: &[KontoAnsicht]) {
        self.je_konto
            .retain(|konto_id, _| konten.iter().any(|konto| konto.id == *konto_id));
    }
}

/// Die Ordner eines Kontos, das nicht gewählt ist. Die des gewählten stehen
/// in `Postfach::ordner`.
pub(crate) enum Nebenordner {
    Laedt,
    Da(Vec<OrdnerAnsicht>),
    Fehler,
}

pub(crate) type Nebenkonten = HashMap<String, Nebenordner>;

/// Was am zugeklappten Konto steht: die ungelesenen Mails im Eingang. Nicht
/// die Summe aller Ordner, sonst zählte der Junk mit.
fn eingang_ungelesen(ordner: &[OrdnerAnsicht]) -> u32 {
    ordner
        .iter()
        .filter(|ordner| ordner.rolle == Ordnerrolle::Eingang)
        .map(|ordner| ordner.ungelesen)
        .sum()
}

/// Welcher Ordner aufgeht, wenn die Ordnerliste eines Kontos da ist: der
/// angeklickte, sonst der Eingang.
pub(crate) fn zu_oeffnen(ordner: &[OrdnerAnsicht], ziel: Option<&str>) -> Option<String> {
    ordner
        .iter()
        .find(|ordner| Some(ordner.id.as_str()) == ziel)
        .or_else(|| {
            ordner
                .iter()
                .find(|ordner| ordner.rolle == Ordnerrolle::Eingang)
        })
        .map(|ordner| ordner.id.clone())
}

impl Postfach {
    /// Die Ordner eines Kontos, soweit bekannt.
    pub(crate) fn ordner_von(&self, konto_id: &str) -> &[OrdnerAnsicht] {
        if self.gewaehltes_konto.as_deref() == Some(konto_id) && !self.ordner.is_empty() {
            return &self.ordner;
        }
        match self.nebenkonten.get(konto_id) {
            Some(Nebenordner::Da(ordner)) => ordner,
            _ => &[],
        }
    }

    /// Die Zahl am zugeklappten Konto.
    pub(crate) fn konto_ungelesen(&self, konto_id: &str) -> u32 {
        eingang_ungelesen(self.ordner_von(konto_id))
    }

    /// Was unter einem offenen Konto steht, solange es keine Ordner zeigt.
    pub(crate) fn ordner_ersatztext(&self, konto_id: &str) -> Option<&'static str> {
        if !self.ordner_von(konto_id).is_empty() {
            return None;
        }
        if self.gewaehltes_konto.as_deref() == Some(konto_id) {
            return self.laedt.then_some("lädt…");
        }
        match self.nebenkonten.get(konto_id) {
            Some(Nebenordner::Laedt) => Some("lädt…"),
            Some(Nebenordner::Fehler) => Some("Ordner nicht erreichbar"),
            _ => None,
        }
    }

    /// Der Pfeil am Kontokopf. Ein Knopf, damit er auch mit Tab und
    /// Leertaste geht.
    pub(crate) fn klappknopf(
        &self,
        nummer: usize,
        konto: &KontoAnsicht,
        cx: &mut Context<Self>,
    ) -> Button {
        let offen = self.klappen.offen(&konto.id);
        let id = konto.id.clone();
        Button::new(("konto-klappen", nummer))
            .ghost()
            .xsmall()
            .icon(
                Icon::new(if offen {
                    Symbol::ChevronDown
                } else {
                    Symbol::ChevronRight
                })
                .xsmall()
                .text_color(cx.theme().muted_foreground),
            )
            .accessibility_label(format!("Ordner von {}", konto.beschriftung))
            .aria_expanded(offen)
            .tooltip(if offen { "Zuklappen" } else { "Aufklappen" })
            .on_click(cx.listener(move |dies, _, window, cx| {
                // Sonst nähme der Kopf darunter denselben Klick und wählte.
                cx.stop_propagation();
                let offen = !dies.klappen.offen(&id);
                dies.konto_klappen(&id, offen, window, cx)
            }))
    }

    pub(crate) fn konto_klappen(
        &mut self,
        konto_id: &str,
        offen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.klappen.setzen(konto_id, offen) {
            self.klappen_speichern();
        }
        if offen {
            // Kam die Ordnerliste vorhin nicht, ist das der neue Versuch.
            self.nebenkonten_laden(window, cx);
        }
        cx.notify();
    }

    /// Ein Konto, das die App von selbst wählt, zeigt seine Ordner, ausser
    /// jemand hat es zugeklappt.
    pub(crate) fn konto_zeigen(&mut self, konto_id: &str) {
        if self.klappen.vorgabe_offen(konto_id) {
            self.klappen_speichern();
        }
    }

    fn klappen_speichern(&mut self) {
        if let Err(fehler) = self
            .klappen
            .speichern_in(&Klappzustand::datei(&datenverzeichnis()))
        {
            tracing::warn!(%fehler, "Seitenleiste nicht gespeichert");
            self.hinweis = Some(format!(
                "Seitenleiste gilt bis zum Beenden — speichern ging nicht: {fehler}"
            ));
        }
    }

    /// Nach jedem Lesen der Kontenliste: Entfernte vergessen, Fehlendes holen.
    pub(crate) fn nebenkonten_abgleichen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.klappen.nur(&self.konten);
        let konten = &self.konten;
        self.nebenkonten
            .retain(|konto_id, _| konten.iter().any(|konto| konto.id == *konto_id));
        self.nebenkonten_laden(window, cx);
    }

    /// Holt die Ordnerlisten der nicht gewählten Konten, die noch fehlen oder
    /// beim letzten Mal nicht kamen — auch die der zugeklappten, denn an
    /// ihnen steht eine Zahl. Je Konto eine eigene Verbindung, das gewählte
    /// wartet also nicht. Ein Fehler steht beim Konto, nicht über der Liste
    /// des gewählten.
    pub(crate) fn nebenkonten_laden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let fehlend: Vec<String> = self
            .konten
            .iter()
            .map(|konto| konto.id.clone())
            .filter(|id| self.gewaehltes_konto.as_ref() != Some(id))
            .filter(|id| matches!(self.nebenkonten.get(id), None | Some(Nebenordner::Fehler)))
            .collect();
        for konto_id in fehlend {
            self.nebenkonten
                .insert(konto_id.clone(), Nebenordner::Laedt);
            let kern = kern.clone();
            let angefragt = konto_id.clone();
            self.im_kern(
                window,
                cx,
                async move { kern.ordner(konto_id).await },
                move |dies, ergebnis, _window, _cx| {
                    let stand = match ergebnis {
                        Ok(ordner) => Nebenordner::Da(ordner),
                        Err(fehler) => {
                            tracing::warn!(%fehler, "Ordnerliste eines Kontos fehlgeschlagen");
                            Nebenordner::Fehler
                        }
                    };
                    // Inzwischen entfernt oder vom Wählen schon versorgt?
                    if let Some(platz @ Nebenordner::Laedt) = dies.nebenkonten.get_mut(&angefragt) {
                        *platz = stand;
                    }
                },
            );
        }
    }

    /// Das gewählte Konto wechselt: Die Ordner des alten bleiben stehen.
    pub(crate) fn ordner_beiseite(&mut self) {
        let ordner = std::mem::take(&mut self.ordner);
        if let Some(konto_id) = self.gewaehltes_konto.clone()
            && !ordner.is_empty()
        {
            self.nebenkonten.insert(konto_id, Nebenordner::Da(ordner));
        }
    }

    /// Setzt die Ungelesen-Zahlen eines Kontos, gewählt oder nicht.
    pub(crate) fn zahlen_setzen(&mut self, konto_id: &str, je_ordner: &HashMap<String, u32>) {
        let setzen = |liste: &mut Vec<OrdnerAnsicht>| {
            for ordner in liste {
                ordner.ungelesen = je_ordner.get(&ordner.id).copied().unwrap_or(0);
            }
        };
        if self.gewaehltes_konto.as_deref() == Some(konto_id) {
            setzen(&mut self.ordner);
        }
        if let Some(Nebenordner::Da(ordner)) = self.nebenkonten.get_mut(konto_id) {
            setzen(ordner);
        }
    }

    /// Ein Klick auf einen Ordner der Seitenleiste. Gehört er zu einem
    /// anderen Konto, wird das gewählt und gleich dieser Ordner geöffnet.
    pub(crate) fn ordner_angeklickt(
        &mut self,
        konto_id: String,
        ordner_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.einstellungen.is_some() {
            self.einstellungen_schliessen(cx);
        }
        self.vorschlaege.offen = false;
        if self.gewaehltes_konto.as_ref() == Some(&konto_id) {
            self.ordner_waehlen(ordner_id, window, cx);
        } else {
            self.konto_waehlen_mit(konto_id, Some(ordner_id), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;
    use mail_core::Gesundheit;

    fn konto(id: &str) -> KontoAnsicht {
        KontoAnsicht {
            id: id.into(),
            beschriftung: id.into(),
            adresse: format!("{id}@localhost"),
            absendername: None,
            gesundheit: Gesundheit::Gut,
            ungelesen: 0,
        }
    }

    fn ordner(id: &str, rolle: Ordnerrolle, ungelesen: u32) -> OrdnerAnsicht {
        OrdnerAnsicht {
            id: id.into(),
            pfad: id.into(),
            beschriftung: id.into(),
            rolle,
            gesamt: 9,
            ungelesen,
            serverrolle: None,
        }
    }

    #[test]
    fn klappzustand_uebersteht_speichern_und_lesen() {
        let verzeichnis =
            std::env::temp_dir().join(format!("rustymail-klappen-{}", std::process::id()));
        let datei = Klappzustand::datei(&verzeichnis.to_string_lossy());

        // Erster Start: keine Datei, kein Verzeichnis.
        assert_eq!(Klappzustand::lesen_aus(&datei), Klappzustand::default());

        let mut klappen = Klappzustand::default();
        klappen.setzen("a", true);
        klappen.setzen("b", true);
        klappen.setzen("c", false);
        klappen.speichern_in(&datei).expect("speichern");
        let gelesen = Klappzustand::lesen_aus(&datei);
        assert_eq!(gelesen, klappen);
        assert!(gelesen.offen("a") && gelesen.offen("b") && !gelesen.offen("c"));

        // Kaputte Zeilen halten die heilen nicht auf.
        std::fs::write(&datei, "Unsinn\nvielleicht a\n\nauf b\n").expect("schreiben");
        let gelesen = Klappzustand::lesen_aus(&datei);
        assert!(!gelesen.offen("a") && gelesen.offen("b"));

        std::fs::remove_dir_all(&verzeichnis).ok();
    }

    #[test]
    fn konten_klappen_unabhaengig_voneinander() {
        let mut klappen = Klappzustand::default();
        assert!(!klappen.offen("a"), "nie angefasst ist zu");
        assert!(klappen.setzen("a", true));
        assert!(klappen.setzen("b", true));
        assert!(klappen.offen("a") && klappen.offen("b"));
        assert!(!klappen.setzen("a", true), "nichts geändert");
        assert!(klappen.setzen("a", false));
        assert!(!klappen.offen("a") && klappen.offen("b"));
    }

    #[test]
    fn von_selbst_gewaehlt_klappt_nichts_auf_was_jemand_zugeklappt_hat() {
        let mut klappen = Klappzustand::default();
        assert!(klappen.vorgabe_offen("neu"));
        assert!(klappen.offen("neu"));

        klappen.setzen("neu", false);
        assert!(!klappen.vorgabe_offen("neu"));
        assert!(!klappen.offen("neu"));
    }

    #[test]
    fn entfernte_konten_werden_vergessen() {
        let mut klappen = Klappzustand::default();
        klappen.setzen("a", true);
        klappen.setzen("weg", true);
        klappen.nur(&[konto("a")]);
        assert!(klappen.offen("a") && !klappen.offen("weg"));
    }

    #[test]
    fn am_zugeklappten_konto_zaehlt_nur_der_eingang() {
        let liste = [
            ordner("k/INBOX", Ordnerrolle::Eingang, 3),
            ordner("k/Junk", Ordnerrolle::Spam, 40),
        ];
        assert_eq!(eingang_ungelesen(&liste), 3);
        assert_eq!(eingang_ungelesen(&[]), 0);
    }

    #[test]
    fn der_angeklickte_ordner_geht_vor_dem_eingang() {
        let liste = [
            ordner("k/Archiv", Ordnerrolle::Archiv, 0),
            ordner("k/INBOX", Ordnerrolle::Eingang, 0),
        ];
        let oeffnen = |ziel| zu_oeffnen(&liste, ziel);
        assert_eq!(oeffnen(Some("k/Archiv")).as_deref(), Some("k/Archiv"));
        assert_eq!(oeffnen(None).as_deref(), Some("k/INBOX"));
        // Inzwischen beim Server gelöscht: der Eingang statt nichts.
        assert_eq!(oeffnen(Some("k/weg")).as_deref(), Some("k/INBOX"));
        assert_eq!(zu_oeffnen(&[], None), None);
    }
}
