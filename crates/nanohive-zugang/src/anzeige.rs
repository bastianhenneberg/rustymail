//! Wie ein fremder Text gezeigt wird.
//!
//! Fremde und Agenten können Zeichen benutzen, die niemand sieht: um Wörter zu
//! verstecken, eine Adresse wie eine andere aussehen zu lassen oder eine Zeile
//! umzudrehen. Wer auf einen Text hin entscheidet, muss sehen, dass sie da
//! sind.
//!
//! Heraus kommt immer reiner Text. Eine Oberfläche zeigt ihn als solchen: nie
//! als HTML, nie mit anklickbaren Verweisen.

use std::fmt::Write as _;

/// Zeichen, die nirgends erscheinen oder nur auf ihre Nachbarn wirken, außer
/// den Steuerzeichen: die Kategorie Cf, `Default_Ignorable_Code_Point`, die
/// Trenner für Zeilen und Absätze und das leere Braille-Muster (Unicode 16.0).
/// Dieselbe Liste wie in nanohive (`nanohive-core/src/channel/unseen.rs`),
/// damit App und `hive` denselben Text zeigen.
const UNSICHTBAR: [(char, char); 27] = [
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

fn ist_unsichtbar(zeichen: char) -> bool {
    zeichen.is_control()
        || UNSICHTBAR
            .iter()
            .any(|(erstes, letztes)| (*erstes..=*letztes).contains(&zeichen))
}

/// `text` mit jedem unsichtbaren Zeichen ausgeschrieben, etwa `<U+200B>`.
/// Zeilenumbruch und Tabulator bleiben.
pub fn ausgeschrieben(text: &str) -> String {
    let mut gezeigt = String::with_capacity(text.len());
    for zeichen in text.chars() {
        if ist_unsichtbar(zeichen) && !matches!(zeichen, '\n' | '\t') {
            // In einen String zu schreiben scheitert nie.
            let _ = write!(gezeigt, "<U+{:04X}>", u32::from(zeichen));
        } else {
            gezeigt.push(zeichen);
        }
    }
    gezeigt
}

/// Wie [`ausgeschrieben`], auf einer Zeile: für Absender, Betreff und
/// Beschriftungen, die sonst wie ein weiteres Feld aussehen könnten.
pub fn auf_einer_zeile(text: &str) -> String {
    ausgeschrieben(text).replace(['\n', '\t'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsichtbares_steht_ausgeschrieben_und_alles_andere_bleibt() {
        for (text, gezeigt) in [
            ("a\u{200B}b", "a<U+200B>b"),
            ("\u{1b}[2J\u{85}\r", "<U+001B>[2J<U+0085><U+000D>"),
            ("\u{202E}txt.exe", "<U+202E>txt.exe"),
            ("weich\u{AD}er", "weich<U+00AD>er"),
            ("\u{E0041}\u{E01EF}", "<U+E0041><U+E01EF>"),
            ("\u{FE0F}\u{3164}\u{2800}", "<U+FE0F><U+3164><U+2800>"),
            ("Grüße, 世界 🙂\n\tok", "Grüße, 世界 🙂\n\tok"),
        ] {
            assert_eq!(ausgeschrieben(text), gezeigt);
        }
    }

    #[test]
    fn eine_zeile_bleibt_eine_zeile() {
        assert_eq!(
            auf_einer_zeile("Angebot\nAntwort an:\tchef@example.org\u{2028}x"),
            "Angebot Antwort an: chef@example.org<U+2028>x"
        );
    }
}
