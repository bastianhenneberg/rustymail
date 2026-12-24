//! Formatted writing (#11452): the **compose document**.
//!
//! Whoever writes a formatted mail writes into this document — on the
//! desktop directly, on iOS and Android through the conversions here. It is
//! not the same as the reading `MailDocument` (`crate::document`): that one
//! has to show every foreign mail somehow, this one has to give back every
//! change without loss. That is why it knows less, but knows it exactly.
//!
//! **Why in the core and not in the platform editors.** Compose has no HTML
//! export, `NSAttributedString` produces a whole document with CSS classes
//! and the Times font, different for each iOS version. Three outputs, three
//! text versions, three readers for a draft from the server — or one here.
//!
//! **Flat**, like the reading document: a sequence of blocks with runs. A
//! list is a sequence of items with a level, a quote a depth on the block.
//! The FFI boundary carries no recursion, and an editor computes with
//! "block 7, byte 12" more easily than with a path through a tree.
//!
//! **Images** are a run of their own with the character U+FFFC in the text —
//! that is how gpui-base counts an embedded object too, and a position in the
//! block is the same byte number everywhere.
//!
//! **What the editor cannot represent** (tables, the layout of an Outlook
//! signature) is kept as `BlockKind::Preserved`: sanitized HTML, not
//! editable, to be deleted as a whole. An imported signature is not silently
//! taken apart.

mod edit;
mod html;
mod link_suggestion;
mod own_text;
mod revision;

pub use edit::*;
pub use link_suggestion::suggest_link;
pub use own_text::{
    DocumentGap, DocumentRange, OwnText, RevisedDocument, document_gaps, own_text, revise_document,
};
pub use revision::{
    DiffKind, DiffPiece, RevisionLine, RevisionPlan, apply_revision, gaps, own_text_end,
    plan_revision, revision_lines, text_diff,
};
#[allow(unused_imports)]
pub(crate) use html::{FORMATTED_MARKER, blocks_as_html, html_frame};
pub use html::{
    Insertion, as_html, as_html_body, compose_document_insert, from_html, insert_from_html,
};

/// This is how the content IDs of images in the own text begin. Signature
/// images begin with `signatur.` — when a draft is reopened, the former
/// belong to the text, the latter to the signature.
pub(crate) const CID_IMAGE: &str = "bild.";

/// At most this wide is an inserted image shown. Wider ones (photos,
/// screenshots) get a smaller display size; the file stays.
pub const MAX_IMAGE_DISPLAY: u32 = 600;

/// At most this large may an image in the text be. Larger ones belong to the
/// mail as an attachment, not in the text.
pub const MAX_IMAGE: usize = 10 * 1024 * 1024;

/// An image with its bytes — in the text of a mail or in the signature.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeImage {
    /// Without angle brackets, as it appears after `cid:`.
    pub content_id: String,
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// An image, ready to insert: the bytes and the run for it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EmbeddedImage {
    pub image: ComposeImage,
    pub inline: InlineImage,
}

/// Checks an image file for the text (PNG, JPEG, GIF — all mail programs
/// show those), assigns a content ID and computes the display size.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn prepare_image(file: crate::compose::DraftFile) -> crate::Result<EmbeddedImage> {
    let file_name = crate::attachment::safe_file_name(&file.file_name);
    if file.content.len() > MAX_IMAGE {
        return Err(crate::CoreError::InvalidInput {
            reason: mail_texts::inline_image_too_big(
                &file_name,
                (file.content.len() / (1024 * 1024)) as u64,
                (MAX_IMAGE / (1024 * 1024)) as u64,
            ),
        });
    }
    let Some((media_type, width, height)) = crate::signature::image_dimensions(&file.content)
    else {
        return Err(crate::CoreError::InvalidInput {
            reason: mail_texts::inline_image_wrong_format(&file_name),
        });
    };
    let (width, height) = display_size(width, height);
    let content_id = format!("{CID_IMAGE}{}@rustymail", uuid::Uuid::new_v4().simple());
    let old = file_name
        .rsplit_once('.')
        .map_or(file_name.as_str(), |(name, _)| name)
        .to_owned();
    Ok(EmbeddedImage {
        inline: InlineImage {
            content_id: content_id.clone(),
            width,
            height,
            old,
        },
        image: ComposeImage {
            content_id,
            file_name,
            media_type: media_type.to_owned(),
            content: file.content,
        },
    })
}

/// The display size: at most `MAX_IMAGE_DISPLAY` wide, sides in
/// proportion.
pub fn display_size(width: u32, height: u32) -> (u32, u32) {
    if width > MAX_IMAGE_DISPLAY {
        let new =
            (u64::from(height) * u64::from(MAX_IMAGE_DISPLAY) / u64::from(width.max(1))) as u32;
        (MAX_IMAGE_DISPLAY, new.max(1))
    } else {
        (width, height)
    }
}

/// The character that stands for an image in the text of a block.
pub const IMAGE_CHAR: char = '\u{FFFC}';
const IMAGE_CHAR_TEXT: &str = "\u{FFFC}";

/// No list nests deeper. No mail needs more, and every level indents by a
/// thumb's width.
pub const LIST_LEVEL_MAX: u32 = 5;

/// No quote that one sets oneself nests deeper. When quoting a history it
/// can get deeper; it then stays that way.
pub const QUOTE_LEVEL_MAX: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum BlockKind {
    Paragraph,
    /// Level 1 to 3.
    Heading {
        level: u32,
    },
    /// An item of a bulleted list. Level 0 is the outermost.
    Bullet {
        depth: u32,
    },
    /// An item of a numbered list. The number follows from the neighbors
    /// (`numbers`), it is not stored in the block.
    Numbered {
        depth: u32,
    },
    /// Something the editor cannot represent — a table, the layout of a
    /// signature. Sanitized HTML, not editable.
    Preserved {
        html: String,
    },
}

impl BlockKind {
    pub fn is_list(&self) -> bool {
        matches!(self, BlockKind::Bullet { .. } | BlockKind::Numbered { .. })
    }

    pub fn list_level(&self) -> Option<u32> {
        match self {
            BlockKind::Bullet { depth } | BlockKind::Numbered { depth } => Some(*depth),
            _ => None,
        }
    }
}

/// Font size of a paragraph. Per paragraph and not per character: gpui-base
/// cannot set a second size within a line, and a mail needs the size for
/// small print or an announcement — both paragraphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FontSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl FontSize {
    /// The size in pixels as it appears in the HTML. `None` for Normal: there
    /// whatever the recipient's program uses for body text applies.
    pub fn pixel(self) -> Option<u32> {
        match self {
            FontSize::Small => Some(12),
            FontSize::Normal => None,
            FontSize::Large => Some(18),
        }
    }
}

/// Alignment of a block. Mainly for signatures (centered logos, closing
/// lines); in the HTML `text-align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    /// The value for `text-align`; `None` for left, which applies anyway.
    pub fn css(self) -> Option<&'static str> {
        match self {
            TextAlign::Left => None,
            TextAlign::Center => Some("center"),
            TextAlign::Right => Some("right"),
        }
    }
}

/// An image in the text. The bytes are kept with the draft (`Core::save_draft_images`)
/// or with the signature; here is only what it points to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct InlineImage {
    /// Without angle brackets, as it appears after `cid:`.
    pub content_id: String,
    /// It is shown this large, in CSS pixels.
    pub width: u32,
    pub height: u32,
    pub old: String,
}

/// A piece of text with the same style — or an image.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Run {
    /// For an image exactly `IMAGE_CHAR`. A line break within a paragraph
    /// (Shift+Enter) is a `\n` in the text.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// `#rrggbb`, lower case.
    pub color: Option<String>,
    pub link: Option<String>,
    pub image: Option<InlineImage>,
}

impl Run {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn image(image: InlineImage) -> Self {
        Self {
            text: IMAGE_CHAR_TEXT.to_owned(),
            image: Some(image),
            ..Self::default()
        }
    }

    /// The style without text and image.
    pub fn style(&self) -> TextStyle {
        TextStyle {
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
            color: self.color.clone(),
            link: self.link.clone(),
        }
    }

    fn with(text: String, style: &TextStyle) -> Self {
        Self {
            text,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strikethrough: style.strikethrough,
            color: style.color.clone(),
            link: style.link.clone(),
            image: None,
        }
    }

    fn same_style(&self, other: &Run) -> bool {
        self.image.is_none() && other.image.is_none() && self.style() == other.style()
    }
}

/// How a piece of text is styled — without the text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeBlock {
    pub kind: BlockKind,
    /// How deeply quoted; 0 is own text.
    pub quote: u32,
    pub size: FontSize,
    pub align: TextAlign,
    /// Empty for an empty paragraph and for `Preserved`.
    pub runs: Vec<Run>,
}

impl ComposeBlock {
    pub fn paragraph(runs: Vec<Run>) -> Self {
        Self {
            kind: BlockKind::Paragraph,
            quote: 0,
            size: FontSize::Normal,
            align: TextAlign::Left,
            runs,
        }
    }

    pub fn empty() -> Self {
        Self::paragraph(Vec::new())
    }

    /// The text of the block, images as `IMAGE_CHAR`. Positions in the block
    /// are byte positions in this text.
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    pub fn length(&self) -> usize {
        self.runs.iter().map(|run| run.text.len()).sum()
    }

    pub fn is_preserved(&self) -> bool {
        matches!(self.kind, BlockKind::Preserved { .. })
    }

    /// Without text, without image. A preserved block is never empty.
    pub fn is_empty(&self) -> bool {
        !self.is_preserved() && self.runs.iter().all(|run| run.text.is_empty())
    }

    /// Merge neighbors with the same style, drop empty runs. After every
    /// change: otherwise a paragraph falls apart into a hundred runs while
    /// typing.
    pub fn normalize(&mut self) {
        let mut new: Vec<Run> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if run.text.is_empty() {
                continue;
            }
            match new.last_mut() {
                Some(last) if last.same_style(&run) => {
                    last.text.push_str(&run.text);
                }
                _ => new.push(run),
            }
        }
        self.runs = new;
    }

    /// The text as a sequence of (run, byte start in the block).
    pub fn runs_with_start(&self) -> impl Iterator<Item = (usize, &Run)> {
        let mut start = 0;
        self.runs.iter().map(move |run| {
            let here = start;
            start += run.text.len();
            (here, run)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeDocument {
    /// Never empty: a document without text has one empty paragraph.
    pub blocks: Vec<ComposeBlock>,
}

impl Default for ComposeDocument {
    fn default() -> Self {
        Self {
            blocks: vec![ComposeBlock::empty()],
        }
    }
}

impl ComposeDocument {
    /// Without own content: only empty paragraphs.
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(ComposeBlock::is_empty)
    }

    /// Keeps the invariant: at least one block, runs in order.
    pub fn normalize(&mut self) {
        for block in &mut self.blocks {
            block.normalize();
        }
        if self.blocks.is_empty() {
            self.blocks.push(ComposeBlock::empty());
        }
    }

    /// The inline images the document points to, in their order.
    pub fn images(&self) -> Vec<&InlineImage> {
        self.blocks
            .iter()
            .flat_map(|block| block.runs.iter())
            .filter_map(|run| run.image.as_ref())
            .collect()
    }

    /// The number of every block in a numbered list (otherwise `None`).
    /// Counting is per quote depth and level; a block that is not a list
    /// item ends the list, a shallower item restarts the deeper ones.
    pub fn numbers(&self) -> Vec<Option<u32>> {
        let mut counter: Vec<(u32, u32, bool, u32)> = Vec::new(); // (quote, level, numbered, count)
        let mut out = Vec::with_capacity(self.blocks.len());
        for block in &self.blocks {
            let Some(depth) = block.kind.list_level() else {
                counter.clear();
                out.push(None);
                continue;
            };
            let numbered = matches!(block.kind, BlockKind::Numbered { .. });
            counter.retain(|(quote, e, _, _)| *quote == block.quote && *e <= depth);
            match counter.iter_mut().find(|(_, e, _, _)| *e == depth) {
                Some(entry) if entry.2 == numbered => entry.3 += 1,
                Some(entry) => *entry = (block.quote, depth, numbered, 1),
                None => counter.push((block.quote, depth, numbered, 1)),
            }
            let number = counter
                .iter()
                .find(|(_, e, _, _)| *e == depth)
                .map_or(1, |entry| entry.3);
            out.push(numbered.then_some(number));
        }
        out
    }

    /// The text version for `text/plain`: lists as "- " and "1. ", links as
    /// "Text <url>", quotes with "> ", images as "[alt text]".
    pub fn as_text(&self) -> String {
        let numbers = self.numbers();
        let mut rows: Vec<String> = Vec::new();
        for (block, number) in self.blocks.iter().zip(numbers) {
            let quote = ">".repeat(block.quote as usize);
            let quote = if quote.is_empty() {
                String::new()
            } else {
                format!("{quote} ")
            };
            if let BlockKind::Preserved { html } = &block.kind {
                for row in crate::signature::text_version(html).lines() {
                    rows.push(format!("{quote}{row}").trim_end().to_owned());
                }
                continue;
            }
            let mut content = String::new();
            for run in &block.runs {
                if let Some(image) = &run.image {
                    let old = image.old.trim();
                    content.push_str(&format!(
                        "[{}]",
                        if old.is_empty() {
                            mail_texts::image_placeholder()
                        } else {
                            old
                        }
                    ));
                    continue;
                }
                content.push_str(&run.text);
                if let Some(target) = &run.link {
                    let without = target.strip_prefix("mailto:").unwrap_or(target);
                    if run.text.trim() != target && run.text.trim() != without {
                        content.push_str(&format!(" <{target}>"));
                    }
                }
            }
            let (first, following) = match &block.kind {
                BlockKind::Bullet { depth } => {
                    let indent = "  ".repeat(*depth as usize);
                    (format!("{indent}- "), format!("{indent}  "))
                }
                BlockKind::Numbered { depth } => {
                    let indent = "  ".repeat(*depth as usize);
                    let marker = format!("{}. ", number.unwrap_or(1));
                    let next = " ".repeat(marker.len());
                    (format!("{indent}{marker}"), format!("{indent}{next}"))
                }
                _ => (String::new(), String::new()),
            };
            for (position, row) in content.split('\n').enumerate() {
                let front = if position == 0 { &first } else { &following };
                rows.push(format!("{quote}{front}{row}").trim_end().to_owned());
            }
        }
        // Empty lines at the end carry nothing.
        while rows.last().is_some_and(|row| row.trim().is_empty()) {
            rows.pop();
        }
        rows.join("\n")
    }

    /// A document from plain text: every line a paragraph, lines indented
    /// with ">" as a quote. For an original without HTML and for a draft
    /// that was started as "Nur Text".
    pub fn from_text(text: &str) -> Self {
        let mut blocks = Vec::new();
        for row in text.replace("\r\n", "\n").split('\n') {
            let mut quote = 0;
            let mut rest = row;
            while let Some(next) = rest.strip_prefix('>') {
                quote += 1;
                rest = next.strip_prefix(' ').unwrap_or(next);
            }
            let mut block = ComposeBlock::paragraph(vec![Run::text(rest)]);
            block.quote = quote;
            block.normalize();
            blocks.push(block);
        }
        let mut document = Self { blocks };
        document.normalize();
        document
    }

    /// Plain text as it is pasted: every line a paragraph, nothing else.
    /// ">" at the start of a line stays text.
    pub fn from_plain_text(text: &str) -> Self {
        let blocks = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(|row| {
                let mut block = ComposeBlock::paragraph(vec![Run::text(row.replace('\t', "    "))]);
                block.normalize();
                block
            })
            .collect();
        let mut document = Self { blocks };
        document.normalize();
        document
    }

    /// Where the quote begins — an HTML signature goes above it. The same
    /// rule as `signature::quote_start` on the text: the header of a
    /// forward, otherwise the block of quoted paragraphs at the end together
    /// with the attribution before it, if it ends in ":". Without a quote,
    /// the length.
    pub fn quote_start(&self) -> usize {
        self.quote_start_if(|block| block.quote > 0)
    }

    /// [`Self::quote_start`] with another rule for what is quoted.
    pub(crate) fn quote_start_if(&self, is_quoted: impl Fn(&ComposeBlock) -> bool) -> usize {
        if let Some(position) = self
            .blocks
            .iter()
            .position(|block| is_forward_header(&block.text()))
        {
            return position;
        }
        let mut first = self.blocks.len();
        let mut quoted = false;
        while first > 0 {
            let block = &self.blocks[first - 1];
            if is_quoted(block) {
                quoted = true;
            } else if !block.is_empty() {
                break;
            }
            first -= 1;
        }
        if !quoted {
            return self.blocks.len();
        }
        while first < self.blocks.len() && self.blocks[first].is_empty() {
            first += 1;
        }
        if first > 0 && self.blocks[first - 1].text().trim_end().ends_with(':') {
            first -= 1;
        }
        first
    }
}

/// Whether a line is the one above a forwarded message, as the UIs write it
/// (`mail_texts::forward_header`). In either language: a draft started in
/// English stays one when the app is switched to German.
pub fn is_forward_header(line: &str) -> bool {
    let line = line.trim();
    [mail_texts::Language::German, mail_texts::Language::English]
        .into_iter()
        .any(|language| line == mail_texts::forward_header_in(language))
}

/// The document a reply or forward starts with: an empty line to write in,
/// the signature (plain text, if the account has one), the attribution and
/// the original — one quote level deeper when replying.
///
/// The attribution ("Am 15.12.2026 um 10:00 schrieb …:" or the header of a
/// forward) is built by the UI, because it formats the date with its own
/// means. Here it arrives line by line.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn quote_document(
    response: bool,
    signature: Option<String>,
    attribution: String,
    original: ComposeDocument,
) -> ComposeDocument {
    let mut blocks = vec![ComposeBlock::empty()];
    if let Some(signature) = signature.filter(|text| !text.trim().is_empty()) {
        blocks.push(ComposeBlock::empty());
        for row in signature.split('\n') {
            blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
        }
    }
    blocks.push(ComposeBlock::empty());
    for row in attribution.trim_end_matches('\n').split('\n') {
        blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
    }
    if !response {
        blocks.push(ComposeBlock::empty());
    }
    // Empty paragraphs at the start and end of the original carry nothing.
    let mut original = original.blocks;
    while original.last().is_some_and(ComposeBlock::is_empty) {
        original.pop();
    }
    let start = original
        .iter()
        .position(|b| !b.is_empty())
        .unwrap_or(original.len());
    for mut block in original.into_iter().skip(start) {
        if response {
            block.quote += 1;
        }
        blocks.push(block);
    }
    let mut document = ComposeDocument { blocks };
    document.normalize();
    document
}

/// The plain-text signature with its separator as lines, as `quote_document`
/// expects it — or for a new mail.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn new_document(signature: Option<String>) -> ComposeDocument {
    let mut blocks = vec![ComposeBlock::empty()];
    if let Some(signature) = signature.filter(|text| !text.trim().is_empty()) {
        blocks.push(ComposeBlock::empty());
        for row in signature.split('\n') {
            blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
        }
    }
    let mut document = ComposeDocument { blocks };
    document.normalize();
    document
}

/// For the UIs: HTML (pasted or from a draft) as a document.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_from_html(html: String) -> ComposeDocument {
    from_html(&html)
}

/// For the UIs: the document as HTML (body, without frame).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_to_html(document: ComposeDocument) -> String {
    as_html_body(&document)
}

/// For the UIs: the text version.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_to_text(document: ComposeDocument) -> String {
    document.as_text()
}

/// For the UIs: plain text as a document (">" becomes a quote).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_from_text(text: String) -> ComposeDocument {
    ComposeDocument::from_text(&text)
}

#[cfg(test)]
mod revision_tests;
#[cfg(test)]
mod tests;
