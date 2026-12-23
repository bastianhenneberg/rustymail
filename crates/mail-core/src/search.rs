//! Search hits for display: what is highlighted, which snippet of the text
//! stands below the subject, and what of a mail goes into the index.
//!
//! The highlighting lives here and not in the UI: it has to use the same
//! search form as the index ("grusse" highlights "Grüße"), and that exists
//! only once — in `mail-store`. It goes out as a sequence of text pieces,
//! not as character positions: Rust counts bytes, Swift and Kotlin count
//! UTF-16 units, and a position that crosses the boundary lands in the
//! middle of a character on the other side.

use mail_store::{search_form, search_terms};

use crate::body::{Parsed, text_from_html};
use crate::info::{Address, TextPiece};

/// At most this many characters of text go into the snippet.
const SNIPPET_CHARS: usize = 160;
/// This many characters of lead-in before the first hit, so that it does not
/// stand without context at the start of the line.
const LEAD_CHARS: usize = 40;

/// Does the character belong to a word? Like the `unicode61` tokenizer:
/// letters and digits, plus combining characters (a decomposed "ü" is one
/// word, not two).
fn word_chars(chars: char) -> bool {
    chars.is_alphanumeric() || ('\u{0300}'..='\u{036F}').contains(&chars)
}

/// Splits `text` into pieces; words whose search form starts with one of the
/// search terms are highlighted. Adjacent pieces of the same kind are
/// merged.
pub fn pieces(text: &str, words: &[String]) -> Vec<TextPiece> {
    let mut pieces: Vec<TextPiece> = Vec::new();
    let mut append = |part: &str, highlighted: bool| {
        if part.is_empty() {
            return;
        }
        match pieces.last_mut() {
            Some(last) if last.highlighted == highlighted => last.text.push_str(part),
            _ => pieces.push(TextPiece {
                text: part.to_owned(),
                highlighted,
            }),
        }
    };

    let mut start = 0;
    let mut in_word = false;
    let mut finish = |part: &str, word: bool| {
        let matches_word = word && {
            let form = search_form(part);
            words.iter().any(|wanted| form.starts_with(wanted.as_str()))
        };
        append(part, matches_word);
    };
    for (position, chars) in text.char_indices() {
        let is_word = word_chars(chars);
        if is_word != in_word {
            finish(&text[start..position], in_word);
            start = position;
            in_word = is_word;
        }
    }
    finish(&text[start..], in_word);
    pieces
}

/// The snippet of a text around the first hit, whitespace collapsed. With no
/// hit in the text (found via subject, sender or recipient) the beginning —
/// like a preview.
pub fn snippet(text: &str, words: &[String]) -> Vec<TextPiece> {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let all = pieces(&flat, words);

    // Where is the first hit, counted in characters?
    let mut before_hit = 0;
    let mut found = false;
    for piece in &all {
        if piece.highlighted {
            found = true;
            break;
        }
        before_hit += piece.text.chars().count();
    }
    let start = if found {
        before_hit.saturating_sub(LEAD_CHARS)
    } else {
        0
    };

    let chars: Vec<char> = flat.chars().collect();
    // Start at the beginning of a word, not in the middle of one.
    let mut start = start;
    while start > 0 && start < chars.len() && word_chars(chars[start - 1]) {
        start += 1;
    }
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut piece: String = chars[start.min(end)..end].iter().collect();
    if start > 0 {
        piece.insert(0, '…');
    }
    if end < chars.len() {
        piece.push('…');
    }
    pieces(&piece, words)
}

/// The search terms of an input, as the index sees them.
pub fn words(input: &str) -> Vec<String> {
    search_terms(input)
}

/// What of a parsed mail goes into the index: recipients (To and Cc, with
/// names) and text — for an HTML-only mail the text from the HTML, otherwise
/// every newsletter could only be found by its subject.
pub fn index_text(parsed: &Parsed) -> (String, String) {
    let to = parsed
        .to
        .iter()
        .chain(&parsed.cc)
        .map(|Address { name, address }| match name {
            Some(name) => format!("{name} {address}"),
            None => address.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let text = match (&parsed.text, &parsed.html) {
        (Some(text), _) if !text.trim().is_empty() => text.clone(),
        (_, Some(html)) => text_from_html(html),
        (Some(text), None) => text.clone(),
        (None, None) => String::new(),
    };
    (to, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(pieces: &[TextPiece]) -> Vec<&str> {
        pieces
            .iter()
            .filter(|piece| piece.highlighted)
            .map(|piece| piece.text.as_str())
            .collect()
    }

    fn together(pieces: &[TextPiece]) -> String {
        pieces.iter().map(|piece| piece.text.as_str()).collect()
    }

    #[test]
    fn highlighting_follows_the_search_form() {
        let w = words("grusse ang");
        let s = pieces("Re: Angebot — viele Grüße, Jürgen", &w);
        assert_eq!(flagged(&s), ["Angebot", "Grüße"]);
        assert_eq!(
            together(&s),
            "Re: Angebot — viele Grüße, Jürgen",
            "nothing is lost"
        );
        assert!(
            flagged(&pieces("Mangel", &w)).is_empty(),
            "only word starts"
        );
    }

    #[test]
    fn snippet_surrounds_the_first_hit() {
        let text = format!(
            "{} Die Ziegel kommen am Montag. {}",
            "Vorrede ".repeat(40),
            "Schluss ".repeat(40)
        );
        let s = snippet(&text, &words("ziegel"));
        let whole = together(&s);
        assert!(whole.starts_with('…') && whole.ends_with('…'), "{whole}");
        assert_eq!(flagged(&s), ["Ziegel"]);
        assert!(whole.chars().count() <= SNIPPET_CHARS + 2);
        assert!(
            !whole.starts_with("…orrede"),
            "starts at a word start: {whole}"
        );

        let without = snippet("Kurz\n\n und  knapp", &words("betreffwort"));
        assert_eq!(together(&without), "Kurz und knapp");
    }

    #[test]
    fn snippet_survives_multibyte_chars_at_the_edges() {
        let text = "ä".repeat(300) + " Treffer " + &"ü".repeat(300);
        let s = snippet(&text, &words("treffer"));
        assert_eq!(flagged(&s), ["Treffer"]);
    }
}
