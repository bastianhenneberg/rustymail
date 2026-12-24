//! Selecting text in the original view.
//!
//! Blitz keeps the selection itself (anchor and focus per text block) and paints
//! it while rasterising. Added here is what Blitz does not know for ordinary
//! text: a double click selects a word, a triple click a paragraph; and beside
//! the text (between two paragraphs, in the margin) the nearest text counts.
//! Also, which vertical range a selection has changed
//! — only the tiles there are rasterised again.

use std::ops::Range;

use blitz_dom::{BaseDocument, NodeId};

/// What lies at a point of the rendering — for the mouse pointer and for
/// showing the link target on hover.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitTarget {
    pub link: Option<Link>,
    /// Selectable text.
    pub text: bool,
}

/// A link: where it leads and what it shows as text. Both together,
/// because exactly the difference between them gives away a phishing mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: String,
    pub text: String,
}

/// One step of selecting with the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionStep {
    /// Mouse button pressed. `clicks`: 1 sets the start, 2 selects the
    /// word, 3 the paragraph.
    Start { x: f32, y: f32, clicks: u8 },
    /// Mouse moved with the button held.
    Extend { x: f32, y: f32 },
    /// Clear the selection.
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

/// The text position at a point, or the nearest one if there is no text right
/// there, as in a browser. Nearest is first of all vertically: in the gap
/// between two columns the text beside it, between two paragraphs the closer one.
fn nearest_text_position(document: &BaseDocument, x: f32, y: f32) -> Option<(NodeId, usize)> {
    if let Some(found) = document.find_text_position(x, y) {
        return Some(found);
    }
    let mut nearest: Option<((f32, f32), NodeId)> = None;
    let mut open = vec![document.root_element().id];
    while let Some(id) = open.pop() {
        let Some(node) = document.get_node(id) else {
            continue;
        };
        if let Some(children) = node.layout_children.borrow().as_ref() {
            open.extend(children.iter().copied());
        }
        let size = node.final_layout().size;
        let has_text = block_text(document, id).is_some_and(|text| !text.trim().is_empty());
        if !node.flags.is_inline_root() || !has_text || size.width <= 0.0 || size.height <= 0.0 {
            continue;
        }
        let place = node.absolute_position(0.0, 0.0);
        let beyond = |at: f32, from: f32, length: f32| (from - at).max(at - from - length).max(0.0);
        let distance = (
            beyond(y, place.y, size.height),
            beyond(x, place.x, size.width),
        );
        if nearest.is_none_or(|(least, _)| distance < least) {
            nearest = Some((distance, id));
        }
    }
    let (_, id) = nearest?;
    let node = document.get_node(id)?;
    let place = node.absolute_position(0.0, 0.0);
    let layout = node.final_layout();
    // Into the content box, where the text's own coordinates begin. Just
    // inside its edges: beyond them is no line.
    let height = layout.size.height
        - layout.padding.top
        - layout.padding.bottom
        - layout.border.top
        - layout.border.bottom;
    let top = y - place.y - layout.padding.top - layout.border.top;
    let offset = node.text_offset_at_point(
        x - place.x - layout.padding.left - layout.border.left,
        top.clamp(0.0, (height - 1.0).max(0.0)),
    )?;
    Some((id, offset))
}

/// Performs a step. Returns whether anything may have changed.
pub(crate) fn step(document: &mut BaseDocument, step: SelectionStep) -> bool {
    match step {
        SelectionStep::Start { x, y, clicks } => {
            // A double click beside the text means no word.
            let found = if clicks <= 1 {
                nearest_text_position(document, x, y)
            } else {
                document.find_text_position(x, y)
            };
            let Some((block, pos)) = found else {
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
        SelectionStep::Extend { x, y } => {
            // Not Blitz's `extend_text_selection_to_point`: beside the text it
            // does nothing. As the worker drops all but the last of the
            // waiting steps, whoever let go between two paragraphs had
            // nothing selected at all (#11905).
            let Some((block, pos)) = nearest_text_position(document, x, y) else {
                return false;
            };
            document.update_selection_focus(block, pos);
            true
        }
        SelectionStep::Clear => {
            let had = document.has_text_selection();
            document.clear_text_selection();
            had
        }
    }
}

/// The selected text. Paragraphs are on lines of their own — Blitz itself
/// joins them with spaces.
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

/// The vertical range (logical points) the selection spans
/// — or nothing if there is none.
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

/// The word around a position (byte offset). A word is letters, digits
/// and `_`; if something else is there, it is that one character.
pub(crate) fn word_around(text: &str, pos: usize) -> Range<usize> {
    let mut pos = pos.min(text.len());
    while !text.is_char_boundary(pos) {
        pos -= 1;
    }
    let is_word_char = |character: char| character.is_alphanumeric() || character == '_';
    // Clicked at the end of a word (after the last letter): the
    // word before it.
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
        // After the last letter: still the word.
        assert_eq!(word("Grüße".len()), "Grüße");
        assert_eq!(word(text.find("Bär").unwrap() + 2), "Bärbel");
        assert_eq!(word(text.find("bis").unwrap()), "bis_bald");
        assert_eq!(word(text.find(',').unwrap() + 1), " ");
        assert_eq!(word(text.len()), "!");
        assert_eq!(word_around("", 0), 0..0);
        // In the middle of a multi-byte character: do not crash.
        assert_eq!(word(3), word(2));
    }
}
