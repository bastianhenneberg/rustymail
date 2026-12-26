//! Validation of every response, the same for all sources.
//!
//! The schema binds a model only as far as its source enforces it. A server
//! source will later deliver suggestions generated elsewhere. So the same
//! rule applies to all here: whatever does not fit is
//! [`ShapeError::Unusable`]. Nothing is ever truncated — a text that is too
//! long is not a suggestion but an error.

use std::fmt::Write as _;

use serde_json::Value;

use crate::mail_kind::settled_folder;
use crate::markdown::{plain_text, plain_text_like};
use crate::schema::{MAIL_KIND, NO_FOLDER};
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
///   it looks valid. One exception: the kind of mail may settle the folder.
/// - The year in an archive by year comes from the date of the mail
///   ([`crate::YearArchive`]), whichever one the model chose.
/// - The text is [`sanitized`](sanitize) and must not be empty afterwards.
/// - Summary at most [`MAX_SUMMARY_CHARS`] characters, reply at most
///   [`MAX_REPLY_BYTES`] bytes.
/// - A folder must be one of those passed in; only upper and lower case may
///   differ, and only if that leaves no doubt. [`NO_FOLDER`] means none
///   fits and leaves the field empty; a missing field is an error.
/// - Own text (proofread, rephrase) comes back with exactly as many lines
///   and the same image markers.
/// - Markdown is taken out ([`plain_text`]): every app shows plain text.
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
    let mut suggestion = Suggestion::default();
    if let Action::Proofread { text } | Action::Rephrase { text, .. } = action {
        suggestion.lines = Some(own_lines(text, &texts(content, field)?)?);
        return Ok(suggestion);
    }
    let raw = match (action, content) {
        // One entry per paragraph; a source that sends one string is fine too.
        (Action::Reply { .. } | Action::ReviseReply { .. }, content @ Value::Array(_)) => {
            texts(content, field)?
                .iter()
                .map(|paragraph| paragraph.trim())
                .filter(|paragraph| !paragraph.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        }
        (_, Value::String(raw)) => raw,
        _ => return Err(unusable(mail_texts::shape_field_not_text(field))),
    };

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
        Action::Reply { .. } | Action::ReviseReply { .. } => {
            let text = clean_text(&raw, field)?;
            if text.len() > MAX_REPLY_BYTES {
                return Err(unusable(mail_texts::shape_reply_too_long(
                    text.len() as u64,
                    MAX_REPLY_BYTES as u64,
                )));
            }
            if is_preamble(text.lines().next().unwrap_or_default()) {
                return Err(unusable(mail_texts::shape_preamble()));
            }
            suggestion.reply = Some(text);
        }
        Action::Folder { folder, archive } => {
            let Some(found) = listed_folder(folder, &raw) else {
                return Err(unusable(mail_texts::reason_folder_not_listed()));
            };
            let settled = fields
                .get(MAIL_KIND)
                .and_then(Value::as_str)
                .and_then(|kind| settled_folder(kind, folder));
            let found = match archive.as_ref().filter(|archive| archive.contains(found)) {
                Some(archive) => settled
                    .filter(|settled| *settled != NO_FOLDER || !archive.only_archives)
                    .unwrap_or(&archive.folder),
                None => settled.unwrap_or(found),
            };
            suggestion.folder = (found != NO_FOLDER).then(|| found.to_owned());
        }
        Action::Proofread { .. } | Action::Rephrase { .. } => unreachable!("returned above"),
    }
    Ok(suggestion)
}

/// The entry of the list, [`NO_FOLDER`] included, that `raw` names. Verbatim first; Claude up to 5.5 may return an
/// enum value in different upper and lower case (Anthropic's documentation,
/// 23.12.2026), so that counts as well if exactly one folder matches.
/// Nothing else is forgiven: a merely similar name is a different folder.
fn listed_folder<'a>(folder: &'a [String], raw: &str) -> Option<&'a str> {
    let names = || folder.iter().map(String::as_str).chain([NO_FOLDER]);
    if let Some(found) = names().find(|name| *name == raw) {
        return Some(found);
    }
    let lower = raw.to_lowercase();
    let mut similar = names().filter(|name| name.to_lowercase() == lower);
    match (similar.next(), similar.next()) {
        (Some(found), None) => Some(found),
        _ => None,
    }
}

fn clean_text(raw: &str, field: &str) -> Result<String, ShapeError> {
    let text = plain_text(&sanitize(raw)).trim().to_owned();
    if text.is_empty() {
        return Err(unusable(mail_texts::shape_field_empty(field)));
    }
    Ok(text)
}

fn texts(content: Value, field: &str) -> Result<Vec<String>, ShapeError> {
    serde_json::from_value(content).map_err(|_| unusable(mail_texts::shape_field_not_text(field)))
}

/// The human's own text with the model's lines in place of its own: exactly
/// one per line with text, blank lines stay where they are.
fn own_lines(original: &str, answer: &[String]) -> Result<Vec<String>, ShapeError> {
    let expected = original
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    if answer.len() != expected {
        return Err(unusable(mail_texts::shape_line_count(
            answer.len() as u64,
            expected as u64,
        )));
    }
    let limit = original.chars().count() * 2 + 200;
    let char_count: usize = answer.iter().map(|line| line.chars().count()).sum();
    if char_count > limit {
        return Err(unusable(mail_texts::shape_own_text_too_long(
            char_count as u64,
            limit as u64,
        )));
    }
    let mut answer = answer.iter();
    let mut lines = Vec::new();
    for (position, own) in original.lines().enumerate() {
        if own.trim().is_empty() {
            lines.push(own.to_owned());
            continue;
        }
        let raw = answer.next().map(String::as_str).unwrap_or_default();
        let line = own_line(own, raw)?;
        if position == 0 && is_preamble(&line) && !is_preamble(own) {
            return Err(unusable(mail_texts::shape_preamble()));
        }
        lines.push(line);
    }
    Ok(lines)
}

/// One line of the answer for one own line. It goes into the human's mail,
/// so invisible characters are dropped instead of spelled out — except
/// those the human's line has itself (an emoji's variation selector).
fn own_line(own: &str, raw: &str) -> Result<String, ShapeError> {
    let kept: String = raw
        .chars()
        .filter(|char| own.contains(*char) || !(char.is_control() || in_list(&INVISIBLE, *char)))
        .collect();
    let line = plain_text_like(&kept, own);
    let line = line.trim();
    if line.is_empty() {
        return Err(unusable(mail_texts::shape_line_empty()));
    }
    if image_markers(own) != image_markers(line) {
        return Err(unusable(mail_texts::shape_marker_lost()));
    }
    // Indentation is the human's, not the model's.
    let start = own.len() - own.trim_start().len();
    let end = own.trim_end().len();
    Ok(format!("{}{line}{}", &own[..start], &own[end..]))
}

/// The markers that stand for images, `[[1]]`, in order.
fn image_markers(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && after[digits..].starts_with("]]") {
            found.push(&after[..digits]);
            rest = &after[digits + 2..];
        } else {
            rest = after;
        }
    }
    found
}

/// Whether a line announces the text instead of being it: "Hier ist dein
/// Text:", "Here is the corrected version:".
fn is_preamble(line: &str) -> bool {
    // i18n: keep-start — how models announce their answer, in both languages
    const START: [&str; 8] = [
        "hier ist",
        "hier kommt",
        "gerne",
        "gern,",
        "here is",
        "here's",
        "sure",
        "korrigierte",
    ];
    const WHAT: [&str; 11] = [
        "text",
        "antwort",
        "vorschlag",
        "entwurf",
        "fassung",
        "version",
        "reply",
        "answer",
        "draft",
        "suggestion",
        "zusammenfassung",
    ];
    // i18n: keep-end
    let line = line.trim().to_lowercase();
    line.ends_with(':')
        && START.iter().any(|start| line.starts_with(start))
        && WHAT.iter().any(|what| line.contains(what))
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
            archive: None,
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
            r#"{"antwort":"Gern.","ordner":"Bank","an":"x@böse.example","termin":{"titel":"t","beginn":"b"}}"#,
        )
        .expect("valid");
        assert_eq!(suggestion.reply.as_deref(), Some("Gern."));
        assert_eq!(suggestion.folder, None);
        assert_eq!(suggestion.appointment, None);
        let serialized = serde_json::to_value(&suggestion).expect("serialize");
        assert_eq!(serialized, serde_json::json!({"antwort": "Gern."}));
    }

    #[test]
    fn folder_must_be_in_the_list() {
        let suggestion = validate(&folder(), r#"{"ordner":"Privat"}"#).expect("valid");
        assert_eq!(suggestion.folder.as_deref(), Some("Privat"));
        for wrong in ["Bank", "Priva", "Privat ", "Privat\u{200B}", ""] {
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

    /// The kind of mail settles the folder where it can, whatever the model
    /// chose; otherwise its choice counts, also with a kind nobody knows.
    #[test]
    fn the_kind_of_mail_may_settle_the_folder() {
        let action = Action::Folder {
            archive: None,
            folder: ["Bank", "Kunden", "Rechnungen"].map(str::to_owned).to_vec(),
        };
        for (kind, chosen, folder) in [
            ("Bewerbung", "Kunden", None),
            ("Paket", "Bank", None),
            ("Rechnung", "Bank", Some("Rechnungen")),
            ("Bank", "(keiner passt)", Some("Bank")),
            ("Reise", "Kunden", Some("Kunden")),
            ("Anfrage", "Kunden", Some("Kunden")),
            ("Erfunden", "Kunden", Some("Kunden")),
        ] {
            let reply = format!(r#"{{"art":"x","kategorie":"{kind}","ordner":"{chosen}"}}"#);
            let suggestion = validate(&action, &reply).expect(kind);
            assert_eq!(suggestion.folder.as_deref(), folder, "{kind}");
        }
        // The kind excuses no invented folder.
        assert!(validate(&action, r#"{"kategorie":"Paket","ordner":"Pakete"}"#).is_err());
    }

    /// In an archive by year the date decides. The kind says "none" only if
    /// there are folders for topics; one made for the kind always wins.
    #[test]
    fn the_date_picks_the_year_in_an_archive() {
        let ask = |folder: &[&str], kind: &str, chosen: &str| {
            let folder: Vec<String> = folder.iter().map(|name| (*name).to_owned()).collect();
            let action = Action::Folder {
                archive: crate::YearArchive::find(&["Ablage".into()], &folder, 1_798_207_380_000),
                folder,
            };
            let reply = format!(r#"{{"art":"x","kategorie":"{kind}","ordner":"{chosen}"}}"#);
            validate(&action, &reply).expect(kind).folder
        };
        let archive = ["Ablage", "Ablage / 2025", "Ablage / 2026"];
        for (kind, chosen, folder) in [
            ("Anderes", "Ablage", Some("Ablage / 2026")),
            ("Meldung", "Ablage / 2026", Some("Ablage / 2026")),
            ("Paket", "Ablage / 2025", Some("Ablage / 2026")),
            ("Anderes", "(keiner passt)", None),
        ] {
            assert_eq!(ask(&archive, kind, chosen).as_deref(), folder, "{kind}");
        }
        let topics = [&archive[..], &["Kunden", "Rechnungen"]].concat();
        for (kind, chosen, folder) in [
            ("Anderes", "Ablage / 2025", Some("Ablage / 2026")),
            ("Paket", "Ablage / 2026", None),
            ("Rechnung", "Ablage / 2026", Some("Rechnungen")),
            ("Anfrage", "Kunden", Some("Kunden")),
        ] {
            assert_eq!(ask(&topics, kind, chosen).as_deref(), folder, "{kind}");
        }
    }

    /// The kind of mail the model writes first is not part of the suggestion.
    #[test]
    fn the_kind_of_mail_is_dropped() {
        assert_eq!(
            validate(
                &folder(),
                r#"{"art":"Newsletter","ordner":"(keiner passt)"}"#
            ),
            Ok(Suggestion::default())
        );
    }

    /// Claude up to 5.5 may change the case of an enum value. The list's own
    /// spelling comes back; two folders that differ only in case stay apart.
    #[test]
    fn folder_in_different_case_counts_only_without_doubt() {
        let ask = |folder: &[&str], name: &str| {
            let action = Action::Folder {
                archive: None,
                folder: folder.iter().map(|name| (*name).to_owned()).collect(),
            };
            validate(&action, &serde_json::json!({ "ordner": name }).to_string())
                .map(|suggestion| suggestion.folder)
        };
        assert_eq!(
            ask(&["Kunden / müller", "Privat"], "Kunden / Müller"),
            Ok(Some("Kunden / müller".into()))
        );
        assert_eq!(ask(&["Bank", "bank"], "bank"), Ok(Some("bank".into())));
        assert!(ask(&["Bank", "bank"], "BANK").is_err());
    }

    /// "None fits" has to be said, with the entry from the list: a missing
    /// field, an empty or an invented name is not that.
    #[test]
    fn no_folder_fits_has_to_be_said() {
        assert_eq!(
            validate(&folder(), r#"{"ordner":"(keiner passt)"}"#),
            Ok(Suggestion::default())
        );
        for wrong in [
            "{}",
            r#"{"ordner":""}"#,
            r#"{"ordner":null}"#,
            r#"{"ordner":"keiner"}"#,
        ] {
            assert!(validate(&folder(), wrong).is_err(), "{wrong}");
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

    fn revise(text: &str, answer: &[&str]) -> Result<Vec<String>, ShapeError> {
        let reply = serde_json::json!({ "zeilen": answer }).to_string();
        validate(&Action::Proofread { text: text.into() }, &reply)
            .map(|suggestion| suggestion.lines.expect("lines"))
    }

    #[test]
    fn own_lines_go_back_to_their_places() {
        assert_eq!(
            revise(
                "Hallo,\n\n  - vielen dank\nGruß",
                &["Hallo,", "- vielen Dank", "Gruß"]
            ),
            Ok(vec![
                "Hallo,".into(),
                String::new(),
                "  - vielen Dank".into(),
                "Gruß".into()
            ])
        );
    }

    /// Nothing half: a missing line, a lost image, an empty line, an
    /// announcement or a text that has grown out of proportion is no answer.
    #[test]
    fn a_wrong_answer_to_own_text_is_unusable() {
        for (own, answer) in [
            ("a\nb", vec!["a"]),
            ("a", vec!["a", "b"]),
            ("a", vec![" "]),
            ("Bild [[1]] hier", vec!["Bild hier"]),
            ("[[1]] und [[2]]", vec!["[[2]] und [[1]]"]),
            ("Text", vec!["Bild [[1]]"]),
            ("vielen dank", vec!["Hier ist dein korrigierter Text:"]),
            ("thanks", vec!["Here is the corrected version:"]),
        ] {
            assert!(
                matches!(revise(own, &answer), Err(ShapeError::Unusable { .. })),
                "{own:?} {answer:?}"
            );
        }
        let long = "x".repeat(300);
        assert!(revise("kurz", &[&long]).is_err());
        assert!(validate(&Action::Proofread { text: "a".into() }, r#"{"zeilen":"a"}"#).is_err());
        // The human wrote it like that: it is the text.
        let own = "Hier ist der Text:";
        assert_eq!(revise(own, &[own]), Ok(vec![own.into()]));
    }

    #[test]
    fn own_invisible_characters_and_marks_stay_new_ones_do_not() {
        assert_eq!(
            revise(
                "Danke ❤\u{FE0F} für 2 ** 3",
                &["Danke ❤\u{FE0F}\u{200B} für 2 ** 3"]
            ),
            Ok(vec!["Danke ❤\u{FE0F} für 2 ** 3".into()])
        );
        assert_eq!(
            revise("wichtig", &["**wichtig**"]),
            Ok(vec!["wichtig".into()])
        );
    }

    #[test]
    fn a_reply_as_paragraphs_or_as_one_string() {
        let action = Action::Reply { hint: None };
        let reply = |json: &str| validate(&action, json).map(|s| s.reply.expect("reply"));
        assert_eq!(
            reply(r#"{"antwort":["Hallo,",""," **Gern.** ","Gruß"]}"#),
            Ok("Hallo,\n\nGern.\n\nGruß".into())
        );
        assert_eq!(
            reply(r#"{"antwort":"Hallo,\n\nGern."}"#),
            Ok("Hallo,\n\nGern.".into())
        );
        assert!(reply(r#"{"antwort":["Hier ist mein Vorschlag:","Hallo"]}"#).is_err());
        assert!(reply(r#"{"antwort":[]}"#).is_err());
        assert!(reply(r#"{"antwort":[1]}"#).is_err());
        // An ordinary sentence that starts the same way is a reply.
        assert!(reply(r#"{"antwort":["Hier ist die Adresse:","Weg 1"]}"#).is_ok());
    }
}
