//! Die verlangte Form als JSON-Schema, je Auftrag.
//!
//! Jede Quelle gibt es ihrem Modell so mit, wie ihr Anbieter es nimmt
//! (Anthropic: `output_config.format`, Ollama: `format`). Das Schema schränkt
//! ein, was das Modell schreiben kann; geprüft wird trotzdem jede Antwort
//! ([`crate::pruefen`]), weil nicht jede Quelle es durchsetzt.
//!
//! Nur, was beide Anbieter verstehen: `object`, `string`, `enum`,
//! `required`, `additionalProperties: false`. Keine Längengrenzen — die kennt
//! Anthropics Schema nicht; sie prüft [`crate::pruefen`].

use serde_json::{Value, json};

use crate::shape::Action;

/// Ein Objekt mit genau dem einen Feld des Auftrags
/// ([`crate::Auftragsart::feld`]). Beim Ordner ist der Wert auf die
/// übergebenen Namen beschränkt.
pub fn schema(action: &Action) -> Value {
    let field = action.kind().field();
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

    /// Schema und Typ hängen zusammen: Ein Vorschlag mit nur dem Feld des
    /// Auftrags hat genau die Schlüssel, die das Schema verlangt. Benennt
    /// jemand ein Feld in `Vorschlag` um, wird dieser Test rot.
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
            let serialized = serde_json::to_value(&suggestion).expect("schreiben");
            let key_names: Vec<&String> = serialized.as_object().expect("Objekt").keys().collect();

            let schema = schema(&action);
            let required: Vec<&str> = schema["required"]
                .as_array()
                .expect("required")
                .iter()
                .map(|value| value.as_str().expect("Name"))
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
