//! Text markieren in der Originalansicht.
//!
//! Blitz führt die Auswahl selbst (Anker und Fokus je Textblock) und zeichnet
//! sie beim Rastern mit. Hier kommt dazu, was Blitz für gewöhnlichen Text
//! nicht kennt: Doppelklick markiert ein Wort, Dreifachklick einen Absatz.
//! Ausserdem, welcher senkrechte Bereich sich durch eine Auswahl geändert hat
//! — nur die Kacheln dort werden neu gerastert.

use std::ops::Range;

use blitz_dom::{BaseDocument, NodeId};

/// Was an einer Stelle der Darstellung liegt — für den Mauszeiger und die
/// Anzeige des Linkziels beim Überfahren.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ort {
    pub verweis: Option<Verweis>,
    /// Markierbarer Text.
    pub text: bool,
}

/// Ein Verweis: wohin er führt und was er als Text zeigt. Beides zusammen,
/// weil genau der Unterschied zwischen beiden eine Phishing-Mail verrät.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verweis {
    pub ziel: String,
    pub text: String,
}

/// Ein Schritt des Markierens mit der Maus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Auswahlschritt {
    /// Maustaste gedrückt. `klicks`: 1 setzt den Anfang, 2 markiert das
    /// Wort, 3 den Absatz.
    Beginnen { x: f32, y: f32, klicks: u8 },
    /// Maus mit gedrückter Taste bewegt.
    Erweitern { x: f32, y: f32 },
    /// Auswahl aufheben.
    Loeschen,
}

pub(crate) fn ort(dokument: &BaseDocument, x: f32, y: f32) -> Ort {
    Ort {
        verweis: verweis_bei(dokument, x, y),
        text: dokument.find_text_position(x, y).is_some(),
    }
}

pub(crate) fn verweis_bei(dokument: &BaseDocument, x: f32, y: f32) -> Option<Verweis> {
    let treffer = dokument.hit(x, y)?;
    let mut knoten = dokument.get_node(treffer.node_id);
    while let Some(aktuell) = knoten {
        if let Some(element) = aktuell.element_data()
            && &*element.name.local == "a"
            && let Some(ziel) = element.attr(blitz_dom::local_name!("href"))
        {
            let ziel = ziel.trim();
            if !ziel.is_empty() && !ziel.starts_with('#') {
                return Some(Verweis {
                    ziel: ziel.to_owned(),
                    text: aktuell
                        .text_content()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                });
            }
        }
        knoten = aktuell.parent.and_then(|id| dokument.get_node(id));
    }
    None
}

/// Führt einen Schritt aus. Gibt zurück, ob sich etwas geändert haben kann.
pub(crate) fn schritt(dokument: &mut BaseDocument, schritt: Auswahlschritt) -> bool {
    match schritt {
        Auswahlschritt::Beginnen { x, y, klicks } => {
            let Some((block, stelle)) = dokument.find_text_position(x, y) else {
                let hatte = dokument.has_text_selection();
                dokument.clear_text_selection();
                return hatte;
            };
            let bereich = match klicks {
                0 | 1 => stelle..stelle,
                2 => blocktext(dokument, block)
                    .map(|text| wort_um(text, stelle))
                    .unwrap_or(stelle..stelle),
                _ => 0..blocktext(dokument, block).map_or(stelle, str::len),
            };
            dokument.set_text_selection(block, bereich.start, block, bereich.end);
            true
        }
        Auswahlschritt::Erweitern { x, y } => dokument.extend_text_selection_to_point(x, y),
        Auswahlschritt::Loeschen => {
            let hatte = dokument.has_text_selection();
            dokument.clear_text_selection();
            hatte
        }
    }
}

/// Der markierte Text. Absätze stehen auf eigenen Zeilen — Blitz selbst
/// hängt sie mit Leerzeichen aneinander.
pub(crate) fn text(dokument: &BaseDocument) -> Option<String> {
    let mut ergebnis: Vec<String> = Vec::new();
    for (block, anfang, ende) in dokument.get_text_selection_ranges() {
        let Some(layout) = dokument
            .get_node(block)
            .and_then(|knoten| knoten.element_data())
            .and_then(|element| element.inline_layout_data.as_ref())
        else {
            continue;
        };
        let Some(stueck) = layout.text.get(anfang..ende) else {
            continue;
        };
        let stueck: String = stueck
            .char_indices()
            .filter(|(stelle, _)| !layout.is_inline_box_char(anfang + stelle))
            .map(|(_, zeichen)| zeichen)
            .collect();
        if !stueck.trim().is_empty() {
            ergebnis.push(stueck);
        }
    }
    (!ergebnis.is_empty()).then(|| ergebnis.join("\n"))
}

/// Der senkrechte Bereich (logische Punkte), über den sich die Auswahl
/// erstreckt — oder nichts, wenn keine besteht.
pub(crate) fn bereich(dokument: &BaseDocument) -> Option<(f32, f32)> {
    let mut oben = f32::INFINITY;
    let mut unten = f32::NEG_INFINITY;
    for (block, _, _) in dokument.get_text_selection_ranges() {
        let Some(knoten) = dokument.get_node(block) else {
            continue;
        };
        let lage = knoten.absolute_position(0.0, 0.0);
        oben = oben.min(lage.y);
        unten = unten.max(lage.y + knoten.final_layout().size.height);
    }
    (oben <= unten).then_some((oben, unten))
}

fn blocktext(dokument: &BaseDocument, block: NodeId) -> Option<&str> {
    dokument
        .get_node(block)?
        .element_data()?
        .inline_layout_data
        .as_ref()
        .map(|layout| layout.text.as_str())
}

/// Das Wort um eine Stelle (Byte-Versatz). Ein Wort sind Buchstaben, Ziffern
/// und `_`; steht dort etwas anderes, ist es dieses eine Zeichen.
pub(crate) fn wort_um(text: &str, stelle: usize) -> Range<usize> {
    let mut stelle = stelle.min(text.len());
    while !text.is_char_boundary(stelle) {
        stelle -= 1;
    }
    let ist_wort = |zeichen: char| zeichen.is_alphanumeric() || zeichen == '_';
    // Am Ende eines Wortes geklickt (hinter dem letzten Buchstaben): das
    // Wort davor.
    let davor = text[..stelle].chars().next_back();
    let dort = text[stelle..].chars().next();
    let in_wort = dort.is_some_and(ist_wort) || davor.is_some_and(ist_wort);
    if !in_wort {
        return match dort {
            Some(zeichen) => stelle..stelle + zeichen.len_utf8(),
            None => match davor {
                Some(zeichen) => stelle - zeichen.len_utf8()..stelle,
                None => stelle..stelle,
            },
        };
    }
    let anfang = text[..stelle]
        .char_indices()
        .rev()
        .take_while(|(_, zeichen)| ist_wort(*zeichen))
        .last()
        .map_or(stelle, |(stelle, _)| stelle);
    let ende = text[stelle..]
        .char_indices()
        .find(|(_, zeichen)| !ist_wort(*zeichen))
        .map_or(text.len(), |(versatz, _)| stelle + versatz);
    anfang..ende
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wort_um_findet_das_wort() {
        let text = "Grüße an Bärbel, bis_bald!";
        let wort = |stelle| &text[wort_um(text, stelle)];
        assert_eq!(wort(0), "Grüße");
        assert_eq!(wort(3), "Grüße");
        // Hinter dem letzten Buchstaben: noch das Wort.
        assert_eq!(wort("Grüße".len()), "Grüße");
        assert_eq!(wort(text.find("Bär").unwrap() + 2), "Bärbel");
        assert_eq!(wort(text.find("bis").unwrap()), "bis_bald");
        assert_eq!(wort(text.find(',').unwrap() + 1), " ");
        assert_eq!(wort(text.len()), "!");
        assert_eq!(wort_um("", 0), 0..0);
        // Mitten in einem Mehrbyte-Zeichen: nicht abstürzen.
        assert_eq!(wort(3), wort(2));
    }
}
