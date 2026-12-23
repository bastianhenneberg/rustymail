//! Validation of every response, the same for all sources.
//!
//! The schema binds a model only as far as its source enforces it. A server
//! source will later deliver suggestions generated elsewhere. So the same
//! rule applies to all here: whatever does not fit is
//! [`ShapeError::Unusable`]. Nothing is ever truncated — a text that is too
//! long is not a suggestion but an error.

use std::fmt::Write as _;

use serde_json::Value;

use crate::shape::{Action, Suggestion};

/// A summary has at most this many characters. A longer one does not
/// summarize.
pub const MAX_SUMMARY_CHARS: usize = 1_200;

/// A reply text has at most this many bytes (32 KiB).
pub const MAX_REPLY_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    /// The model's response does not fit the shape. `reason` says why,
    /// without repeating the text of the response.
    #[error("{}", mail_texts::assistant_unusable(.reason))]
    Unusable { reason: String },
    /// The thread is too long to send. It is not truncated.
    #[error("{}", mail_texts::assistant_too_long(*.char_count as u64, *.limit as u64))]
    TooLong { char_count: usize, limit: usize },
    #[error("{}", mail_texts::shape_empty())]
    Empty,
    /// The id between the markers is unusable (too short, or it already
    /// appears in the mail). An error of the calling source.
    #[error("{}", mail_texts::shape_invalid_id())]
    InvalidId,
}

fn unusable(reason: impl Into<String>) -> ShapeError {
    ShapeError::Unusable {
        reason: reason.into(),
    }
}

/// Reads `reply` (the JSON the model wrote) for `action`.
///
/// - Only the action's field counts. Every other one is discarded, even if
///   it looks valid.
/// - The text is [`sanitized`](sanitize) and must not be empty afterwards.
/// - Summary at most [`MAX_SUMMARY_CHARS`] characters, reply at most
///   [`MAX_REPLY_BYTES`] bytes.
/// - A folder must be **verbatim** one of those passed in.
pub fn validate(action: &Action, reply: &str) -> Result<Suggestion, ShapeError> {
    let value: Value =
        serde_json::from_str(reply.trim()).map_err(|_| unusable(mail_texts::shape_no_json()))?;
    let Value::Object(mut fields) = value else {
        return Err(unusable(mail_texts::shape_no_json_object()));
    };
    let field = action.kind().field();
    let Some(content) = fields.remove(field) else {
        return Err(unusable(mail_texts::shape_field_missing(field)));
    };
    let Value::String(raw) = content else {
        return Err(unusable(mail_texts::shape_field_not_text(field)));
    };

    let mut suggestion = Suggestion::default();
    match action {
        Action::Summarize => {
            let text = clean_text(&raw, field)?;
            let char_count = text.chars().count();
            if char_count > MAX_SUMMARY_CHARS {
                return Err(unusable(mail_texts::shape_summary_too_long(
                    char_count as u64,
                    MAX_SUMMARY_CHARS as u64,
                )));
            }
            suggestion.summary = Some(text);
        }
        Action::Reply { .. } => {
            let text = clean_text(&raw, field)?;
            if text.len() > MAX_REPLY_BYTES {
                return Err(unusable(mail_texts::shape_reply_too_long(
                    text.len() as u64,
                    MAX_REPLY_BYTES as u64,
                )));
            }
            suggestion.reply = Some(text);
        }
        Action::Folder { folder } => {
            // Verbatim, not sanitized and not case-insensitive: a folder
            // whose name is merely similar is a different folder.
            let Some(found) = folder.iter().find(|name| **name == raw) else {
                return Err(unusable(mail_texts::reason_folder_not_listed()));
            };
            suggestion.folder = Some(found.clone());
        }
    }
    Ok(suggestion)
}

fn clean_text(raw: &str, field: &str) -> Result<String, ShapeError> {
    let text = sanitize(raw).trim().to_owned();
    if text.is_empty() {
        return Err(unusable(mail_texts::shape_field_empty(field)));
    }
    Ok(text)
}

/// Characters that flip the writing direction: they make a text look
/// different from what it is (U+202E before "txt.exe"). They are removed.
const BIDI_CONTROLS: [(char, char); 5] = [
    ('\u{061C}', '\u{061C}'),
    ('\u{200E}', '\u{200F}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2066}', '\u{2069}'),
    ('\u{206A}', '\u{206F}'),
];

/// Characters that never appear or only affect their neighbours, apart from
/// the control characters. The same list as in nanohive (as of 22.12.2026);
/// `tests/display.rs` pins it down with a fixed table.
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

/// A text from the model, as it may be shown:
///
/// - Control characters and characters that flip the writing direction are
///   dropped. Line feed and tab stay, `\r\n` becomes `\n`.
/// - Every other invisible character is spelled out, e.g. `<U+200B>` — as
///   with the suggestions from nanohive.
pub fn sanitize(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for char_count in text.replace("\r\n", "\n").chars() {
        if matches!(char_count, '\n' | '\t') {
            shown.push(char_count);
        } else if char_count.is_control() || in_list(&BIDI_CONTROLS, char_count) {
            continue;
        } else if in_list(&INVISIBLE, char_count) {
            // Writing into a String never fails.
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
        .expect("valid");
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
        .expect("valid");
        assert_eq!(suggestion.reply.as_deref(), Some("Gern."));
        assert_eq!(suggestion.folder, None);
        assert_eq!(suggestion.appointment, None);
        let serialized = serde_json::to_value(&suggestion).expect("serialize");
        assert_eq!(serialized, serde_json::json!({"antwort": "Gern."}));
    }

    #[test]
    fn folder_must_match_the_list_verbatim() {
        let suggestion = validate(&folder(), r#"{"ordner":"Privat"}"#).expect("valid");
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
            .expect_err("not in the list");
        assert!(!err.to_string().contains("GEHEIMER"));
    }
}
