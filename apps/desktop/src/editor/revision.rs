//! The editor's side of proofreading and rephrasing: which text goes out,
//! and how an answer is put in. What counts as own text and how formatting
//! survives is decided in `mail_core::compose_document` (`revision.rs`).

use gpui_kit::*;
use mail_core::compose_document::{
    Position, RevisionLine, RevisionPlan, apply_revision, end, gaps, own_text_end, plan_revision,
    revision_lines,
};
use mail_core::{ComposeBlock, ComposeDocument};

use super::surface::Decoration;
use super::{ComposeField, Group};

/// A piece of own text on its way to the assistant, and the blocks as they
/// were then.
#[derive(Clone)]
pub(crate) struct Revision {
    lines: Vec<RevisionLine>,
    first_block: usize,
    blocks: Vec<ComposeBlock>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NothingToRevise {
    /// Nothing written yet.
    NoText,
    /// Only quote or signature is selected.
    NotOwn,
}

impl Revision {
    /// The selection, or without one the whole own text.
    fn new(
        document: &ComposeDocument,
        selection: Option<(Position, Position)>,
    ) -> Result<Self, NothingToRevise> {
        let (from, until) = selection.unwrap_or((Position::default(), end(document)));
        let lines = revision_lines(document, from, until);
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return Err(match selection {
                Some(_) => NothingToRevise::NotOwn,
                None => NothingToRevise::NoText,
            });
        };
        let (first_block, last_block) = (first.from.block, last.from.block);
        Ok(Self {
            first_block,
            blocks: document.blocks[first_block..=last_block].to_vec(),
            lines,
        })
    }

    /// What goes out, one line per line.
    pub(crate) fn text(&self) -> String {
        self.lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether the text still stands where it stood.
    fn unchanged_in(&self, document: &ComposeDocument) -> bool {
        document
            .blocks
            .get(self.first_block..self.first_block + self.blocks.len())
            == Some(&self.blocks[..])
    }

    /// What adopting `new` would do; `None` if the text has changed since or
    /// the answer does not fit.
    pub(crate) fn plan(&self, document: &ComposeDocument, new: &str) -> Option<RevisionPlan> {
        if !self.unchanged_in(document) {
            return None;
        }
        let new: Vec<String> = new.split('\n').map(str::to_owned).collect();
        plan_revision(document, &self.lines, &new)
    }
}

impl ComposeField {
    pub(crate) fn set_assistant_slots(
        &mut self,
        buttons: AnyView,
        panel: AnyView,
        cx: &mut Context<Self>,
    ) {
        self.toolbar_slot = Some(buttons);
        self.panel_slot = Some(panel);
        cx.notify();
    }

    pub(crate) fn revision(&self) -> Result<Revision, NothingToRevise> {
        let selection = self.has_selection().then(|| self.ordered());
        Revision::new(&self.document, selection)
    }

    /// Puts the answer in, as one step for "Zurück". `false` if the text has
    /// changed since: then nothing happens.
    pub(crate) fn adopt_revision(
        &mut self,
        revision: &Revision,
        new: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(plan) = revision.plan(&self.document, new) else {
            return false;
        };
        self.change(Group::Other, cx, |document, _, until| {
            apply_revision(document, &plan).unwrap_or(until)
        });
        true
    }

    /// Puts a suggested reply at the top, above signature and quote, as an
    /// ordinary change: it is saved with the draft and can be undone. Nothing
    /// is selected afterwards, not even a gap: "Rechtschreibung" would then
    /// check only that.
    pub(crate) fn insert_suggestion(&mut self, text: &str, cx: &mut Context<Self>) {
        self.anchor = Position::default();
        self.header = Position::default();
        self.insert_document(ComposeDocument::from_plain_text(text), Vec::new(), cx);
        let start = Position::default();
        self.set_selection(start, start, cx);
    }

    /// The gaps in the own text, `[Datum]`.
    fn gaps(&self) -> Vec<(Position, Position)> {
        self.document.blocks[..own_text_end(&self.document)]
            .iter()
            .enumerate()
            .filter(|(_, block)| !block.is_preserved())
            .flat_map(|(index, block)| {
                gaps(&block.text())
                    .into_iter()
                    .map(move |range| {
                        (
                            Position::new(index, range.start),
                            Position::new(index, range.end),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The gaps as text, for the label above a suggestion.
    pub(crate) fn gap_names(&self) -> Vec<String> {
        self.gaps()
            .into_iter()
            .map(|(from, until)| {
                self.document.blocks[from.block].text()[from.byte..until.byte].to_owned()
            })
            .collect()
    }

    /// Highlights the gaps, below a selection. Only in the compose form: a
    /// signature in the settings has no gaps.
    pub(super) fn mark_gaps(&self, color: Hsla, decoration: &mut Decoration) {
        if self.panel_slot.is_none() {
            return;
        }
        for (from, until) in self.gaps() {
            decoration
                .entry(from.block as u64)
                .or_default()
                .insert(0, (from.byte..until.byte, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use mail_core::compose_document::quote_document;

    use super::*;

    fn reply(own: &str) -> ComposeDocument {
        let mut document = quote_document(
            true,
            Some("-- \nFirma".into()),
            "Am 23.12.2026 schrieb Eva:".into(),
            ComposeDocument::from_plain_text("Zitat"),
        );
        document
            .blocks
            .splice(0..1, ComposeDocument::from_plain_text(own).blocks);
        document
    }

    #[test]
    fn without_a_selection_the_own_text_goes_out() {
        let document = reply("hallo\n\nvielen dank");
        let revision = Revision::new(&document, None).ok().expect("own text");
        assert_eq!(revision.text(), "hallo\nvielen dank");
        assert_eq!(
            Revision::new(&reply(""), None).err(),
            Some(NothingToRevise::NoText)
        );
    }

    #[test]
    fn a_selection_in_the_quote_does_not_go_out() {
        let document = reply("hallo");
        let last = document.blocks.len() - 1;
        let quote = (Position::new(last, 0), end(&document));
        assert_eq!(
            Revision::new(&document, Some(quote)).err(),
            Some(NothingToRevise::NotOwn)
        );
        // Everything selected is still only the own text.
        let all = (Position::default(), end(&document));
        let revision = Revision::new(&document, Some(all)).ok().expect("own text");
        assert_eq!(revision.text(), "hallo");
    }

    /// Whoever types on while the assistant works loses nothing.
    #[test]
    fn a_text_changed_since_is_left_alone() {
        let mut document = reply("hallo\nvielen dank");
        let revision = Revision::new(&document, None).ok().expect("own text");
        let new = "Hallo\nvielen Dank";
        assert!(revision.plan(&document, new).is_some());
        document.blocks[1] = ComposeDocument::from_plain_text("vielen herzlichen dank")
            .blocks
            .remove(0);
        assert!(revision.plan(&document, new).is_none());
    }
}
