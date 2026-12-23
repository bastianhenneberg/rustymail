//! Editing: what happens to the document when typing, deleting and
//! formatting.
//!
//! Pure functions on `ComposeDocument` and `Position` — no window, no font,
//! testable with `cargo test`. The desktop editor only works out *where*
//! something happens (click, arrow key, selection); *what* happens is here.
//! Android and iOS bring their own editors and do not need this, but may use
//! it.
//!
//! A **position** is a block and a byte offset in its text (images as
//! `IMAGE_CHAR`). A preserved block has length 1: position 0 is before it, 1
//! after it; selecting from 0 to 1 covers all of it.

use std::ops::Range;

use super::{
    BlockKind, ComposeBlock, ComposeDocument, FontSize, InlineImage, LIST_LEVEL_MAX,
    QUOTE_LEVEL_MAX, Run, TextAlign, TextStyle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Position {
    pub block: usize,
    pub byte: usize,
}

impl Position {
    pub fn new(block: usize, byte: usize) -> Self {
        Self { block, byte }
    }
}

/// A text style that can be switched on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleFlag {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl StyleFlag {
    pub fn to(self, style: &TextStyle) -> bool {
        match self {
            StyleFlag::Bold => style.bold,
            StyleFlag::Italic => style.italic,
            StyleFlag::Underline => style.underline,
            StyleFlag::Strikethrough => style.strikethrough,
        }
    }

    pub fn set(self, style: &mut TextStyle, value: bool) {
        match self {
            StyleFlag::Bold => style.bold = value,
            StyleFlag::Italic => style.italic = value,
            StyleFlag::Underline => style.underline = value,
            StyleFlag::Strikethrough => style.strikethrough = value,
        }
    }

    fn at_run(self, run: &Run) -> bool {
        match self {
            StyleFlag::Bold => run.bold,
            StyleFlag::Italic => run.italic,
            StyleFlag::Underline => run.underline,
            StyleFlag::Strikethrough => run.strikethrough,
        }
    }

    fn set_at_run(self, run: &mut Run, value: bool) {
        match self {
            StyleFlag::Bold => run.bold = value,
            StyleFlag::Italic => run.italic = value,
            StyleFlag::Underline => run.underline = value,
            StyleFlag::Strikethrough => run.strikethrough = value,
        }
    }
}

/// What the toolbar offers as paragraph format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphFormat {
    Paragraph,
    Heading(u32),
    Bullet,
    Numbered,
}

/// The length of a block in positions — a preserved one counts 1.
pub fn length(block: &ComposeBlock) -> usize {
    if block.is_preserved() {
        1
    } else {
        block.length()
    }
}

/// The position at the end of the document.
pub fn end(document: &ComposeDocument) -> Position {
    let block = document.blocks.len().saturating_sub(1);
    Position::new(block, document.blocks.get(block).map_or(0, length))
}

/// Clamps a position to the document and to a character boundary.
pub fn clamp(document: &ComposeDocument, position: Position) -> Position {
    let block = position.block.min(document.blocks.len().saturating_sub(1));
    let Some(b) = document.blocks.get(block) else {
        return Position::default();
    };
    let mut byte = position.byte.min(length(b));
    if !b.is_preserved() {
        let text = b.text();
        while byte > 0 && !text.is_char_boundary(byte) {
            byte -= 1;
        }
    }
    Position::new(block, byte)
}

fn ordered(a: Position, b: Position) -> (Position, Position) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Makes sure a run starts at `byte`, and returns its index in `runs` (or
/// `runs.len()` at the end).
fn cut(block: &mut ComposeBlock, byte: usize) -> usize {
    let mut start = 0;
    for position in 0..block.runs.len() {
        let length = block.runs[position].text.len();
        if byte == start {
            return position;
        }
        if byte < start + length {
            let run = &mut block.runs[position];
            let rest = run.text.split_off(byte - start);
            let mut second = run.clone();
            second.text = rest;
            block.runs.insert(position + 1, second);
            return position + 1;
        }
        start += length;
    }
    block.runs.len()
}

/// The runs of a block between two positions, taken out.
fn take_out(block: &mut ComposeBlock, from: usize, until: usize) -> Vec<Run> {
    // Cut at the front first: a cut shifts the runs behind it.
    let from = cut(block, from);
    let until = cut(block, until);
    let removed: Vec<Run> = block.runs.drain(from..until).collect();
    block.normalize();
    removed
}

fn copy_out(block: &ComposeBlock, from: usize, until: usize) -> Vec<Run> {
    let mut cc = block.clone();
    take_out(&mut cc, from, until)
}

fn paragraph_like(block: &ComposeBlock) -> ComposeBlock {
    let mut new = ComposeBlock::empty();
    new.quote = block.quote;
    new
}

/// Moves end points that sit at a preserved block without covering any of it
/// onto the neighbour: (b, 1) as start becomes (b+1, 0), (b, 0) as end
/// becomes the end of b-1.
fn preserved_edges(
    document: &ComposeDocument,
    from: Position,
    until: Position,
) -> (Position, Position) {
    let mut from = from;
    let mut until = until;
    if document.blocks[from.block].is_preserved()
        && from.byte >= 1
        && from.block + 1 < document.blocks.len()
    {
        from = Position::new(from.block + 1, 0);
    }
    if document.blocks[until.block].is_preserved() && until.byte == 0 && until.block > 0 {
        until = Position::new(until.block - 1, length(&document.blocks[until.block - 1]));
    }
    (from, until)
}

/// Deletes between two positions and returns the caret afterwards.
pub fn delete(document: &mut ComposeDocument, a: Position, b: Position) -> Position {
    let (from, until) = ordered(clamp(document, a), clamp(document, b));
    if from == until {
        return from;
    }
    let (from, until) = preserved_edges(document, from, until);
    if from >= until {
        return ordered(a, b).0.min(end(document));
    }
    if from.block == until.block {
        let block = &mut document.blocks[from.block];
        if block.is_preserved() {
            *block = paragraph_like(block);
            return Position::new(from.block, 0);
        }
        take_out(block, from.byte, until.byte);
        return from;
    }
    let first_preserved = document.blocks[from.block].is_preserved();
    let last_preserved = document.blocks[until.block].is_preserved();
    match (first_preserved, last_preserved) {
        (false, false) => {
            let mut last = document.blocks[until.block].clone();
            let closing = length(&last);
            let rest = take_out(&mut last, until.byte, closing);
            let first = &mut document.blocks[from.block];
            let closing = length(first);
            take_out(first, from.byte, closing);
            first.runs.extend(rest);
            first.normalize();
            document.blocks.drain(from.block + 1..=until.block);
            from
        }
        (true, false) => {
            let last = &mut document.blocks[until.block];
            take_out(last, 0, until.byte);
            document.blocks.drain(from.block..until.block);
            Position::new(from.block, 0)
        }
        (false, true) => {
            let first = &mut document.blocks[from.block];
            let closing = length(first);
            take_out(first, from.byte, closing);
            document.blocks.drain(from.block + 1..=until.block);
            from
        }
        (true, true) => {
            let fallback = paragraph_like(&document.blocks[from.block]);
            document.blocks.splice(from.block..=until.block, [fallback]);
            Position::new(from.block, 0)
        }
    }
}

/// Where writing happens at a preserved block: in a new paragraph before it
/// (position 0) or after it (position 1).
fn writable(document: &mut ComposeDocument, position: Position) -> Position {
    let position = clamp(document, position);
    if !document.blocks[position.block].is_preserved() {
        return position;
    }
    let new = paragraph_like(&document.blocks[position.block]);
    let target = if position.byte == 0 {
        position.block
    } else {
        position.block + 1
    };
    document.blocks.insert(target, new);
    Position::new(target, 0)
}

/// Replaces the range with text in this style. `\n` in the text is a line
/// break within the paragraph (Shift+Enter), not a new paragraph.
pub fn replace(
    document: &mut ComposeDocument,
    a: Position,
    b: Position,
    text: &str,
    style: &TextStyle,
) -> Position {
    let position = delete(document, a, b);
    if text.is_empty() {
        return position;
    }
    let position = writable(document, position);
    let block = &mut document.blocks[position.block];
    let here = cut(block, position.byte);
    block.runs.insert(here, Run::with(text.to_owned(), style));
    block.normalize();
    Position::new(position.block, position.byte + text.len())
}

/// Puts an image at the position (replaces a selection).
pub fn insert_image(
    document: &mut ComposeDocument,
    a: Position,
    b: Position,
    image: InlineImage,
) -> Position {
    let position = delete(document, a, b);
    let position = writable(document, position);
    let block = &mut document.blocks[position.block];
    let here = cut(block, position.byte);
    let run = Run::image(image);
    let length = run.text.len();
    block.runs.insert(here, run);
    block.normalize();
    Position::new(position.block, position.byte + length)
}

/// Enter: splits the paragraph. In an empty list item it outdents (in the
/// end it is no longer a list item), in an empty quoted line it leaves one
/// quote level — that is how one gets out of both.
pub fn split(document: &mut ComposeDocument, position: Position) -> Position {
    let position = clamp(document, position);
    let block = &mut document.blocks[position.block];
    if block.is_preserved() {
        let new = paragraph_like(block);
        if position.byte == 0 {
            document.blocks.insert(position.block, new);
            return Position::new(position.block + 1, 0);
        }
        document.blocks.insert(position.block + 1, new);
        return Position::new(position.block + 1, 0);
    }
    if block.is_empty() {
        match block.kind {
            BlockKind::Bullet { depth } if depth > 0 => {
                block.kind = BlockKind::Bullet { depth: depth - 1 };
                return position;
            }
            BlockKind::Numbered { depth } if depth > 0 => {
                block.kind = BlockKind::Numbered { depth: depth - 1 };
                return position;
            }
            BlockKind::Bullet { .. } | BlockKind::Numbered { .. } => {
                block.kind = BlockKind::Paragraph;
                return position;
            }
            _ if block.quote > 0 => {
                let below = document
                    .blocks
                    .get(position.block + 1)
                    .is_none_or(|next_one| next_one.quote < document.blocks[position.block].quote);
                // In the middle of a quote an empty line splits it, as anywhere.
                if below {
                    document.blocks[position.block].quote -= 1;
                    return position;
                }
            }
            _ => {}
        }
    }
    let block = &mut document.blocks[position.block];
    let closing = length(block);
    let rest = take_out(block, position.byte, closing);
    let mut new = ComposeBlock {
        kind: match &block.kind {
            BlockKind::Heading { .. } => BlockKind::Paragraph,
            other => other.clone(),
        },
        quote: block.quote,
        size: block.size,
        align: block.align,
        runs: rest,
    };
    // Pressing Enter at the start of a heading pushes it down.
    if position.byte == 0 && matches!(block.kind, BlockKind::Heading { .. }) {
        new.kind = block.kind.clone();
        block.kind = BlockKind::Paragraph;
    }
    new.normalize();
    document.blocks.insert(position.block + 1, new);
    Position::new(position.block + 1, 0)
}

/// Backspace at the start of a block. First the format goes (list item,
/// quote level), then it joins the block before it.
pub fn backspace_at_start(document: &mut ComposeDocument, block: usize) -> Position {
    let block = block.min(document.blocks.len().saturating_sub(1));
    let here = &document.blocks[block];
    if here.is_preserved() {
        // Before a preserved block: an empty paragraph before it goes away,
        // otherwise the caret jumps to the end of the previous one.
        if block == 0 {
            return Position::new(0, 0);
        }
        if document.blocks[block - 1].is_empty() {
            document.blocks.remove(block - 1);
            return Position::new(block - 1, 0);
        }
        return Position::new(block - 1, length(&document.blocks[block - 1]));
    }
    if here.kind.is_list() {
        document.blocks[block].kind = BlockKind::Paragraph;
        return Position::new(block, 0);
    }
    let quote_before = block
        .checked_sub(1)
        .map_or(0, |before| document.blocks[before].quote);
    if here.quote > quote_before {
        document.blocks[block].quote -= 1;
        return Position::new(block, 0);
    }
    if block == 0 {
        if !matches!(here.kind, BlockKind::Paragraph) {
            document.blocks[0].kind = BlockKind::Paragraph;
        }
        return Position::new(0, 0);
    }
    if document.blocks[block - 1].is_preserved() {
        if document.blocks[block].is_empty() {
            document.blocks.remove(block);
            return Position::new(block - 1, 1);
        }
        document.blocks.remove(block - 1);
        return Position::new(block - 1, 0);
    }
    join(document, block - 1)
}

/// Delete at the end of a block: the next one comes up.
pub fn remove_at_end(document: &mut ComposeDocument, block: usize) -> Position {
    let block = block.min(document.blocks.len().saturating_sub(1));
    let at_end = Position::new(block, length(&document.blocks[block]));
    if block + 1 >= document.blocks.len() || document.blocks[block].is_preserved() {
        return at_end;
    }
    if document.blocks[block + 1].is_preserved() {
        if document.blocks[block].is_empty() {
            document.blocks.remove(block);
            return Position::new(block, 0);
        }
        document.blocks.remove(block + 1);
        return at_end;
    }
    join(document, block)
}

/// Appends block `upper + 1` to `upper`. If `upper` is empty, it takes on
/// the format of the lower one — otherwise a list item below an empty line
/// would become an ordinary paragraph on backspace.
fn join(document: &mut ComposeDocument, upper: usize) -> Position {
    let below = document.blocks.remove(upper + 1);
    let target = &mut document.blocks[upper];
    let position = Position::new(upper, length(target));
    if target.is_empty() {
        target.kind = below.kind;
        target.quote = below.quote;
        target.size = below.size;
        target.align = below.align;
    }
    target.runs.extend(below.runs);
    target.normalize();
    position
}

/// The editable pieces of a range: (block, byte range).
fn pieces(
    document: &ComposeDocument,
    from: Position,
    until: Position,
) -> Vec<(usize, Range<usize>)> {
    let (from, until) = ordered(clamp(document, from), clamp(document, until));
    let mut out = Vec::new();
    let range = document.blocks.iter().enumerate();
    for (number, block) in range.take(until.block + 1).skip(from.block) {
        if block.is_preserved() {
            continue;
        }
        let start = if number == from.block { from.byte } else { 0 };
        let closing = if number == until.block {
            until.byte
        } else {
            block.length()
        };
        if start < closing {
            out.push((number, start..closing));
        }
    }
    out
}

/// Applies `f` to all runs in the range (images excluded if `images` is
/// false).
fn in_range(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    images: bool,
    mut f: impl FnMut(&mut Run),
) {
    for (number, range) in pieces(document, from, until) {
        let block = &mut document.blocks[number];
        let start = cut(block, range.start);
        let end = cut(block, range.end);
        for run in &mut block.runs[start..end] {
            if images || run.image.is_none() {
                f(run);
            }
        }
        block.normalize();
    }
}

/// Does all of the text in the range have this style flag?
pub fn style_flag_everywhere(
    document: &ComposeDocument,
    from: Position,
    until: Position,
    style_flag: StyleFlag,
) -> bool {
    let mut seen = false;
    for (number, range) in pieces(document, from, until) {
        let block = &document.blocks[number];
        for (start, run) in block.runs_with_start() {
            let closing = start + run.text.len();
            if closing <= range.start || start >= range.end || run.image.is_some() {
                continue;
            }
            seen = true;
            if !style_flag.at_run(run) {
                return false;
            }
        }
    }
    seen
}

/// Toggles a style flag in the range: if everything has it already, it goes
/// away, otherwise everything gets it. Returns the new state.
pub fn toggle_style_flag(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    style_flag: StyleFlag,
) -> bool {
    let value = !style_flag_everywhere(document, from, until, style_flag);
    in_range(document, from, until, false, |run| {
        style_flag.set_at_run(run, value)
    });
    value
}

/// Text colour in the range; `None` removes it.
pub fn set_color(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    color: Option<String>,
) {
    let color = color.and_then(|f| super::html::read_color(&f));
    in_range(document, from, until, false, |run| {
        run.color = color.clone()
    });
}

/// Link in the range (images included); `None` removes it. A target nobody
/// can open safely is not set. Returns whether it was set. "www.…" and
/// "name@…" get their scheme.
pub fn set_link(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    target: Option<String>,
) -> bool {
    let target = match target {
        Some(target) => match complete_link(&target) {
            Some(target) => Some(target),
            None => return false,
        },
        None => None,
    };
    in_range(document, from, until, true, |run| run.link = target.clone());
    true
}

/// Turns what someone types into the link dialog into a target — or `None`
/// if it must not be one (`javascript:`, `data:`, spaces). Exported so that
/// the editors on Android and iOS use the same check instead of rebuilding
/// it (#11455).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn complete_link(target: &str) -> Option<String> {
    let target = target.trim();
    if target.is_empty() || target.contains(char::is_whitespace) {
        return None;
    }
    if let Some(target) = super::html::link_target(target) {
        return Some(target);
    }
    if target.contains(':') && !target.contains('@') {
        // Another scheme (javascript:, data:, file:) — no.
        return None;
    }
    if target.contains('@') && !target.contains('/') {
        return Some(format!("mailto:{target}"));
    }
    if target.contains('.') {
        return Some(format!("https://{target}"));
    }
    None
}

/// Removes all styling in the range — links and images stay. Headings become
/// paragraphs, the size normal. Lists and quotes stay: they are structure,
/// not formatting.
pub fn clear_formatting(document: &mut ComposeDocument, from: Position, until: Position) {
    in_range(document, from, until, false, |run| {
        run.bold = false;
        run.italic = false;
        run.underline = false;
        run.strikethrough = false;
        run.color = None;
    });
    let (from, until) = ordered(clamp(document, from), clamp(document, until));
    for block in &mut document.blocks[from.block..=until.block] {
        if matches!(block.kind, BlockKind::Heading { .. }) {
            block.kind = BlockKind::Paragraph;
        }
        block.size = FontSize::Normal;
        block.align = TextAlign::Left;
    }
}

fn blocks_of(document: &ComposeDocument, from: Position, until: Position) -> Range<usize> {
    let (from, until) = ordered(clamp(document, from), clamp(document, until));
    from.block..until.block + 1
}

/// Which format the blocks in the range share, if any.
pub fn paragraph_format(
    document: &ComposeDocument,
    from: Position,
    until: Position,
) -> Option<ParagraphFormat> {
    let mut shapes = document.blocks[blocks_of(document, from, until)]
        .iter()
        .filter(|block| !block.is_preserved())
        .map(|block| match block.kind {
            BlockKind::Paragraph | BlockKind::Preserved { .. } => ParagraphFormat::Paragraph,
            BlockKind::Heading { level } => ParagraphFormat::Heading(level),
            BlockKind::Bullet { .. } => ParagraphFormat::Bullet,
            BlockKind::Numbered { .. } => ParagraphFormat::Numbered,
        });
    let first = shapes.next()?;
    shapes.all(|form| form == first).then_some(first)
}

/// Sets the format of the blocks. A list that all of them already are
/// becomes paragraph again — the same button switches on and off.
pub fn set_paragraph_format(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    form: ParagraphFormat,
) {
    let range = blocks_of(document, from, until);
    let existing = paragraph_format(document, from, until) == Some(form);
    for block in &mut document.blocks[range] {
        if block.is_preserved() {
            continue;
        }
        let depth = block.kind.list_level().unwrap_or(0);
        block.kind = match form {
            ParagraphFormat::Bullet | ParagraphFormat::Numbered if existing => BlockKind::Paragraph,
            ParagraphFormat::Paragraph => BlockKind::Paragraph,
            ParagraphFormat::Heading(level) => BlockKind::Heading {
                level: level.clamp(1, 3),
            },
            ParagraphFormat::Bullet => BlockKind::Bullet { depth },
            ParagraphFormat::Numbered => BlockKind::Numbered { depth },
        };
    }
}

/// Indents list items in the range (`+1`) or outdents them (`-1`). A list
/// item on level 0 becomes a paragraph when outdented. Returns whether
/// anything changed — otherwise Tab may do something else.
pub fn indent(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    direction: i32,
) -> bool {
    let range = blocks_of(document, from, until);
    let mut changed = false;
    for block in &mut document.blocks[range] {
        let new = match (&block.kind, direction > 0) {
            (BlockKind::Bullet { depth }, true) => BlockKind::Bullet {
                depth: (depth + 1).min(LIST_LEVEL_MAX),
            },
            (BlockKind::Numbered { depth }, true) => BlockKind::Numbered {
                depth: (depth + 1).min(LIST_LEVEL_MAX),
            },
            (BlockKind::Bullet { depth: 0 }, false) | (BlockKind::Numbered { depth: 0 }, false) => {
                BlockKind::Paragraph
            }
            (BlockKind::Bullet { depth }, false) => BlockKind::Bullet { depth: depth - 1 },
            (BlockKind::Numbered { depth }, false) => BlockKind::Numbered { depth: depth - 1 },
            _ => continue,
        };
        if new != block.kind {
            block.kind = new;
            changed = true;
        }
    }
    changed
}

/// Quote on and off: if all blocks are quoted, one level less, otherwise one
/// more.
pub fn toggle_quote(document: &mut ComposeDocument, from: Position, until: Position) {
    let range = blocks_of(document, from, until);
    let all = document.blocks[range.clone()].iter().all(|b| b.quote > 0);
    for block in &mut document.blocks[range] {
        block.quote = if all {
            block.quote - 1
        } else {
            (block.quote + 1).min(QUOTE_LEVEL_MAX)
        };
    }
}

pub fn set_size(document: &mut ComposeDocument, from: Position, until: Position, size: FontSize) {
    let range = blocks_of(document, from, until);
    for block in &mut document.blocks[range] {
        if !block.is_preserved() {
            block.size = size;
        }
    }
}

/// Aligns the blocks from `from` to `until`. Preserved ones stay as they
/// are.
pub fn set_align(
    document: &mut ComposeDocument,
    from: Position,
    until: Position,
    align: TextAlign,
) {
    let range = blocks_of(document, from, until);
    for block in &mut document.blocks[range] {
        if !block.is_preserved() {
            block.align = align;
        }
    }
}

/// The style at the position: that of the character before it, at the start
/// of a block that of the first. That way one keeps typing bold inside a
/// bold word.
pub fn style_at(document: &ComposeDocument, position: Position) -> TextStyle {
    let position = clamp(document, position);
    let block = &document.blocks[position.block];
    let mut found: Option<&Run> = None;
    for (start, run) in block.runs_with_start() {
        if run.image.is_some() {
            continue;
        }
        let closing = start + run.text.len();
        if position.byte == 0 {
            found = Some(run);
            break;
        }
        if start < position.byte && position.byte <= closing {
            found = Some(run);
            break;
        }
    }
    found.map(Run::style).unwrap_or_default()
}

/// The style used for typing at this position: as before it, but without
/// the link if the link ends here — whoever keeps writing after a link does
/// not want to extend it.
pub fn typing_style(document: &ComposeDocument, position: Position) -> TextStyle {
    let mut style = style_at(document, position);
    if style.link.is_some() {
        let after = style_at(
            document,
            Position::new(position.block, next_boundary(document, position).byte),
        );
        let at_edge = position.byte == 0
            || next_boundary(document, position) == position
            || after.link != style.link;
        if at_edge {
            style.link = None;
        }
    }
    style
}

fn next_boundary(document: &ComposeDocument, position: Position) -> Position {
    let block = &document.blocks[position.block];
    let text = block.text();
    let byte = text[position.byte.min(text.len())..]
        .chars()
        .next()
        .map_or(position.byte, |chars| position.byte + chars.len_utf8());
    Position::new(position.block, byte)
}

/// The whole link the position is in (or that ends right before it). For
/// "Link bearbeiten" without a selection.
pub fn link_range(
    document: &ComposeDocument,
    position: Position,
) -> Option<(Position, Position, String)> {
    let position = clamp(document, position);
    let block = &document.blocks[position.block];
    let runs: Vec<(usize, &Run)> = block.runs_with_start().collect();
    let hits = runs.iter().position(|(start, run)| {
        run.link.is_some() && *start <= position.byte && position.byte <= start + run.text.len()
    })?;
    let target = runs[hits].1.link.clone()?;
    let mut first = hits;
    while first > 0 && runs[first - 1].1.link.as_ref() == Some(&target) {
        first -= 1;
    }
    let mut last = hits;
    while last + 1 < runs.len() && runs[last + 1].1.link.as_ref() == Some(&target) {
        last += 1;
    }
    let from = runs[first].0;
    let until = runs[last].0 + runs[last].1.text.len();
    Some((
        Position::new(position.block, from),
        Position::new(position.block, until),
        target,
    ))
}

/// What lies between two positions, as a document of its own (copying).
pub fn snippet(document: &ComposeDocument, a: Position, b: Position) -> ComposeDocument {
    let (from, until) = ordered(clamp(document, a), clamp(document, b));
    let mut blocks = Vec::new();
    let range = document.blocks.iter().enumerate();
    for (number, block) in range.take(until.block + 1).skip(from.block) {
        if block.is_preserved() {
            let start = if number == from.block { from.byte } else { 0 };
            let closing = if number == until.block { until.byte } else { 1 };
            if start < closing {
                blocks.push(block.clone());
            }
            continue;
        }
        let start = if number == from.block { from.byte } else { 0 };
        let closing = if number == until.block {
            until.byte
        } else {
            block.length()
        };
        let mut cc = block.clone();
        cc.runs = copy_out(block, start, closing);
        blocks.push(cc);
    }
    let mut document = ComposeDocument { blocks };
    // Quote depth relative to the shallowest block: whoever copies from a
    // quote pastes text, not a quote.
    let flat = document.blocks.iter().map(|b| b.quote).min().unwrap_or(0);
    for block in &mut document.blocks {
        block.quote -= flat;
    }
    document.normalize();
    document
}

/// Inserts a document at the position (replaces a selection). The first
/// block merges with the text before it, the last with the text after it;
/// whatever lies between comes as blocks of its own.
pub fn insert_document(
    document: &mut ComposeDocument,
    a: Position,
    b: Position,
    insert: ComposeDocument,
) -> Position {
    let position = delete(document, a, b);
    let mut new_ones = insert.blocks;
    if new_ones.is_empty() {
        return position;
    }
    let position = writable(document, position);
    let target_quote = document.blocks[position.block].quote;
    for block in &mut new_ones {
        block.quote = (block.quote + target_quote).min(64);
    }
    // A single paragraph: only its runs, the target's format stays.
    if new_ones.len() == 1 && !new_ones[0].is_preserved() {
        let block = &mut document.blocks[position.block];
        let here = cut(block, position.byte);
        let runs = std::mem::take(&mut new_ones[0].runs);
        let length: usize = runs.iter().map(|l| l.text.len()).sum();
        for (offset, run) in runs.into_iter().enumerate() {
            block.runs.insert(here + offset, run);
        }
        block.normalize();
        return Position::new(position.block, position.byte + length);
    }
    // Split the target block at the position: the head stays, the tail goes
    // behind the inserted part.
    let target = &mut document.blocks[position.block];
    let closing = target.length();
    let tail_runs = take_out(target, position.byte, closing);
    let mut tail = target.clone();
    tail.runs = tail_runs;
    let header_empty = target.is_empty();

    let mut insert_at: Vec<ComposeBlock> = Vec::new();
    let mut first = new_ones.remove(0);
    if first.is_preserved() {
        insert_at.push(first);
    } else if header_empty {
        // An empty head takes on the format of the inserted part.
        let target = &mut document.blocks[position.block];
        target.kind = first.kind.clone();
        target.size = first.size;
        target.align = first.align;
        target.quote = first.quote;
        target.runs = std::mem::take(&mut first.runs);
    } else {
        let target = &mut document.blocks[position.block];
        target.runs.append(&mut first.runs);
        target.normalize();
    }
    insert_at.extend(new_ones);
    let last_preserved = insert_at.last().is_some_and(ComposeBlock::is_preserved);
    let end_position;
    if last_preserved || insert_at.is_empty() {
        // The tail stays a block of its own.
        let count = insert_at.len();
        end_position = if tail.is_empty() && last_preserved {
            Position::new(position.block + count, 1)
        } else {
            Position::new(position.block + count + 1, 0)
        };
        if !(tail.is_empty() && last_preserved) {
            insert_at.push(tail);
        }
    } else {
        let last = insert_at.last_mut().expect("not empty");
        let length = last.length();
        last.runs.extend(tail.runs);
        last.normalize();
        end_position = Position::new(position.block + insert_at.len(), length);
    }
    let location = position.block + 1;
    document.blocks.splice(location..location, insert_at);
    document.normalize();
    clamp(document, end_position)
}
