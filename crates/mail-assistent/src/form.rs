//! Die feste Form: Aufträge, Eingabe, Ausgabe.

use serde::{Deserialize, Serialize};

/// Was der Assistent mit einem Gespräch tun soll. Nur auf Knopfdruck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "art", rename_all = "snake_case")]
pub enum Auftrag {
    Zusammenfassen,
    /// Einen Antworttext vorschlagen. `hinweis` ist die Zeile des Menschen,
    /// etwa „freundlich absagen“.
    Antworten {
        hinweis: Option<String>,
    },
    /// Einen der `ordner` vorschlagen: die vorhandenen Ordner des Kontos,
    /// so wie sie heißen. Ein anderer Name gilt nicht.
    Ordner {
        ordner: Vec<String>,
    },
}

impl Auftrag {
    pub fn art(&self) -> Auftragsart {
        match self {
            Self::Zusammenfassen => Auftragsart::Zusammenfassen,
            Self::Antworten { .. } => Auftragsart::Antworten,
            Self::Ordner { .. } => Auftragsart::Ordner,
        }
    }
}

/// Der Auftrag ohne seine Angaben: wofür ein Zustand gilt, welches Feld
/// eines [`Vorschlag`]s zählt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Auftragsart {
    Zusammenfassen,
    Antworten,
    Ordner,
}

impl Auftragsart {
    /// Das Feld im [`Vorschlag`], das zu dieser Art gehört — und das einzige
    /// im Schema.
    pub fn feld(self) -> &'static str {
        match self {
            Self::Zusammenfassen => "zusammenfassung",
            Self::Antworten => "antwort",
            Self::Ordner => "ordner",
        }
    }
}

/// Das Gespräch, so weit es das Gerät verlässt: je Nachricht Absender,
/// Datum, Betreff und Text. Von Anhängen nur die Namen, keine anderen Mails.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Mailinhalt {
    /// Älteste zuerst.
    pub nachrichten: Vec<Nachricht>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Nachricht {
    pub absender_name: Option<String>,
    pub absender_adresse: String,
    /// Millisekunden seit 1970, UTC.
    pub datum_ms: i64,
    pub betreff: String,
    /// Reiner Text, bei HTML-Mails der daraus gewonnene.
    pub text: String,
    /// Vom Konto selbst geschickt.
    pub von_mir: bool,
    /// Nur die Dateinamen. Der Inhalt geht nie hinaus.
    pub anhaenge: Vec<String>,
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
pub struct Vorschlag {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zusammenfassung: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antwort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aufgabe: Option<Aufgabe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub termin: Option<Termin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aufgabe {
    pub titel: String,
    /// Datum oder Zeitpunkt nach ISO 8601, wie das Modell es liest.
    pub faellig: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Termin {
    pub titel: String,
    /// Zeitpunkte nach ISO 8601.
    pub beginn: String,
    pub ende: Option<String>,
    pub ort: Option<String>,
}
