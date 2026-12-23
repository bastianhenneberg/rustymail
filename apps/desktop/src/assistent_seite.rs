//! Die Einstellungsseite „Assistent“ (#11762): woher der Postfachassistent
//! seine Vorschläge holt, und für welche Konten er Mails lesen darf.
//!
//! Was gespeichert ist, weiss der Kern (`mail_core::assistent`); hier steht
//! nur, was die Seite gerade zeigt. Der API-Schlüssel geht beim Speichern
//! in den Tresor und ist danach für die Oberfläche weg: Sie fragt den Kern
//! nur noch, *ob* einer hinterlegt ist.
//!
//! Bei jeder Quelle steht, wohin der Mailtext geht (Bastian, 22.12.2026:
//! „für manche ist es ja auch ein datenschutzrelevantes Thema“). Nur das —
//! keine Aussagen über Löschfristen oder Training, die hier niemand belegt.
//!
//! „Claude (Abo)“ (#11753) ruft das installierte `claude` auf; die Seite
//! zeigt, ob es gefunden wird und angemeldet ist. Weitere Quellen (Codex
//! #11751, OpenAI-kompatibel #11754) kommen als weitere Variante von
//! [`Quellwahl`] dazu.

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantSource, SubscriptionDetection, SubscriptionLogin};

use crate::einstellungen::{beschriftet, gruppe, seitenkopf, unterzeile};
use crate::{Postfach, Symbol, leise, zeitpunkt_lang};

/// Wo Ollama üblicherweise lauscht.
pub(crate) const OLLAMA_VORGABE: &str = "http://127.0.0.1:11434";

/// Die Modelle von Anthropic zur Wahl; das erste ist die Vorgabe
/// (Bastian, 22.12.2026: „Sonnet 5.5“).
pub(crate) const CLAUDE_MODELLE: [(&str, &str); 3] = [
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
];

/// Die Knopfreihe „Quelle“. Anders als [`Assistentquelle`] ohne Angaben:
/// Ollama kann gewählt sein, bevor ein Modell feststeht und gespeichert ist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quellwahl {
    Aus,
    Claude,
    ClaudeAbo,
    Ollama,
}

impl Quellwahl {
    pub(crate) const ALLE: [(Quellwahl, &'static str); 4] = [
        (Quellwahl::Aus, "Aus"),
        (Quellwahl::Claude, "Claude (API-Schlüssel)"),
        (Quellwahl::ClaudeAbo, "Claude (Abo)"),
        (Quellwahl::Ollama, "Ollama"),
    ];

    pub(crate) fn von(quelle: &AssistantSource) -> Self {
        match quelle {
            AssistantSource::Off => Self::Aus,
            AssistantSource::Anthropic { .. } => Self::Claude,
            AssistantSource::ClaudeAbo { .. } => Self::ClaudeAbo,
            AssistantSource::Ollama { .. } => Self::Ollama,
        }
    }
}

/// Liegt die Adresse auf diesem Rechner? Nur was ohne Nachschlagen sicher
/// ist: `localhost`, 127.0.0.0/8 und `::1` (so auch der Kern). Ein Name,
/// der zufällig hierher zeigt, zählt nicht — lieber einmal zu oft „geht an“.
pub(crate) fn auf_diesem_rechner(adresse: &str) -> bool {
    match url::Url::parse(adresse.trim())
        .ok()
        .and_then(|url| url.host().map(|host| host.to_owned()))
    {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Der Satz bei der Einwilligung: wohin der Text der Mails geht. Sachlich,
/// ohne Versprechen über das, was dort damit geschieht.
pub(crate) fn zielsatz(quelle: &AssistantSource) -> Option<String> {
    const ANFANG: &str = "Der Text der Mails, die du zusammenfassen lässt,";
    match quelle {
        AssistantSource::Off => None,
        AssistantSource::Anthropic { .. } => Some(format!("{ANFANG} geht an Anthropic (USA).")),
        AssistantSource::ClaudeAbo { .. } => Some(format!(
            "{ANFANG} geht über dein installiertes claude an Anthropic (USA), abgerechnet über \
             dein Abo."
        )),
        AssistantSource::Ollama {
            address: adresse, ..
        } if auf_diesem_rechner(adresse) => Some(format!(
            "{ANFANG} bleibt auf diesem Rechner (Ollama unter {adresse})."
        )),
        AssistantSource::Ollama {
            address: adresse, ..
        } => Some(format!("{ANFANG} geht an das Ollama unter {adresse}.")),
    }
}

/// Wer den Vorschlag geschrieben hat, für die Marke über einer
/// Zusammenfassung (`assistent.rs`).
pub(crate) fn herkunft(quelle: &AssistantSource) -> Option<String> {
    match quelle {
        AssistantSource::Off => None,
        AssistantSource::Anthropic { .. } => Some("von Claude".into()),
        AssistantSource::ClaudeAbo { .. } => Some("von Claude (Abo)".into()),
        AssistantSource::Ollama { model: modell, .. } => Some(format!("von Ollama {modell}")),
    }
}

/// Was nach dem Speichern einer Quelle unten steht.
pub(crate) fn gespeichert_satz(quelle: &AssistantSource, zurueckgesetzt: bool) -> String {
    let mut satz = match zielsatz(quelle) {
        None => "Der Assistent ist aus.".to_owned(),
        Some(ziel) => format!("Gespeichert. {ziel}"),
    };
    if zurueckgesetzt {
        satz.push_str(" Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein.");
    }
    satz
}

/// Der Satz vor einem Wechsel, solange Konten eingeschaltet sind.
pub(crate) const WECHSELSATZ: &str =
    "Wechselst du zu einem anderen Ziel, musst du den Assistenten für jedes Konto neu einschalten.";

/// Die Knöpfe der Modellwahl für Claude: die bekannten, und ein anders
/// gespeichertes Modell zusätzlich mit seinem Namen, damit es nicht
/// unsichtbar gewählt ist.
pub(crate) fn claude_modelle(gespeichert: Option<&str>) -> Vec<(String, String)> {
    let mut modelle: Vec<(String, String)> = CLAUDE_MODELLE
        .iter()
        .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
        .collect();
    if let Some(eigenes) = gespeichert.filter(|modell| !modelle.iter().any(|(id, _)| id == modell))
    {
        modelle.push((eigenes.to_owned(), eigenes.to_owned()));
    }
    modelle
}

/// Was nach einer Aktion auf der Seite unten steht.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Rueckmeldung {
    Gut(String),
    Fehler(String),
}

/// Der Zustand der Seite und, für die Leseansicht, was der Kern zuletzt
/// über Quelle und Einwilligungen gesagt hat.
pub(crate) struct Assistentseite {
    /// Was der Kern gespeichert hat.
    pub(crate) quelle: AssistantSource,
    /// Was die Knopfreihe zeigt. Weicht nur ab, solange Ollama gewählt,
    /// aber noch kein Modell gespeichert ist.
    pub(crate) wahl: Quellwahl,
    /// `None`: noch nicht gefragt.
    pub(crate) schluessel_vorhanden: Option<bool>,
    /// „Ändern“ gedrückt: Das Feld steht wieder da.
    schluessel_aendern: bool,
    schluesselfeld: Entity<InputState>,
    adressfeld: Entity<InputState>,
    /// Der Hinweis des Kerns zur Adresse (unverschlüsselt im Netz), oder
    /// warum es keine Adresse ist.
    adresse: Result<Option<String>, String>,
    /// Die Modelle des Ollama unter der Adresse; `None`: noch nicht gefragt.
    modelle: Option<Result<Vec<String>, String>>,
    /// Die Adresse, für die `modelle` gilt.
    modelle_fuer: String,
    modelle_laden: bool,
    /// Claude (Abo): eigener Pfad zum Programm, leer = suchen.
    abo_pfadfeld: Entity<InputState>,
    /// Claude (Abo): eigenes Modell, leer = Standardmodell des Programms.
    abo_modellfeld: Entity<InputState>,
    /// Wo `claude` liegt und ob es angemeldet ist; `None`: noch nicht gefragt.
    abo_erkennung: Option<SubscriptionDetection>,
    abo_pruefen: bool,
    /// Je Konto: seit wann eingewilligt (`None`: nicht).
    pub(crate) einwilligungen: HashMap<String, Option<i64>>,
    laeuft: bool,
    rueckmeldung: Option<Rueckmeldung>,
    _adresse_abo: Subscription,
}

impl Assistentseite {
    pub(crate) fn neu(window: &mut Window, cx: &mut Context<Postfach>) -> Self {
        let schluesselfeld = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("sk-ant-…")
        });
        let adressfeld = cx.new(|cx| InputState::new(window, cx).default_value(OLLAMA_VORGABE));
        let abo_pfadfeld =
            cx.new(|cx| InputState::new(window, cx).placeholder("leer: automatisch suchen"));
        let abo_modellfeld =
            cx.new(|cx| InputState::new(window, cx).placeholder("leer: Standardmodell von claude"));
        let abo =
            cx.subscribe_in(
                &adressfeld,
                window,
                |dies, _feld, ereignis, window, cx| match ereignis {
                    InputEvent::Change => dies.assistent_adresse_geaendert(cx),
                    InputEvent::PressEnter { .. } => dies.assistent_modelle_holen(window, cx),
                    _ => {}
                },
            );
        Self {
            quelle: AssistantSource::Off,
            wahl: Quellwahl::Aus,
            schluessel_vorhanden: None,
            schluessel_aendern: false,
            schluesselfeld,
            adressfeld,
            adresse: Ok(None),
            modelle: None,
            modelle_fuer: String::new(),
            modelle_laden: false,
            abo_pfadfeld,
            abo_modellfeld,
            abo_erkennung: None,
            abo_pruefen: false,
            einwilligungen: HashMap::new(),
            laeuft: false,
            rueckmeldung: None,
            _adresse_abo: abo,
        }
    }

    /// Ist der Assistent für dieses Konto freigegeben?
    pub(crate) fn eingewilligt(&self, konto_id: &str) -> bool {
        matches!(self.einwilligungen.get(konto_id), Some(Some(_)))
    }

    /// Für wie viele Konten der Assistent eingeschaltet ist.
    pub(crate) fn freigegeben(&self) -> usize {
        self.einwilligungen
            .values()
            .filter(|seit| seit.is_some())
            .count()
    }
}

impl Postfach {
    /// Die Seite wird gezeigt: alles neu lesen, und ist Ollama gewählt,
    /// gleich dessen Modelle zur Auswahl holen (`/api/tags`, lädt nichts).
    pub(crate) fn assistent_seite_oeffnen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistent.rueckmeldung = None;
        self.assistent.modelle = None;
        self.assistent.modelle_fuer.clear();
        self.assistent_laden_und(true, window, cx);
    }

    /// Liest Quelle, ob ein Schlüssel da ist, und die Einwilligungen aller
    /// Konten. Nach dem Laden der Konten (für den Knopf „Zusammenfassen“)
    /// und beim Öffnen der Seite.
    pub(crate) fn assistent_laden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistent_laden_und(false, window, cx);
    }

    fn assistent_laden_und(
        &mut self,
        modelle_holen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let konten: Vec<String> = self.konten.iter().map(|konto| konto.id.clone()).collect();
        self.im_kern(
            window,
            cx,
            async move {
                let quelle = kern.assistant_setting();
                let schluessel = kern.assistant_has_key();
                let einwilligungen: Vec<_> = konten
                    .into_iter()
                    .map(|id| {
                        let stand = kern.assistant_consent(id.clone());
                        (id, stand)
                    })
                    .collect();
                (quelle, schluessel, einwilligungen)
            },
            move |dies, (quelle, schluessel, einwilligungen), window, cx| {
                let seite = &mut dies.assistent;
                match quelle {
                    Ok(quelle) => {
                        let ollama = matches!(quelle, AssistantSource::Ollama { .. });
                        let abo = matches!(quelle, AssistantSource::ClaudeAbo { .. });
                        dies.assistent_quelle_uebernehmen(quelle, window, cx);
                        if modelle_holen && ollama {
                            dies.assistent_modelle_holen(window, cx);
                        }
                        if modelle_holen && abo {
                            dies.assistent_abo_erkennen(window, cx);
                        }
                    }
                    Err(fehler) => {
                        seite.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                    }
                }
                let seite = &mut dies.assistent;
                match schluessel {
                    Ok(da) => seite.schluessel_vorhanden = Some(da),
                    Err(fehler) => {
                        seite.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                    }
                }
                for (id, stand) in einwilligungen {
                    match stand {
                        Ok(seit) => {
                            seite.einwilligungen.insert(id, seit);
                        }
                        Err(fehler) => {
                            seite.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                        }
                    }
                }
            },
        );
    }

    /// Was der Kern gespeichert hat, auf die Seite: Wahl, und bei Ollama
    /// die Adresse ins Feld.
    fn assistent_quelle_uebernehmen(
        &mut self,
        quelle: AssistantSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seite = &mut self.assistent;
        seite.wahl = Quellwahl::von(&quelle);
        if let AssistantSource::Ollama {
            address: adresse, ..
        } = &quelle
            && seite.adressfeld.read(cx).value().trim() != adresse
        {
            let adresse = adresse.clone();
            seite
                .adressfeld
                .update(cx, |feld, cx| feld.set_value(adresse, window, cx));
        }
        if let AssistantSource::ClaudeAbo {
            path: pfad,
            model: modell,
        } = &quelle
        {
            for (feld, wert) in [
                (seite.abo_pfadfeld.clone(), pfad.clone().unwrap_or_default()),
                (
                    seite.abo_modellfeld.clone(),
                    modell.clone().unwrap_or_default(),
                ),
            ] {
                if feld.read(cx).value().trim() != wert {
                    feld.update(cx, |feld, cx| feld.set_value(wert, window, cx));
                }
            }
        }
        self.assistent.quelle = quelle;
        self.assistent_adresse_geaendert(cx);
    }

    /// Claude (Abo), wie es in den Feldern steht.
    fn assistent_abo_aus_feldern(&self, cx: &App) -> AssistantSource {
        let wert = |feld: &Entity<InputState>| {
            Some(feld.read(cx).value().trim().to_owned()).filter(|wert| !wert.is_empty())
        };
        AssistantSource::ClaudeAbo {
            path: wert(&self.assistent.abo_pfadfeld),
            model: wert(&self.assistent.abo_modellfeld),
        }
    }

    /// Sucht `claude` (eigener Pfad aus dem Feld, sonst die festen Orte und
    /// dann `PATH`) und fragt, ob es angemeldet ist. Liest keine Mail.
    fn assistent_abo_erkennen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let pfad = Some(
            self.assistent
                .abo_pfadfeld
                .read(cx)
                .value()
                .trim()
                .to_owned(),
        )
        .filter(|pfad| !pfad.is_empty());
        self.assistent.abo_pruefen = true;
        self.im_kern(
            window,
            cx,
            async move { kern.assistant_detect_subscription(pfad).await },
            |dies, erkennung, _window, _cx| {
                dies.assistent.abo_pruefen = false;
                dies.assistent.abo_erkennung = Some(erkennung);
            },
        );
        cx.notify();
    }

    /// Speichert Pfad und Modell aus den Feldern und prüft neu.
    fn assistent_abo_speichern(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let quelle = self.assistent_abo_aus_feldern(cx);
        self.assistent_einstellen(quelle, window, cx);
        self.assistent_abo_erkennen(window, cx);
    }

    /// Prüft die Adresse im Feld beim Tippen: Hinweis bei `http://` ins
    /// Netz, Fehler bei etwas, das keine Adresse ist. Die Modellliste gilt
    /// dann nicht mehr.
    fn assistent_adresse_geaendert(&mut self, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let adresse = self.assistent.adressfeld.read(cx).value().trim().to_owned();
        let seite = &mut self.assistent;
        seite.adresse = kern
            .assistant_check_ollama(adresse.clone())
            .map(|angabe| angabe.hint)
            .map_err(|fehler| fehler.to_string());
        if adresse != seite.modelle_fuer {
            seite.modelle = None;
        }
        cx.notify();
    }

    fn assistent_quelle_waehlen(
        &mut self,
        wahl: Quellwahl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.assistent.wahl = wahl;
        self.assistent.rueckmeldung = None;
        match wahl {
            Quellwahl::Aus => self.assistent_einstellen(AssistantSource::Off, window, cx),
            Quellwahl::Claude => {
                let modell = match &self.assistent.quelle {
                    AssistantSource::Anthropic { model: modell } => modell.clone(),
                    _ => CLAUDE_MODELLE[0].0.to_owned(),
                };
                self.assistent_einstellen(AssistantSource::Anthropic { model: modell }, window, cx)
            }
            Quellwahl::ClaudeAbo => {
                let quelle = self.assistent_abo_aus_feldern(cx);
                self.assistent_einstellen(quelle, window, cx);
                self.assistent_abo_erkennen(window, cx);
            }
            // Gespeichert wird erst mit dem Modell; vorher die Liste holen.
            Quellwahl::Ollama => {
                if !matches!(self.assistent.quelle, AssistantSource::Ollama { .. }) {
                    self.assistent_modelle_holen(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Speichert die Quelle. Wechselt dabei das Ziel der Mails, entzieht
    /// der Kern allen Konten die Einwilligung; deshalb werden sie danach
    /// neu gelesen.
    fn assistent_einstellen(
        &mut self,
        quelle: AssistantSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let konten: Vec<String> = self.konten.iter().map(|konto| konto.id.clone()).collect();
        let vorher = self.assistent.freigegeben();
        self.assistent.laeuft = true;
        self.im_kern(
            window,
            cx,
            async move {
                let ergebnis = kern.assistant_configure(quelle);
                let einwilligungen: Vec<_> = konten
                    .into_iter()
                    .map(|id| {
                        let stand = kern.assistant_consent(id.clone());
                        (id, stand)
                    })
                    .collect();
                (ergebnis, einwilligungen)
            },
            move |dies, (ergebnis, einwilligungen), window, cx| {
                dies.assistent.laeuft = false;
                for (id, stand) in einwilligungen {
                    if let Ok(seit) = stand {
                        dies.assistent.einwilligungen.insert(id, seit);
                    }
                }
                match ergebnis {
                    Ok(quelle) => {
                        let zurueckgesetzt = vorher > 0 && dies.assistent.freigegeben() == 0;
                        dies.assistent.rueckmeldung =
                            Some(Rueckmeldung::Gut(gespeichert_satz(&quelle, zurueckgesetzt)));
                        dies.assistent_quelle_uebernehmen(quelle, window, cx);
                    }
                    Err(fehler) => {
                        dies.assistent.wahl = Quellwahl::von(&dies.assistent.quelle);
                        dies.assistent.rueckmeldung =
                            Some(Rueckmeldung::Fehler(fehler.to_string()));
                    }
                }
            },
        );
    }

    /// Fragt das Ollama unter der Adresse im Feld nach seinen Modellen
    /// (`/api/tags`). Lädt kein Modell.
    fn assistent_modelle_holen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        if self.assistent.adresse.is_err() {
            return;
        }
        let adresse = self.assistent.adressfeld.read(cx).value().trim().to_owned();
        self.assistent.modelle_laden = true;
        self.assistent.modelle_fuer = adresse.clone();
        self.im_kern(
            window,
            cx,
            async move { kern.assistant_ollama_models(adresse).await },
            |dies, ergebnis, _window, _cx| {
                let seite = &mut dies.assistent;
                seite.modelle_laden = false;
                seite.modelle = Some(ergebnis.map_err(|fehler| fehler.to_string()));
            },
        );
        cx.notify();
    }

    fn assistent_schluessel_speichern(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let schluessel = self.assistent.schluesselfeld.read(cx).value().to_string();
        // Das Feld wird sofort leer, nicht erst nach dem Speichern: Der
        // Schlüssel soll keinen Augenblick länger im Fenster stehen als nötig.
        self.assistent
            .schluesselfeld
            .update(cx, |feld, cx| feld.set_value("", window, cx));
        if schluessel.trim().is_empty() {
            return;
        }
        self.assistent.laeuft = true;
        self.im_kern(
            window,
            cx,
            async move { kern.assistant_set_key(schluessel) },
            |dies, ergebnis, _window, _cx| {
                let seite = &mut dies.assistent;
                seite.laeuft = false;
                match ergebnis {
                    Ok(()) => {
                        seite.schluessel_vorhanden = Some(true);
                        seite.schluessel_aendern = false;
                        seite.rueckmeldung =
                            Some(Rueckmeldung::Gut("API-Schlüssel gespeichert.".into()));
                    }
                    Err(fehler) => {
                        seite.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                    }
                }
            },
        );
        cx.notify();
    }

    fn assistent_schluessel_entfernen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.assistent.laeuft = true;
        self.im_kern(
            window,
            cx,
            async move { kern.assistant_delete_key() },
            |dies, ergebnis, _window, _cx| {
                let seite = &mut dies.assistent;
                seite.laeuft = false;
                match ergebnis {
                    Ok(()) => {
                        seite.schluessel_vorhanden = Some(false);
                        seite.schluessel_aendern = false;
                        seite.rueckmeldung =
                            Some(Rueckmeldung::Gut("API-Schlüssel entfernt.".into()));
                    }
                    Err(fehler) => {
                        seite.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                    }
                }
            },
        );
        cx.notify();
    }

    fn assistent_einwilligen(
        &mut self,
        konto_id: String,
        ja: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        self.im_kern(
            window,
            cx,
            async move {
                let stand = kern.assistant_grant_consent(konto_id.clone(), ja);
                (konto_id, stand)
            },
            |dies, (konto_id, stand), _window, _cx| match stand {
                Ok(seit) => {
                    dies.assistent.einwilligungen.insert(konto_id, seit);
                    // „Schalte sie neu ein“ ist damit erledigt.
                    dies.assistent.rueckmeldung = None;
                }
                Err(fehler) => {
                    dies.assistent.rueckmeldung = Some(Rueckmeldung::Fehler(fehler.to_string()))
                }
            },
        );
    }

    /// Eine Reihe von Knöpfen für Möglichkeiten, die erst zur Laufzeit
    /// feststehen (Modelle). Wie [`Postfach::wahl`], nur mit Text.
    fn assistent_knopfreihe(
        &self,
        id: &'static str,
        moeglichkeiten: Vec<(String, String)>,
        aktuell: Option<&str>,
        cx: &mut Context<Self>,
        waehlen: impl Fn(&mut Postfach, String, &mut Window, &mut Context<Postfach>) + 'static,
    ) -> Div {
        let waehlen = std::rc::Rc::new(waehlen);
        h_flex()
            .gap_1()
            .flex_wrap()
            .children(moeglichkeiten.into_iter().enumerate().map(
                |(nummer, (wert, beschriftung))| {
                    let gewaehlt = aktuell == Some(wert.as_str());
                    let waehlen = waehlen.clone();
                    Button::new((id, nummer))
                        .small()
                        .disabled(self.assistent.laeuft)
                        .when(gewaehlt, |knopf| knopf.primary())
                        .when(!gewaehlt, |knopf| knopf.outline())
                        .label(beschriftung)
                        .on_click(cx.listener(move |dies, _, window, cx| {
                            waehlen(dies, wert.clone(), window, cx)
                        }))
                },
            ))
    }

    pub(crate) fn seite_assistent(&self, cx: &mut Context<Self>) -> AnyElement {
        let seite = &self.assistent;
        let quellwahl = self.wahl(
            "assistent-quelle",
            &Quellwahl::ALLE,
            seite.wahl,
            cx,
            |dies, wahl, window, cx| dies.assistent_quelle_waehlen(wahl, window, cx),
        );

        let mut inhalt = v_flex()
            .child(seitenkopf(
                "Assistent",
                unterzeile(
                    "Fasst ein Gespräch auf Knopfdruck zusammen. Gilt für dieses Gerät; welche \
                     Konten er lesen darf, steht unten.",
                    cx,
                ),
                cx,
            ))
            .child(
                gruppe(
                    "Quelle",
                    Some("Welches Modell die Mails liest. Ohne Quelle ist RustyMail ein Mail-Client ohne Assistent."),
                    cx,
                )
                .child(h_flex().child(quellwahl))
                .when(seite.freigegeben() > 0, |gruppe| gruppe.child(leise(WECHSELSATZ, cx))),
            );

        inhalt = match seite.wahl {
            Quellwahl::Aus => inhalt,
            Quellwahl::Claude => inhalt.child(self.assistent_claude(cx)),
            Quellwahl::ClaudeAbo => inhalt.child(self.assistent_claude_abo(cx)),
            Quellwahl::Ollama => inhalt.child(self.assistent_ollama(cx)),
        };

        inhalt = inhalt.child(self.assistent_konten(cx));

        let theme = cx.theme();
        inhalt
            .when_some(seite.rueckmeldung.clone(), |inhalt, rueckmeldung| {
                let (symbol, farbe, text) = match rueckmeldung {
                    Rueckmeldung::Gut(text) => (Symbol::CircleCheck, theme.success, text),
                    Rueckmeldung::Fehler(text) => (Symbol::CircleX, theme.danger, text),
                };
                inhalt.child(
                    h_flex()
                        .id("assistent-rueckmeldung")
                        .gap_1p5()
                        .items_start()
                        .pt_3()
                        .text_sm()
                        .text_color(farbe)
                        .child(Icon::new(symbol).small())
                        .child(div().flex_1().min_w_0().whitespace_normal().child(text)),
                )
            })
            .into_any_element()
    }

    fn assistent_claude(&self, cx: &mut Context<Self>) -> Div {
        let seite = &self.assistent;
        let modell = match &seite.quelle {
            AssistantSource::Anthropic { model: modell } => Some(modell.as_str()),
            _ => None,
        };
        let modellwahl = self.assistent_knopfreihe(
            "assistent-claude-modell",
            claude_modelle(modell),
            modell,
            cx,
            |dies, modell, window, cx| {
                dies.assistent_einstellen(AssistantSource::Anthropic { model: modell }, window, cx)
            },
        );

        let schluessel: AnyElement = match (seite.schluessel_vorhanden, seite.schluessel_aendern) {
            (Some(true), false) => h_flex()
                .gap_2()
                .items_center()
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .text_sm()
                        .text_color(cx.theme().success)
                        .child(Icon::new(Symbol::CircleCheck).small())
                        .child("Gespeichert"),
                )
                .child(
                    Button::new("assistent-schluessel-aendern")
                        .outline()
                        .small()
                        .disabled(seite.laeuft)
                        .label("Ändern")
                        .on_click(cx.listener(|dies, _, _window, cx| {
                            dies.assistent.schluessel_aendern = true;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("assistent-schluessel-entfernen")
                        .danger()
                        .small()
                        .disabled(seite.laeuft)
                        .label("Entfernen")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.assistent_schluessel_entfernen(window, cx)
                        })),
                )
                .into_any_element(),
            _ => h_flex()
                .gap_2()
                .items_end()
                .child(
                    v_flex()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if seite.schluessel_aendern {
                                    "Neuer API-Schlüssel"
                                } else {
                                    "API-Schlüssel"
                                }),
                        )
                        .child(Input::new(&seite.schluesselfeld).small()),
                )
                .child(
                    Button::new("assistent-schluessel-speichern")
                        .primary()
                        .small()
                        .loading(seite.laeuft)
                        .disabled(seite.laeuft)
                        .label("Speichern")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.assistent_schluessel_speichern(window, cx)
                        })),
                )
                .when(seite.schluessel_aendern, |reihe| {
                    reihe.child(
                        Button::new("assistent-schluessel-abbrechen")
                            .ghost()
                            .small()
                            .label("Abbrechen")
                            .on_click(cx.listener(|dies, _, window, cx| {
                                dies.assistent.schluessel_aendern = false;
                                dies.assistent
                                    .schluesselfeld
                                    .update(cx, |feld, cx| feld.set_value("", window, cx));
                                cx.notify();
                            })),
                    )
                })
                .into_any_element(),
        };

        gruppe(
            "Claude",
            Some(
                "Mit deinem eigenen API-Schlüssel von Anthropic (console.anthropic.com). Er liegt \
                 im Schlüsselbund des Systems, nicht in der Datenbank, und wird hier nie wieder \
                 angezeigt.",
            ),
            cx,
        )
        .child(schluessel)
        .child(beschriftet("Modell", modellwahl, cx))
    }

    /// Claude (Abo): ob `claude` gefunden wird (mit Pfad), ob es angemeldet
    /// ist, eigener Pfad und eigenes Modell.
    fn assistent_claude_abo(&self, cx: &mut Context<Self>) -> Div {
        let seite = &self.assistent;
        let theme = cx.theme();
        let zeile = |symbol: Symbol, farbe: Hsla, text: String| {
            h_flex()
                .gap_1p5()
                .items_start()
                .text_sm()
                .text_color(farbe)
                .child(Icon::new(symbol).small())
                .child(div().flex_1().min_w_0().whitespace_normal().child(text))
        };
        let stand: AnyElement = match &seite.abo_erkennung {
            _ if seite.abo_pruefen => leise("Suche claude …", cx).into_any_element(),
            None => leise("Noch nicht geprüft.", cx).into_any_element(),
            Some(SubscriptionDetection { path: None, .. }) => v_flex()
                .gap_1()
                .child(zeile(
                    Symbol::CircleX,
                    theme.danger,
                    "claude nicht gefunden.".into(),
                ))
                .child(leise(
                    "Gesucht in /usr/bin, /usr/local/bin, ~/.local/bin, ~/.claude/local, \
                     ~/.npm-global/bin, dann im PATH. Liegt es woanders, trag den Pfad unten \
                     ein.",
                    cx,
                ))
                .into_any_element(),
            Some(SubscriptionDetection {
                path: Some(pfad),
                login: anmeldung,
            }) => {
                let anmeldung = match anmeldung {
                    SubscriptionLogin::LoginResult { subscription: abo } => zeile(
                        Symbol::CircleCheck,
                        theme.success,
                        match abo {
                            Some(abo) => format!("Angemeldet (Abo: {abo})."),
                            None => "Angemeldet.".into(),
                        },
                    ),
                    SubscriptionLogin::NotLoggedIn => zeile(
                        Symbol::CircleX,
                        theme.danger,
                        "Nicht angemeldet – bitte im Terminal `claude` starten und anmelden."
                            .into(),
                    ),
                    SubscriptionLogin::Unknown => zeile(
                        Symbol::Info,
                        theme.warning,
                        "Ob claude angemeldet ist, ließ sich nicht feststellen.".into(),
                    ),
                };
                v_flex()
                    .gap_1()
                    .child(zeile(
                        Symbol::CircleCheck,
                        theme.success,
                        format!("Gefunden: {pfad}"),
                    ))
                    .child(anmeldung)
                    .into_any_element()
            }
        };
        let feld = |titel: &'static str, eingabe: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(titel),
                )
                .child(Input::new(eingabe).small())
        };

        gruppe(
            "Claude (Abo)",
            Some(
                "Über das auf diesem Rechner installierte claude (Claude Code) und das Abo, mit \
                 dem es angemeldet ist. RustyMail ruft es ohne Werkzeuge auf: Es bekommt nur \
                 den Text der Mails und kann keine Dateien lesen und keine Befehle ausführen.",
            ),
            cx,
        )
        .child(stand)
        .child(feld("Eigener Pfad zu claude", &seite.abo_pfadfeld))
        .child(feld(
            "Modell (z. B. sonnet oder opus)",
            &seite.abo_modellfeld,
        ))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("assistent-abo-speichern")
                        .primary()
                        .small()
                        .loading(seite.laeuft)
                        .disabled(seite.laeuft)
                        .label("Speichern")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.assistent_abo_speichern(window, cx)
                        })),
                )
                .child(
                    Button::new("assistent-abo-pruefen")
                        .outline()
                        .small()
                        .loading(seite.abo_pruefen)
                        .disabled(seite.abo_pruefen)
                        .label("Erneut prüfen")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.assistent_abo_erkennen(window, cx)
                        })),
                ),
        )
    }

    fn assistent_ollama(&self, cx: &mut Context<Self>) -> Div {
        let seite = &self.assistent;
        // Gewählt ist ein Modell nur für die gespeicherte Adresse. Steht im
        // Feld eine andere, ist für sie noch nichts gespeichert.
        let feld = seite.adressfeld.read(cx).value().trim().to_owned();
        let gespeichert = match &seite.quelle {
            AssistantSource::Ollama {
                model: modell,
                address: adresse,
            } if *adresse == feld => Some(modell.as_str()),
            _ => None,
        };

        let theme = cx.theme();
        let adresshinweis: Option<Div> = match &seite.adresse {
            Ok(None) => None,
            Ok(Some(hinweis)) => Some(
                h_flex()
                    .gap_1p5()
                    .items_start()
                    .text_sm()
                    .text_color(theme.warning)
                    .child(Icon::new(Symbol::Info).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(hinweis.clone()),
                    ),
            ),
            Err(fehler) => Some(
                h_flex()
                    .gap_1p5()
                    .items_start()
                    .text_sm()
                    .text_color(theme.danger)
                    .child(Icon::new(Symbol::CircleX).small())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(fehler.clone()),
                    ),
            ),
        };

        let modelle: AnyElement = match &seite.modelle {
            None if seite.modelle_laden => {
                leise("Frage Ollama nach seinen Modellen …", cx).into_any_element()
            }
            None => match gespeichert {
                // Gespeichert, aber die Liste noch nicht geholt: das Modell
                // als einziger Knopf, gewählt.
                Some(modell) => self
                    .assistent_knopfreihe(
                        "assistent-ollama-modell",
                        vec![(modell.to_owned(), modell.to_owned())],
                        Some(modell),
                        cx,
                        |_, _, _, _| {},
                    )
                    .into_any_element(),
                None => leise("Noch keine Modelle abgerufen.", cx).into_any_element(),
            },
            Some(Err(fehler)) => div()
                .text_sm()
                .whitespace_normal()
                .text_color(theme.danger)
                .child(fehler.clone())
                .into_any_element(),
            Some(Ok(liste)) if liste.is_empty() => leise(
                "Dieses Ollama hat keine Modelle. RustyMail lädt keine herunter; das geht mit \
                 „ollama pull“ auf dem Rechner, auf dem Ollama läuft.",
                cx,
            )
            .into_any_element(),
            Some(Ok(liste)) => self
                .assistent_knopfreihe(
                    "assistent-ollama-modell",
                    liste.iter().map(|m| (m.clone(), m.clone())).collect(),
                    gespeichert,
                    cx,
                    |dies, modell, window, cx| {
                        let adresse = dies.assistent.adressfeld.read(cx).value().trim().to_owned();
                        dies.assistent_einstellen(
                            AssistantSource::Ollama {
                                address: adresse,
                                model: modell,
                            },
                            window,
                            cx,
                        )
                    },
                )
                .into_any_element(),
        };

        gruppe(
            "Ollama",
            Some(
                "Ein Ollama, das schon läuft — auf diesem Rechner oder einem anderen im Netz \
                 oder VPN. RustyMail startet und installiert nichts.",
            ),
            cx,
        )
        .child(
            h_flex()
                .gap_2()
                .items_end()
                .child(
                    v_flex()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Adresse"),
                        )
                        .child(Input::new(&seite.adressfeld).small()),
                )
                .child(
                    Button::new("assistent-modelle-holen")
                        .outline()
                        .small()
                        .loading(seite.modelle_laden)
                        .disabled(seite.modelle_laden || seite.adresse.is_err())
                        .label("Modelle abrufen")
                        .on_click(cx.listener(|dies, _, window, cx| {
                            dies.assistent_modelle_holen(window, cx)
                        })),
                ),
        )
        .children(adresshinweis)
        .child(beschriftet("Modell", modelle, cx))
        .when(gespeichert.is_none(), |gruppe| {
            gruppe.child(leise(
                "Gespeichert wird, sobald ein Modell gewählt ist. Bis dahin gilt die bisherige \
                 Quelle.",
                cx,
            ))
        })
    }

    /// Je Konto ein Schalter. Darunter, wenn er an ist, wohin die Mails gehen.
    fn assistent_konten(&self, cx: &mut Context<Self>) -> Div {
        let seite = &self.assistent;
        let ziel = zielsatz(&seite.quelle);
        let aus = seite.quelle == AssistantSource::Off;
        let mut gruppe = gruppe(
            "Konten",
            Some(
                "Für welche Konten der Assistent Mails lesen darf. Er liest nur, wenn du in einem \
                 Gespräch „Zusammenfassen“ drückst.",
            ),
            cx,
        );
        if self.konten.is_empty() {
            return gruppe.child(leise("Noch kein Konto eingerichtet.", cx));
        }
        for (nummer, konto) in self.konten.iter().enumerate() {
            let seit = seite.einwilligungen.get(&konto.id).copied().flatten();
            let id = konto.id.clone();
            gruppe = gruppe.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex().child(
                            Switch::new(("assistent-konto", nummer))
                                .checked(seit.is_some())
                                .disabled(aus && seit.is_none())
                                .label(format!("{} ({})", konto.label, konto.address))
                                .on_click(cx.listener(move |dies, an: &bool, window, cx| {
                                    dies.assistent_einwilligen(id.clone(), *an, window, cx)
                                })),
                        ),
                    )
                    .when_some(seit.zip(ziel.clone()), |zeile, (seit, ziel)| {
                        zeile.child(
                            leise(
                                format!("{ziel} Eingeschaltet am {}.", zeitpunkt_lang(seit)),
                                cx,
                            )
                            .pl_10()
                            .whitespace_normal(),
                        )
                    }),
            );
        }
        gruppe.when(aus, |gruppe| {
            gruppe.child(leise("Erst eine Quelle wählen.", cx))
        })
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Das holt `gpui_kit::*` herein, und dessen `test`
    // überdeckt `#[test]` (#7313).
    use super::{
        Quellwahl, auf_diesem_rechner, claude_modelle, gespeichert_satz, herkunft, zielsatz,
    };
    use mail_core::AssistantSource;

    fn ollama(adresse: &str) -> AssistantSource {
        AssistantSource::Ollama {
            address: adresse.into(),
            model: "llama3.1:8b".into(),
        }
    }

    fn abo() -> AssistantSource {
        AssistantSource::ClaudeAbo {
            path: None,
            model: None,
        }
    }

    /// Claude per Abo: der Satz aus dem Auftrag, Herkunft und Knopf.
    #[test]
    fn claude_abo_ziel_herkunft_und_wahl() {
        assert_eq!(
            zielsatz(&abo()).as_deref(),
            Some(
                "Der Text der Mails, die du zusammenfassen lässt, geht über dein installiertes \
                 claude an Anthropic (USA), abgerechnet über dein Abo."
            )
        );
        assert_eq!(herkunft(&abo()).as_deref(), Some("von Claude (Abo)"));
        assert_eq!(Quellwahl::von(&abo()), Quellwahl::ClaudeAbo);
        assert!(
            Quellwahl::ALLE
                .iter()
                .any(|(wahl, name)| *wahl == Quellwahl::ClaudeAbo && *name == "Claude (Abo)")
        );
    }

    #[test]
    fn diese_adressen_sind_dieser_rechner() {
        for adresse in [
            "http://127.0.0.1:11434",
            "http://localhost:11434",
            "http://LOCALHOST:11434/",
            "http://127.0.0.2:11434",
            "http://[::1]:11434",
            "https://localhost",
        ] {
            assert!(auf_diesem_rechner(adresse), "{adresse}");
        }
    }

    #[test]
    fn andere_adressen_sind_nicht_dieser_rechner() {
        for adresse in [
            "http://192.168.1.20:11434",
            "http://100.97.56.232:11434",
            "https://ollama.example.org",
            "http://localhost.example.org:11434",
            "http://[fd00::1]:11434",
            "",
            "kein url",
        ] {
            assert!(!auf_diesem_rechner(adresse), "{adresse}");
        }
    }

    /// Jede Quelle nennt ihr Ziel; „aus“ hat keins.
    #[test]
    fn zielsatz_nennt_wohin_der_text_geht() {
        assert_eq!(zielsatz(&AssistantSource::Off), None);
        assert_eq!(
            zielsatz(&AssistantSource::Anthropic {
                model: "claude-sonnet-5-5".into()
            })
            .as_deref(),
            Some("Der Text der Mails, die du zusammenfassen lässt, geht an Anthropic (USA).")
        );
        assert_eq!(
            zielsatz(&ollama("http://127.0.0.1:11434")).as_deref(),
            Some(
                "Der Text der Mails, die du zusammenfassen lässt, bleibt auf diesem Rechner \
                 (Ollama unter http://127.0.0.1:11434)."
            )
        );
        assert_eq!(
            zielsatz(&ollama("http://100.97.56.232:11434")).as_deref(),
            Some(
                "Der Text der Mails, die du zusammenfassen lässt, geht an das Ollama unter \
                 http://100.97.56.232:11434."
            )
        );
    }

    /// Kein Satz verspricht etwas über Speicherdauer oder Training — das
    /// ist hier nicht belegt (Auftrag #11762).
    #[test]
    fn zielsatz_verspricht_nichts_weiter() {
        for quelle in [
            AssistantSource::Anthropic {
                model: "claude-sonnet-5-5".into(),
            },
            ollama("http://127.0.0.1:11434"),
            ollama("http://192.168.1.20:11434"),
            abo(),
        ] {
            let satz = zielsatz(&quelle).unwrap().to_lowercase();
            for wort in [
                "gelöscht",
                "speicher",
                "training",
                "trainiert",
                "tage",
                "sicher",
            ] {
                assert!(!satz.contains(wort), "{satz} enthält {wort}");
            }
        }
    }

    /// Nach dem Speichern: das Ziel, und ob die Konten neu einzuschalten
    /// sind.
    #[test]
    fn gespeichert_satz_sagt_ziel_und_zuruecksetzen() {
        assert_eq!(
            gespeichert_satz(&AssistantSource::Off, true),
            "Der Assistent ist aus. Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein."
        );
        let claude = AssistantSource::Anthropic {
            model: "claude-sonnet-5-5".into(),
        };
        assert_eq!(
            gespeichert_satz(&claude, false),
            "Gespeichert. Der Text der Mails, die du zusammenfassen lässt, geht an Anthropic (USA)."
        );
        assert!(gespeichert_satz(&claude, true).ends_with("schalte sie unten neu ein."));
    }

    #[test]
    fn herkunft_nennt_quelle_und_bei_ollama_das_modell() {
        assert_eq!(herkunft(&AssistantSource::Off), None);
        assert_eq!(
            herkunft(&AssistantSource::Anthropic {
                model: "claude-opus-5-5".into()
            })
            .as_deref(),
            Some("von Claude")
        );
        assert_eq!(
            herkunft(&ollama("http://127.0.0.1:11434")).as_deref(),
            Some("von Ollama llama3.1:8b")
        );
    }

    #[test]
    fn quellwahl_folgt_der_gespeicherten_quelle() {
        assert_eq!(Quellwahl::von(&AssistantSource::Off), Quellwahl::Aus);
        assert_eq!(
            Quellwahl::von(&AssistantSource::Anthropic {
                model: String::new()
            }),
            Quellwahl::Claude
        );
        assert_eq!(
            Quellwahl::von(&ollama("http://127.0.0.1:11434")),
            Quellwahl::Ollama
        );
    }

    /// Sonnet 5.5 ist die Vorgabe und steht vorn; ein anders gespeichertes
    /// Modell bekommt einen eigenen Knopf, ein bekanntes keinen zweiten.
    #[test]
    fn claude_modelle_vorgabe_vorn_und_eigenes_dazu() {
        let bekannt = claude_modelle(Some("claude-opus-5-5"));
        assert_eq!(bekannt.len(), 3);
        assert_eq!(bekannt[0].0, "claude-sonnet-5-5");
        assert_eq!(mail_ki_vorgabe(), bekannt[0].0);

        let eigenes = claude_modelle(Some("claude-fable-5-2"));
        assert_eq!(eigenes.len(), 4);
        assert_eq!(eigenes[3].0, "claude-fable-5-2");
        assert_eq!(claude_modelle(None).len(), 3);
    }

    /// Die Vorgabe der Seite ist die des Kerns.
    fn mail_ki_vorgabe() -> String {
        match AssistantSource::default_value() {
            AssistantSource::Anthropic { model: modell } => modell,
            andere => panic!("Vorgabe ist {andere:?}"),
        }
    }
}
