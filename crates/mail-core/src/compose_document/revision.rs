//! Putting a proofread or rephrased text back into the document, without
//! losing its formatting.
//!
//! The assistant works on plain lines and returns exactly as many. Each line
//! belongs to one place in one block, so lists, headings and alignment are
//! never touched. Inside a line old and new are compared word by word and
//! only what differs is replaced: every word that stays keeps its bold, its
//! colour and its link. What replaces a passage takes on the style the whole
//! passage had; if only part of it was styled, that part of the formatting
//! is lost, and [`plan_revision`] says so **before** anything is adopted.

use std::ops::Range;

use super::{ComposeBlock, ComposeDocument, IMAGE_CHAR, Position, TextStyle, length, replace};

/// One line of the own text: where it stands and what goes out for it.
/// Images in it are markers (`[[1]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionLine {
    pub from: Position,
    pub until: Position,
    pub text: String,
    /// The markers in `text` that stand for its images, in order.
    markers: Vec<String>,
}

/// Where the human's own text ends: at the quote, or before that at a
/// plain-text signature ("-- "). Also in "Nur Text", where a quote is only
/// lines with ">".
pub fn own_text_end(document: &ComposeDocument) -> usize {
    // For the rule in `quote_start` a line with ">" counts as quoted.
    let marked = ComposeDocument {
        blocks: document
            .blocks
            .iter()
            .map(|block| {
                let mut block = block.clone();
                if is_quoted(&block) {
                    block.quote = block.quote.max(1);
                }
                block
            })
            .collect(),
    };
    let quote = marked.quote_start().min(document.blocks.len());
    document.blocks[..quote]
        .iter()
        .position(|block| block.text().trim_end() == "--")
        .unwrap_or(quote)
}

fn is_quoted(block: &ComposeBlock) -> bool {
    block.quote > 0 || block.text().starts_with('>')
}

/// The lines between two positions that may be revised: own text only.
/// Quoted, preserved and blank lines and those with nothing but images are
/// left out; they never go out and never change.
pub fn revision_lines(
    document: &ComposeDocument,
    from: Position,
    until: Position,
) -> Vec<RevisionLine> {
    let (from, until) = if from <= until {
        (from, until)
    } else {
        (until, from)
    };
    let mut lines = Vec::new();
    // A marker the human typed must not stand for an image.
    let typed: String = document.blocks.iter().map(ComposeBlock::text).collect();
    let mut number = 0;
    for (index, block) in document.blocks[..own_text_end(document)].iter().enumerate() {
        if index < from.block || index > until.block || block.is_preserved() || is_quoted(block) {
            continue;
        }
        let text = block.text();
        let start = if index == from.block { from.byte } else { 0 };
        let end = if index == until.block {
            until.byte.min(length(block))
        } else {
            length(block)
        };
        let Some(selected) = text.get(start..end) else {
            continue;
        };
        let mut at = start;
        for row in selected.split('\n') {
            let row_start = at;
            at += row.len() + 1;
            if row.trim().trim_matches(IMAGE_CHAR).trim().is_empty() {
                continue;
            }
            let mut sent = String::with_capacity(row.len());
            let mut markers = Vec::new();
            for char in row.chars() {
                if char == IMAGE_CHAR {
                    number += 1;
                    while typed.contains(&marker(number)) {
                        number += 1;
                    }
                    sent.push_str(&marker(number));
                    markers.push(marker(number));
                } else {
                    sent.push(char);
                }
            }
            lines.push(RevisionLine {
                from: Position::new(index, row_start),
                until: Position::new(index, row_start + row.len()),
                text: sent,
                markers,
            });
        }
    }
    lines
}

fn marker(number: usize) -> String {
    format!("[[{number}]]")
}

/// One replacement in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    block: usize,
    range: Range<usize>,
    text: String,
    style: TextStyle,
}

/// What adopting would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionPlan {
    changes: Vec<Change>,
    /// In how many places formatting is lost.
    pub lost: usize,
}

impl RevisionPlan {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// Works out the replacements for `new`, one entry per line. `None` if the
/// answer does not fit the lines (count or image markers).
pub fn plan_revision(
    document: &ComposeDocument,
    lines: &[RevisionLine],
    new: &[String],
) -> Option<RevisionPlan> {
    if lines.len() != new.len() {
        return None;
    }
    let mut plan = RevisionPlan::default();
    for (line, new) in lines.iter().zip(new) {
        let block = document.blocks.get(line.from.block)?;
        let text = block.text();
        let old = text.get(line.from.byte..line.until.byte)?;
        // Between two images the text is compared on its own, so an image is
        // never inside a replacement.
        let olds: Vec<&str> = old.split(IMAGE_CHAR).collect();
        let news = between_markers(new, &line.markers)?;
        if news.len() != olds.len() {
            return None;
        }
        let mut start = line.from.byte;
        for (old, new) in olds.iter().zip(news) {
            for (range, text) in word_changes(old, new) {
                let range = start + range.start..start + range.end;
                let (style, lost) = style_for(block, &range, text.is_empty());
                plan.lost += usize::from(lost);
                plan.changes.push(Change {
                    block: line.from.block,
                    range,
                    text,
                    style,
                });
            }
            start += old.len() + IMAGE_CHAR.len_utf8();
        }
    }
    Some(plan)
}

/// Carries out the plan and returns the caret: the end of the last change.
pub fn apply_revision(document: &mut ComposeDocument, plan: &RevisionPlan) -> Option<Position> {
    let mut caret = None;
    // From the back, so the positions further up stay right.
    for change in plan.changes.iter().rev() {
        let end = replace(
            document,
            Position::new(change.block, change.range.start),
            Position::new(change.block, change.range.end),
            &change.text,
            &change.style,
        );
        match &mut caret {
            None => caret = Some(end),
            // An earlier change in the same block moves the caret along.
            Some(caret) if caret.block == change.block => {
                caret.byte = (caret.byte + change.text.len()).saturating_sub(change.range.len());
            }
            Some(_) => {}
        }
    }
    caret
}

/// Splits `new` at the image markers, in their order.
fn between_markers<'a>(new: &'a str, markers: &[String]) -> Option<Vec<&'a str>> {
    let mut parts = Vec::with_capacity(markers.len() + 1);
    let mut rest = new;
    for marker in markers {
        let (before, after) = rest.split_once(marker.as_str())?;
        parts.push(before);
        rest = after;
    }
    parts.push(rest);
    Some(parts)
}

/// The style for what replaces `range`: what the whole passage has in
/// common. Also whether formatting is lost that way.
fn style_for(block: &ComposeBlock, range: &Range<usize>, removed: bool) -> (TextStyle, bool) {
    let touching: Vec<TextStyle> = block
        .runs_with_start()
        .filter(|(start, run)| {
            let end = start + run.text.len();
            run.image.is_none()
                && if range.is_empty() {
                    // Inserted: what stands on both sides.
                    *start <= range.start && range.start <= end
                } else {
                    *start < range.end && range.start < end
                }
        })
        .map(|(_, run)| run.style())
        .collect();
    let mut styles = touching.iter();
    let Some(first) = styles.next() else {
        return (TextStyle::default(), false);
    };
    let common = styles.fold(first.clone(), |common, style| TextStyle {
        bold: common.bold && style.bold,
        italic: common.italic && style.italic,
        underline: common.underline && style.underline,
        strikethrough: common.strikethrough && style.strikethrough,
        color: common.color.filter(|c| style.color.as_ref() == Some(c)),
        link: common.link.filter(|l| style.link.as_ref() == Some(l)),
    });
    // Removed words take their bold with them; a link that goes is a loss.
    let lost = !range.is_empty()
        && if removed {
            touching.iter().any(|style| style.link.is_some())
        } else {
            touching.iter().any(|style| *style != common)
        };
    (common, lost)
}

// ----- Comparing ----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DiffKind {
    Same,
    Removed,
    Added,
}

/// A piece of the comparison, in reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DiffPiece {
    pub kind: DiffKind,
    pub text: String,
}

/// Compares two texts word by word, for the preview before a revision is
/// adopted. With the same number of lines they are compared line by line,
/// exactly as [`plan_revision`] replaces.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn text_diff(old: String, new: String) -> Vec<DiffPiece> {
    let (olds, news): (Vec<&str>, Vec<&str>) =
        (old.split('\n').collect(), new.split('\n').collect());
    let mut pieces = Vec::new();
    if olds.len() == news.len() {
        for (index, (old, new)) in olds.into_iter().zip(news).enumerate() {
            if index > 0 {
                push(&mut pieces, DiffKind::Same, "\n");
            }
            line_diff(old, new, &mut pieces);
        }
    } else {
        line_diff(&old, &new, &mut pieces);
    }
    pieces
}

fn line_diff(old: &str, new: &str, pieces: &mut Vec<DiffPiece>) {
    let mut at = 0;
    for (range, text) in word_changes(old, new) {
        push(pieces, DiffKind::Same, &old[at..range.start]);
        push(pieces, DiffKind::Removed, &old[range.clone()]);
        push(pieces, DiffKind::Added, &text);
        at = range.end;
    }
    push(pieces, DiffKind::Same, &old[at..]);
}

fn push(pieces: &mut Vec<DiffPiece>, kind: DiffKind, text: &str) {
    if text.is_empty() {
        return;
    }
    match pieces.last_mut() {
        Some(last) if last.kind == kind => last.text.push_str(text),
        _ => pieces.push(DiffPiece {
            kind,
            text: text.to_owned(),
        }),
    }
}

/// Words, and everything else character by character.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut word = None;
    for (at, char) in text.char_indices() {
        if char.is_alphanumeric() {
            word.get_or_insert(at);
            continue;
        }
        if let Some(start) = word.take() {
            out.push(&text[start..at]);
        }
        out.push(&text[at..at + char.len_utf8()]);
    }
    if let Some(start) = word {
        out.push(&text[start..]);
    }
    out
}

/// Above this many comparisons a line counts as one single change.
const MAX_CELLS: usize = 4_000_000;

/// What to replace in `old` to get `new`: byte ranges and their new text.
///
/// Corrections of neighbouring words stay apart, each with its own style.
/// Where the wording itself changes, the passage is one change: which of
/// the new words should inherit the bold of an old one, nobody can say.
fn word_changes(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let (a, b) = (tokens(old), tokens(new));
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a_mid, b_mid) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    if a_mid.is_empty() && b_mid.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    if (a_mid.len() + 1) * (b_mid.len() + 1) > MAX_CELLS {
        found.push((start..a.len() - end, start..b.len() - end));
    } else {
        for (x, y) in differences(a_mid, b_mid) {
            let next = (
                x.start + start..x.end + start,
                y.start + start..y.end + start,
            );
            match found.last_mut() {
                Some(last) if belongs_together(&a, &b, last, &next) => {
                    last.0.end = next.0.end;
                    last.1.end = next.1.end;
                }
                _ => found.push(next),
            }
        }
    }
    let offset = |tokens: &[&str], count: usize| tokens[..count].iter().map(|t| t.len()).sum();
    found
        .into_iter()
        .map(|(x, y)| {
            let range: Range<usize> = offset(&a, x.start)..offset(&a, x.end);
            (range, b[y].concat())
        })
        .collect()
}

/// The longest common subsequence, as the stretches that differ.
fn differences(a: &[&str], b: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let width = b.len() + 1;
    let mut table = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i * width + j] = if a[i] == b[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        let from = (i, j);
        while (i < a.len() || j < b.len()) && !(i < a.len() && j < b.len() && a[i] == b[j]) {
            if j == b.len()
                || (i < a.len() && table[(i + 1) * width + j] >= table[i * width + j + 1])
            {
                i += 1;
            } else {
                j += 1;
            }
        }
        out.push((from.0..i, from.1..j));
    }
    out
}

/// Two changes with only blanks and punctuation between them are one,
/// unless both are corrections of a word.
fn belongs_together(
    a: &[&str],
    b: &[&str],
    last: &(Range<usize>, Range<usize>),
    next: &(Range<usize>, Range<usize>),
) -> bool {
    let between = &a[last.0.end..next.0.start];
    let only_blanks = between
        .iter()
        .all(|token| !token.chars().any(char::is_alphanumeric));
    let correction = |(x, y): &(Range<usize>, Range<usize>)| {
        alike(&a[x.clone()].concat(), &b[y.clone()].concat())
    };
    only_blanks && !(correction(last) && correction(next))
}

/// Whether one is a correction of the other: at least half of the letters in
/// common, in order. Pure punctuation always counts as a correction.
fn alike(old: &str, new: &str) -> bool {
    let letters = |text: &str| -> Vec<char> {
        text.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    };
    let (old, new) = (letters(old), letters(new));
    if old.is_empty() && new.is_empty() {
        return true;
    }
    if old.is_empty() || new.is_empty() || old.len().max(new.len()) > 60 {
        return false;
    }
    let mut row = vec![0usize; new.len() + 1];
    for x in &old {
        let mut diagonal = 0;
        for (j, y) in new.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if x == y {
                diagonal + 1
            } else {
                above.max(row[j])
            };
            diagonal = above;
        }
    }
    row[new.len()] * 4 >= old.len() + new.len()
}

// ----- Gaps ----------------------------------------------------------------

/// A gap is at most this long, brackets included.
const MAX_GAP_CHARS: usize = 40;

/// The gaps a suggestion leaves for the human, `[Datum]`: brackets around
/// something that starts with a letter, on one line. Byte ranges.
pub fn gaps(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut open = None;
    for (at, char) in text.char_indices() {
        match char {
            '[' => open = Some(at),
            '\n' => open = None,
            ']' => {
                if let Some(start) = open.take() {
                    let inside = &text[start + 1..at];
                    if inside.starts_with(char::is_alphabetic)
                        && inside.chars().count() + 2 <= MAX_GAP_CHARS
                    {
                        found.push(start..at + 1);
                    }
                }
            }
            _ => {}
        }
    }
    found
}
