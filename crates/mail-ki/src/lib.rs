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

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod abo;
mod anthropic;
mod fehler;
mod klient;
mod ollama;

use async_trait::async_trait;
use mail_assistant::{Request, Action, MailContent, Suggestion};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use abo::{
    Aboprogramm, Anmeldestand, ClaudeAbo, DURCHGELASSEN, FESTE_UMGEBUNG, anmeldung_pruefen,
    fremdes_startskript, programm_finden, programm_suchen, programm_suchen_in,
};
pub use anthropic::Anthropic;
pub use fehler::Assistentfehler;
pub use ollama::{Adresshinweis, Ollama, Ollamaadresse, ollama_adresse_pruefen};

/// Wo der Assistent denkt. Jede Umsetzung bekommt dieselbe Eingabe und
/// muss einen nach `mail_assistent::pruefen` geprüften Vorschlag liefern.
#[async_trait]
pub trait Quelle: Send + Sync {
    async fn bearbeiten(
        &self,
        auftrag: &Action,
        mail: &MailContent,
    ) -> Result<Suggestion, Assistentfehler>;
}

/// Die Anfrage mit einer frischen, zufälligen Kennung für die Marken.
/// Prüft auch, ob das Gespräch zu lang ist — vor jedem Netzzugriff.
pub(crate) fn vorbereiten(
    auftrag: &Action,
    mail: &MailContent,
) -> Result<Request, Assistentfehler> {
    let kennung = uuid::Uuid::new_v4().simple().to_string();
    Ok(mail_assistant::request(auftrag, mail, &kennung)?)
}
