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

use mail_ai::{Anthropic, Ollama, Source};
use mail_assistant::{Action, MailContent, Message};
use thiserror::Error;

use crate::core::{Core, now_ms, parse};
use crate::info::{FolderInfo, FolderRole, MessageInfo};

/// Unter dieser Kennung liegt der API-Schlüssel für Anthropic im Tresor:
/// `assistent:` und die Kennung der Quelle.
pub const KEYRING_ANTHROPIC: &str = "assistent:anthropic";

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
pub enum AssistantSource {
    Off,
    /// Die Messages-API mit dem eigenen API-Schlüssel.
    Anthropic {
        model: String,
    },
    /// Ein schon laufendes Ollama unter einer frei gewählten Adresse.
    Ollama {
        address: String,
        model: String,
    },
    /// Das auf diesem Rechner installierte `claude` mit dem Abo des
    /// Menschen (#11753). Nur am Rechner; ohne Tresor-Eintrag. `pfad`: ein
    /// eigener Pfad zum Programm, sonst wird gesucht. `modell`: `None` ist
    /// das Standardmodell des Programms.
    ClaudeAbo {
        path: Option<String>,
        model: Option<String>,
    },
}

/// Die Namen der Arten in der Datenbank. Heute ist die Art zugleich die
/// Kennung, weil es je Art nur einen Eintrag gibt.
const KIND_ANTHROPIC: &str = "anthropic";
const KIND_OLLAMA: &str = "ollama";
const KIND_CLAUDE_SUBSCRIPTION: &str = "claude_abo";

impl AssistantSource {
    /// Was beim ersten Einschalten gilt.
    pub fn default_value() -> Self {
        Self::Anthropic {
            model: Anthropic::DEFAULT_MODEL.into(),
        }
    }

    /// Die Kennung der Quelle in der Datenbank; `None` für „aus“.
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Off => None,
            Self::Anthropic { .. } => Some(KIND_ANTHROPIC),
            Self::Ollama { .. } => Some(KIND_OLLAMA),
            Self::ClaudeAbo { .. } => Some(KIND_CLAUDE_SUBSCRIPTION),
        }
    }

    /// Der Tresor-Eintrag dieser Quelle, falls sie einen braucht.
    pub fn keyring_id(&self) -> Option<String> {
        match self {
            Self::Anthropic { .. } => self.id().map(|id| format!("assistent:{id}")),
            Self::Off | Self::Ollama { .. } | Self::ClaudeAbo { .. } => None,
        }
    }

    fn as_line(&self) -> Option<mail_store::SourceRow> {
        let (kind, address, model) = match self {
            Self::Off => return None,
            Self::Anthropic { model } => (KIND_ANTHROPIC, None, Some(model.clone())),
            Self::Ollama { address, model } => {
                (KIND_OLLAMA, Some(address.clone()), Some(model.clone()))
            }
            // Der eigene Pfad liegt in `adresse`: Es ist die Stelle, an der
            // die Quelle zu finden ist.
            Self::ClaudeAbo { path, model } => {
                (KIND_CLAUDE_SUBSCRIPTION, path.clone(), model.clone())
            }
        };
        Some(mail_store::SourceRow {
            id: self.id()?.to_owned(),
            kind: kind.into(),
            address,
            model,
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
    fn target(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Off => None,
            Self::Anthropic { .. } => Some((KIND_ANTHROPIC, None)),
            Self::ClaudeAbo { .. } => Some((KIND_CLAUDE_SUBSCRIPTION, None)),
            Self::Ollama { address, .. } => Some((KIND_OLLAMA, Some(address))),
        }
    }

    /// Eine Art, die diese Fassung nicht kennt, ist „aus“.
    fn from_line(row: mail_store::SourceRow) -> Self {
        if row.kind == KIND_CLAUDE_SUBSCRIPTION {
            return Self::ClaudeAbo {
                path: row.address,
                model: row.model,
            };
        }
        let model = row.model.unwrap_or_default();
        match row.kind.as_str() {
            KIND_ANTHROPIC => Self::Anthropic { model },
            KIND_OLLAMA => Self::Ollama {
                address: row.address.unwrap_or_default(),
                model,
            },
            _ => Self::Off,
        }
    }
}

/// Was die Einstellung zu einer Ollama-Adresse anzeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct OllamaAddressInfo {
    /// So, wie sie gespeichert wird.
    pub address: String,
    /// Ein sachlicher Hinweis bei `http://` außerhalb dieses Rechners. Keine
    /// Sperre.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AssistantAction {
    Summarize,
    Reply,
    Folder,
}

/// Ein Ordner, in den das Gespräch nach Ansicht des Modells gehört. Es
/// gibt ihn: Gewählt wird nur aus der Liste, die das Konto hat.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FolderSuggestion {
    pub folder_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AssistantResult {
    Running,
    Summary { text: String },
    Reply { text: String },
    Folder { suggestion: FolderSuggestion },
    CoreError { message: String },
}

/// Der Stand eines Gesprächs, je Auftrag. `None`: nie verlangt (oder
/// vergessen).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AssistantState {
    pub summary: Option<AssistantResult>,
    pub response: Option<AssistantResult>,
    pub folder: Option<AssistantResult>,
}

/// Was schiefgehen kann, mit deutschem Text für die Oberfläche. Kein Text
/// enthält je den Schlüssel, die Mail oder die Antwort des Modells.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum AssistantError {
    #[error("Der Assistent ist ausgeschaltet.")]
    Off,
    #[error("Für dieses Konto ist der Assistent nicht freigegeben.")]
    NoConsent { account_id: String },
    #[error("Für dieses Gespräch läuft der Auftrag schon.")]
    Running,
    #[error("Es gibt keinen anderen Ordner, in den das Gespräch gehören könnte.")]
    NoFolder,
    #[error("Das Gespräch ist nicht lesbar: {reason}")]
    Mail { reason: String },
    #[error("Der lokale Speicher dieser App ist nicht lesbar: {reason}")]
    Store { reason: String },
    #[error("Der Tresor ist nicht erreichbar: {reason}")]
    Keyring { reason: String },
    #[error("Für Anthropic ist kein API-Schlüssel hinterlegt.")]
    MissingKey,
    #[error("Anthropic hat den API-Schlüssel abgelehnt.")]
    KeyRejected,
    #[error("Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht.")]
    NoCredit,
    #[error("Zu viele Anfragen an das Modell. Bitte etwas später noch einmal.")]
    TooManyRequests { retry_in_s: Option<u64> },
    #[error("Das Modell „{model}“ gibt es bei Anthropic nicht (oder nicht für dieses Konto).")]
    ModelNotFound { model: String },
    #[error("Das Modell hat abgelehnt.")]
    Rejected,
    #[error("Das Modell hat seine Antwort nicht zu Ende geschrieben.")]
    Truncated,
    #[error("Die Antwort des Modells ist unbrauchbar: {reason}")]
    Unusable { reason: String },
    #[error("Das Gespräch ist zu lang für den Assistenten ({chars} Zeichen, höchstens {limit}).")]
    TooLong { chars: u64, limit: u64 },
    #[error("Ollama läuft nicht unter {address}.")]
    OllamaUnreachable { address: String },
    #[error("Modell {model} ist nicht geladen.")]
    ModelNotLoaded { model: String },
    #[error("„{address}“ ist keine Adresse für Ollama (etwa http://127.0.0.1:11434).")]
    InvalidAddress { address: String },
    #[error("Keine Verbindung zum Modell: {reason}")]
    Network { reason: String },
    #[error("Das Modell hat nicht innerhalb von {seconds} Sekunden geantwortet.")]
    Timeout { seconds: u64 },
    #[error("Der Dienst hat mit Fehler {status} geantwortet.")]
    Service { status: u16 },
    #[error("{program} nicht gefunden.")]
    ProgramNotFound { program: String },
    #[error("{program} ist nicht angemeldet – bitte im Terminal `{program}` starten und anmelden.")]
    NotLoggedIn { program: String },
    #[error("Abo-Grenze erreicht. Bitte später noch einmal.")]
    SubscriptionLimit,
    #[error("{program} ist mit einem Fehler beendet.")]
    ProgramFailed { program: String },
    #[error("Der Assistent ist nicht einrichtbar: {reason}")]
    CoreConfig { reason: String },
}

/// The sentence for an assistant error, as the desktop shows it. UniFFI's
/// Kotlin and Swift exceptions carry only the fields, not the core's text,
/// so the apps ask for it here instead of keeping their own copy.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn assistant_error_text(error: AssistantError) -> String {
    error.to_string()
}

impl From<mail_ai::AssistantError> for AssistantError {
    fn from(error: mail_ai::AssistantError) -> Self {
        use mail_ai::AssistantError as Ai;
        match error {
            Ai::MissingKey => Self::MissingKey,
            Ai::KeyRejected => Self::KeyRejected,
            Ai::NoCredit => Self::NoCredit,
            Ai::TooManyRequests {
                retry_after_s: retry_in_s,
            } => Self::TooManyRequests { retry_in_s },
            Ai::ModelNotFound { model } => Self::ModelNotFound { model },
            Ai::Refused => Self::Rejected,
            Ai::Truncated => Self::Truncated,
            Ai::Unusable { reason } => Self::Unusable { reason },
            Ai::TooLong {
                char_count: chars,
                limit,
            } => Self::TooLong {
                chars: chars as u64,
                limit: limit as u64,
            },
            Ai::OllamaUnreachable { address } => Self::OllamaUnreachable { address },
            Ai::ModelNotLoaded { model } => Self::ModelNotLoaded { model },
            Ai::InvalidAddress { address } => Self::InvalidAddress { address },
            Ai::Network { reason } => Self::Network { reason },
            Ai::Timeout { seconds } => Self::Timeout { seconds },
            Ai::Service { status } => Self::Service { status },
            Ai::ProgramNotFound { program } => Self::ProgramNotFound { program },
            Ai::NotLoggedIn { program } => Self::NotLoggedIn { program },
            Ai::SubscriptionLimit => Self::SubscriptionLimit,
            Ai::ProgramFailed { program } => Self::ProgramFailed { program },
            Ai::Setup { reason } => Self::CoreConfig { reason },
        }
    }
}

fn store_error(error: impl std::fmt::Display) -> AssistantError {
    AssistantError::Store {
        reason: error.to_string(),
    }
}

fn mail_error(error: crate::CoreError) -> AssistantError {
    AssistantError::Mail {
        reason: error.to_string(),
    }
}

/// Der Zustand je Gespräch und Auftrag, nur im Arbeitsspeicher.
pub(crate) struct AssistantLedger {
    state: Mutex<HashMap<Key, AssistantResult>>,
    /// Der leere Arbeitsordner für ein Programm wie `claude`: ein eigener
    /// Ordner unter dem Datenverzeichnis, nicht `/tmp` und nicht das Home,
    /// damit es keine CLAUDE.md oder AGENTS.md mitliest.
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    work_dir: std::path::PathBuf,
    /// Tests: Anthropic gegen eine Attrappe statt gegen die echte API.
    #[cfg(test)]
    pub(crate) anthropic_address: Mutex<Option<String>>,
}

/// Konto, Gespräch, Auftrag. Die Kennung eines Gesprächs gilt über Ordner
/// hinweg (`threading::gruppieren`), also nicht je Ordner.
type Key = (String, String, AssistantAction);

/// Der Name des leeren Arbeitsordners unter dem Datenverzeichnis.
pub(crate) const WORK_DIR: &str = "assistent-leer";

impl AssistantLedger {
    pub(crate) fn new(data_dir: &std::path::Path) -> Self {
        Self {
            state: Mutex::default(),
            work_dir: data_dir.join(WORK_DIR),
            #[cfg(test)]
            anthropic_address: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, HashMap<Key, AssistantResult>> {
        // Ein Eintrag wird immer als Ganzes gesetzt; halb ist er nie.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Hält „läuft“ für einen Auftrag. Bricht der Aufruf ab (die Oberfläche
/// verwirft ihn), räumt der Wächter den Eintrag weg; sonst bliebe das
/// Gespräch für immer „läuft“.
struct Run<'a> {
    ledger: &'a AssistantLedger,
    key: Key,
    done: bool,
}

impl<'a> Run<'a> {
    fn begin(ledger: &'a AssistantLedger, key: Key) -> Result<Self, AssistantError> {
        let mut state = ledger.state();
        if state.get(&key) == Some(&AssistantResult::Running) {
            return Err(AssistantError::Running);
        }
        state.insert(key.clone(), AssistantResult::Running);
        Ok(Self {
            ledger,
            key,
            done: false,
        })
    }

    fn end(mut self, state: AssistantResult) {
        self.ledger.state().insert(self.key.clone(), state);
        self.done = true;
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.ledger.state().remove(&self.key);
        }
    }
}

/// Was ein Auftrag zurückgibt.
enum Yield {
    Text(String),
    Folder(FolderSuggestion),
}

/// Die Nachrichten des Gesprächs, wie der Assistent sie sieht: Absender,
/// Datum, Betreff, Text, ob vom Konto selbst, und von den Anhängen nur die
/// Namen (eingebettete Bilder nicht).
fn mail_content(messages: &[MessageInfo]) -> MailContent {
    MailContent {
        messages: messages
            .iter()
            .map(|message| Message {
                sender_name: message.from.name.clone(),
                sender_address: message.from.address.clone(),
                date_ms: message.sent_at,
                subject: message.subject.clone(),
                text: message.body_text(),
                from_me: message.from_me,
                attachments: message
                    .attachments
                    .iter()
                    .filter(|attachment| !attachment.inline)
                    .map(|attachment| attachment.file_name.clone())
                    .collect(),
            })
            .collect(),
    }
}

/// Die Ordner, die zur Wahl stehen: alle außer Entwürfe, Gesendet,
/// Papierkorb und dem Ordner, in dem das Gespräch gerade liegt.
fn choices(folder: Vec<FolderInfo>, current_folder: &str) -> Vec<FolderInfo> {
    folder
        .into_iter()
        .filter(|folder| {
            !matches!(
                folder.role,
                FolderRole::Drafts | FolderRole::Sent | FolderRole::Trash
            ) && folder.id != current_folder
        })
        .collect()
}

/// Was die Einstellung über das installierte Programm weiß.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionDetection {
    /// Wo es liegt; `None`: nicht gefunden.
    pub path: Option<String>,
    pub login: SubscriptionLogin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionLogin {
    /// `abo`: die Art des Abos, falls das Programm sie nennt.
    LoginResult {
        subscription: Option<String>,
    },
    NotLoggedIn,
    /// Nicht gefunden, oder das Programm sagt es nicht verständlich.
    Unknown,
}

/// Die Umgebungsvariable, über die ein Test-Bau `claude` findet. Ohne sie
/// (und ohne eigenen Pfad in der Einstellung) findet ein Test-Bau keins:
/// Er soll nie aus Versehen das Abo auf dem Rechner benutzen.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_CLAUDE: &str = "RUSTYMAIL_TEST_CLAUDE";

/// Ein `PATH`, den ein Test-Bau statt seines eigenen durchsucht — ohne die
/// festen Orte, damit nie das `claude` des Rechners greift. So lässt sich
/// die Suche (etwa ein Wechsler-Skript im `PATH`) bis zur Seite prüfen.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_SEARCH_PATH: &str = "RUSTYMAIL_TEST_CLAUDE_SUCHPFAD";

/// Sucht `claude`: der eigene Pfad, sonst die festen Orte, dann `PATH`. Im
/// Test-Bau statt der Suche nur [`TESTBAU_CLAUDE`] oder
/// [`TESTBAU_SUCHPFAD`].
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn find_subscription_cli(own_path: Option<&str>) -> Option<std::path::PathBuf> {
    #[cfg(feature = "test-support")]
    {
        test_build_search(
            own_path,
            std::env::var(TEST_BUILD_CLAUDE).ok(),
            std::env::var_os(TEST_BUILD_SEARCH_PATH),
        )
    }
    #[cfg(not(feature = "test-support"))]
    mail_ai::find_program(mail_ai::SubscriptionCli::Claude, own_path)
}

/// Die Suche des Test-Baus, mit den Werten der beiden Variablen als
/// Argument (Tests setzen keine Umgebung). Eigener Pfad oder
/// [`TESTBAU_CLAUDE`] gelten allein; sonst nur [`TESTBAU_SUCHPFAD`], ohne
/// feste Orte; sonst nichts.
#[cfg(all(
    feature = "test-support",
    not(any(target_os = "android", target_os = "ios"))
))]
fn test_build_search(
    own_path: Option<&str>,
    test_build_claude: Option<String>,
    search_path: Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    let claude = mail_ai::SubscriptionCli::Claude;
    match own_path
        .map(str::to_owned)
        .or(test_build_claude)
        .filter(|path| !path.trim().is_empty())
    {
        Some(own) => mail_ai::search_program_in(claude, Some(&own), &[], None),
        None => mail_ai::search_program_in(claude, None, &[], Some(search_path?)),
    }
}

/// Die Umgebungsvariable, über die ein Test-Bau Anthropic findet: die Adresse
/// einer Attrappe auf diesem Rechner.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_ANTHROPIC: &str = "RUSTYMAIL_TEST_ANTHROPIC";

/// Wohin ein Test-Bau mit Anthropic spricht: nur zur Attrappe. Fehlt die
/// Variable, ist das ein Fehler, und es geht keine Anfrage hinaus — ein
/// Test-Bau soll nie aus Versehen beim echten Dienst landen (#11762).
#[cfg(feature = "test-support")]
pub(crate) fn test_build_anthropic_address(env: Option<String>) -> Result<String, AssistantError> {
    match env.map(|address| address.trim().to_owned()) {
        Some(address) if !address.is_empty() => Ok(address),
        _ => Err(AssistantError::CoreConfig {
            reason: format!(
                "Test-Bau: Anthropic nur über eine Attrappe; {TEST_BUILD_ANTHROPIC} ist nicht gesetzt"
            ),
        }),
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    // --- Einstellung -------------------------------------------------------

    /// Die gewählte Quelle. Nie eingestellt (oder eine Art, die diese
    /// Fassung nicht kennt): aus.
    pub fn assistant_setting(&self) -> Result<AssistantSource, AssistantError> {
        Ok(self
            .store()
            .map_err(mail_error)?
            .selected_assistant()
            .map_err(store_error)?
            .map_or(AssistantSource::Off, AssistantSource::from_line))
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
    pub fn assistant_configure(
        &self,
        source: AssistantSource,
    ) -> Result<AssistantSource, AssistantError> {
        let source = match source {
            AssistantSource::Off => AssistantSource::Off,
            AssistantSource::Anthropic { model } => {
                let model = model.trim();
                AssistantSource::Anthropic {
                    model: if model.is_empty() {
                        Anthropic::DEFAULT_MODEL.into()
                    } else {
                        model.into()
                    },
                }
            }
            AssistantSource::Ollama { address, model } => {
                let address = mail_ai::validate_ollama_address(&address)?.address;
                let model = model.trim();
                if model.is_empty() {
                    return Err(AssistantError::CoreConfig {
                        reason: "für Ollama ist kein Modell gewählt".into(),
                    });
                }
                AssistantSource::Ollama {
                    address,
                    model: model.into(),
                }
            }
            AssistantSource::ClaudeAbo { path, model } => {
                let empty_is_none = |value: Option<String>| {
                    value
                        .map(|value| value.trim().to_owned())
                        .filter(|value| !value.is_empty())
                };
                AssistantSource::ClaudeAbo {
                    path: empty_is_none(path),
                    model: empty_is_none(model),
                }
            }
        };
        let before = self.assistant_setting()?;
        let store = self.store().map_err(mail_error)?;
        // Zuerst die Einwilligungen: Scheitert danach etwas, sind sie weg,
        // aber nie gelten sie für ein Ziel, für das niemand eingewilligt hat.
        if before.target() != source.target() {
            store.revoke_all_assistant_consents().map_err(store_error)?;
        }
        if let Some(row) = source.as_line() {
            store.save_assistant_source(&row).map_err(store_error)?;
        }
        store.select_assistant(source.id()).map_err(store_error)?;
        Ok(source)
    }

    /// Schaltet ein: Ist der Assistent aus, gilt danach
    /// [`Assistentquelle::vorgabe`]. Sonst bleibt die Wahl.
    pub fn assistant_enable(&self) -> Result<AssistantSource, AssistantError> {
        match self.assistant_setting()? {
            AssistantSource::Off => self.assistant_configure(AssistantSource::default_value()),
            chosen => Ok(chosen),
        }
    }

    /// Für die Einstellung: die Adresse, wie sie gespeichert würde, und der
    /// Hinweis dazu.
    pub fn assistant_check_ollama(
        &self,
        address: String,
    ) -> Result<OllamaAddressInfo, AssistantError> {
        let checked = mail_ai::validate_ollama_address(&address)?;
        Ok(OllamaAddressInfo {
            address: checked.address,
            hint: checked.hint.map(|hint| hint.to_string()),
        })
    }

    /// Die Modelle, die das Ollama unter `adresse` kennt (`/api/tags`). Lädt
    /// nichts.
    pub async fn assistant_ollama_models(
        &self,
        address: String,
    ) -> Result<Vec<String>, AssistantError> {
        Ok(Ollama::new(&address, "")?.models().await?)
    }

    // --- Schlüssel ---------------------------------------------------------

    /// Legt den API-Schlüssel für Anthropic in den Tresor, nie in die
    /// Datenbank.
    pub fn assistant_set_key(&self, key: String) -> Result<(), AssistantError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(AssistantError::MissingKey);
        }
        self.keyring
            .write(KEYRING_ANTHROPIC.into(), key.into())
            .map_err(|error| AssistantError::Keyring {
                reason: error.to_string(),
            })
    }

    pub fn assistant_delete_key(&self) -> Result<(), AssistantError> {
        self.keyring
            .delete(KEYRING_ANTHROPIC.into())
            .map_err(|error| AssistantError::Keyring {
                reason: error.to_string(),
            })
    }

    /// Ob ein Schlüssel hinterlegt ist. Den Schlüssel selbst gibt der Kern
    /// nicht heraus.
    pub fn assistant_has_key(&self) -> Result<bool, AssistantError> {
        Ok(self.anthropic_key()?.is_some())
    }

    // --- Einwilligung ------------------------------------------------------

    /// Seit wann (ms seit 1970) die Mails dieses Kontos an die gewählte
    /// Quelle gehen dürfen; `None`: nicht.
    pub fn assistant_consent(&self, account_id: String) -> Result<Option<i64>, AssistantError> {
        self.store()
            .map_err(mail_error)?
            .assistant_consent(&account_id)
            .map_err(store_error)
    }

    /// Ein- oder ausschalten für ein Konto. Gibt den neuen Stand zurück.
    pub fn assistant_grant_consent(
        &self,
        account_id: String,
        granted: bool,
    ) -> Result<Option<i64>, AssistantError> {
        {
            let store = self.store().map_err(mail_error)?;
            if granted {
                store.grant_assistant_consent(&account_id, now_ms())
            } else {
                store.revoke_assistant_consent(&account_id)
            }
            .map_err(store_error)?;
        }
        self.assistant_consent(account_id)
    }

    // --- Aufträge ----------------------------------------------------------

    /// Fasst das Gespräch zusammen.
    pub async fn assistant_summarize(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<String, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, AssistantAction::Summarize, None)
            .await?
        {
            Yield::Text(text) => Ok(text),
            Yield::Folder(_) => unreachable!("Zusammenfassen gibt Text"),
        }
    }

    /// Schlägt den Text einer Antwort vor — nur den Text, ohne Empfänger
    /// und Betreff. Was daraus wird, entscheidet die Oberfläche (Entwurf).
    pub async fn assistant_suggest_reply(
        &self,
        folder_id: String,
        thread_id: String,
        hint: Option<String>,
    ) -> Result<String, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, AssistantAction::Reply, hint)
            .await?
        {
            Yield::Text(text) => Ok(text),
            Yield::Folder(_) => unreachable!("Antworten gibt Text"),
        }
    }

    /// Schlägt einen vorhandenen Ordner des Kontos vor. Verschiebt nichts.
    pub async fn assistant_suggest_folder(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<FolderSuggestion, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, AssistantAction::Folder, None)
            .await?
        {
            Yield::Folder(suggestion) => Ok(suggestion),
            Yield::Text(_) => unreachable!("Ordner gibt einen Ordner"),
        }
    }

    /// Der Stand der Aufträge für ein Gespräch, ohne etwas anzustoßen.
    pub fn assistant_state(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<AssistantState, AssistantError> {
        let (account_id, _) = parse(&folder_id).map_err(mail_error)?;
        let state = self.assistant_ledger.state();
        let state = |action| {
            state
                .get(&(account_id.clone(), thread_id.clone(), action))
                .cloned()
        };
        Ok(AssistantState {
            summary: state(AssistantAction::Summarize),
            response: state(AssistantAction::Reply),
            folder: state(AssistantAction::Folder),
        })
    }

    /// Vergisst, was für das Gespräch vorliegt (nicht, was gerade läuft).
    pub fn assistant_forget_state(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<(), AssistantError> {
        let (account_id, _) = parse(&folder_id).map_err(mail_error)?;
        self.assistant_ledger
            .state()
            .retain(|(account, thread, _), state| {
                *account != account_id || *thread != thread_id || *state == AssistantResult::Running
            });
        Ok(())
    }
}

/// Not exported: `uniffi::export` takes every method of its block
/// regardless of visibility. The key never crosses the boundary, and
/// everything about Claude (subscription) exists only on the desktop.
impl Core {
    fn anthropic_key(&self) -> Result<Option<String>, AssistantError> {
        Ok(self
            .keyring
            .read(KEYRING_ANTHROPIC.into())
            .map_err(|error| AssistantError::Keyring {
                reason: error.to_string(),
            })?
            .filter(|key| !key.trim().is_empty()))
    }

    /// Baut die gewählte Quelle. Für Anthropic aus dem Schlüssel im Tresor.
    fn assistant_source(
        &self,
        setting: &AssistantSource,
    ) -> Result<Arc<dyn Source>, AssistantError> {
        Ok(match setting {
            AssistantSource::Off => return Err(AssistantError::Off),
            AssistantSource::Anthropic { model } => {
                let key = self.anthropic_key()?.ok_or(AssistantError::MissingKey)?;
                #[cfg(test)]
                if let Some(address) = self
                    .assistant_ledger
                    .anthropic_address
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    return Ok(Arc::new(Anthropic::with_address(&key, model, &address)?));
                }
                // Ein Test-Bau fragt Anthropic nie selbst, sondern nur die
                // Attrappe aus `RUSTYMAIL_TEST_ANTHROPIC`; ohne sie gibt es
                // einen Fehler und keine Anfrage (#11762). Im ausgelieferten
                // Programm liest niemand diese Variable.
                #[cfg(feature = "test-support")]
                {
                    let address =
                        test_build_anthropic_address(std::env::var(TEST_BUILD_ANTHROPIC).ok())?;
                    return Ok(Arc::new(Anthropic::with_address(&key, model, &address)?));
                }
                #[cfg(not(feature = "test-support"))]
                Arc::new(Anthropic::new(&key, model)?)
            }
            AssistantSource::Ollama { address, model } => Arc::new(Ollama::new(address, model)?),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            AssistantSource::ClaudeAbo { path, model } => {
                let path = find_subscription_cli(path.as_deref()).ok_or_else(|| {
                    AssistantError::ProgramNotFound {
                        program: mail_ai::SubscriptionCli::Claude.command().into(),
                    }
                })?;
                Arc::new(mail_ai::ClaudeSubscription::new(
                    path,
                    model.clone(),
                    self.assistant_ledger.work_dir.clone(),
                ))
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            AssistantSource::ClaudeAbo { .. } => {
                return Err(AssistantError::CoreConfig {
                    reason: "Claude per Abo gibt es nur am Rechner".into(),
                });
            }
        })
    }

    /// Für die Einstellung: Wo liegt `claude`, und ist es angemeldet?
    /// `pfad`: ein eigener Pfad, sonst wird gesucht. Liest keine Mail.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub async fn assistant_detect_subscription(
        &self,
        path: Option<String>,
    ) -> SubscriptionDetection {
        let Some(found) = find_subscription_cli(path.as_deref()) else {
            return SubscriptionDetection {
                path: None,
                login: SubscriptionLogin::Unknown,
            };
        };
        let login = match mail_ai::check_login(mail_ai::SubscriptionCli::Claude, &found).await {
            mail_ai::LoginStatus::LoggedIn { subscription } => {
                SubscriptionLogin::LoginResult { subscription }
            }
            mail_ai::LoginStatus::NotLoggedIn => SubscriptionLogin::NotLoggedIn,
            mail_ai::LoginStatus::Unknown => SubscriptionLogin::Unknown,
        };
        SubscriptionDetection {
            path: Some(found.to_string_lossy().into_owned()),
            login,
        }
    }

    async fn assistant_action(
        &self,
        folder_id: &str,
        thread_id: &str,
        kind: AssistantAction,
        hint: Option<String>,
    ) -> Result<Yield, AssistantError> {
        let (account_id, _) = parse(folder_id).map_err(mail_error)?;

        // Erst die Freigaben, dann alles andere: Ohne Quelle oder ohne
        // Einwilligung wird nicht einmal das Gespräch zusammengestellt.
        let setting = self.assistant_setting()?;
        if setting == AssistantSource::Off {
            return Err(AssistantError::Off);
        }
        if self.assistant_consent(account_id.clone())?.is_none() {
            return Err(AssistantError::NoConsent { account_id });
        }
        let source = self.assistant_source(&setting)?;

        let run = Run::begin(
            &self.assistant_ledger,
            (account_id.clone(), thread_id.to_owned(), kind),
        )?;
        tracing::debug!(?kind, "Assistent beginnt");
        let result = self
            .assistant_run(&*source, &account_id, folder_id, thread_id, kind, hint)
            .await;
        run.end(match &result {
            Ok(Yield::Text(text)) => match kind {
                AssistantAction::Reply => AssistantResult::Reply { text: text.clone() },
                _ => AssistantResult::Summary { text: text.clone() },
            },
            Ok(Yield::Folder(suggestion)) => AssistantResult::Folder {
                suggestion: suggestion.clone(),
            },
            Err(error) => AssistantResult::CoreError {
                message: error.to_string(),
            },
        });
        // Nur, ob es ging — nie, was herauskam.
        tracing::debug!(?kind, succeeded = result.is_ok(), "Assistent fertig");
        result
    }

    async fn assistant_run(
        &self,
        source: &dyn Source,
        account_id: &str,
        folder_id: &str,
        thread_id: &str,
        kind: AssistantAction,
        hint: Option<String>,
    ) -> Result<Yield, AssistantError> {
        let messages = self
            .thread(folder_id.to_owned(), thread_id.to_owned())
            .await
            .map_err(mail_error)?;
        let mail = mail_content(&messages);
        match kind {
            AssistantAction::Summarize => {
                let suggestion = source.run(&Action::Summarize, &mail).await?;
                Ok(Yield::Text(suggestion.summary.unwrap_or_default()))
            }
            AssistantAction::Reply => {
                let action = Action::Reply {
                    hint: hint.filter(|hint| !hint.trim().is_empty()),
                };
                let suggestion = source.run(&action, &mail).await?;
                Ok(Yield::Text(suggestion.reply.unwrap_or_default()))
            }
            AssistantAction::Folder => {
                let folder = choices(
                    self.folders(account_id.to_owned())
                        .await
                        .map_err(mail_error)?,
                    folder_id,
                );
                if folder.is_empty() {
                    return Err(AssistantError::NoFolder);
                }
                // Das Modell sieht die Pfade: Die sind im Konto eindeutig,
                // die Beschriftungen nicht unbedingt.
                let action = Action::Folder {
                    folder: folder.iter().map(|folder| folder.path.clone()).collect(),
                };
                let suggestion = source.run(&action, &mail).await?;
                let chosen = suggestion.folder.unwrap_or_default();
                // `mail_assistent::pruefen` lässt nur Einträge der Liste
                // durch; hier noch einmal, damit nie eine Kennung entsteht,
                // die es nicht gibt.
                let hits = folder
                    .into_iter()
                    .find(|folder| folder.path == chosen)
                    .ok_or_else(|| AssistantError::Unusable {
                        reason: "der Ordner steht nicht in der Liste".into(),
                    })?;
                Ok(Yield::Folder(FolderSuggestion {
                    folder_id: hits.id,
                    name: hits.label,
                }))
            }
        }
    }
}

#[cfg(test)]
#[path = "assistant_tests.rs"]
mod tests;
