//! For Android and iOS: which text a revision sends, how it is put back, and
//! where the gaps are. Their editors have positions of their own, so these
//! three take and return whole documents; the rules are those of
//! `revision.rs`, which the desktop calls directly.

use super::{
    ComposeDocument, Position, apply_revision, end, gaps, own_text_end, plan_revision,
    revision_lines,
};

/// A selection in the document. Offsets count UTF-16 units in the text of
/// the block, as Kotlin and Swift (`NSString`) do; an image is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DocumentRange {
    pub from_block: u32,
    pub from: u32,
    pub until_block: u32,
    pub until: u32,
}

/// What there is to proofread or rephrase.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum OwnText {
    /// This goes out, one line per line.
    Found { text: String },
    /// Nothing written yet.
    Nothing,
    /// Only quote or signature is selected.
    NotOwn,
}

/// The document with the new text in it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RevisedDocument {
    pub document: ComposeDocument,
    /// In how many places formatting is lost.
    pub lost: u32,
}

/// A gap, `[Datum]`: where it stands (UTF-16, as in [`DocumentRange`]) and
/// how it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DocumentGap {
    pub block: u32,
    pub from: u32,
    pub until: u32,
    pub text: String,
}

fn utf16(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// The byte at a UTF-16 offset; beyond the end, the end.
fn byte_at(text: &str, offset: u32) -> usize {
    let mut units = 0;
    for (byte, char) in text.char_indices() {
        if units >= offset {
            return byte;
        }
        units += char.len_utf16() as u32;
    }
    text.len()
}

fn position(document: &ComposeDocument, block: u32, offset: u32) -> Position {
    match document.blocks.get(block as usize) {
        Some(found) => Position::new(block as usize, byte_at(&found.text(), offset)),
        None => end(document),
    }
}

fn bounds(document: &ComposeDocument, selection: Option<DocumentRange>) -> (Position, Position) {
    match selection {
        Some(range) => (
            position(document, range.from_block, range.from),
            position(document, range.until_block, range.until),
        ),
        None => (Position::default(), end(document)),
    }
}

/// The own text in the selection, or without one the whole own text.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn own_text(document: ComposeDocument, selection: Option<DocumentRange>) -> OwnText {
    let (from, until) = bounds(&document, selection);
    let lines = revision_lines(&document, from, until);
    if lines.is_empty() {
        return match selection {
            Some(_) => OwnText::NotOwn,
            None => OwnText::Nothing,
        };
    }
    let lines: Vec<String> = lines.into_iter().map(|line| line.text).collect();
    OwnText::Found {
        text: lines.join("\n"),
    }
}

/// Puts `new` where `old` (from [`own_text`] with the same selection) stands,
/// keeping the formatting. `None` if the text has changed since or the answer
/// does not fit: then nothing may be changed.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn revise_document(
    document: ComposeDocument,
    selection: Option<DocumentRange>,
    old: String,
    new: String,
) -> Option<RevisedDocument> {
    let mut document = document;
    let (from, until) = bounds(&document, selection);
    let lines = revision_lines(&document, from, until);
    if !lines
        .iter()
        .map(|line| line.text.as_str())
        .eq(old.split('\n'))
    {
        return None;
    }
    let new: Vec<String> = new.split('\n').map(str::to_owned).collect();
    let plan = plan_revision(&document, &lines, &new)?;
    apply_revision(&mut document, &plan);
    Some(RevisedDocument {
        document,
        lost: plan.lost as u32,
    })
}

/// The gaps in the own text, in reading order.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn document_gaps(document: ComposeDocument) -> Vec<DocumentGap> {
    let mut found = Vec::new();
    for (index, block) in document.blocks[..own_text_end(&document)]
        .iter()
        .enumerate()
    {
        if block.is_preserved() {
            continue;
        }
        let text = block.text();
        for range in gaps(&text) {
            found.push(DocumentGap {
                block: index as u32,
                from: utf16(&text[..range.start]),
                until: utf16(&text[..range.end]),
                text: text[range].to_owned(),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::{Run, quote_document};
    use super::*;

    /// "Grüße 👋" is 8 UTF-16 units and 12 bytes: offsets are not bytes.
    fn reply() -> ComposeDocument {
        let mut document = quote_document(
            true,
            Some("-- \nFirma [Ort]".into()),
            "Am 23.12.2026 schrieb Eva:".into(),
            ComposeDocument::from_plain_text("Zitat [Datum]"),
        );
        let mut own = ComposeDocument::from_plain_text("Grüße 👋 biss [Datum]\nvielen dank");
        own.blocks[1].runs = vec![Run {
            bold: true,
            ..Run::text("vielen dank")
        }];
        document.blocks.splice(0..1, own.blocks);
        document
    }

    fn range(from: (u32, u32), until: (u32, u32)) -> Option<DocumentRange> {
        Some(DocumentRange {
            from_block: from.0,
            from: from.1,
            until_block: until.0,
            until: until.1,
        })
    }

    #[test]
    fn only_own_text_goes_out_by_utf16_offsets() {
        let found = |text: &str| OwnText::Found { text: text.into() };
        assert_eq!(
            own_text(reply(), None),
            found("Grüße 👋 biss [Datum]\nvielen dank")
        );
        assert_eq!(own_text(reply(), range((0, 9), (0, 13))), found("biss"));
        let last = reply().blocks.len() as u32 - 1;
        assert_eq!(
            own_text(reply(), range((last, 0), (last, 5))),
            OwnText::NotOwn
        );
        assert_eq!(
            own_text(ComposeDocument::from_plain_text(""), None),
            OwnText::Nothing
        );
    }

    #[test]
    fn the_new_text_goes_where_the_old_stood_or_nowhere() {
        let selection = range((0, 9), (1, 11));
        let old = "biss [Datum]\nvielen dank".to_owned();
        let new = "bis [Datum]\nvielen Dank".to_owned();
        assert_eq!(
            own_text(reply(), selection),
            OwnText::Found { text: old.clone() }
        );
        let revised = revise_document(reply(), selection, old.clone(), new.clone()).expect("fits");
        assert_eq!(revised.lost, 0);
        assert_eq!(revised.document.blocks[0].text(), "Grüße 👋 bis [Datum]");
        assert_eq!(revised.document.blocks[1].text(), "vielen Dank");
        assert!(revised.document.blocks[1].runs.iter().all(|run| run.bold));
        assert_eq!(revised.document.blocks[2..], reply().blocks[2..]);

        let mut changed = reply();
        changed.blocks[1] = ComposeDocument::from_plain_text("tausend dank")
            .blocks
            .remove(0);
        assert_eq!(revise_document(changed, selection, old.clone(), new), None);
        // One line too few does not fit.
        assert_eq!(revise_document(reply(), selection, old, "bis".into()), None);
    }

    #[test]
    fn gaps_stand_in_the_own_text_only() {
        assert_eq!(
            document_gaps(reply()),
            [DocumentGap {
                block: 0,
                from: 14,
                until: 21,
                text: "[Datum]".into(),
            }]
        );
    }
}
