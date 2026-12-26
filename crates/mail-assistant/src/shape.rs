//! The fixed shape: actions, input, output.

use serde::{Deserialize, Serialize};

use crate::year_archive::YearArchive;

/// What the assistant is to do with a thread. Only at the press of a button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "art", rename_all = "snake_case")]
pub enum Action {
    #[serde(rename = "zusammenfassen")]
    Summarize,
    /// Suggest a reply text. `hint` (serde: `hinweis`) is the human's line,
    /// e.g. "freundlich absagen" (politely decline).
    #[serde(rename = "antworten")]
    Reply {
        #[serde(rename = "hinweis")]
        hint: Option<String>,
    },
    /// Rework a suggested reply. An action of its own and not a
    /// [`Self::Reply`] with a longer hint: the draft is text a model wrote
    /// after reading foreign mail, so it goes along as data and never among
    /// the instructions, and the task is to change it, not to write anew.
    /// The result is a reply like any other ([`ActionKind::Reply`]).
    #[serde(rename = "antwort_ueberarbeiten")]
    ReviseReply {
        #[serde(rename = "entwurf")]
        draft: String,
        /// The human's instructions, oldest first. The last one is new, the
        /// others are already worked into `draft`.
        #[serde(rename = "anweisungen")]
        instructions: Vec<String>,
    },
    /// Suggest one of the `folder` entries: the account's existing folders,
    /// as the human reads them ("Kunden / Müller"), each name once and
    /// none of them [`crate::NO_FOLDER`]. Any other name does not count.
    #[serde(rename = "ordner")]
    Folder {
        #[serde(rename = "ordner")]
        folder: Vec<String>,
        /// The archive among them that is sorted by year, if there is one.
        /// The model is not told; [`crate::validate`] picks the year.
        #[serde(default)]
        archive: Option<YearArchive>,
    },
    /// Correct spelling, grammar and punctuation of the human's own text.
    /// No mail goes along.
    #[serde(rename = "rechtschreibung")]
    Proofread { text: String },
    /// Put the human's own text into other words. No mail goes along.
    #[serde(rename = "umformulieren")]
    Rephrase {
        text: String,
        #[serde(rename = "richtung")]
        tone: Tone,
    },
}

/// The direction of a rephrasing. A fixed list, no free field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Shorter,
    Friendlier,
    MoreFormal,
    MoreCasual,
    Clearer,
}

impl Action {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Summarize => ActionKind::Summarize,
            Self::Reply { .. } | Self::ReviseReply { .. } => ActionKind::Reply,
            Self::Folder { .. } => ActionKind::Folder,
            Self::Proofread { .. } => ActionKind::Proofread,
            Self::Rephrase { .. } => ActionKind::Rephrase,
        }
    }
}

/// The action without its parameters: what a state applies to, which field
/// of a [`Suggestion`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    #[serde(rename = "zusammenfassen")]
    Summarize,
    #[serde(rename = "antworten")]
    Reply,
    #[serde(rename = "ordner")]
    Folder,
    #[serde(rename = "rechtschreibung")]
    Proofread,
    #[serde(rename = "umformulieren")]
    Rephrase,
}

impl ActionKind {
    /// The field in the [`Suggestion`] that belongs to this kind — and the only
    /// one in the schema.
    pub fn field(self) -> &'static str {
        match self {
            Self::Summarize => "zusammenfassung",
            Self::Reply => "antwort",
            Self::Folder => "ordner",
            Self::Proofread | Self::Rephrase => "zeilen",
        }
    }
}

/// The thread, as far as it leaves the device: per message sender, date,
/// subject and text. Of attachments only the names, no other mails.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MailContent {
    /// Oldest first.
    #[serde(rename = "nachrichten")]
    pub messages: Vec<Message>,
}

// i18n: keep-start — field names of the JSON the model reads
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Message {
    #[serde(rename = "absender_name")]
    pub sender_name: Option<String>,
    #[serde(rename = "absender_adresse")]
    pub sender_address: String,
    /// Milliseconds since 1970, UTC.
    #[serde(rename = "datum_ms")]
    pub date_ms: i64,
    #[serde(rename = "betreff")]
    pub subject: String,
    /// Plain text; for HTML mails the text extracted from it. Without
    /// [`Self::quoted`], where the core can tell the two apart.
    pub text: String,
    /// What stands quoted or forwarded below the text: words of somebody
    /// else. Empty where there is none or it cannot be told apart.
    #[serde(rename = "zitat", default, skip_serializing_if = "String::is_empty")]
    pub quoted: String,
    /// Sent by the account itself.
    #[serde(rename = "von_mir")]
    pub from_me: bool,
    /// Only the file names. The content never leaves the device.
    #[serde(rename = "anhaenge")]
    pub attachments: Vec<String>,
}
// i18n: keep-end

/// What the assistant suggests. **One** shape for every action and every
/// source; per action only its field is set ([`ActionKind::field`]).
///
/// `task` and `appointment` are already in the shape so that it stays stable
/// for the server side (plan, section 6). They are not requested yet:
/// RustyMail has neither tasks nor a calendar.
///
/// A reply carries only text: **no recipients, no subject.** The core sets
/// those as it does for "Reply".
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Suggestion {
    #[serde(
        rename = "zusammenfassung",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub summary: Option<String>,
    #[serde(rename = "antwort", default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    /// For [`Action::Folder`], `None` is an answer too: no folder fits.
    #[serde(rename = "ordner", default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The human's own text after proofreading or rephrasing: every line of
    /// the text that went in, blank ones included, in the same order.
    #[serde(rename = "zeilen", default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(rename = "aufgabe", default, skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    #[serde(rename = "termin", default, skip_serializing_if = "Option::is_none")]
    pub appointment: Option<Appointment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    #[serde(rename = "titel")]
    pub title: String,
    /// Date or point in time per ISO 8601, as the model reads it.
    #[serde(rename = "faellig")]
    pub due: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appointment {
    #[serde(rename = "titel")]
    pub title: String,
    /// Points in time per ISO 8601.
    #[serde(rename = "beginn")]
    pub start: String,
    #[serde(rename = "ende")]
    pub end: Option<String>,
    #[serde(rename = "ort")]
    pub location: Option<String>,
}
