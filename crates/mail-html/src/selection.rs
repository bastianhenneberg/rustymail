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
pub struct HitTarget {
    pub link: Option<Link>,
    /// Markierbarer Text.
    pub text: bool,
}

/// Ein Verweis: wohin er führt und was er als Text zeigt. Beides zusammen,
/// weil genau der Unterschied zwischen beiden eine Phishing-Mail verrät.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: String,
    pub text: String,
}

/// Ein Schritt des Markierens mit der Maus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionStep {
    /// Maustaste gedrückt. `klicks`: 1 setzt den Anfang, 2 markiert das
    /// Wort, 3 den Absatz.
    Start { x: f32, y: f32, clicks: u8 },
    /// Maus mit gedrückter Taste bewegt.
    Extend { x: f32, y: f32 },
    /// Auswahl aufheben.
    Clear,
}

pub(crate) fn hit_target(document: &BaseDocument, x: f32, y: f32) -> HitTarget {
    HitTarget {
        link: link_at(document, x, y),
        text: document.find_text_position(x, y).is_some(),
    }
}

pub(crate) fn link_at(document: &BaseDocument, x: f32, y: f32) -> Option<Link> {
    let hit = document.hit(x, y)?;
    let mut node = document.get_node(hit.node_id);
    while let Some(current) = node {
        if let Some(element) = current.element_data()
            && &*element.name.local == "a"
            && let Some(target) = element.attr(blitz_dom::local_name!("href"))
        {
            let target = target.trim();
            if !target.is_empty() && !target.starts_with('#') {
                return Some(Link {
                    target: target.to_owned(),
                    text: current
                        .text_content()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                });
            }
        }
        node = current.parent.and_then(|id| document.get_node(id));
    }
    None
}

/// Führt einen Schritt aus. Gibt zurück, ob sich etwas geändert haben kann.
pub(crate) fn step(document: &mut BaseDocument, step: SelectionStep) -> bool {
    match step {
        SelectionStep::Start { x, y, clicks } => {
            let Some((block, pos)) = document.find_text_position(x, y) else {
                let had = document.has_text_selection();
                document.clear_text_selection();
                return had;
            };
            let extent = match clicks {
                0 | 1 => pos..pos,
                2 => block_text(document, block)
                    .map(|text| word_around(text, pos))
                    .unwrap_or(pos..pos),
                _ => 0..block_text(document, block).map_or(pos, str::len),
            };
            document.set_text_selection(block, extent.start, block, extent.end);
            true
        }
        SelectionStep::Extend { x, y } => document.extend_text_selection_to_point(x, y),
        SelectionStep::Clear => {
            let had = document.has_text_selection();
            document.clear_text_selection();
            had
        }
    }
}

/// Der markierte Text. Absätze stehen auf eigenen Zeilen — Blitz selbst
/// hängt sie mit Leerzeichen aneinander.
pub(crate) fn text(document: &BaseDocument) -> Option<String> {
    let mut result: Vec<String> = Vec::new();
    for (block, start, end) in document.get_text_selection_ranges() {
        let Some(layout) = document
            .get_node(block)
            .and_then(|node| node.element_data())
            .and_then(|element| element.inline_layout_data.as_ref())
        else {
            continue;
        };
        let Some(piece) = layout.text.get(start..end) else {
            continue;
        };
        let piece: String = piece
            .char_indices()
            .filter(|(pos, _)| !layout.is_inline_box_char(start + pos))
            .map(|(_, character)| character)
            .collect();
        if !piece.trim().is_empty() {
            result.push(piece);
        }
    }
    (!result.is_empty()).then(|| result.join("\n"))
}

/// Der senkrechte Bereich (logische Punkte), über den sich die Auswahl
/// erstreckt — oder nichts, wenn keine besteht.
pub(crate) fn extent(document: &BaseDocument) -> Option<(f32, f32)> {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for (block, _, _) in document.get_text_selection_ranges() {
        let Some(node) = document.get_node(block) else {
            continue;
        };
        let position = node.absolute_position(0.0, 0.0);
        top = top.min(position.y);
        bottom = bottom.max(position.y + node.final_layout().size.height);
    }
    (top <= bottom).then_some((top, bottom))
}

fn block_text(document: &BaseDocument, block: NodeId) -> Option<&str> {
    document
        .get_node(block)?
        .element_data()?
        .inline_layout_data
        .as_ref()
        .map(|layout| layout.text.as_str())
}

/// Das Wort um eine Stelle (Byte-Versatz). Ein Wort sind Buchstaben, Ziffern
/// und `_`; steht dort etwas anderes, ist es dieses eine Zeichen.
pub(crate) fn word_around(text: &str, pos: usize) -> Range<usize> {
    let mut pos = pos.min(text.len());
    while !text.is_char_boundary(pos) {
        pos -= 1;
    }
    let is_word_char = |character: char| character.is_alphanumeric() || character == '_';
    // Am Ende eines Wortes geklickt (hinter dem letzten Buchstaben): das
    // Wort davor.
    let before = text[..pos].chars().next_back();
    let at = text[pos..].chars().next();
    let in_word = at.is_some_and(is_word_char) || before.is_some_and(is_word_char);
    if !in_word {
        return match at {
            Some(character) => pos..pos + character.len_utf8(),
            None => match before {
                Some(character) => pos - character.len_utf8()..pos,
                None => pos..pos,
            },
        };
    }
    let start = text[..pos]
        .char_indices()
        .rev()
        .take_while(|(_, character)| is_word_char(*character))
        .last()
        .map_or(pos, |(pos, _)| pos);
    let end = text[pos..]
        .char_indices()
        .find(|(_, character)| !is_word_char(*character))
        .map_or(text.len(), |(offset, _)| pos + offset);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_around_finds_the_word() {
        let text = "Grüße an Bärbel, bis_bald!";
        let word = |pos| &text[word_around(text, pos)];
        assert_eq!(word(0), "Grüße");
        assert_eq!(word(3), "Grüße");
        // Hinter dem letzten Buchstaben: noch das Wort.
        assert_eq!(word("Grüße".len()), "Grüße");
        assert_eq!(word(text.find("Bär").unwrap() + 2), "Bärbel");
        assert_eq!(word(text.find("bis").unwrap()), "bis_bald");
        assert_eq!(word(text.find(',').unwrap() + 1), " ");
        assert_eq!(word(text.len()), "!");
        assert_eq!(word_around("", 0), 0..0);
        // Mitten in einem Mehrbyte-Zeichen: nicht abstürzen.
        assert_eq!(word(3), word(2));
    }
}
