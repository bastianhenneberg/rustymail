//! Die feste Form: Aufträge, Eingabe, Ausgabe.

use serde::{Deserialize, Serialize};

/// Was der Assistent mit einem Gespräch tun soll. Nur auf Knopfdruck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "art", rename_all = "snake_case")]
pub enum Action {
    #[serde(rename = "zusammenfassen")]
    Summarize,
    /// Einen Antworttext vorschlagen. `hinweis` ist die Zeile des Menschen,
    /// etwa „freundlich absagen“.
    #[serde(rename = "antworten")]
    Reply {
        #[serde(rename = "hinweis")]
        hint: Option<String>,
    },
    /// Einen der `ordner` vorschlagen: die vorhandenen Ordner des Kontos,
    /// so wie sie heißen. Ein anderer Name gilt nicht.
    #[serde(rename = "ordner")]
    Folder {
        #[serde(rename = "ordner")]
        folder: Vec<String>,
    },
}

impl Action {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Summarize => ActionKind::Summarize,
            Self::Reply { .. } => ActionKind::Reply,
            Self::Folder { .. } => ActionKind::Folder,
        }
    }
}

/// Der Auftrag ohne seine Angaben: wofür ein Zustand gilt, welches Feld
/// eines [`Vorschlag`]s zählt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    #[serde(rename = "zusammenfassen")]
    Summarize,
    #[serde(rename = "antworten")]
    Reply,
    #[serde(rename = "ordner")]
    Folder,
}

impl ActionKind {
    /// Das Feld im [`Vorschlag`], das zu dieser Art gehört — und das einzige
    /// im Schema.
    pub fn field(self) -> &'static str {
        match self {
            Self::Summarize => "zusammenfassung",
            Self::Reply => "antwort",
            Self::Folder => "ordner",
        }
    }
}

/// Das Gespräch, so weit es das Gerät verlässt: je Nachricht Absender,
/// Datum, Betreff und Text. Von Anhängen nur die Namen, keine anderen Mails.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MailContent {
    /// Älteste zuerst.
    #[serde(rename = "nachrichten")]
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Message {
    #[serde(rename = "absender_name")]
    pub sender_name: Option<String>,
    #[serde(rename = "absender_adresse")]
    pub sender_address: String,
    /// Millisekunden seit 1970, UTC.
    #[serde(rename = "datum_ms")]
    pub date_ms: i64,
    #[serde(rename = "betreff")]
    pub subject: String,
    /// Reiner Text, bei HTML-Mails der daraus gewonnene.
    pub text: String,
    /// Vom Konto selbst geschickt.
    #[serde(rename = "von_mir")]
    pub from_me: bool,
    /// Nur die Dateinamen. Der Inhalt geht nie hinaus.
    #[serde(rename = "anhaenge")]
    pub attachments: Vec<String>,
}

/// Was der Assistent vorschlägt. **Eine** Form für jeden Auftrag und jede
/// Quelle; je Auftrag ist nur sein Feld gesetzt ([`Auftragsart::feld`]).
///
/// `aufgabe` und `termin` stehen schon in der Form, damit sie für die
/// Server-Seite stabil bleibt (Plan, Abschnitt 6). Verlangt werden sie noch
/// nicht: Es gibt in RustyMail weder Aufgaben noch Kalender.
///
/// Eine Antwort trägt nur Text: **keine Empfänger, keinen Betreff.** Die
/// setzt der Kern wie bei „Antworten“.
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
    #[serde(rename = "ordner", default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(rename = "aufgabe", default, skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    #[serde(rename = "termin", default, skip_serializing_if = "Option::is_none")]
    pub appointment: Option<Appointment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    #[serde(rename = "titel")]
    pub title: String,
    /// Datum oder Zeitpunkt nach ISO 8601, wie das Modell es liest.
    #[serde(rename = "faellig")]
    pub due: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appointment {
    #[serde(rename = "titel")]
    pub title: String,
    /// Zeitpunkte nach ISO 8601.
    #[serde(rename = "beginn")]
    pub start: String,
    #[serde(rename = "ende")]
    pub end: Option<String>,
    #[serde(rename = "ort")]
    pub location: Option<String>,
}
