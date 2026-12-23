//! Die Prüfung jeder Antwort, gleich für alle Quellen.
//!
//! Das Schema hält ein Modell nur so weit, wie seine Quelle es durchsetzt.
//! Eine Server-Quelle liefert später fremd erzeugte Vorschläge. Deshalb gilt
//! hier dasselbe für alle: Was nicht passt, ist [`Formfehler::Unbrauchbar`].
//! Gekürzt wird nie — ein zu langer Text ist kein Vorschlag, sondern ein
//! Fehler.

use std::fmt::Write as _;

use serde_json::Value;

use crate::shape::{Action, Suggestion};

/// Höchstens so viele Zeichen hat eine Zusammenfassung. Eine längere
/// fasst nicht zusammen.
pub const MAX_SUMMARY_CHARS: usize = 1_200;

/// Höchstens so viele Bytes hat ein Antworttext (32 KiB).
pub const MAX_REPLY_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    /// Die Antwort des Modells passt nicht zur Form. `grund` sagt, woran es
    /// lag, ohne den Text der Antwort zu wiederholen.
    #[error("Die Antwort des Modells ist unbrauchbar: {reason}")]
    Unusable { reason: String },
    /// Das Gespräch ist zu lang, um es zu schicken. Es wird nicht gekürzt.
    #[error(
        "Das Gespräch ist zu lang für den Assistenten ({char_count} Zeichen, höchstens {limit})."
    )]
    TooLong { char_count: usize, limit: usize },
    #[error("Das Gespräch hat keine Nachricht.")]
    Empty,
    /// Die Kennung zwischen den Marken taugt nicht (zu kurz, oder sie steht
    /// schon in der Mail). Ein Fehler der aufrufenden Quelle.
    #[error("Die Kennung der Anfrage taugt nicht.")]
    InvalidId,
}

fn unusable(reason: impl Into<String>) -> ShapeError {
    ShapeError::Unusable {
        reason: reason.into(),
    }
}

/// Liest `antwort` (das JSON, das das Modell geschrieben hat) für `auftrag`.
///
/// - Es zählt nur das Feld des Auftrags. Jedes andere wird verworfen, auch
///   wenn es gültig aussieht.
/// - Der Text wird [`bereinigt`](bereinigen) und darf danach nicht leer sein.
/// - Zusammenfassung höchstens [`ZUSAMMENFASSUNG_HOECHSTENS`] Zeichen,
///   Antwort höchstens [`ANTWORT_HOECHSTENS_BYTES`] Bytes.
/// - Ein Ordner muss **wörtlich** einer der übergebenen sein.
pub fn validate(action: &Action, reply: &str) -> Result<Suggestion, ShapeError> {
    let value: Value =
        serde_json::from_str(reply.trim()).map_err(|_| unusable("kein gültiges JSON"))?;
    let Value::Object(mut fields) = value else {
        return Err(unusable("kein JSON-Objekt"));
    };
    let field = action.kind().field();
    let Some(content) = fields.remove(field) else {
        return Err(unusable(format!("das Feld „{field}“ fehlt")));
    };
    let Value::String(raw) = content else {
        return Err(unusable(format!("„{field}“ ist kein Text")));
    };

    let mut suggestion = Suggestion::default();
    match action {
        Action::Summarize => {
            let text = clean_text(&raw, field)?;
            let char_count = text.chars().count();
            if char_count > MAX_SUMMARY_CHARS {
                return Err(unusable(format!(
                    "die Zusammenfassung hat {char_count} Zeichen, höchstens {MAX_SUMMARY_CHARS}"
                )));
            }
            suggestion.summary = Some(text);
        }
        Action::Reply { .. } => {
            let text = clean_text(&raw, field)?;
            if text.len() > MAX_REPLY_BYTES {
                return Err(unusable(format!(
                    "die Antwort hat {} Bytes, höchstens {MAX_REPLY_BYTES}",
                    text.len()
                )));
            }
            suggestion.reply = Some(text);
        }
        Action::Folder { folder } => {
            // Wörtlich, nicht bereinigt und nicht ohne Groß-/Kleinschreibung:
            // Ein Ordner, der nur ähnlich heißt, ist ein anderer Ordner.
            let Some(found) = folder.iter().find(|name| **name == raw) else {
                return Err(unusable("der Ordner steht nicht in der Liste"));
            };
            suggestion.folder = Some(found.clone());
        }
    }
    Ok(suggestion)
}

fn clean_text(raw: &str, field: &str) -> Result<String, ShapeError> {
    let text = sanitize(raw).trim().to_owned();
    if text.is_empty() {
        return Err(unusable(format!("„{field}“ ist leer")));
    }
    Ok(text)
}

/// Zeichen, die die Schreibrichtung drehen: Sie lassen einen Text anders
/// aussehen, als er ist (U+202E vor „txt.exe“). Sie fliegen raus.
const BIDI_CONTROLS: [(char, char); 5] = [
    ('\u{061C}', '\u{061C}'),
    ('\u{200E}', '\u{200F}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2066}', '\u{2069}'),
    ('\u{206A}', '\u{206F}'),
];

/// Zeichen, die nirgends erscheinen oder nur auf ihre Nachbarn wirken, außer
/// den Steuerzeichen. Dieselbe Liste wie in nanohive (Stand 22.12.2026);
/// `tests/anzeige.rs` hält sie mit einer festen Tabelle fest.
const INVISIBLE: [(char, char); 27] = [
    ('\u{00AD}', '\u{00AD}'),
    ('\u{034F}', '\u{034F}'),
    ('\u{0600}', '\u{0605}'),
    ('\u{061C}', '\u{061C}'),
    ('\u{06DD}', '\u{06DD}'),
    ('\u{070F}', '\u{070F}'),
    ('\u{0890}', '\u{0891}'),
    ('\u{08E2}', '\u{08E2}'),
    ('\u{115F}', '\u{1160}'),
    ('\u{17B4}', '\u{17B5}'),
    ('\u{180B}', '\u{180F}'),
    ('\u{200B}', '\u{200F}'),
    ('\u{2028}', '\u{2029}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2060}', '\u{206F}'),
    ('\u{2800}', '\u{2800}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{FFF0}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0000}', '\u{E0FFF}'),
];

fn in_list(list: &[(char, char)], char_count: char) -> bool {
    list.iter()
        .any(|(first, last)| (*first..=*last).contains(&char_count))
}

/// Ein Text des Modells, wie er gezeigt werden darf:
///
/// - Steuerzeichen und Zeichen, die die Schreibrichtung drehen, fallen weg.
///   Zeilenumbruch und Tabulator bleiben, `\r\n` wird `\n`.
/// - Jedes andere unsichtbare Zeichen steht ausgeschrieben da, etwa
///   `<U+200B>` — wie bei den Vorschlägen aus nanohive.
pub fn sanitize(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for char_count in text.replace("\r\n", "\n").chars() {
        if matches!(char_count, '\n' | '\t') {
            shown.push(char_count);
        } else if char_count.is_control() || in_list(&BIDI_CONTROLS, char_count) {
            continue;
        } else if in_list(&INVISIBLE, char_count) {
            // In einen String zu schreiben scheitert nie.
            let _ = write!(shown, "<U+{:04X}>", u32::from(char_count));
        } else {
            shown.push(char_count);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> Action {
        Action::Folder {
            folder: vec!["Rechnungen".into(), "Privat".into()],
        }
    }

    #[test]
    fn sanitizes_control_bidi_and_invisible_chars() {
        assert_eq!(sanitize("a\u{200B}b"), "a<U+200B>b");
        assert_eq!(sanitize("\u{1b}[2Jok\u{7}"), "[2Jok");
        assert_eq!(sanitize("\u{202E}txt.exe\u{2066}x\u{2069}"), "txt.exex");
        assert_eq!(sanitize("Zeile\r\nzwei\tTab\r"), "Zeile\nzwei\tTab");
        assert_eq!(sanitize("weich\u{AD}er"), "weich<U+00AD>er");
        assert_eq!(sanitize("Grüße, 世界 🙂"), "Grüße, 世界 🙂");
    }

    #[test]
    fn summary_is_read_and_sanitized() {
        let suggestion = validate(
            &Action::Summarize,
            r#"{"zusammenfassung":"  Herr Klein\u202e bittet um Rückruf.\u200b "}"#,
        )
        .expect("gültig");
        assert_eq!(
            suggestion,
            Suggestion {
                summary: Some("Herr Klein bittet um Rückruf.<U+200B>".into()),
                ..Suggestion::default()
            }
        );
    }

    #[test]
    fn foreign_fields_are_dropped() {
        let suggestion = validate(
            &Action::Reply { hint: None },
            r#"{"antwort":"Gern.","ordner":"Bank","an":"x@böse.de","termin":{"titel":"t","beginn":"b"}}"#,
        )
        .expect("gültig");
        assert_eq!(suggestion.reply.as_deref(), Some("Gern."));
        assert_eq!(suggestion.folder, None);
        assert_eq!(suggestion.appointment, None);
        let serialized = serde_json::to_value(&suggestion).expect("schreiben");
        assert_eq!(serialized, serde_json::json!({"antwort": "Gern."}));
    }

    #[test]
    fn folder_must_match_the_list_verbatim() {
        let suggestion = validate(&folder(), r#"{"ordner":"Privat"}"#).expect("gültig");
        assert_eq!(suggestion.folder.as_deref(), Some("Privat"));
        for wrong in ["Bank", "privat", "Privat ", "Privat\u{200B}", ""] {
            let reply = serde_json::json!({ "ordner": wrong }).to_string();
            assert!(
                matches!(
                    validate(&folder(), &reply),
                    Err(ShapeError::Unusable { .. })
                ),
                "{wrong:?}"
            );
        }
    }

    #[test]
    fn wrong_shape_is_unusable() {
        for reply in [
            "",
            "Hier ist die Zusammenfassung:",
            "[]",
            r#"{"antwort":"falsches Feld"}"#,
            r#"{"zusammenfassung":42}"#,
            r#"{"zusammenfassung":"   "}"#,
            r#"{"zusammenfassung":"\u0007\u202e"}"#,
        ] {
            assert!(
                matches!(
                    validate(&Action::Summarize, reply),
                    Err(ShapeError::Unusable { .. })
                ),
                "{reply:?}"
            );
        }
    }

    #[test]
    fn length_limits_apply_without_truncating() {
        let exact = "a".repeat(MAX_SUMMARY_CHARS);
        let reply = serde_json::json!({ "zusammenfassung": exact }).to_string();
        assert!(validate(&Action::Summarize, &reply).is_ok());
        let too_long = "ä".repeat(MAX_SUMMARY_CHARS + 1);
        let reply = serde_json::json!({ "zusammenfassung": too_long }).to_string();
        assert!(matches!(
            validate(&Action::Summarize, &reply),
            Err(ShapeError::Unusable { .. })
        ));

        let action = Action::Reply { hint: None };
        let exact = "a".repeat(MAX_REPLY_BYTES);
        let reply = serde_json::json!({ "antwort": exact }).to_string();
        assert!(validate(&action, &reply).is_ok());
        let too_long = "a".repeat(MAX_REPLY_BYTES + 1);
        let reply = serde_json::json!({ "antwort": too_long }).to_string();
        assert!(matches!(
            validate(&action, &reply),
            Err(ShapeError::Unusable { .. })
        ));
    }

    #[test]
    fn error_text_does_not_repeat_the_response() {
        let err = validate(&folder(), r#"{"ordner":"GEHEIMER-ORDNERNAME"}"#)
            .expect_err("nicht in der Liste");
        assert!(!err.to_string().contains("GEHEIMER"));
    }
}
