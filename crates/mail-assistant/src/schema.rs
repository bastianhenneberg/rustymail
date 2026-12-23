//! The required shape as a JSON schema, per action.
//!
//! Each source passes it to its model the way its provider takes it
//! (Anthropic: `output_config.format`, Ollama: `format`). The schema limits
//! what the model can write; every response is validated anyway
//! ([`crate::validate`]), because not every source enforces it.
//!
//! Only what both providers understand: `object`, `string`, `enum`,
//! `required`, `additionalProperties: false`. No length limits — Anthropic's
//! schema does not know them; [`crate::validate`] checks them.

use serde_json::{Value, json};

use crate::shape::Action;

/// An object with exactly the one field of the action
/// ([`crate::ActionKind::field`]). For a folder the value is restricted to
/// the names passed in.
pub fn schema(action: &Action) -> Value {
    let field = action.kind().field();
    // i18n: keep-start — descriptions the model reads, part of the prompt
    let value = match action {
        Action::Summarize => json!({
            "type": "string",
            "description": "Die Zusammenfassung des Gesprächs, reiner Text.",
        }),
        Action::Reply { .. } => json!({
            "type": "string",
            "description": "Nur der Text der Antwort, ohne Betreff und ohne Empfänger.",
        }),
        Action::Folder { folder } => json!({
            "type": "string",
            "enum": folder,
            "description": "Genau einer der vorhandenen Ordner.",
        }),
    };
    // i18n: keep-end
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

    fn actions() -> [Action; 3] {
        [
            Action::Summarize,
            Action::Reply { hint: None },
            Action::Folder {
                folder: vec!["Rechnungen".into(), "Privat".into()],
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
            assert_eq!(key_names, fields, "{action:?}");
            assert_eq!(required, [action.kind().field()]);
            assert_eq!(schema["additionalProperties"], false);
        }
    }

    #[test]
    fn folder_only_from_the_list() {
        let schema = schema(&Action::Folder {
            folder: vec!["Rechnungen".into(), "Privat".into()],
        });
        assert_eq!(
            schema["properties"]["ordner"]["enum"],
            json!(["Rechnungen", "Privat"])
        );
    }
}
