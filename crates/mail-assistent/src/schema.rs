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

use crate::form::Auftrag;

/// Ein Objekt mit genau dem einen Feld des Auftrags
/// ([`crate::Auftragsart::feld`]). Beim Ordner ist der Wert auf die
/// übergebenen Namen beschränkt.
pub fn schema(auftrag: &Auftrag) -> Value {
    let feld = auftrag.art().feld();
    let wert = match auftrag {
        Auftrag::Zusammenfassen => json!({
            "type": "string",
            "description": "Die Zusammenfassung des Gesprächs, reiner Text.",
        }),
        Auftrag::Antworten { .. } => json!({
            "type": "string",
            "description": "Nur der Text der Antwort, ohne Betreff und ohne Empfänger.",
        }),
        Auftrag::Ordner { ordner } => json!({
            "type": "string",
            "enum": ordner,
            "description": "Genau einer der vorhandenen Ordner.",
        }),
    };
    json!({
        "type": "object",
        "properties": { feld: wert },
        "required": [feld],
        "additionalProperties": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Auftragsart, Vorschlag};

    fn auftraege() -> [Auftrag; 3] {
        [
            Auftrag::Zusammenfassen,
            Auftrag::Antworten { hinweis: None },
            Auftrag::Ordner {
                ordner: vec!["Rechnungen".into(), "Privat".into()],
            },
        ]
    }

    /// Schema und Typ hängen zusammen: Ein Vorschlag mit nur dem Feld des
    /// Auftrags hat genau die Schlüssel, die das Schema verlangt. Benennt
    /// jemand ein Feld in `Vorschlag` um, wird dieser Test rot.
    #[test]
    fn schema_verlangt_genau_das_feld_des_vorschlags() {
        for auftrag in auftraege() {
            let mut vorschlag = Vorschlag::default();
            let wert = Some("x".to_owned());
            match auftrag.art() {
                Auftragsart::Zusammenfassen => vorschlag.zusammenfassung = wert,
                Auftragsart::Antworten => vorschlag.antwort = wert,
                Auftragsart::Ordner => vorschlag.ordner = wert,
            }
            let geschrieben = serde_json::to_value(&vorschlag).expect("schreiben");
            let schluessel: Vec<&String> =
                geschrieben.as_object().expect("Objekt").keys().collect();

            let schema = schema(&auftrag);
            let verlangt: Vec<&str> = schema["required"]
                .as_array()
                .expect("required")
                .iter()
                .map(|wert| wert.as_str().expect("Name"))
                .collect();
            let felder: Vec<&String> = schema["properties"]
                .as_object()
                .expect("properties")
                .keys()
                .collect();
            assert_eq!(schluessel, felder, "{auftrag:?}");
            assert_eq!(verlangt, [auftrag.art().feld()]);
            assert_eq!(schema["additionalProperties"], false);
        }
    }

    #[test]
    fn ordner_nur_aus_der_liste() {
        let schema = schema(&Auftrag::Ordner {
            ordner: vec!["Rechnungen".into(), "Privat".into()],
        });
        assert_eq!(
            schema["properties"]["ordner"]["enum"],
            json!(["Rechnungen", "Privat"])
        );
    }
}
