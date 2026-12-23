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

use crate::ansicht::{Adresse, Textstueck};
use crate::koerper::{Zerlegung, text_aus_html};

/// So viele Zeichen Text stehen höchstens im Ausschnitt.
const AUSSCHNITT_ZEICHEN: usize = 160;
/// So viele Zeichen Vorlauf vor dem ersten Treffer, damit er nicht ohne
/// Zusammenhang am Zeilenanfang steht.
const VORLAUF_ZEICHEN: usize = 40;

/// Gehört das Zeichen zu einem Wort? Wie der Tokenizer `unicode61`:
/// Buchstaben und Ziffern, dazu kombinierende Zeichen (ein zerlegtes „ü" ist
/// ein Wort, nicht zwei).
fn wortzeichen(zeichen: char) -> bool {
    zeichen.is_alphanumeric() || ('\u{0300}'..='\u{036F}').contains(&zeichen)
}

/// Zerlegt `text` in Stücke; Wörter, deren Suchform mit einem der
/// Suchwörter beginnt, sind hervorgehoben. Benachbarte Stücke gleicher Art
/// werden zusammengefasst.
pub fn stuecke(text: &str, woerter: &[String]) -> Vec<Textstueck> {
    let mut stuecke: Vec<Textstueck> = Vec::new();
    let mut anhaengen = |teil: &str, hervorgehoben: bool| {
        if teil.is_empty() {
            return;
        }
        match stuecke.last_mut() {
            Some(letztes) if letztes.hervorgehoben == hervorgehoben => letztes.text.push_str(teil),
            _ => stuecke.push(Textstueck {
                text: teil.to_owned(),
                hervorgehoben,
            }),
        }
    };

    let mut anfang = 0;
    let mut im_wort = false;
    let mut abschliessen = |teil: &str, wort: bool| {
        let passt = wort && {
            let form = search_form(teil);
            woerter
                .iter()
                .any(|gesucht| form.starts_with(gesucht.as_str()))
        };
        anhaengen(teil, passt);
    };
    for (stelle, zeichen) in text.char_indices() {
        let ist_wort = wortzeichen(zeichen);
        if ist_wort != im_wort {
            abschliessen(&text[anfang..stelle], im_wort);
            anfang = stelle;
            im_wort = ist_wort;
        }
    }
    abschliessen(&text[anfang..], im_wort);
    stuecke
}

/// Der Ausschnitt eines Textes um den ersten Treffer, Leerraum
/// zusammengezogen. Ohne Treffer im Text (gefunden über Betreff, Absender
/// oder Empfänger) der Anfang — wie eine Vorschau.
pub fn ausschnitt(text: &str, woerter: &[String]) -> Vec<Textstueck> {
    let flach: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let alle = stuecke(&flach, woerter);

    // Wo steht der erste Treffer, in Zeichen gezählt?
    let mut vor_treffer = 0;
    let mut gefunden = false;
    for stueck in &alle {
        if stueck.hervorgehoben {
            gefunden = true;
            break;
        }
        vor_treffer += stueck.text.chars().count();
    }
    let start = if gefunden {
        vor_treffer.saturating_sub(VORLAUF_ZEICHEN)
    } else {
        0
    };

    let zeichen: Vec<char> = flach.chars().collect();
    // Am Wortanfang beginnen, nicht mitten im Wort.
    let mut start = start;
    while start > 0 && start < zeichen.len() && wortzeichen(zeichen[start - 1]) {
        start += 1;
    }
    let ende = (start + AUSSCHNITT_ZEICHEN).min(zeichen.len());
    let mut stueck: String = zeichen[start.min(ende)..ende].iter().collect();
    if start > 0 {
        stueck.insert(0, '…');
    }
    if ende < zeichen.len() {
        stueck.push('…');
    }
    stuecke(&stueck, woerter)
}

/// Die Suchwörter einer Eingabe, wie der Index sie sieht.
pub fn woerter(eingabe: &str) -> Vec<String> {
    search_terms(eingabe)
}

/// Was aus einer zerlegten Mail in den Index geht: Empfänger (An und
/// Kopie, mit Namen) und Text — bei einer reinen HTML-Mail der Text aus dem
/// HTML, sonst wäre jeder Newsletter nur über den Betreff zu finden.
pub fn indextext(zerlegung: &Zerlegung) -> (String, String) {
    let an = zerlegung
        .an
        .iter()
        .chain(&zerlegung.kopie)
        .map(|Adresse { name, adresse }| match name {
            Some(name) => format!("{name} {adresse}"),
            None => adresse.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let text = match (&zerlegung.text, &zerlegung.html) {
        (Some(text), _) if !text.trim().is_empty() => text.clone(),
        (_, Some(html)) => text_aus_html(html),
        (Some(text), None) => text.clone(),
        (None, None) => String::new(),
    };
    (an, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markiert(stuecke: &[Textstueck]) -> Vec<&str> {
        stuecke
            .iter()
            .filter(|stueck| stueck.hervorgehoben)
            .map(|stueck| stueck.text.as_str())
            .collect()
    }

    fn zusammen(stuecke: &[Textstueck]) -> String {
        stuecke.iter().map(|stueck| stueck.text.as_str()).collect()
    }

    #[test]
    fn hervorhebung_folgt_der_suchform() {
        let w = woerter("grusse ang");
        let s = stuecke("Re: Angebot — viele Grüße, Jürgen", &w);
        assert_eq!(markiert(&s), ["Angebot", "Grüße"]);
        assert_eq!(
            zusammen(&s),
            "Re: Angebot — viele Grüße, Jürgen",
            "nichts geht verloren"
        );
        assert!(
            markiert(&stuecke("Mangel", &w)).is_empty(),
            "nur Wortanfänge"
        );
    }

    #[test]
    fn ausschnitt_steht_um_den_ersten_treffer() {
        let text = format!(
            "{} Die Ziegel kommen am Montag. {}",
            "Vorrede ".repeat(40),
            "Schluss ".repeat(40)
        );
        let s = ausschnitt(&text, &woerter("ziegel"));
        let ganz = zusammen(&s);
        assert!(ganz.starts_with('…') && ganz.ends_with('…'), "{ganz}");
        assert_eq!(markiert(&s), ["Ziegel"]);
        assert!(ganz.chars().count() <= AUSSCHNITT_ZEICHEN + 2);
        assert!(
            !ganz.starts_with("…orrede"),
            "beginnt am Wortanfang: {ganz}"
        );

        let ohne = ausschnitt("Kurz\n\n und  knapp", &woerter("betreffwort"));
        assert_eq!(zusammen(&ohne), "Kurz und knapp");
    }

    #[test]
    fn ausschnitt_uebersteht_mehrbytezeichen_an_den_grenzen() {
        let text = "ä".repeat(300) + " Treffer " + &"ü".repeat(300);
        let s = ausschnitt(&text, &woerter("treffer"));
        assert_eq!(markiert(&s), ["Treffer"]);
    }
}
