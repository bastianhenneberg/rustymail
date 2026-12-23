//! The reasons of the deeper crates (`texts/details.toml`, #11774 I5) read
//! English in English: the core sentence and the reason after its colon are
//! one language, never "Mailbox unreachable: der Server …".
//!
//! Tests never set the global language; they ask for a language with `_in`.

use mail_texts::Language::{English, German};
use mail_texts::*;

/// A core error with the reason mail-proto gives, in both languages. German
/// is what stood there before I5, byte for byte.
#[test]
fn a_core_error_reads_english_with_its_reason() {
    assert_eq!(
        error_unreachable_in(English, proto_connection_closed_in(English)),
        "Mailbox unreachable: the server closed the connection"
    );
    assert_eq!(
        error_unreachable_in(German, proto_connection_closed_in(German)),
        "Postfach nicht erreichbar: der Server hat die Verbindung geschlossen"
    );

    assert_eq!(
        error_unexpected_in(English, proto_login_service_no_token_in(English)),
        "Unexpected response from the server: the login service delivers no token"
    );
    assert_eq!(
        error_unexpected_in(German, proto_login_service_no_token_in(German)),
        "Unerwartete Antwort vom Server: der Anmeldedienst liefert kein Token"
    );

    // Nested: the assistant's sentence, mail-ai's reason, its placeholder.
    assert_eq!(
        assistant_network_in(English, ai_ollama_at_in(English, "http://127.0.0.1:11434")),
        "No connection to the model: Ollama at http://127.0.0.1:11434"
    );
    assert_eq!(
        assistant_network_in(German, ai_ollama_at_in(German, "http://127.0.0.1:11434")),
        "Keine Verbindung zum Modell: Ollama unter http://127.0.0.1:11434"
    );

    // mail-assistant's check of the model's response, with numbers.
    assert_eq!(
        assistant_unusable_in(English, shape_summary_too_long_in(English, 1_300, 1_200)),
        "The model's answer is unusable: the summary has 1300 characters, at most 1200"
    );
}

/// German function words and marks. An English text with one of them is
/// most likely a German text pasted into `en`.
fn german_marks(text: &str) -> Vec<String> {
    const WORDS: &[&str] = &[
        "nicht",
        "kein",
        "keine",
        "keinen",
        "ist",
        "sind",
        "und",
        "oder",
        "mit",
        "für",
        "ohne",
        "bitte",
        "wird",
        "wurde",
        "der",
        "die",
        "das",
        "dem",
        "den",
        "eine",
        "einen",
        "von",
        "zu",
        "auf",
        "abgelehnt",
        "unbekannt",
        "nach",
        "unter",
    ];
    let mut marks: Vec<String> = text
        .chars()
        .filter(|c| "äöüÄÖÜß„".contains(*c))
        .map(String::from)
        .collect();
    marks.extend(
        text.split(|c: char| !c.is_alphabetic())
            .filter(|word| WORDS.contains(&word.to_lowercase().as_str()))
            .map(str::to_owned),
    );
    marks
}

#[test]
fn no_english_reason_carries_a_german_mark() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("texts/details.toml"),
    )
    .expect("details.toml");
    let table: toml::Table = source.parse().expect("toml");
    // Fewer means the reader broke, not that the reasons are gone.
    assert!(table.len() >= 100, "only {} entries read", table.len());
    let mut found = Vec::new();
    for (key, entry) in &table {
        let en = entry.get("en").and_then(|v| v.as_str()).unwrap_or_default();
        let marks = german_marks(en);
        if !marks.is_empty() {
            found.push(format!("[{key}] {en:?}: {marks:?}"));
        }
    }
    assert!(found.is_empty(), "German in English:\n{}", found.join("\n"));
}

#[test]
fn the_mark_check_finds_german() {
    assert_eq!(german_marks("der Server antwortet nicht"), ["der", "nicht"]);
    assert_eq!(german_marks("Bild zu gross"), ["zu"]);
    assert_eq!(german_marks("Begrüssung"), ["ü"]);
    assert!(german_marks("the server does not respond").is_empty());
}
