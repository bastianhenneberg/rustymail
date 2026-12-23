//! Real answers of qwen3:8b (Ollama, 23.12.2026) to invented mails, as the
//! apps would show them (#11819).
//!
//! `qwen3_summary_stars.json` is read off the iOS screenshot of that day
//! (hyphenation undone); the others are the response byte for byte.

use mail_assistant::{Action, validate};

#[test]
fn a_summary_with_stars_reads_as_plain_text() {
    let answer = include_str!("fixtures/qwen3_summary_stars.json");
    assert_eq!(answer.matches("**").count(), 10);
    let summary = validate(&Action::Summarize, answer)
        .expect("valid")
        .summary
        .expect("summary");
    assert!(!summary.contains('*'), "{summary}");
    assert!(summary.contains("1. Mauerentfernung: Der Untergrund"));
    assert_eq!(
        summary,
        serde_json::from_str::<serde_json::Value>(answer).expect("JSON")["zusammenfassung"]
            .as_str()
            .expect("text")
            .replace("**", "")
    );
}

#[test]
fn a_list_item_stays_as_it_is() {
    let answer = include_str!("fixtures/qwen3_summary_list.json");
    let summary = validate(&Action::Summarize, answer)
        .expect("valid")
        .summary
        .expect("summary");
    assert!(summary.starts_with("- Umzug des Lagers: Räumung"));
}

#[test]
fn a_reply_keeps_its_paragraphs() {
    let answer = include_str!("fixtures/qwen3_reply.json");
    let reply = validate(&Action::Reply { hint: None }, answer)
        .expect("valid")
        .reply
        .expect("reply");
    let paragraphs: Vec<&str> = reply.split("\n\n").collect();
    assert_eq!(paragraphs.len(), 3);
    assert_eq!(paragraphs[0], "Sehr geehrter Herr Weber,");
    assert_eq!(paragraphs[2], "Mit freundlichen Grüßen");
}
