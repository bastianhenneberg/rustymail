//! Der Postfachassistent im Kern: Einstellung, Schlüssel, Einwilligung je
//! Konto und die drei Aufträge (zusammenfassen, Antwort vorschlagen, Ordner
//! vorschlagen).
//!
//! Die App fragt das Modell selbst (Bastian, 22.12.2026). Was hinausgeht,
//! baut und prüft `mail-assistent`; wer gefragt wird, steht hinter dem
//! Merkmal [`mail_ki::Quelle`]. Ein Vorschlag ist nur Text: Er sendet nichts,
//! verschiebt nichts und nennt keine Empfänger. Eine Antwort landet erst
//! über die Oberfläche in „Entwürfe“, gesendet wird nur auf Knopfdruck.
//!
//! Ohne Einwilligung für das Konto geht **keine** Anfrage hinaus, und das
//! ist ein Fehler, keine leere Antwort. Der Zustand je Gespräch (läuft,
//! liegt vor, Fehler) lebt nur im Arbeitsspeicher, nie in der Datenbank
//! oder im Protokoll.
//!
//! Dieser Block ist (noch) nicht über FFI exportiert. Die Typen tragen ihre
//! UniFFI-Ableitungen schon, damit B2 nur das Exportieren bleibt.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mail_assistant::{Action, MailContent, Message};
use mail_ai::{Anthropic, Ollama, Source};
use thiserror::Error;

use crate::ansicht::{NachrichtAnsicht, OrdnerAnsicht, Ordnerrolle};
use crate::kern::{Kern, jetzt_ms, zerlege};

/// Unter dieser Kennung liegt der API-Schlüssel für Anthropic im Tresor:
/// `assistent:` und die Kennung der Quelle.
pub const TRESOR_ANTHROPIC: &str = "assistent:anthropic";

/// Woher der Assistent seine Vorschläge holt. Gilt für alle Konten.
///
/// Eine Variante je Art, jede mit ihren eigenen Angaben. In der Datenbank
/// ist jede eingerichtete Quelle eine Zeile mit eigener [`Self::kennung`],
/// Art, Adresse und Modell; ihr Schlüssel liegt, falls sie einen braucht,
/// im Tresor unter `assistent:<kennung>` ([`Self::tresorkennung`]).
///
/// Was später dazukommt, passt ohne Umbau und ohne neue Wanderung hinein
/// (gebaut ist davon nichts):
/// - `OpenAiKompatibel { kennung, adresse, modell }` für OpenRouter, Gemini,
///   Grok/Groq …: mehrere Einträge, je mit eigener Kennung und eigenem
///   Tresor-Schlüssel (#11754).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Assistentquelle {
    Aus,
    /// Die Messages-API mit dem eigenen API-Schlüssel.
    Anthropic {
        modell: String,
    },
    /// Ein schon laufendes Ollama unter einer frei gewählten Adresse.
    Ollama {
        adresse: String,
        modell: String,
    },
    /// Das auf diesem Rechner installierte `claude` mit dem Abo des
    /// Menschen (#11753). Nur am Rechner; ohne Tresor-Eintrag. `pfad`: ein
    /// eigener Pfad zum Programm, sonst wird gesucht. `modell`: `None` ist
    /// das Standardmodell des Programms.
    ClaudeAbo {
        pfad: Option<String>,
        modell: Option<String>,
    },
}

/// Die Namen der Arten in der Datenbank. Heute ist die Art zugleich die
/// Kennung, weil es je Art nur einen Eintrag gibt.
const ART_ANTHROPIC: &str = "anthropic";
const ART_OLLAMA: &str = "ollama";
const ART_CLAUDE_ABO: &str = "claude_abo";

impl Assistentquelle {
    /// Was beim ersten Einschalten gilt.
    pub fn vorgabe() -> Self {
        Self::Anthropic {
            modell: Anthropic::DEFAULT_MODEL.into(),
        }
    }

    /// Die Kennung der Quelle in der Datenbank; `None` für „aus“.
    pub fn kennung(&self) -> Option<&str> {
        match self {
            Self::Aus => None,
            Self::Anthropic { .. } => Some(ART_ANTHROPIC),
            Self::Ollama { .. } => Some(ART_OLLAMA),
            Self::ClaudeAbo { .. } => Some(ART_CLAUDE_ABO),
        }
    }

    /// Der Tresor-Eintrag dieser Quelle, falls sie einen braucht.
    pub fn tresorkennung(&self) -> Option<String> {
        match self {
            Self::Anthropic { .. } => self.kennung().map(|kennung| format!("assistent:{kennung}")),
            Self::Aus | Self::Ollama { .. } | Self::ClaudeAbo { .. } => None,
        }
    }

    fn als_zeile(&self) -> Option<mail_store::SourceRow> {
        let (art, adresse, modell) = match self {
            Self::Aus => return None,
            Self::Anthropic { modell } => (ART_ANTHROPIC, None, Some(modell.clone())),
            Self::Ollama { adresse, modell } => {
                (ART_OLLAMA, Some(adresse.clone()), Some(modell.clone()))
            }
            // Der eigene Pfad liegt in `adresse`: Es ist die Stelle, an der
            // die Quelle zu finden ist.
            Self::ClaudeAbo { pfad, modell } => (ART_CLAUDE_ABO, pfad.clone(), modell.clone()),
        };
        Some(mail_store::SourceRow {
            id: self.kennung()?.to_owned(),
            kind: art.into(),
            address: adresse,
            model: modell,
        })
    }

    /// Wohin der Text der Mails geht: die Art und, bei Ollama, die
    /// Adresse. Das Modell gehört nicht dazu. `None`: nirgendwohin (aus).
    ///
    /// Claude per Abo ist ein anderes Ziel als Claude per API-Schlüssel,
    /// obwohl beides bei Anthropic landet: Der Weg (ein Programm auf dem
    /// Rechner) und die Abrechnung (das Abo) sind andere, und dafür hat
    /// niemand eingewilligt (Auftrag rm-abo-quellen). Ein anderer Pfad zum
    /// Programm bleibt dasselbe Ziel.
    fn ziel(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Aus => None,
            Self::Anthropic { .. } => Some((ART_ANTHROPIC, None)),
            Self::ClaudeAbo { .. } => Some((ART_CLAUDE_ABO, None)),
            Self::Ollama { adresse, .. } => Some((ART_OLLAMA, Some(adresse))),
        }
    }

    /// Eine Art, die diese Fassung nicht kennt, ist „aus“.
    fn aus_zeile(zeile: mail_store::SourceRow) -> Self {
        if zeile.kind == ART_CLAUDE_ABO {
            return Self::ClaudeAbo {
                pfad: zeile.address,
                modell: zeile.model,
            };
        }
        let modell = zeile.model.unwrap_or_default();
        match zeile.kind.as_str() {
            ART_ANTHROPIC => Self::Anthropic { modell },
            ART_OLLAMA => Self::Ollama {
                adresse: zeile.address.unwrap_or_default(),
                modell,
            },
            _ => Self::Aus,
        }
    }
}

/// Was die Einstellung zu einer Ollama-Adresse anzeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Ollamaangabe {
    /// So, wie sie gespeichert wird.
    pub adresse: String,
    /// Ein sachlicher Hinweis bei `http://` außerhalb dieses Rechners. Keine
    /// Sperre.
    pub hinweis: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Assistentauftrag {
    Zusammenfassen,
    Antworten,
    Ordner,
}

/// Ein Ordner, in den das Gespräch nach Ansicht des Modells gehört. Es
/// gibt ihn: Gewählt wird nur aus der Liste, die das Konto hat.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Ordnervorschlag {
    pub ordner_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Assistentstand {
    Laeuft,
    Zusammenfassung { text: String },
    Antwort { text: String },
    Ordner { vorschlag: Ordnervorschlag },
    Fehler { meldung: String },
}

/// Der Stand eines Gesprächs, je Auftrag. `None`: nie verlangt (oder
/// vergessen).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Assistentlage {
    pub zusammenfassung: Option<Assistentstand>,
    pub antwort: Option<Assistentstand>,
    pub ordner: Option<Assistentstand>,
}

/// Was schiefgehen kann, mit deutschem Text für die Oberfläche. Kein Text
/// enthält je den Schlüssel, die Mail oder die Antwort des Modells.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum Assistentfehler {
    #[error("Der Assistent ist ausgeschaltet.")]
    Aus,
    #[error("Für dieses Konto ist der Assistent nicht freigegeben.")]
    KeineEinwilligung { konto_id: String },
    #[error("Für dieses Gespräch läuft der Auftrag schon.")]
    Laeuft,
    #[error("Es gibt keinen anderen Ordner, in den das Gespräch gehören könnte.")]
    KeinOrdner,
    #[error("Das Gespräch ist nicht lesbar: {grund}")]
    Mail { grund: String },
    #[error("Der lokale Speicher dieser App ist nicht lesbar: {grund}")]
    Speicher { grund: String },
    #[error("Der Tresor ist nicht erreichbar: {grund}")]
    Tresor { grund: String },
    #[error("Für Anthropic ist kein API-Schlüssel hinterlegt.")]
    KeinSchluessel,
    #[error("Anthropic hat den API-Schlüssel abgelehnt.")]
    SchluesselAbgelehnt,
    #[error("Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.")]
    KeinGuthaben,
    #[error("Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.")]
    ZuVieleAnfragen { erneut_in_s: Option<u64> },
    #[error("Das Modell „{modell}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).")]
    ModellNichtGefunden { modell: String },
    #[error("Das Modell hat abgelehnt.")]
    Abgelehnt,
    #[error("Das Modell hat seine Antwort nicht zu Ende geschrieben.")]
    Abgebrochen,
    #[error("Die Antwort des Modells ist unbrauchbar: {grund}")]
    Unbrauchbar { grund: String },
    #[error(
        "Das Gespräch ist zu lang für den Assistenten ({zeichen} Zeichen, höchstens {grenze})."
    )]
    ZuLang { zeichen: u64, grenze: u64 },
    #[error("Ollama läuft nicht unter {adresse}.")]
    OllamaNichtErreichbar { adresse: String },
    #[error("Modell {modell} ist nicht geladen.")]
    ModellNichtGeladen { modell: String },
    #[error("„{adresse}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).")]
    AdresseUngueltig { adresse: String },
    #[error("Keine Verbindung zum Modell: {grund}")]
    Netz { grund: String },
    #[error("Das Modell hat nicht innerhalb von {sekunden} Sekunden geantwortet.")]
    Zeitueberschreitung { sekunden: u64 },
    #[error("Der Dienst hat mit Fehler {status} geantwortet.")]
    Dienst { status: u16 },
    #[error("{programm} nicht gefunden.")]
    ProgrammNichtGefunden { programm: String },
    #[error(
        "{programm} ist nicht angemeldet – bitte im Terminal `{programm}` starten und anmelden."
    )]
    NichtAngemeldet { programm: String },
    #[error("Abo-Grenze erreicht. Bitte später noch einmal.")]
    AboGrenze,
    #[error("{programm} ist mit einem Fehler beendet.")]
    ProgrammFehler { programm: String },
    #[error("Der Assistent ist nicht einrichtbar: {grund}")]
    Einrichtung { grund: String },
}

/// The sentence for an assistant error, as the desktop shows it. UniFFI's
/// Kotlin and Swift exceptions carry only the fields, not the core's text,
/// so the apps ask for it here instead of keeping their own copy.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn assistant_error_text(error: Assistentfehler) -> String {
    error.to_string()
}

impl From<mail_ai::AssistantError> for Assistentfehler {
    fn from(fehler: mail_ai::AssistantError) -> Self {
        use mail_ai::AssistantError as Ki;
        match fehler {
            Ki::MissingKey => Self::KeinSchluessel,
            Ki::KeyRejected => Self::SchluesselAbgelehnt,
            Ki::NoCredit => Self::KeinGuthaben,
            Ki::TooManyRequests { retry_after_s: erneut_in_s } => Self::ZuVieleAnfragen { erneut_in_s },
            Ki::ModelNotFound { model: modell } => Self::ModellNichtGefunden { modell },
            Ki::Refused => Self::Abgelehnt,
            Ki::Truncated => Self::Abgebrochen,
            Ki::Unusable { reason: grund } => Self::Unbrauchbar { grund },
            Ki::TooLong { char_count: zeichen, limit: grenze } => Self::ZuLang {
                zeichen: zeichen as u64,
                grenze: grenze as u64,
            },
            Ki::OllamaUnreachable { address: adresse } => Self::OllamaNichtErreichbar { adresse },
            Ki::ModelNotLoaded { model: modell } => Self::ModellNichtGeladen { modell },
            Ki::InvalidAddress { address: adresse } => Self::AdresseUngueltig { adresse },
            Ki::Network { reason: grund } => Self::Netz { grund },
            Ki::Timeout { seconds: sekunden } => Self::Zeitueberschreitung { sekunden },
            Ki::Service { status } => Self::Dienst { status },
            Ki::ProgramNotFound { program: programm } => Self::ProgrammNichtGefunden { programm },
            Ki::NotLoggedIn { program: programm } => Self::NichtAngemeldet { programm },
            Ki::SubscriptionLimit => Self::AboGrenze,
            Ki::ProgramFailed { program: programm } => Self::ProgrammFehler { programm },
            Ki::Setup { reason: grund } => Self::Einrichtung { grund },
        }
    }
}

fn speicherfehler(fehler: impl std::fmt::Display) -> Assistentfehler {
    Assistentfehler::Speicher {
        grund: fehler.to_string(),
    }
}

fn mailfehler(fehler: crate::Fehler) -> Assistentfehler {
    Assistentfehler::Mail {
        grund: fehler.to_string(),
    }
}

/// Der Zustand je Gespräch und Auftrag, nur im Arbeitsspeicher.
pub(crate) struct Assistentbuch {
    lage: Mutex<HashMap<Schluessel, Assistentstand>>,
    /// Der leere Arbeitsordner für ein Programm wie `claude`: ein eigener
    /// Ordner unter dem Datenverzeichnis, nicht `/tmp` und nicht das Home,
    /// damit es keine CLAUDE.md oder AGENTS.md mitliest.
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    arbeitsordner: std::path::PathBuf,
    /// Tests: Anthropic gegen eine Attrappe statt gegen die echte API.
    #[cfg(test)]
    pub(crate) anthropic_adresse: Mutex<Option<String>>,
}

/// Konto, Gespräch, Auftrag. Die Kennung eines Gesprächs gilt über Ordner
/// hinweg (`threading::gruppieren`), also nicht je Ordner.
type Schluessel = (String, String, Assistentauftrag);

/// Der Name des leeren Arbeitsordners unter dem Datenverzeichnis.
pub(crate) const ARBEITSORDNER: &str = "assistent-leer";

impl Assistentbuch {
    pub(crate) fn neu(datenverzeichnis: &std::path::Path) -> Self {
        Self {
            lage: Mutex::default(),
            arbeitsordner: datenverzeichnis.join(ARBEITSORDNER),
            #[cfg(test)]
            anthropic_adresse: Mutex::default(),
        }
    }

    fn lage(&self) -> MutexGuard<'_, HashMap<Schluessel, Assistentstand>> {
        // Ein Eintrag wird immer als Ganzes gesetzt; halb ist er nie.
        self.lage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Hält „läuft“ für einen Auftrag. Bricht der Aufruf ab (die Oberfläche
/// verwirft ihn), räumt der Wächter den Eintrag weg; sonst bliebe das
/// Gespräch für immer „läuft“.
struct Lauf<'a> {
    buch: &'a Assistentbuch,
    schluessel: Schluessel,
    fertig: bool,
}

impl<'a> Lauf<'a> {
    fn beginnen(buch: &'a Assistentbuch, schluessel: Schluessel) -> Result<Self, Assistentfehler> {
        let mut lage = buch.lage();
        if lage.get(&schluessel) == Some(&Assistentstand::Laeuft) {
            return Err(Assistentfehler::Laeuft);
        }
        lage.insert(schluessel.clone(), Assistentstand::Laeuft);
        Ok(Self {
            buch,
            schluessel,
            fertig: false,
        })
    }

    fn ende(mut self, stand: Assistentstand) {
        self.buch.lage().insert(self.schluessel.clone(), stand);
        self.fertig = true;
    }
}

impl Drop for Lauf<'_> {
    fn drop(&mut self) {
        if !self.fertig {
            self.buch.lage().remove(&self.schluessel);
        }
    }
}

/// Was ein Auftrag zurückgibt.
enum Ausbeute {
    Text(String),
    Ordner(Ordnervorschlag),
}

/// Die Nachrichten des Gesprächs, wie der Assistent sie sieht: Absender,
/// Datum, Betreff, Text, ob vom Konto selbst, und von den Anhängen nur die
/// Namen (eingebettete Bilder nicht).
fn mailinhalt(nachrichten: &[NachrichtAnsicht]) -> MailContent {
    MailContent {
        messages: nachrichten
            .iter()
            .map(|nachricht| Message {
                sender_name: nachricht.von.name.clone(),
                sender_address: nachricht.von.adresse.clone(),
                date_ms: nachricht.gesendet_am,
                subject: nachricht.betreff.clone(),
                text: nachricht.koerper_text(),
                from_me: nachricht.von_mir,
                attachments: nachricht
                    .anhaenge
                    .iter()
                    .filter(|anhang| !anhang.inline)
                    .map(|anhang| anhang.dateiname.clone())
                    .collect(),
            })
            .collect(),
    }
}

/// Die Ordner, die zur Wahl stehen: alle außer Entwürfe, Gesendet,
/// Papierkorb und dem Ordner, in dem das Gespräch gerade liegt.
fn zur_wahl(ordner: Vec<OrdnerAnsicht>, jetzt_in: &str) -> Vec<OrdnerAnsicht> {
    ordner
        .into_iter()
        .filter(|ordner| {
            !matches!(
                ordner.rolle,
                Ordnerrolle::Entwuerfe | Ordnerrolle::Gesendet | Ordnerrolle::Papierkorb
            ) && ordner.id != jetzt_in
        })
        .collect()
}

/// Was die Einstellung über das installierte Programm weiß.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aboerkennung {
    /// Wo es liegt; `None`: nicht gefunden.
    pub pfad: Option<String>,
    pub anmeldung: Abomeldung,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abomeldung {
    /// `abo`: die Art des Abos, falls das Programm sie nennt.
    Angemeldet {
        abo: Option<String>,
    },
    NichtAngemeldet,
    /// Nicht gefunden, oder das Programm sagt es nicht verständlich.
    Unbekannt,
}

/// Die Umgebungsvariable, über die ein Test-Bau `claude` findet. Ohne sie
/// (und ohne eigenen Pfad in der Einstellung) findet ein Test-Bau keins:
/// Er soll nie aus Versehen das Abo auf dem Rechner benutzen.
#[cfg(feature = "test-support")]
pub const TESTBAU_CLAUDE: &str = "RUSTYMAIL_TEST_CLAUDE";

/// Ein `PATH`, den ein Test-Bau statt seines eigenen durchsucht — ohne die
/// festen Orte, damit nie das `claude` des Rechners greift. So lässt sich
/// die Suche (etwa ein Wechsler-Skript im `PATH`) bis zur Seite prüfen.
#[cfg(feature = "test-support")]
pub const TESTBAU_SUCHPFAD: &str = "RUSTYMAIL_TEST_CLAUDE_SUCHPFAD";

/// Sucht `claude`: der eigene Pfad, sonst die festen Orte, dann `PATH`. Im
/// Test-Bau statt der Suche nur [`TESTBAU_CLAUDE`] oder
/// [`TESTBAU_SUCHPFAD`].
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn abo_programm_finden(eigener_pfad: Option<&str>) -> Option<std::path::PathBuf> {
    #[cfg(feature = "test-support")]
    {
        testbau_suchen(
            eigener_pfad,
            std::env::var(TESTBAU_CLAUDE).ok(),
            std::env::var_os(TESTBAU_SUCHPFAD),
        )
    }
    #[cfg(not(feature = "test-support"))]
    mail_ai::find_program(mail_ai::SubscriptionCli::Claude, eigener_pfad)
}

/// Die Suche des Test-Baus, mit den Werten der beiden Variablen als
/// Argument (Tests setzen keine Umgebung). Eigener Pfad oder
/// [`TESTBAU_CLAUDE`] gelten allein; sonst nur [`TESTBAU_SUCHPFAD`], ohne
/// feste Orte; sonst nichts.
#[cfg(all(
    feature = "test-support",
    not(any(target_os = "android", target_os = "ios"))
))]
fn testbau_suchen(
    eigener_pfad: Option<&str>,
    testbau_claude: Option<String>,
    suchpfad: Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    let claude = mail_ai::SubscriptionCli::Claude;
    match eigener_pfad
        .map(str::to_owned)
        .or(testbau_claude)
        .filter(|pfad| !pfad.trim().is_empty())
    {
        Some(eigen) => mail_ai::search_program_in(claude, Some(&eigen), &[], None),
        None => mail_ai::search_program_in(claude, None, &[], Some(suchpfad?)),
    }
}

/// Die Umgebungsvariable, über die ein Test-Bau Anthropic findet: die Adresse
/// einer Attrappe auf diesem Rechner.
#[cfg(feature = "test-support")]
pub const TESTBAU_ANTHROPIC: &str = "RUSTYMAIL_TEST_ANTHROPIC";

/// Wohin ein Test-Bau mit Anthropic spricht: nur zur Attrappe. Fehlt die
/// Variable, ist das ein Fehler, und es geht keine Anfrage hinaus — ein
/// Test-Bau soll nie aus Versehen beim echten Dienst landen (#11762).
#[cfg(feature = "test-support")]
pub(crate) fn testbau_anthropic_adresse(
    umgebung: Option<String>,
) -> Result<String, Assistentfehler> {
    match umgebung.map(|adresse| adresse.trim().to_owned()) {
        Some(adresse) if !adresse.is_empty() => Ok(adresse),
        _ => Err(Assistentfehler::Einrichtung {
            grund: format!(
                "Test-Bau: Anthropic nur über eine Attrappe; {TESTBAU_ANTHROPIC} ist nicht gesetzt"
            ),
        }),
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    // --- Einstellung -------------------------------------------------------

    /// Die gewählte Quelle. Nie eingestellt (oder eine Art, die diese
    /// Fassung nicht kennt): aus.
    pub fn assistent_einstellung(&self) -> Result<Assistentquelle, Assistentfehler> {
        Ok(self
            .speicher()
            .map_err(mailfehler)?
            .selected_assistant()
            .map_err(speicherfehler)?
            .map_or(Assistentquelle::Aus, Assistentquelle::aus_zeile))
    }

    /// Setzt die Quelle und gibt zurück, was gespeichert wurde. Die
    /// Ollama-Adresse wird geprüft und vereinheitlicht; jede ist erlaubt.
    /// Ein leeres Anthropic-Modell wird das Vorgabemodell. Die Angaben der
    /// anderen Quellen bleiben gespeichert, damit man zurückwechseln kann.
    ///
    /// Wechselt dabei das Ziel der Mails (andere Art, andere
    /// Ollama-Adresse, oder aus), verfallen die Einwilligungen aller Konten:
    /// Wer für sein Ollama eingewilligt hat, hat nicht für Anthropic
    /// eingewilligt (Keeper, 22.12.2026). Ein anderes Modell am selben Ziel
    /// lässt sie stehen.
    pub fn assistent_einstellen(
        &self,
        quelle: Assistentquelle,
    ) -> Result<Assistentquelle, Assistentfehler> {
        let quelle = match quelle {
            Assistentquelle::Aus => Assistentquelle::Aus,
            Assistentquelle::Anthropic { modell } => {
                let modell = modell.trim();
                Assistentquelle::Anthropic {
                    modell: if modell.is_empty() {
                        Anthropic::DEFAULT_MODEL.into()
                    } else {
                        modell.into()
                    },
                }
            }
            Assistentquelle::Ollama { adresse, modell } => {
                let adresse = mail_ai::validate_ollama_address(&adresse)?.address;
                let modell = modell.trim();
                if modell.is_empty() {
                    return Err(Assistentfehler::Einrichtung {
                        grund: "für Ollama ist kein Modell gewählt".into(),
                    });
                }
                Assistentquelle::Ollama {
                    adresse,
                    modell: modell.into(),
                }
            }
            Assistentquelle::ClaudeAbo { pfad, modell } => {
                let leer_ist_none = |wert: Option<String>| {
                    wert.map(|wert| wert.trim().to_owned())
                        .filter(|wert| !wert.is_empty())
                };
                Assistentquelle::ClaudeAbo {
                    pfad: leer_ist_none(pfad),
                    modell: leer_ist_none(modell),
                }
            }
        };
        let vorher = self.assistent_einstellung()?;
        let speicher = self.speicher().map_err(mailfehler)?;
        // Zuerst die Einwilligungen: Scheitert danach etwas, sind sie weg,
        // aber nie gelten sie für ein Ziel, für das niemand eingewilligt hat.
        if vorher.ziel() != quelle.ziel() {
            speicher
                .revoke_all_assistant_consents()
                .map_err(speicherfehler)?;
        }
        if let Some(zeile) = quelle.als_zeile() {
            speicher
                .save_assistant_source(&zeile)
                .map_err(speicherfehler)?;
        }
        speicher
            .select_assistant(quelle.kennung())
            .map_err(speicherfehler)?;
        Ok(quelle)
    }

    /// Schaltet ein: Ist der Assistent aus, gilt danach
    /// [`Assistentquelle::vorgabe`]. Sonst bleibt die Wahl.
    pub fn assistent_einschalten(&self) -> Result<Assistentquelle, Assistentfehler> {
        match self.assistent_einstellung()? {
            Assistentquelle::Aus => self.assistent_einstellen(Assistentquelle::vorgabe()),
            gewaehlt => Ok(gewaehlt),
        }
    }

    /// Für die Einstellung: die Adresse, wie sie gespeichert würde, und der
    /// Hinweis dazu.
    pub fn assistent_ollama_pruefen(
        &self,
        adresse: String,
    ) -> Result<Ollamaangabe, Assistentfehler> {
        let geprueft = mail_ai::validate_ollama_address(&adresse)?;
        Ok(Ollamaangabe {
            adresse: geprueft.address,
            hinweis: geprueft.hint.map(|hinweis| hinweis.to_string()),
        })
    }

    /// Die Modelle, die das Ollama unter `adresse` kennt (`/api/tags`). Lädt
    /// nichts.
    pub async fn assistent_ollama_modelle(
        &self,
        adresse: String,
    ) -> Result<Vec<String>, Assistentfehler> {
        Ok(Ollama::new(&adresse, "")?.models().await?)
    }

    // --- Schlüssel ---------------------------------------------------------

    /// Legt den API-Schlüssel für Anthropic in den Tresor, nie in die
    /// Datenbank.
    pub fn assistent_schluessel_setzen(&self, schluessel: String) -> Result<(), Assistentfehler> {
        let schluessel = schluessel.trim();
        if schluessel.is_empty() {
            return Err(Assistentfehler::KeinSchluessel);
        }
        self.tresor
            .schreib(TRESOR_ANTHROPIC.into(), schluessel.into())
            .map_err(|fehler| Assistentfehler::Tresor {
                grund: fehler.to_string(),
            })
    }

    pub fn assistent_schluessel_loeschen(&self) -> Result<(), Assistentfehler> {
        self.tresor
            .loesche(TRESOR_ANTHROPIC.into())
            .map_err(|fehler| Assistentfehler::Tresor {
                grund: fehler.to_string(),
            })
    }

    /// Ob ein Schlüssel hinterlegt ist. Den Schlüssel selbst gibt der Kern
    /// nicht heraus.
    pub fn assistent_schluessel_vorhanden(&self) -> Result<bool, Assistentfehler> {
        Ok(self.anthropic_schluessel()?.is_some())
    }

    // --- Einwilligung ------------------------------------------------------

    /// Seit wann (ms seit 1970) die Mails dieses Kontos an die gewählte
    /// Quelle gehen dürfen; `None`: nicht.
    pub fn assistent_einwilligung(&self, konto_id: String) -> Result<Option<i64>, Assistentfehler> {
        self.speicher()
            .map_err(mailfehler)?
            .assistant_consent(&konto_id)
            .map_err(speicherfehler)
    }

    /// Ein- oder ausschalten für ein Konto. Gibt den neuen Stand zurück.
    pub fn assistent_einwilligen(
        &self,
        konto_id: String,
        ja: bool,
    ) -> Result<Option<i64>, Assistentfehler> {
        {
            let speicher = self.speicher().map_err(mailfehler)?;
            if ja {
                speicher.grant_assistant_consent(&konto_id, jetzt_ms())
            } else {
                speicher.revoke_assistant_consent(&konto_id)
            }
            .map_err(speicherfehler)?;
        }
        self.assistent_einwilligung(konto_id)
    }

    // --- Aufträge ----------------------------------------------------------

    /// Fasst das Gespräch zusammen.
    pub async fn assistent_zusammenfassen(
        &self,
        ordner_id: String,
        thread_id: String,
    ) -> Result<String, Assistentfehler> {
        match self
            .assistent_auftrag(
                &ordner_id,
                &thread_id,
                Assistentauftrag::Zusammenfassen,
                None,
            )
            .await?
        {
            Ausbeute::Text(text) => Ok(text),
            Ausbeute::Ordner(_) => unreachable!("Zusammenfassen gibt Text"),
        }
    }

    /// Schlägt den Text einer Antwort vor — nur den Text, ohne Empfänger
    /// und Betreff. Was daraus wird, entscheidet die Oberfläche (Entwurf).
    pub async fn assistent_antwort_vorschlagen(
        &self,
        ordner_id: String,
        thread_id: String,
        hinweis: Option<String>,
    ) -> Result<String, Assistentfehler> {
        match self
            .assistent_auftrag(&ordner_id, &thread_id, Assistentauftrag::Antworten, hinweis)
            .await?
        {
            Ausbeute::Text(text) => Ok(text),
            Ausbeute::Ordner(_) => unreachable!("Antworten gibt Text"),
        }
    }

    /// Schlägt einen vorhandenen Ordner des Kontos vor. Verschiebt nichts.
    pub async fn assistent_ordner_vorschlagen(
        &self,
        ordner_id: String,
        thread_id: String,
    ) -> Result<Ordnervorschlag, Assistentfehler> {
        match self
            .assistent_auftrag(&ordner_id, &thread_id, Assistentauftrag::Ordner, None)
            .await?
        {
            Ausbeute::Ordner(vorschlag) => Ok(vorschlag),
            Ausbeute::Text(_) => unreachable!("Ordner gibt einen Ordner"),
        }
    }

    /// Der Stand der Aufträge für ein Gespräch, ohne etwas anzustoßen.
    pub fn assistent_lage(
        &self,
        ordner_id: String,
        thread_id: String,
    ) -> Result<Assistentlage, Assistentfehler> {
        let (konto_id, _) = zerlege(&ordner_id).map_err(mailfehler)?;
        let lage = self.assistentbuch.lage();
        let stand = |auftrag| {
            lage.get(&(konto_id.clone(), thread_id.clone(), auftrag))
                .cloned()
        };
        Ok(Assistentlage {
            zusammenfassung: stand(Assistentauftrag::Zusammenfassen),
            antwort: stand(Assistentauftrag::Antworten),
            ordner: stand(Assistentauftrag::Ordner),
        })
    }

    /// Vergisst, was für das Gespräch vorliegt (nicht, was gerade läuft).
    pub fn assistent_lage_vergessen(
        &self,
        ordner_id: String,
        thread_id: String,
    ) -> Result<(), Assistentfehler> {
        let (konto_id, _) = zerlege(&ordner_id).map_err(mailfehler)?;
        self.assistentbuch
            .lage()
            .retain(|(konto, thread, _), stand| {
                *konto != konto_id || *thread != thread_id || *stand == Assistentstand::Laeuft
            });
        Ok(())
    }
}

/// Not exported: `uniffi::export` takes every method of its block
/// regardless of visibility. The key never crosses the boundary, and
/// everything about Claude (subscription) exists only on the desktop.
impl Kern {
    fn anthropic_schluessel(&self) -> Result<Option<String>, Assistentfehler> {
        Ok(self
            .tresor
            .lies(TRESOR_ANTHROPIC.into())
            .map_err(|fehler| Assistentfehler::Tresor {
                grund: fehler.to_string(),
            })?
            .filter(|schluessel| !schluessel.trim().is_empty()))
    }

    /// Baut die gewählte Quelle. Für Anthropic aus dem Schlüssel im Tresor.
    fn assistent_quelle(
        &self,
        einstellung: &Assistentquelle,
    ) -> Result<Arc<dyn Source>, Assistentfehler> {
        Ok(match einstellung {
            Assistentquelle::Aus => return Err(Assistentfehler::Aus),
            Assistentquelle::Anthropic { modell } => {
                let schluessel = self
                    .anthropic_schluessel()?
                    .ok_or(Assistentfehler::KeinSchluessel)?;
                #[cfg(test)]
                if let Some(adresse) = self
                    .assistentbuch
                    .anthropic_adresse
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    return Ok(Arc::new(Anthropic::with_address(
                        &schluessel,
                        modell,
                        &adresse,
                    )?));
                }
                // Ein Test-Bau fragt Anthropic nie selbst, sondern nur die
                // Attrappe aus `RUSTYMAIL_TEST_ANTHROPIC`; ohne sie gibt es
                // einen Fehler und keine Anfrage (#11762). Im ausgelieferten
                // Programm liest niemand diese Variable.
                #[cfg(feature = "test-support")]
                {
                    let adresse = testbau_anthropic_adresse(std::env::var(TESTBAU_ANTHROPIC).ok())?;
                    return Ok(Arc::new(Anthropic::with_address(
                        &schluessel,
                        modell,
                        &adresse,
                    )?));
                }
                #[cfg(not(feature = "test-support"))]
                Arc::new(Anthropic::new(&schluessel, modell)?)
            }
            Assistentquelle::Ollama { adresse, modell } => Arc::new(Ollama::new(adresse, modell)?),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Assistentquelle::ClaudeAbo { pfad, modell } => {
                let pfad = abo_programm_finden(pfad.as_deref()).ok_or_else(|| {
                    Assistentfehler::ProgrammNichtGefunden {
                        programm: mail_ai::SubscriptionCli::Claude.command().into(),
                    }
                })?;
                Arc::new(mail_ai::ClaudeSubscription::new(
                    pfad,
                    modell.clone(),
                    self.assistentbuch.arbeitsordner.clone(),
                ))
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Assistentquelle::ClaudeAbo { .. } => {
                return Err(Assistentfehler::Einrichtung {
                    grund: "Claude per Abo gibt es nur am Rechner".into(),
                });
            }
        })
    }

    /// Für die Einstellung: Wo liegt `claude`, und ist es angemeldet?
    /// `pfad`: ein eigener Pfad, sonst wird gesucht. Liest keine Mail.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub async fn assistent_abo_erkennen(&self, pfad: Option<String>) -> Aboerkennung {
        let Some(gefunden) = abo_programm_finden(pfad.as_deref()) else {
            return Aboerkennung {
                pfad: None,
                anmeldung: Abomeldung::Unbekannt,
            };
        };
        let anmeldung =
            match mail_ai::check_login(mail_ai::SubscriptionCli::Claude, &gefunden).await {
                mail_ai::LoginStatus::LoggedIn { subscription: abo } => Abomeldung::Angemeldet { abo },
                mail_ai::LoginStatus::NotLoggedIn => Abomeldung::NichtAngemeldet,
                mail_ai::LoginStatus::Unknown => Abomeldung::Unbekannt,
            };
        Aboerkennung {
            pfad: Some(gefunden.to_string_lossy().into_owned()),
            anmeldung,
        }
    }

    async fn assistent_auftrag(
        &self,
        ordner_id: &str,
        thread_id: &str,
        art: Assistentauftrag,
        hinweis: Option<String>,
    ) -> Result<Ausbeute, Assistentfehler> {
        let (konto_id, _) = zerlege(ordner_id).map_err(mailfehler)?;

        // Erst die Freigaben, dann alles andere: Ohne Quelle oder ohne
        // Einwilligung wird nicht einmal das Gespräch zusammengestellt.
        let einstellung = self.assistent_einstellung()?;
        if einstellung == Assistentquelle::Aus {
            return Err(Assistentfehler::Aus);
        }
        if self.assistent_einwilligung(konto_id.clone())?.is_none() {
            return Err(Assistentfehler::KeineEinwilligung { konto_id });
        }
        let quelle = self.assistent_quelle(&einstellung)?;

        let lauf = Lauf::beginnen(
            &self.assistentbuch,
            (konto_id.clone(), thread_id.to_owned(), art),
        )?;
        tracing::debug!(?art, "Assistent beginnt");
        let ergebnis = self
            .assistent_ausfuehren(&*quelle, &konto_id, ordner_id, thread_id, art, hinweis)
            .await;
        lauf.ende(match &ergebnis {
            Ok(Ausbeute::Text(text)) => match art {
                Assistentauftrag::Antworten => Assistentstand::Antwort { text: text.clone() },
                _ => Assistentstand::Zusammenfassung { text: text.clone() },
            },
            Ok(Ausbeute::Ordner(vorschlag)) => Assistentstand::Ordner {
                vorschlag: vorschlag.clone(),
            },
            Err(fehler) => Assistentstand::Fehler {
                meldung: fehler.to_string(),
            },
        });
        // Nur, ob es ging — nie, was herauskam.
        tracing::debug!(?art, gelungen = ergebnis.is_ok(), "Assistent fertig");
        ergebnis
    }

    async fn assistent_ausfuehren(
        &self,
        quelle: &dyn Source,
        konto_id: &str,
        ordner_id: &str,
        thread_id: &str,
        art: Assistentauftrag,
        hinweis: Option<String>,
    ) -> Result<Ausbeute, Assistentfehler> {
        let nachrichten = self
            .gespraech(ordner_id.to_owned(), thread_id.to_owned())
            .await
            .map_err(mailfehler)?;
        let mail = mailinhalt(&nachrichten);
        match art {
            Assistentauftrag::Zusammenfassen => {
                let vorschlag = quelle.run(&Action::Summarize, &mail).await?;
                Ok(Ausbeute::Text(
                    vorschlag.summary.unwrap_or_default(),
                ))
            }
            Assistentauftrag::Antworten => {
                let auftrag = Action::Reply {
                    hint: hinweis.filter(|hinweis| !hinweis.trim().is_empty()),
                };
                let vorschlag = quelle.run(&auftrag, &mail).await?;
                Ok(Ausbeute::Text(vorschlag.reply.unwrap_or_default()))
            }
            Assistentauftrag::Ordner => {
                let ordner = zur_wahl(
                    self.ordner(konto_id.to_owned()).await.map_err(mailfehler)?,
                    ordner_id,
                );
                if ordner.is_empty() {
                    return Err(Assistentfehler::KeinOrdner);
                }
                // Das Modell sieht die Pfade: Die sind im Konto eindeutig,
                // die Beschriftungen nicht unbedingt.
                let auftrag = Action::Folder {
                    folder: ordner.iter().map(|ordner| ordner.pfad.clone()).collect(),
                };
                let vorschlag = quelle.run(&auftrag, &mail).await?;
                let gewaehlt = vorschlag.folder.unwrap_or_default();
                // `mail_assistent::pruefen` lässt nur Einträge der Liste
                // durch; hier noch einmal, damit nie eine Kennung entsteht,
                // die es nicht gibt.
                let treffer = ordner
                    .into_iter()
                    .find(|ordner| ordner.pfad == gewaehlt)
                    .ok_or_else(|| Assistentfehler::Unbrauchbar {
                        grund: "der Ordner steht nicht in der Liste".into(),
                    })?;
                Ok(Ausbeute::Ordner(Ordnervorschlag {
                    ordner_id: treffer.id,
                    name: treffer.beschriftung,
                }))
            }
        }
    }
}

#[cfg(test)]
#[path = "assistent_tests.rs"]
mod tests;
