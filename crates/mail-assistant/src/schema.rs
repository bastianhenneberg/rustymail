//! The required shape as a JSON schema, per action.
//!
//! Each source passes it to its model the way its provider takes it
//! (Anthropic: `output_config.format`, Ollama: `format`). The schema limits
//! what the model can write; every response is validated anyway
//! ([`crate::validate`]), because not every source enforces it.
//!
//! Only what both providers understand: `object`, `array`, `string`, `enum`,
//! `required`, `additionalProperties: false`. No length limits — Anthropic's
//! schema does not know them; [`crate::validate`] checks them.
//!
//! A text of several paragraphs is a list, not one string: qwen3:8b drops
//! the line breaks inside a string (measured 23.12.2026), but keeps the
//! entries of a list one to one.

use serde_json::{Value, json};

use crate::mail_kind::kind_names;
use crate::shape::Action;

/// The entry of the folder list that means: none fits. An entry like the
/// others and not `null`: qwen3:8b never chose `null` (0 of 9) and took the
/// archive instead, this entry it chose every time (9 of 9, measured
/// 23.12.2026). No folder passed in may have this name.
pub const NO_FOLDER: &str = "(keiner passt)"; // i18n: keep — part of the prompt

/// Written before the folder: in free words who writes and what the mail is.
/// Nobody reads it ([`crate::validate`] drops it); writing it down first
/// keeps a small model from filing advertising under "Kunden" (qwen3:8b,
/// 25.12.2026: a cold sales mail 0 of 10 right without it, 10 of 10 with it).
/// Then the kind, which may settle the folder ([`crate::mail_kind`]). The
/// names sort before "ordner": Ollama has the fields written in this order.
const MAIL_SUMMARY: &str = "art";
pub(crate) const MAIL_KIND: &str = "kategorie";

/// An object with exactly the one field of the action
/// ([`crate::ActionKind::field`]). For a folder the value is restricted to
/// the names passed in and [`NO_FOLDER`], and what the mail is comes before it.
pub fn schema(action: &Action) -> Value {
    let field = action.kind().field();
    // i18n: keep-start — descriptions the model reads, part of the prompt
    let value = match action {
        Action::Summarize => json!({
            "type": "string",
            "description": "Die Zusammenfassung des Gesprächs, reiner Text.",
        }),
        Action::Reply { .. } | Action::ReviseReply { .. } => json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Nur der Text der Antwort, ohne Betreff und ohne Empfänger, ein Eintrag je Absatz.",
        }),
        Action::Folder { folder, .. } => json!({
            "type": "string",
            "enum": folder.iter().map(String::as_str).chain([NO_FOLDER]).collect::<Vec<_>>(),
            "description": "Genau einer der vorhandenen Ordner, oder dass keiner passt.",
        }),
        Action::Proofread { .. } | Action::Rephrase { .. } => json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Der bearbeitete Text, genau ein Eintrag je Zeile.",
        }),
    };
    // i18n: keep-end
    if matches!(action, Action::Folder { .. }) {
        return json!({
            "type": "object",
            "properties": {
                MAIL_SUMMARY: { "type": "string", "description": "Wer schreibt, was er will und was für eine Mail es ist, in höchstens 15 Wörtern." }, // i18n: keep — part of the prompt
                MAIL_KIND: { "type": "string", "enum": kind_names(), "description": "Die Sorte, zu der die Mail gehört." }, // i18n: keep — part of the prompt
                field: value,
            },
            "required": [MAIL_SUMMARY, MAIL_KIND, field],
            "additionalProperties": false,
        });
    }
    json!({
        "type": "object",
        "properties": { field: value },
        "required": [field],
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionKind, Suggestion};

    fn actions() -> [Action; 5] {
        [
            Action::Summarize,
            Action::Reply { hint: None },
            Action::Folder {
                archive: None,
                folder: vec!["Rechnungen".into(), "Privat".into()],
            },
            Action::Proofread { text: "x".into() },
            Action::Rephrase {
                text: "x".into(),
                tone: crate::Tone::Shorter,
            },
        ]
    }

    /// Schema and type belong together: a suggestion with only the field of
    /// the action has exactly the keys the schema requires. If someone
    /// renames a field in `Suggestion`, this test turns red.
    #[test]
    fn schema_requires_exactly_the_suggestion_field() {
        for action in actions() {
            let mut suggestion = Suggestion::default();
            let value = Some("x".to_owned());
            match action.kind() {
                ActionKind::Summarize => suggestion.summary = value,
                ActionKind::Reply => suggestion.reply = value,
                ActionKind::Folder => suggestion.folder = value,
                ActionKind::Proofread | ActionKind::Rephrase => {
                    suggestion.lines = value.map(|line| vec![line]);
                }
            }
            let serialized = serde_json::to_value(&suggestion).expect("serialize");
            let key_names: Vec<&String> = serialized.as_object().expect("object").keys().collect();

            let schema = schema(&action);
            let required: Vec<&str> = schema["required"]
                .as_array()
                .expect("required")
                .iter()
                .map(|value| value.as_str().expect("name"))
                .collect();
            let fields: Vec<&String> = schema["properties"]
                .as_object()
                .expect("properties")
                .keys()
                .collect();
            // What the mail is comes first; it is no suggestion.
            let extra: &[&str] = match action {
                Action::Folder { .. } => &[MAIL_SUMMARY, MAIL_KIND],
                _ => &[],
            };
            assert_eq!(fields[..extra.len()], *extra, "written first");
            assert_eq!(key_names, fields[extra.len()..], "{action:?}");
            assert_eq!(required, [extra, &[action.kind().field()]].concat());
            assert_eq!(schema["additionalProperties"], false);
        }
    }

    #[test]
    fn folder_only_from_the_list_or_none() {
        let schema = schema(&Action::Folder {
            archive: None,
            folder: vec!["Rechnungen".into(), "Privat".into()],
        });
        assert_eq!(
            schema["properties"]["ordner"]["enum"],
            json!(["Rechnungen", "Privat", "(keiner passt)"])
        );
    }
}
