//! The mailbox assistant in the core: setting, key, consent per
//! account and the actions: summarize, suggest a reply, suggest a folder, and
//! for the human's own text proofread and rephrase.
//!
//! The app asks the model itself (Bastian, 2026-12-22). What goes out is
//! built and validated by `mail-assistant`; who is asked sits behind the
//! trait [`mail_ai::Source`]. A suggestion is only text: it sends nothing,
//! moves nothing and names no recipients. A reply only lands in "Entwürfe"
//! through the UI, and it is sent only at the press of a button.
//!
//! Without consent for the account **no** request goes out, and that
//! is an error, not an empty answer. The state per thread (running,
//! available, error) lives only in memory, never in the database
//! or in the log.
//!
//! This block is not (yet) exported over FFI. The types already carry their
//! UniFFI derives, so that only the exporting is left for B2.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mail_ai::{Anthropic, Ollama, Source};
use mail_assistant::{Action, MailContent, Message, YearArchive};
use thiserror::Error;

use crate::core::{Core, now_ms, parse};
use crate::info::{FolderInfo, FolderRole, MessageInfo};

/// The API key for Anthropic is stored in the keyring under this id:
/// `assistent:` and the id of the source.
pub const KEYRING_ANTHROPIC: &str = "assistent:anthropic";

/// Where the assistant gets its suggestions from. Applies to all accounts.
///
/// One variant per kind, each with its own details. In the database
/// every configured source is a row with its own [`Self::id`],
/// kind, address and model; its key, if it needs one, is
/// in the keyring under `assistent:<id>` ([`Self::keyring_id`]).
///
/// What comes later fits in without restructuring and without a new migration
/// (none of it is built):
/// - `OpenAiCompatible { id, address, model }` for OpenRouter, Gemini,
///   Grok/Groq …: several entries, each with its own id and its own
///   keyring key (#11754).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AssistantSource {
    Off,
    /// The Messages API with one's own API key.
    Anthropic {
        model: String,
    },
    /// An already running Ollama at a freely chosen address.
    Ollama {
        address: String,
        model: String,
    },
    /// The `claude` installed on this computer with the person's
    /// subscription (#11753). Only on the computer; without a keyring entry. `path`: a
    /// custom path to the program, otherwise it is searched for. `model`: `None` is
    /// the program's default model.
    ClaudeSubscription {
        path: Option<String>,
        model: Option<String>,
    },
}

/// The names of the kinds in the database. Today the kind is also the
/// id, because there is only one entry per kind.
const KIND_ANTHROPIC: &str = "anthropic";
const KIND_OLLAMA: &str = "ollama";
const KIND_CLAUDE_SUBSCRIPTION: &str = "claude_abo";

impl AssistantSource {
    /// What applies when first switched on.
    pub fn default_value() -> Self {
        Self::Anthropic {
            model: Anthropic::DEFAULT_MODEL.into(),
        }
    }

    /// The id of the source in the database; `None` for "off".
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Off => None,
            Self::Anthropic { .. } => Some(KIND_ANTHROPIC),
            Self::Ollama { .. } => Some(KIND_OLLAMA),
            Self::ClaudeSubscription { .. } => Some(KIND_CLAUDE_SUBSCRIPTION),
        }
    }

    /// The keyring entry of this source, if it needs one.
    pub fn keyring_id(&self) -> Option<String> {
        match self {
            Self::Anthropic { .. } => self.id().map(|id| format!("assistent:{id}")),
            Self::Off | Self::Ollama { .. } | Self::ClaudeSubscription { .. } => None,
        }
    }

    fn as_line(&self) -> Option<mail_store::SourceRow> {
        let (kind, address, model) = match self {
            Self::Off => return None,
            Self::Anthropic { model } => (KIND_ANTHROPIC, None, Some(model.clone())),
            Self::Ollama { address, model } => {
                (KIND_OLLAMA, Some(address.clone()), Some(model.clone()))
            }
            // The custom path goes in `address`: it is the place where
            // the source is to be found.
            Self::ClaudeSubscription { path, model } => {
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

    /// Where the text of the mails goes: the kind and, for Ollama, the
    /// address. The model is not part of it. `None`: nowhere (off).
    ///
    /// Claude by subscription is a different target than Claude by API key,
    /// although both end up at Anthropic: the way (a program on the
    /// computer) and the billing (the subscription) are different, and nobody
    /// consented to that (task rm-abo-quellen). A different path to the
    /// program stays the same target.
    fn target(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Off => None,
            Self::Anthropic { .. } => Some((KIND_ANTHROPIC, None)),
            Self::ClaudeSubscription { .. } => Some((KIND_CLAUDE_SUBSCRIPTION, None)),
            Self::Ollama { address, .. } => Some((KIND_OLLAMA, Some(address))),
        }
    }

    /// A kind that this version does not know is "off".
    fn from_line(row: mail_store::SourceRow) -> Self {
        if row.kind == KIND_CLAUDE_SUBSCRIPTION {
            return Self::ClaudeSubscription {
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

/// What the setting shows about an Ollama address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct OllamaAddressInfo {
    /// As it is stored.
    pub address: String,
    /// A factual hint for `http://` outside this computer. Not a
    /// block.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AssistantAction {
    Summarize,
    Reply,
    Folder,
}

/// The direction of a rephrasing. A fixed list, no free field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Tone {
    Shorter,
    Friendlier,
    MoreFormal,
    MoreCasual,
    Clearer,
}

impl From<Tone> for mail_assistant::Tone {
    fn from(tone: Tone) -> Self {
        match tone {
            Tone::Shorter => Self::Shorter,
            Tone::Friendlier => Self::Friendlier,
            Tone::MoreFormal => Self::MoreFormal,
            Tone::MoreCasual => Self::MoreCasual,
            Tone::Clearer => Self::Clearer,
        }
    }
}

/// A folder where the thread belongs in the model's view. It
/// exists: the choice is made only from the list the account has.
/// `name` is the whole path as the human reads it ("Kunden / Müller").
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
    Summary {
        text: String,
    },
    Reply {
        text: String,
    },
    /// `None`: no folder fits.
    Folder {
        suggestion: Option<FolderSuggestion>,
    },
    CoreError {
        message: String,
    },
}

/// The state of a thread, per action. `None`: never requested (or
/// forgotten).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AssistantState {
    pub summary: Option<AssistantResult>,
    pub response: Option<AssistantResult>,
    pub folder: Option<AssistantResult>,
}

/// What can go wrong, with a text for the UI (`mail_texts`). No text
/// ever contains the key, the mail or the model's response.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum AssistantError {
    #[error("{}", mail_texts::assistant_off())]
    Off,
    #[error("{}", mail_texts::assistant_no_consent())]
    NoConsent { account_id: String },
    #[error("{}", mail_texts::assistant_running())]
    Running,
    #[error("{}", mail_texts::assistant_no_folder())]
    NoFolder,
    #[error("{}", mail_texts::assistant_too_many_folders(*.count, *.limit))]
    TooManyFolders { count: u64, limit: u64 },
    #[error("{}", mail_texts::assistant_mail(.reason))]
    Mail { reason: String },
    #[error("{}", mail_texts::assistant_store(.reason))]
    Store { reason: String },
    #[error("{}", mail_texts::assistant_keyring(.reason))]
    Keyring { reason: String },
    #[error("{}", mail_texts::assistant_missing_key())]
    MissingKey,
    #[error("{}", mail_texts::assistant_key_rejected())]
    KeyRejected,
    #[error("{}", mail_texts::assistant_no_credit())]
    NoCredit,
    #[error("{}", mail_texts::assistant_too_many_requests())]
    TooManyRequests { retry_in_s: Option<u64> },
    #[error("{}", mail_texts::assistant_model_not_found(.model))]
    ModelNotFound { model: String },
    #[error("{}", mail_texts::assistant_rejected())]
    Rejected,
    #[error("{}", mail_texts::assistant_truncated())]
    Truncated,
    #[error("{}", mail_texts::assistant_unusable(.reason))]
    Unusable { reason: String },
    #[error("{}", mail_texts::assistant_too_long(*.chars, *.limit))]
    TooLong { chars: u64, limit: u64 },
    #[error("{}", mail_texts::assistant_ollama_unreachable(.address))]
    OllamaUnreachable { address: String },
    #[error("{}", mail_texts::assistant_model_not_loaded(.model))]
    ModelNotLoaded { model: String },
    #[error("{}", mail_texts::assistant_invalid_address(.address))]
    InvalidAddress { address: String },
    #[error("{}", mail_texts::assistant_network(.reason))]
    Network { reason: String },
    #[error("{}", mail_texts::assistant_timeout(*.seconds))]
    Timeout { seconds: u64 },
    #[error("{}", mail_texts::assistant_service(u64::from(*.status)))]
    Service { status: u16 },
    #[error("{}", mail_texts::assistant_program_not_found(.program))]
    ProgramNotFound { program: String },
    #[error("{}", mail_texts::assistant_not_logged_in(.program))]
    NotLoggedIn { program: String },
    #[error("{}", mail_texts::assistant_subscription_limit())]
    SubscriptionLimit,
    #[error("{}", mail_texts::assistant_program_failed(.program))]
    ProgramFailed { program: String },
    #[error("{}", mail_texts::assistant_core_config(.reason))]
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

/// The state per thread and action, only in memory.
pub(crate) struct AssistantLedger {
    state: Mutex<HashMap<Key, AssistantResult>>,
    /// The empty working folder for a program like `claude`: a folder of its
    /// own under the data directory, not `/tmp` and not the home,
    /// so that it does not read a CLAUDE.md or AGENTS.md along.
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    work_dir: std::path::PathBuf,
    /// Tests: Anthropic against a fake instead of the real API.
    #[cfg(test)]
    pub(crate) anthropic_address: Mutex<Option<String>>,
}

/// Account, thread, action. A thread's id holds across folders
/// (`threading::group`), so not per folder.
type Key = (String, String, AssistantAction);

/// The name of the empty working folder under the data directory.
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
        // An entry is always set as a whole; it is never half set.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Holds "running" for an action. If the call is cancelled (the UI
/// drops it), the guard clears the entry; otherwise the
/// thread would stay "running" forever.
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

/// An action on a thread, with what it needs.
enum Job {
    Summarize,
    Reply {
        message_id: String,
        hint: Option<String>,
    },
    /// [`Action::ReviseReply`]. `instructions`: of the whole round, the new
    /// one last.
    ReviseReply {
        message_id: String,
        draft: String,
        instructions: Vec<String>,
    },
    Folder,
}

impl Job {
    fn kind(&self) -> AssistantAction {
        match self {
            Self::Summarize => AssistantAction::Summarize,
            Self::Reply { .. } | Self::ReviseReply { .. } => AssistantAction::Reply,
            Self::Folder => AssistantAction::Folder,
        }
    }
}

/// The thread up to and including `message_id`, the reply target. Later
/// messages are left out, not marked: the target is then simply the last one,
/// which a small model cannot get wrong, and nothing of what was said
/// afterwards can slip into a reply to an earlier message.
fn up_to<'a>(
    messages: &'a [MessageInfo],
    message_id: &str,
) -> Result<&'a [MessageInfo], AssistantError> {
    messages
        .iter()
        .position(|message| message.id == message_id)
        .map(|position| &messages[..=position])
        .ok_or_else(|| AssistantError::Mail {
            reason: mail_texts::reason_reply_target_gone().into(),
        })
}

/// What an action returns.
enum Yield {
    Text(String),
    Folder(Option<FolderSuggestion>),
}

/// The messages of the thread as the assistant sees them: sender,
/// date, subject, text, whether from the account itself, and of the attachments only the
/// names (inline images not). What a message quotes or forwards goes apart
/// from what its sender wrote.
fn mail_content(messages: &[MessageInfo]) -> MailContent {
    MailContent {
        messages: messages
            .iter()
            .map(|message| {
                let (text, quoted) = crate::thread::split_quoted(message)
                    .unwrap_or_else(|| (message.body_text(), String::new()));
                Message {
                    sender_name: message.from.name.clone(),
                    sender_address: message.from.address.clone(),
                    date_ms: message.sent_at,
                    subject: message.subject.clone(),
                    text,
                    quoted,
                    from_me: message.from_me,
                    attachments: message
                        .attachments
                        .iter()
                        .filter(|attachment| !attachment.inline)
                        .map(|attachment| attachment.file_name.clone())
                        .collect(),
                }
            })
            .collect(),
    }
}

/// At most this many folders go into a request. Above that there is
/// [`AssistantError::TooManyFolders`] and no request — a list cut off
/// silently would hide the folder that fits.
pub(crate) const MAX_FOLDER_CHOICES: usize = 200;

/// The folders to choose from, each with its name for human and model
/// ([`folder_names`]). Not among them: the folder the thread is in, the inbox
/// (not a place to file to), and Drafts, Sent, Trash, Spam and "Schlummern"
/// with everything below them — also where the server names no roles and only
/// the name tells. What lies below the inbox stays: many servers put all
/// folders there.
fn choices(folders: &[FolderInfo], current_folder: &str) -> Vec<(String, String)> {
    let by_id = by_id(folders);
    let system: std::collections::HashSet<&str> = [
        FolderRole::Drafts,
        FolderRole::Sent,
        FolderRole::Trash,
        FolderRole::Spam,
    ]
    .into_iter()
    .filter_map(|role| crate::folder_info_for_role(folders, role))
    .chain(folders.iter().filter(|folder| {
        !matches!(
            folder.role,
            FolderRole::Inbox | FolderRole::Archive | FolderRole::Other
        )
    }))
    .map(|folder| folder.id.as_str())
    .collect();
    folders
        .iter()
        .zip(folder_names(folders))
        .filter(|(folder, _)| {
            folder.role != FolderRole::Inbox
                && folder.id != current_folder
                && !upwards(folder, &by_id).any(|folder| system.contains(folder.id.as_str()))
        })
        .map(|(folder, name)| (folder.id.clone(), name))
        .collect()
}

/// The names of all archives, as in [`folder_names`]. An account may have
/// several: one the server names and one another program has made.
fn archives(folders: &[FolderInfo]) -> Vec<String> {
    folders
        .iter()
        .zip(folder_names(folders))
        .filter(|(folder, _)| {
            crate::folder_info_for_role(std::slice::from_ref(*folder), FolderRole::Archive)
                .is_some()
        })
        .map(|(_, name)| name)
        .collect()
}

fn by_id(folders: &[FolderInfo]) -> HashMap<&str, &FolderInfo> {
    folders
        .iter()
        .map(|folder| (folder.id.as_str(), folder))
        .collect()
}

/// The folder itself, then the one above it, up to the topmost.
fn upwards<'a>(
    folder: &'a FolderInfo,
    by_id: &'a HashMap<&'a str, &'a FolderInfo>,
) -> impl Iterator<Item = &'a FolderInfo> {
    std::iter::successors(Some(folder), |folder| {
        by_id.get(folder.parent_id.as_deref()?).copied()
    })
    // No deeper than there are folders: a cycle ends here.
    .take(by_id.len())
}

/// The whole path of every folder as the human reads it: "Kunden / Müller".
/// Built from the labels, not from [`FolderInfo::path`] — with JMAP that is
/// the mailbox id, which tells neither human nor model anything. Each name
/// appears once; a second folder of the same name gets a number, so that a
/// name always means one folder — and never "none fits".
fn folder_names(folders: &[FolderInfo]) -> Vec<String> {
    let by_id = by_id(folders);
    let mut taken = std::collections::HashSet::from([mail_assistant::NO_FOLDER.to_owned()]);
    folders
        .iter()
        .map(|folder| {
            let mut parts: Vec<String> = upwards(folder, &by_id)
                .map(|folder| crate::folder_display_name(folder.role.clone(), folder.label.clone()))
                .collect();
            parts.reverse();
            let path = parts.join(" / ");
            let mut name = path.clone();
            let mut number = 2;
            while !taken.insert(name.clone()) {
                name = format!("{path} ({number})");
                number += 1;
            }
            name
        })
        .collect()
}

/// What the setting knows about the installed program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionDetection {
    /// Where it is; `None`: not found.
    pub path: Option<String>,
    pub login: SubscriptionLogin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionLogin {
    /// `subscription`: the kind of subscription, if the program names it.
    LoginResult {
        subscription: Option<String>,
    },
    NotLoggedIn,
    /// Not found, or the program does not say it understandably.
    Unknown,
}

/// The environment variable through which a test build finds `claude`. Without it
/// (and without a custom path in the setting) a test build finds none:
/// it should never use the subscription on the computer by accident.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_CLAUDE: &str = "RUSTYMAIL_TEST_CLAUDE";

/// A `PATH` that a test build searches instead of its own — without the
/// fixed locations, so that the computer's `claude` never kicks in. This way
/// the search (say, a launcher script in the `PATH`) can be checked up to the page.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_SEARCH_PATH: &str = "RUSTYMAIL_TEST_CLAUDE_SUCHPFAD";

/// Looks for `claude`: the custom path, otherwise the fixed locations, then `PATH`. In the
/// test build, instead of the search, only [`TEST_BUILD_CLAUDE`] or
/// [`TEST_BUILD_SEARCH_PATH`].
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

/// The test build's search, with the values of the two variables as
/// arguments (tests set no environment). A custom path or
/// [`TEST_BUILD_CLAUDE`] count on their own; otherwise only [`TEST_BUILD_SEARCH_PATH`], without
/// fixed locations; otherwise nothing.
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

/// The environment variable through which a test build finds Anthropic: the address
/// of a fake on this computer.
#[cfg(feature = "test-support")]
pub const TEST_BUILD_ANTHROPIC: &str = "RUSTYMAIL_TEST_ANTHROPIC";

/// Where a test build talks to Anthropic: only to the fake. If the
/// variable is missing, that is an error, and no request goes out — a
/// test build should never end up at the real service by accident (#11762).
#[cfg(feature = "test-support")]
pub(crate) fn test_build_anthropic_address(env: Option<String>) -> Result<String, AssistantError> {
    match env.map(|address| address.trim().to_owned()) {
        Some(address) if !address.is_empty() => Ok(address),
        _ => Err(AssistantError::CoreConfig {
            reason: format!(
                "Test-Bau: Anthropic nur über eine Attrappe; {TEST_BUILD_ANTHROPIC} ist nicht gesetzt" // i18n: keep — test build only
            ),
        }),
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    // --- Setting -----------------------------------------------------------

    /// The chosen source. Never set (or a kind that this
    /// version does not know): off.
    pub fn assistant_setting(&self) -> Result<AssistantSource, AssistantError> {
        Ok(self
            .store()
            .map_err(mail_error)?
            .selected_assistant()
            .map_err(store_error)?
            .map_or(AssistantSource::Off, AssistantSource::from_line))
    }

    /// Sets the source and returns what was stored. The
    /// Ollama address is validated and normalized; any is allowed.
    /// An empty Anthropic model becomes the default model. The details of the
    /// other sources stay stored, so that one can switch back.
    ///
    /// If this changes the target of the mails (another kind, another
    /// Ollama address, or off), the consents of all accounts lapse:
    /// whoever consented for their Ollama has not consented for Anthropic
    /// (Keeper, 2026-12-22). Another model at the same target
    /// leaves them in place.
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
                        reason: mail_texts::reason_no_ollama_model().into(),
                    });
                }
                AssistantSource::Ollama {
                    address,
                    model: model.into(),
                }
            }
            AssistantSource::ClaudeSubscription { path, model } => {
                let empty_is_none = |value: Option<String>| {
                    value
                        .map(|value| value.trim().to_owned())
                        .filter(|value| !value.is_empty())
                };
                AssistantSource::ClaudeSubscription {
                    path: empty_is_none(path),
                    model: empty_is_none(model),
                }
            }
        };
        let before = self.assistant_setting()?;
        let store = self.store().map_err(mail_error)?;
        // The consents first: if something fails afterwards, they are gone,
        // but they never apply to a target nobody consented to.
        if before.target() != source.target() {
            store.revoke_all_assistant_consents().map_err(store_error)?;
        }
        if let Some(row) = source.as_line() {
            store.save_assistant_source(&row).map_err(store_error)?;
        }
        store.select_assistant(source.id()).map_err(store_error)?;
        Ok(source)
    }

    /// Switches on: if the assistant is off, afterwards
    /// [`AssistantSource::default_value`] applies. Otherwise the choice stays.
    pub fn assistant_enable(&self) -> Result<AssistantSource, AssistantError> {
        match self.assistant_setting()? {
            AssistantSource::Off => self.assistant_configure(AssistantSource::default_value()),
            chosen => Ok(chosen),
        }
    }

    /// For the setting: the address as it would be stored, and the
    /// hint for it.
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

    /// The models that the Ollama at `address` knows (`/api/tags`). Loads
    /// nothing.
    pub async fn assistant_ollama_models(
        &self,
        address: String,
    ) -> Result<Vec<String>, AssistantError> {
        Ok(Ollama::new(&address, "")?.models().await?)
    }

    // --- Key ---------------------------------------------------------------

    /// Puts the API key for Anthropic into the keyring, never into the
    /// database.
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

    /// Whether a key is stored. The core does not hand out the key
    /// itself.
    pub fn assistant_has_key(&self) -> Result<bool, AssistantError> {
        Ok(self.anthropic_key()?.is_some())
    }

    // --- Consent -----------------------------------------------------------

    /// Since when (ms since 1970) the mails of this account may go to the chosen
    /// source; `None`: not.
    pub fn assistant_consent(&self, account_id: String) -> Result<Option<i64>, AssistantError> {
        self.store()
            .map_err(mail_error)?
            .assistant_consent(&account_id)
            .map_err(store_error)
    }

    /// Switch on or off for an account. Returns the new state.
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

    // --- Actions -----------------------------------------------------------

    /// Summarizes the thread.
    pub async fn assistant_summarize(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<String, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, Job::Summarize)
            .await?
        {
            Yield::Text(text) => Ok(text),
            Yield::Folder(_) => unreachable!("Summarize returns text"),
        }
    }

    /// Suggests the text of a reply to `message_id` — only the text, without
    /// recipients and subject. What becomes of it is up to the UI (draft).
    /// The model reads the thread up to that message; what came later stays
    /// here ([`up_to`]).
    pub async fn assistant_suggest_reply(
        &self,
        folder_id: String,
        thread_id: String,
        message_id: String,
        hint: Option<String>,
    ) -> Result<String, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, Job::Reply { message_id, hint })
            .await?
        {
            Yield::Text(text) => Ok(text),
            Yield::Folder(_) => unreachable!("Reply returns text"),
        }
    }

    /// Reworks a suggested reply to `message_id`: the model gets the thread up
    /// to there, `draft` and all `instructions` of the round, the new one
    /// last. The round lives only with the caller; nothing of it is stored.
    pub async fn assistant_revise_reply(
        &self,
        folder_id: String,
        thread_id: String,
        message_id: String,
        draft: String,
        instructions: Vec<String>,
    ) -> Result<String, AssistantError> {
        let job = Job::ReviseReply {
            message_id,
            draft,
            instructions,
        };
        match self.assistant_action(&folder_id, &thread_id, job).await? {
            Yield::Text(text) => Ok(text),
            Yield::Folder(_) => unreachable!("ReviseReply returns text"),
        }
    }

    /// Suggests an existing folder of the account, or `None` if none fits.
    /// Moves nothing: that is up to the UI, with [`Core::move_threads`].
    pub async fn assistant_suggest_folder(
        &self,
        folder_id: String,
        thread_id: String,
    ) -> Result<Option<FolderSuggestion>, AssistantError> {
        match self
            .assistant_action(&folder_id, &thread_id, Job::Folder)
            .await?
        {
            Yield::Folder(suggestion) => Ok(suggestion),
            Yield::Text(_) => unreachable!("Folder returns a folder"),
        }
    }

    /// Corrects spelling, grammar and punctuation of the human's own text.
    /// Only `text` goes out, no mail. The result has exactly the lines of
    /// `text`, blank ones included, so every line can go back to its place.
    /// Changes nothing itself.
    pub async fn assistant_proofread(
        &self,
        account_id: String,
        text: String,
    ) -> Result<String, AssistantError> {
        self.assistant_own_text(&account_id, Action::Proofread { text })
            .await
    }

    /// Puts the human's own text into other words. Otherwise like
    /// [`Self::assistant_proofread`].
    pub async fn assistant_rephrase(
        &self,
        account_id: String,
        text: String,
        tone: Tone,
    ) -> Result<String, AssistantError> {
        let tone = tone.into();
        self.assistant_own_text(&account_id, Action::Rephrase { text, tone })
            .await
    }

    /// The state of the actions for a thread, without triggering anything.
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

    /// Forgets what is available for the thread (not what is currently running).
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

    /// Builds the chosen source. For Anthropic from the key in the keyring.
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
                // A test build never asks Anthropic itself, only the
                // fake from `RUSTYMAIL_TEST_ANTHROPIC`; without it there is
                // an error and no request (#11762). In the shipped
                // program nobody reads this variable.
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
            AssistantSource::ClaudeSubscription { path, model } => {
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
            AssistantSource::ClaudeSubscription { .. } => {
                return Err(AssistantError::CoreConfig {
                    reason: mail_texts::reason_subscription_desktop_only().into(),
                });
            }
        })
    }

    /// For the setting: where is `claude`, and is it logged in?
    /// `path`: a custom path, otherwise it is searched for. Reads no mail.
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

    /// The chosen source, if this account may use it. The only way from an
    /// action to a source.
    fn permitted_source(&self, account_id: &str) -> Result<Arc<dyn Source>, AssistantError> {
        let setting = self.assistant_setting()?;
        if setting == AssistantSource::Off {
            return Err(AssistantError::Off);
        }
        if self.assistant_consent(account_id.to_owned())?.is_none() {
            return Err(AssistantError::NoConsent {
                account_id: account_id.to_owned(),
            });
        }
        self.assistant_source(&setting)
    }

    /// Proofread and rephrase. No entry in the ledger: the text belongs to an
    /// open compose window, not to a thread, and only the window knows it.
    async fn assistant_own_text(
        &self,
        account_id: &str,
        action: Action,
    ) -> Result<String, AssistantError> {
        let source = self.permitted_source(account_id)?;
        let kind = action.kind();
        tracing::debug!(?kind, "Assistant starting");
        let result = source.run(&action, &MailContent::default()).await;
        tracing::debug!(?kind, succeeded = result.is_ok(), "Assistant done");
        Ok(result?.lines.unwrap_or_default().join("\n"))
    }

    async fn assistant_action(
        &self,
        folder_id: &str,
        thread_id: &str,
        job: Job,
    ) -> Result<Yield, AssistantError> {
        let kind = job.kind();
        let (account_id, _) = parse(folder_id).map_err(mail_error)?;

        // Permissions first, then everything else: without a source or without
        // consent not even the thread is put together.
        let source = self.permitted_source(&account_id)?;

        let run = Run::begin(
            &self.assistant_ledger,
            (account_id.clone(), thread_id.to_owned(), kind),
        )?;
        tracing::debug!(?kind, "Assistant starting");
        let result = self
            .assistant_run(&*source, &account_id, folder_id, thread_id, job)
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
        // Only whether it worked — never what came out.
        tracing::debug!(?kind, succeeded = result.is_ok(), "Assistant done");
        result
    }

    async fn assistant_run(
        &self,
        source: &dyn Source,
        account_id: &str,
        folder_id: &str,
        thread_id: &str,
        job: Job,
    ) -> Result<Yield, AssistantError> {
        let messages = self
            .thread(folder_id.to_owned(), thread_id.to_owned())
            .await
            .map_err(mail_error)?;
        match job {
            Job::Summarize => {
                let mail = mail_content(&messages);
                let suggestion = source.run(&Action::Summarize, &mail).await?;
                Ok(Yield::Text(suggestion.summary.unwrap_or_default()))
            }
            Job::Reply { message_id, hint } => {
                let mail = mail_content(up_to(&messages, &message_id)?);
                let action = Action::Reply {
                    hint: hint.filter(|hint| !hint.trim().is_empty()),
                };
                let suggestion = source.run(&action, &mail).await?;
                Ok(Yield::Text(suggestion.reply.unwrap_or_default()))
            }
            Job::ReviseReply {
                message_id,
                draft,
                instructions,
            } => {
                let mail = mail_content(up_to(&messages, &message_id)?);
                let action = Action::ReviseReply {
                    draft,
                    instructions,
                };
                let suggestion = source.run(&action, &mail).await?;
                Ok(Yield::Text(suggestion.reply.unwrap_or_default()))
            }
            Job::Folder => {
                let mail = mail_content(&messages);
                let folders = self
                    .folders(account_id.to_owned())
                    .await
                    .map_err(mail_error)?;
                let choices = choices(&folders, folder_id);
                if choices.is_empty() {
                    return Err(AssistantError::NoFolder);
                }
                if choices.len() > MAX_FOLDER_CHOICES {
                    return Err(AssistantError::TooManyFolders {
                        count: choices.len() as u64,
                        limit: MAX_FOLDER_CHOICES as u64,
                    });
                }
                let names: Vec<String> = choices.iter().map(|(_, name)| name.clone()).collect();
                // The same clock as when archiving (`year_folder.rs`).
                let year = match mail.messages.last() {
                    Some(newest) => self
                        .store()
                        .map_err(mail_error)?
                        .local_year(newest.date_ms)
                        .map_err(|error| mail_error(crate::drag::store_error(error)))?,
                    None => None,
                };
                let action = Action::Folder {
                    archive: year.and_then(|year| {
                        YearArchive::find(&archives(&folders), &names, year.into())
                    }),
                    folder: names,
                };
                let suggestion = source.run(&action, &mail).await?;
                let Some(chosen) = suggestion.folder else {
                    return Ok(Yield::Folder(None));
                };
                // `mail_assistant::validate` lets only entries of the list
                // through; here once more, so that no id ever comes up
                // that does not exist.
                let (folder_id, name) = choices
                    .into_iter()
                    .find(|(_, name)| *name == chosen)
                    .ok_or_else(|| AssistantError::Unusable {
                        reason: mail_texts::reason_folder_not_listed().into(),
                    })?;
                Ok(Yield::Folder(Some(FolderSuggestion { folder_id, name })))
            }
        }
    }
}

#[cfg(test)]
#[path = "assistant_tests.rs"]
mod tests;
