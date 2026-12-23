//! Der Postfachassistent auf diesem Gerät.
//!
//! [`Quelle`] ist die Schnittstelle: Ein Auftrag und ein Gespräch gehen
//! hinein, ein geprüfter [`Vorschlag`] kommt heraus. Dahinter stehen hier
//! zwei Umsetzungen, die beide das Modell selbst fragen:
//!
//! - [`Anthropic`]: die Messages-API mit dem eigenen API-Schlüssel, direkt
//!   über reqwest. Vorgabemodell [`Anthropic::VORGABEMODELL`].
//! - [`Ollama`]: ein **schon laufendes** Ollama unter einer Adresse, die der
//!   Mensch eingibt. Die App startet nichts, installiert nichts und lädt
//!   kein Modell herunter.
//!
//! - [`ClaudeAbo`] (nur am Rechner): das installierte `claude` mit dem Abo
//!   des Menschen, ohne jedes Werkzeug (`abo.rs`).
//!
//! Eine Server-Quelle (nanohive über Hive Mind) kommt später und muss nur
//! dasselbe Merkmal erfüllen. Form, Anweisungen und Prüfung kommen für alle
//! aus `mail-assistent`; keine Quelle darf an der Prüfung vorbei.
//!
//! Wiederholt wird nicht: Ein Fehler geht mit seinem Grund (bei 429 mit der
//! Wartezeit) zur Oberfläche, und der Mensch drückt erneut.

mod anthropic;
mod client;
mod error;
mod ollama;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod subscription;

use async_trait::async_trait;
use mail_assistant::{Action, MailContent, Request, Suggestion};

pub use anthropic::Anthropic;
pub use error::AssistantError;
pub use ollama::{AddressHint, Ollama, OllamaAddress, validate_ollama_address};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use subscription::{
    ClaudeSubscription, FIXED_ENV, LoginStatus, PASSED_THROUGH, SubscriptionCli, check_login,
    find_program, foreign_launcher_script, search_program, search_program_in,
};

/// Wo der Assistent denkt. Jede Umsetzung bekommt dieselbe Eingabe und
/// muss einen nach `mail_assistent::pruefen` geprüften Vorschlag liefern.
#[async_trait]
pub trait Source: Send + Sync {
    async fn run(&self, action: &Action, mail: &MailContent) -> Result<Suggestion, AssistantError>;
}

/// Die Anfrage mit einer frischen, zufälligen Kennung für die Marken.
/// Prüft auch, ob das Gespräch zu lang ist — vor jedem Netzzugriff.
pub(crate) fn prepare(action: &Action, mail: &MailContent) -> Result<Request, AssistantError> {
    let marker_id = uuid::Uuid::new_v4().simple().to_string();
    Ok(mail_assistant::request(action, mail, &marker_id)?)
}
