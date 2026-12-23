//! Suchtreffer für die Anzeige: was hervorgehoben wird, welcher Ausschnitt
//! des Textes unter dem Betreff steht, und was aus einer Mail in den Index
//! geht.
//!
//! Die Hervorhebung steht hier und nicht in der Oberfläche: Sie muss
//! dieselbe Suchform benutzen wie der Index („grusse" hebt „Grüße" hervor),
//! und die gibt es nur einmal — in `mail-store`. Sie geht als Folge von
//! Textstücken hinaus, nicht als Zeichenpositionen: Rust zählt Bytes, Swift
//! und Kotlin zählen UTF-16-Einheiten, und eine Position, die über die
//! Grenze wandert, trifft auf der anderen Seite mitten in ein Zeichen.

use mail_store::{search_form, search_terms};

use crate::body::{Parsed, text_from_html};
use crate::info::{Address, TextPiece};

/// So viele Zeichen Text stehen höchstens im Ausschnitt.
const SNIPPET_CHARS: usize = 160;
/// So viele Zeichen Vorlauf vor dem ersten Treffer, damit er nicht ohne
/// Zusammenhang am Zeilenanfang steht.
const LEAD_CHARS: usize = 40;

/// Gehört das Zeichen zu einem Wort? Wie der Tokenizer `unicode61`:
/// Buchstaben und Ziffern, dazu kombinierende Zeichen (ein zerlegtes „ü" ist
/// ein Wort, nicht zwei).
fn word_chars(chars: char) -> bool {
    chars.is_alphanumeric() || ('\u{0300}'..='\u{036F}').contains(&chars)
}

/// Zerlegt `text` in Stücke; Wörter, deren Suchform mit einem der
/// Suchwörter beginnt, sind hervorgehoben. Benachbarte Stücke gleicher Art
/// werden zusammengefasst.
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

/// Der Ausschnitt eines Textes um den ersten Treffer, Leerraum
/// zusammengezogen. Ohne Treffer im Text (gefunden über Betreff, Absender
/// oder Empfänger) der Anfang — wie eine Vorschau.
pub fn snippet(text: &str, words: &[String]) -> Vec<TextPiece> {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let all = pieces(&flat, words);

    // Wo steht der erste Treffer, in Zeichen gezählt?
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
    // Am Wortanfang beginnen, nicht mitten im Wort.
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

/// Die Suchwörter einer Eingabe, wie der Index sie sieht.
pub fn words(input: &str) -> Vec<String> {
    search_terms(input)
}

/// Was aus einer zerlegten Mail in den Index geht: Empfänger (An und
/// Kopie, mit Namen) und Text — bei einer reinen HTML-Mail der Text aus dem
/// HTML, sonst wäre jeder Newsletter nur über den Betreff zu finden.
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
            "nichts geht verloren"
        );
        assert!(flagged(&pieces("Mangel", &w)).is_empty(), "nur Wortanfänge");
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
            "beginnt am Wortanfang: {whole}"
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
