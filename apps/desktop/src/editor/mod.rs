//! Formatted writing (#11452): the editor for mails and signatures.
//!
//! The document is `mail_core::ComposeDocument` — the same model Android and
//! iOS get. It is edited with the pure functions in
//! `mail_core::compose_document::edit`; here is only what a UI has to know
//! itself: where the caret is, how keys and mouse act on it, what can be
//! undone, and how the document gets onto the screen.
//!
//! Drawing uses gpui-base's editor access (`editor_host`): every paragraph
//! goes in as a `BlockNode` with its own key, and back comes, per paragraph,
//! the geometry for hit testing, caret and selection. The editor draws list
//! markers and quote bars itself, so that every line matches exactly one
//! block of the document.

mod boundary;
mod clipboard;
pub(crate) mod pointer;
mod revision;
mod surface;
mod toolbar;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::text::editor_host::{
    BlockNode, Caret, CaretAffinity, FlowPosition, ImageNode, InlineNode, LeafGeometry, LinkMark,
    Paragraph, RenderContext, TextMark,
};
use gpui_kit::component::input::{Escape, InputState};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::compose_document::{
    self as sd, ParagraphFormat, Position, StyleFlag, backspace_at_start, clamp, delete, end,
    insert_document, insert_image, length, remove_at_end, replace, split, typing_style,
};
use mail_core::{
    BlockKind, ComposeBlock, ComposeDocument, ComposeImage, FontSize, TextAlign, TextStyle,
};

pub(crate) use clipboard::OWN_TEXT;
pub(crate) use revision::{NothingToRevise, Revision};
pub(crate) use toolbar::Dropdown;

// Toolbar icons. A selection, not the whole catalog.
gpui_kit::assets::icon_assets!(
    EditorIcons,
    [
        Bold,
        Italic,
        Underline,
        Strikethrough,
        Heading,
        List,
        ListOrdered,
        ListIndentDecrease,
        ListIndentIncrease,
        TextQuote,
        Link,
        ALargeSmall,
        Palette,
        TextAlignStart,
        TextAlignCenter,
        TextAlignEnd,
        RemoveFormatting,
        Image,
        Undo,
        Redo
    ]
);

/// The toolbar icons for the app's asset source.
pub(crate) struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        EditorIcons.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        EditorIcons.list(path)
    }
}

actions!(
    compose_field,
    [
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        LineStart,
        LineEnd,
        Start,
        End,
        PageUp,
        PageDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectToLineStart,
        SelectToLineEnd,
        SelectToStart,
        SelectToEnd,
        SelectAll,
        Backspace,
        Remove,
        DeleteWordBack,
        DeleteWord,
        Enter,
        LineBreak,
        Indent,
        Outdent,
        Copy,
        Cut,
        Paste,
        PasteAsText,
        Undo,
        Redo,
        Bold,
        Italic,
        Underline,
        Link,
        Close
    ]
);

const CONTEXT: &str = "ComposeField";

/// The editor's keys. Once at startup (`main`).
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys(keys());
}

/// The bindings as a list. Without `App`, so that an ordinary test creates
/// every binding once: `KeyBinding::new` aborts on a shortcut GPUI does not
/// know, and only when the app starts.
pub(crate) fn keys() -> Vec<KeyBinding> {
    let k = Some(CONTEXT);
    #[allow(unused_mut)]
    let mut keys = vec![
        KeyBinding::new("left", Left, k),
        KeyBinding::new("right", Right, k),
        KeyBinding::new("up", Up, k),
        KeyBinding::new("down", Down, k),
        KeyBinding::new("ctrl-left", WordLeft, k),
        KeyBinding::new("ctrl-right", WordRight, k),
        KeyBinding::new("home", LineStart, k),
        KeyBinding::new("end", LineEnd, k),
        KeyBinding::new("ctrl-home", Start, k),
        KeyBinding::new("ctrl-end", End, k),
        KeyBinding::new("pageup", PageUp, k),
        KeyBinding::new("pagedown", PageDown, k),
        KeyBinding::new("shift-left", SelectLeft, k),
        KeyBinding::new("shift-right", SelectRight, k),
        KeyBinding::new("shift-up", SelectUp, k),
        KeyBinding::new("shift-down", SelectDown, k),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, k),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, k),
        KeyBinding::new("shift-home", SelectToLineStart, k),
        KeyBinding::new("shift-end", SelectToLineEnd, k),
        KeyBinding::new("ctrl-shift-home", SelectToStart, k),
        KeyBinding::new("ctrl-shift-end", SelectToEnd, k),
        KeyBinding::new(ctrl!("a"), SelectAll, k),
        KeyBinding::new("backspace", Backspace, k),
        KeyBinding::new("shift-backspace", Backspace, k),
        KeyBinding::new("delete", Remove, k),
        KeyBinding::new("ctrl-backspace", DeleteWordBack, k),
        KeyBinding::new("ctrl-delete", DeleteWord, k),
        KeyBinding::new("enter", Enter, k),
        KeyBinding::new("shift-enter", LineBreak, k),
        KeyBinding::new("tab", Indent, k),
        KeyBinding::new("shift-tab", Outdent, k),
        // The menu shows the last shortcut of an action: the common one.
        KeyBinding::new("ctrl-insert", Copy, k),
        KeyBinding::new(ctrl!("c"), Copy, k),
        KeyBinding::new("shift-delete", Cut, k),
        KeyBinding::new(ctrl!("x"), Cut, k),
        KeyBinding::new("shift-insert", Paste, k),
        KeyBinding::new(ctrl!("v"), Paste, k),
        KeyBinding::new(ctrl!("shift-v"), PasteAsText, k),
        KeyBinding::new(ctrl!("z"), Undo, k),
        KeyBinding::new(ctrl!("shift-z"), Redo, k),
        KeyBinding::new(ctrl!("y"), Redo, k),
        KeyBinding::new(ctrl!("b"), Bold, k),
        KeyBinding::new(ctrl!("i"), Italic, k),
        KeyBinding::new(ctrl!("u"), Underline, k),
        KeyBinding::new(ctrl!("k"), Link, k),
        KeyBinding::new("escape", Close, Some("ComposeFrame && Dropdown")),
    ];
    // On the Mac, Option (⌥) jumps over words and Command (⌘) to the ends of
    // lines and text. The Ctrl keys above stay valid there as well; what is
    // bound with `ctrl!` is already ⌘ on the Mac.
    #[cfg(target_os = "macos")]
    keys.extend([
        KeyBinding::new("alt-left", WordLeft, k),
        KeyBinding::new("alt-right", WordRight, k),
        KeyBinding::new("cmd-left", LineStart, k),
        KeyBinding::new("cmd-right", LineEnd, k),
        KeyBinding::new("cmd-up", Start, k),
        KeyBinding::new("cmd-down", End, k),
        KeyBinding::new("alt-shift-left", SelectWordLeft, k),
        KeyBinding::new("alt-shift-right", SelectWordRight, k),
        KeyBinding::new("cmd-shift-left", SelectToLineStart, k),
        KeyBinding::new("cmd-shift-right", SelectToLineEnd, k),
        KeyBinding::new("cmd-shift-up", SelectToStart, k),
        KeyBinding::new("cmd-shift-down", SelectToEnd, k),
        KeyBinding::new("alt-backspace", DeleteWordBack, k),
        KeyBinding::new("alt-delete", DeleteWord, k),
    ]);
    keys
}

/// What the editor reports to the outside.
pub(crate) enum ComposeEvent {
    /// The document has changed (not the selection).
    Changed,
    /// Something did not quite work out when pasting (foreign images, scripts …).
    Hint(String),
}

impl EventEmitter<ComposeEvent> for ComposeField {}

/// Size of the body text in the editor, as the mail mostly gets it at the
/// recipient. Small and large get their pixels from the core.
const NORMAL: f32 = 14.0;
/// How far one list level indents.
const INDENT: f32 = 22.0;
/// "Zurück" takes back at most this many states.
const HISTORY_MAX: usize = 200;
/// What is typed within this time is one step when undoing.
const TYPING_GROUP: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq)]
struct State {
    document: ComposeDocument,
    anchor: Position,
    header: Position,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Typing,
    Delete,
    Other,
}

#[derive(Default)]
struct History {
    back: Vec<State>,
    forward: Vec<State>,
    last: Option<(Group, Instant, Position)>,
}

impl History {
    /// Saves `before`, before something changes — unless it only continues
    /// typing at the same position.
    fn save(&mut self, before: &State, group: Group) {
        let now = Instant::now();
        let continuation = matches!(
            self.last,
            Some((last, when, where_)) if last == group
                && group != Group::Other
                && now.duration_since(when) < TYPING_GROUP
                && where_ == before.header
                && before.anchor == before.header
        );
        if !continuation {
            self.back.push(before.clone());
            if self.back.len() > HISTORY_MAX {
                self.back.remove(0);
            }
        }
        self.forward.clear();
        self.last = Some((group, now, before.header));
    }

    fn after(&mut self, header: Position) {
        if let Some((_, _, where_)) = self.last.as_mut() {
            *where_ = header;
        }
    }

    fn interrupt(&mut self) {
        self.last = None;
    }
}

/// Where what stood on the screen, from the last frame.
#[derive(Default)]
pub(super) struct Geometry {
    /// Per text block (key: block number) the layout of its characters.
    paginate: HashMap<u64, LeafGeometry>,
    /// Per block the line it takes up.
    lines: Vec<Bounds<Pixels>>,
    /// How far the text was scrolled in that frame.
    scrolled: Pixels,
}

/// A rendered block, as long as it does not change.
struct Node {
    block: ComposeBlock,
    node: BlockNode,
}

/// An image in the text, with its bytes and what GPUI draws.
#[derive(Clone)]
struct ImageData {
    image: ComposeImage,
    drawing: Arc<Image>,
}

pub(crate) struct ComposeField {
    document: ComposeDocument,
    anchor: Position,
    header: Position,
    /// Which side of a soft wrap the caret is on.
    page: CaretAffinity,
    /// How the next text is typed (after Ctrl+B without a selection).
    tip: Option<TextStyle>,
    /// When the last input came — for the measurement "key press to drawn"
    /// (log `rustymail::editor`, level debug).
    pub(super) input_since: Option<Instant>,
    /// When drawing after this input began.
    pub(super) draw_since: Option<Instant>,
    /// What the input method is composing right now.
    flagged: Option<(Position, Position)>,
    history: History,
    images: HashMap<String, ImageData>,
    /// Content IDs the host has not saved yet.
    new: Vec<String>,
    /// The images as a map for drawing; new whenever something changes.
    image_source: Arc<HashMap<String, Arc<Image>>>,
    geometry: Rc<RefCell<Geometry>>,
    node: RefCell<Vec<Option<Node>>>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// Vertical movement keeps the column, even across short lines.
    column: Option<Pixels>,
    /// Bring the caret into view with the next frame.
    show: bool,
    /// The mouse is dragging out a selection.
    drag: Option<pointer::Drag>,
    plain_text: bool,
    placeholder: SharedString,
    pub(crate) dropdown: Option<Dropdown>,
    /// The second toolbar row ("Aa"): the formats one needs now and then.
    pub(crate) more_formats: bool,
    /// Shown at the quote boundary: the signature in the compose form.
    boundary_slot: Option<AnyView>,
    /// At the right end of the toolbar: the assistant's buttons.
    toolbar_slot: Option<AnyView>,
    /// Between toolbar and text: what the assistant is doing or suggests.
    panel_slot: Option<AnyView>,
    /// The quote below the boundary is folded away.
    quote_folded: bool,
    link_field: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl ComposeField {
    pub(crate) fn new(
        document: ComposeDocument,
        images: Vec<ComposeImage>,
        plain_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let link_field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mail_texts::link_target_placeholder())
        });
        let subscriptions = vec![cx.subscribe_in(&link_field, window, toolbar::link_field_event)];
        let mut field = Self {
            document: ComposeDocument::default(),
            anchor: Position::default(),
            header: Position::default(),
            page: CaretAffinity::Downstream,
            tip: None,
            input_since: None,
            draw_since: None,
            flagged: None,
            history: History::default(),
            images: HashMap::new(),
            new: Vec::new(),
            image_source: Arc::default(),
            geometry: Rc::default(),
            node: RefCell::default(),
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            column: None,
            show: false,
            drag: None,
            plain_text,
            placeholder: mail_texts::message_placeholder().into(),
            dropdown: None,
            more_formats: false,
            boundary_slot: None,
            toolbar_slot: None,
            panel_slot: None,
            quote_folded: false,
            link_field,
            _subscriptions: subscriptions,
        };
        field.images_too(images, false);
        field.set_document(document, cx);
        field
    }

    pub(crate) fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub(crate) fn document(&self) -> &ComposeDocument {
        &self.document
    }

    /// Replaces the document; the history starts over, the caret is at the top.
    pub(crate) fn set_document(&mut self, mut document: ComposeDocument, cx: &mut Context<Self>) {
        if document.blocks.is_empty() {
            document = ComposeDocument::default();
        }
        if self.plain_text {
            document = to_plain_text(&document);
        }
        self.document = document;
        self.anchor = Position::default();
        self.header = Position::default();
        self.history = History::default();
        self.node.borrow_mut().clear();
        self.flagged = None;
        self.tip = None;
        cx.notify();
    }

    pub(crate) fn is_plain_text(&self) -> bool {
        self.plain_text
    }

    /// "Nur Text": formatting, lists and images go away, ">" stays as a
    /// character. Back to "Formatiert", ">" becomes a quote again. Can be
    /// undone.
    pub(crate) fn set_plain_text(&mut self, plain_text: bool, cx: &mut Context<Self>) {
        if self.plain_text == plain_text {
            return;
        }
        self.history.save(&self.state(), Group::Other);
        self.plain_text = plain_text;
        self.document = if plain_text {
            to_plain_text(&self.document)
        } else {
            ComposeDocument::from_text(&self.document.as_text())
        };
        self.anchor = Position::default();
        self.header = Position::default();
        self.dropdown = None;
        self.node.borrow_mut().clear();
        cx.emit(ComposeEvent::Changed);
        cx.notify();
    }

    /// Images that were inserted and are not yet saved with the draft or the
    /// signature. After this they count as saved.
    pub(crate) fn take_new_images(&mut self) -> Vec<ComposeImage> {
        std::mem::take(&mut self.new)
            .into_iter()
            .filter_map(|cid| self.images.get(&cid).map(|data| data.image.clone()))
            .collect()
    }

    /// Saving failed: try again next time.
    pub(crate) fn return_images(&mut self, images: &[ComposeImage]) {
        for image in images {
            if !self.new.contains(&image.content_id) {
                self.new.push(image.content_id.clone());
            }
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Loads a saved document with its images — they count as already
    /// saved.
    pub(crate) fn load(
        &mut self,
        document: ComposeDocument,
        images: Vec<ComposeImage>,
        cx: &mut Context<Self>,
    ) {
        self.new.clear();
        self.images.clear();
        self.image_source = Arc::default();
        self.images_too(images, false);
        self.set_document(document, cx);
    }

    /// Images not saved anywhere yet (from inserted HTML).
    pub(crate) fn images_as_new(&mut self, images: Vec<ComposeImage>) {
        self.images_too(images, true);
    }

    fn images_too(&mut self, images: Vec<ComposeImage>, new: bool) {
        if images.is_empty() {
            return;
        }
        for image in images {
            let Some(format) = image_format(&image.media_type) else {
                continue;
            };
            let drawing = Arc::new(Image::from_bytes(format, image.content.clone()));
            if new && !self.new.contains(&image.content_id) {
                self.new.push(image.content_id.clone());
            }
            self.images
                .insert(image.content_id.clone(), ImageData { image, drawing });
        }
        self.image_source = Arc::new(
            self.images
                .iter()
                .map(|(cid, data)| (cid.clone(), data.drawing.clone()))
                .collect(),
        );
    }

    // ----- Selection -----------------------------------------------------

    fn state(&self) -> State {
        State {
            document: self.document.clone(),
            anchor: self.anchor,
            header: self.header,
        }
    }

    fn ordered(&self) -> (Position, Position) {
        if self.anchor <= self.header {
            (self.anchor, self.header)
        } else {
            (self.header, self.anchor)
        }
    }

    fn has_selection(&self) -> bool {
        self.anchor != self.header
    }

    fn set_selection(&mut self, anchor: Position, header: Position, cx: &mut Context<Self>) {
        self.anchor = clamp(&self.document, anchor);
        self.header = clamp(&self.document, header);
        self.unfold_for(self.anchor.block.max(self.header.block));
        self.tip = None;
        self.flagged = None;
        self.show = true;
        self.history.interrupt();
        cx.notify();
    }

    fn move_cursor(&mut self, target: Position, select: bool, cx: &mut Context<Self>) {
        let anchor = if select { self.anchor } else { target };
        self.page = CaretAffinity::Downstream;
        self.set_selection(anchor, target, cx);
        if select {
            self.offer_selection(cx);
        }
    }

    // ----- Changing ------------------------------------------------------

    /// Changes the document: saves the state before, puts the caret where
    /// `change` returns, and reports the change.
    fn change(
        &mut self,
        group: Group,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ComposeDocument, Position, Position) -> Position,
    ) {
        let before = self.state();
        let (from, until) = self.ordered();
        let position = change(&mut self.document, from, until);
        if self.document == before.document {
            // Nothing changed (backspace at the start): only the caret.
            self.set_selection(position, position, cx);
            return;
        }
        if self.document.blocks.is_empty() {
            self.document = ComposeDocument::default();
        }
        self.history.save(&before, group);
        let position = clamp(&self.document, position);
        self.anchor = position;
        self.header = position;
        self.history.after(position);
        self.flagged = None;
        self.column = None;
        self.show = true;
        cx.emit(ComposeEvent::Changed);
        cx.notify();
    }

    /// Changes the style of the selection (bold, list …); the selection stays.
    fn styles(
        &mut self,
        cx: &mut Context<Self>,
        styles: impl FnOnce(&mut ComposeDocument, Position, Position),
    ) {
        if self.plain_text {
            return;
        }
        let before = self.state();
        let (from, until) = self.ordered();
        styles(&mut self.document, from, until);
        if self.document == before.document {
            return;
        }
        self.history.save(&before, Group::Other);
        self.anchor = clamp(&self.document, self.anchor);
        self.header = clamp(&self.document, self.header);
        cx.emit(ComposeEvent::Changed);
        cx.notify();
    }

    /// Text in place of the selection; line breaks split the paragraph.
    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let markup = match &self.tip {
            Some(tip) => tip.clone(),
            None => typing_style(&self.document, self.ordered().0),
        };
        let tip = self.tip.take();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.change(Group::Typing, cx, |document, from, until| {
            let mut position = delete(document, from, until);
            for (index, line) in text.split('\n').enumerate() {
                if index > 0 {
                    position = split(document, position);
                }
                position = replace(document, position, position, line, &markup);
            }
            position
        });
        // Whoever types after Ctrl+B without a selection keeps typing bold —
        // until the next movement.
        if text.is_empty() {
            self.tip = tip;
        }
    }

    pub(crate) fn feature(&mut self, feature: StyleFlag, cx: &mut Context<Self>) {
        if self.plain_text {
            return;
        }
        if !self.has_selection() {
            let mut tip = self
                .tip
                .clone()
                .unwrap_or_else(|| typing_style(&self.document, self.header));
            let value = !feature.to(&tip);
            feature.set(&mut tip, value);
            self.tip = Some(tip);
            cx.notify();
            return;
        }
        self.styles(cx, |document, from, until| {
            sd::toggle_style_flag(document, from, until, feature);
        });
    }

    /// Whether the feature is on — for the toolbar.
    pub(crate) fn feature_on(&self, feature: StyleFlag) -> bool {
        if !self.has_selection() {
            let tip = self
                .tip
                .clone()
                .unwrap_or_else(|| typing_style(&self.document, self.header));
            return feature.to(&tip);
        }
        let (from, until) = self.ordered();
        sd::style_flag_everywhere(&self.document, from, until, feature)
    }

    pub(crate) fn paragraph_style(&self) -> Option<ParagraphFormat> {
        let (from, until) = self.ordered();
        sd::paragraph_format(&self.document, from, until)
    }

    pub(crate) fn set_paragraph_style(&mut self, form: ParagraphFormat, cx: &mut Context<Self>) {
        self.styles(cx, |document, from, until| {
            sd::set_paragraph_format(document, from, until, form)
        });
    }

    pub(crate) fn indent(&mut self, direction: i32, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        self.styles(cx, |document, from, until| {
            changed = sd::indent(document, from, until, direction);
        });
        changed
    }

    pub(crate) fn toggle_quote(&mut self, cx: &mut Context<Self>) {
        self.styles(cx, sd::toggle_quote);
    }

    pub(crate) fn in_quote(&self) -> bool {
        self.document
            .blocks
            .get(self.header.block)
            .is_some_and(|block| block.quote > 0)
    }

    pub(crate) fn size(&self) -> FontSize {
        self.document
            .blocks
            .get(self.header.block)
            .map_or(FontSize::Normal, |block| block.size)
    }

    pub(crate) fn set_size(&mut self, size: FontSize, cx: &mut Context<Self>) {
        self.styles(cx, |document, from, until| {
            sd::set_size(document, from, until, size)
        });
    }

    pub(crate) fn alignment(&self) -> TextAlign {
        self.document
            .blocks
            .get(self.header.block)
            .map_or(TextAlign::Left, |block| block.align)
    }

    pub(crate) fn set_alignment(&mut self, alignment: TextAlign, cx: &mut Context<Self>) {
        self.styles(cx, |document, from, until| {
            sd::set_align(document, from, until, alignment)
        });
    }

    pub(crate) fn set_color(&mut self, color: Option<String>, cx: &mut Context<Self>) {
        if !self.has_selection() {
            if self.plain_text {
                return;
            }
            let mut tip = self
                .tip
                .clone()
                .unwrap_or_else(|| typing_style(&self.document, self.header));
            tip.color = color;
            self.tip = Some(tip);
            cx.notify();
            return;
        }
        self.styles(cx, |document, from, until| {
            sd::set_color(document, from, until, color)
        });
    }

    pub(crate) fn remove_formatting(&mut self, cx: &mut Context<Self>) {
        self.tip = None;
        self.styles(cx, sd::clear_formatting);
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.history.back.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.history.forward.is_empty()
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.history.back.pop() else {
            return;
        };
        self.history.forward.push(self.state());
        self.set_state(state, cx);
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.history.forward.pop() else {
            return;
        };
        self.history.back.push(self.state());
        self.set_state(state, cx);
    }

    fn set_state(&mut self, state: State, cx: &mut Context<Self>) {
        self.document = state.document;
        self.anchor = clamp(&self.document, state.anchor);
        self.header = clamp(&self.document, state.header);
        self.history.interrupt();
        self.flagged = None;
        self.tip = None;
        self.show = true;
        cx.emit(ComposeEvent::Changed);
        cx.notify();
    }

    /// An image in place of the selection.
    pub(crate) fn insert_image(&mut self, embedded: sd::EmbeddedImage, cx: &mut Context<Self>) {
        if self.plain_text {
            return;
        }
        let inline = embedded.inline.clone();
        self.images_too(vec![embedded.image], true);
        self.change(Group::Other, cx, |document, from, until| {
            insert_image(document, from, until, inline)
        });
    }

    /// A whole document (from the clipboard) in place of the selection.
    fn insert_document(
        &mut self,
        mut paste: ComposeDocument,
        images: Vec<ComposeImage>,
        cx: &mut Context<Self>,
    ) {
        if self.plain_text {
            paste = to_plain_text(&paste);
        } else {
            self.images_too(images, true);
        }
        if paste.blocks.is_empty() {
            return;
        }
        self.change(Group::Other, cx, |document, from, until| {
            insert_document(document, from, until, paste)
        });
    }

    /// The link at the caret or around the selection.
    pub(crate) fn link_here(&self) -> Option<String> {
        let (from, until) = self.ordered();
        if from == until {
            return sd::link_range(&self.document, from).map(|(_, _, target)| target);
        }
        let markup = sd::style_at(&self.document, until);
        markup.link
    }

    /// Sets (or with `None` removes) the link. Without a selection it applies
    /// to the link at the caret — or the target itself is inserted.
    pub(crate) fn set_link(&mut self, target: Option<String>, cx: &mut Context<Self>) -> bool {
        if self.plain_text {
            return false;
        }
        let (mut from, mut until) = self.ordered();
        if from == until
            && let Some((a, b, _)) = sd::link_range(&self.document, from)
        {
            from = a;
            until = b;
        }
        if from == until {
            let Some(target) = target.as_deref().and_then(sd::complete_link) else {
                return target.is_none();
            };
            let text = target.strip_prefix("mailto:").unwrap_or(&target).to_owned();
            let markup = TextStyle {
                link: Some(target.clone()),
                ..typing_style(&self.document, from)
            };
            self.change(Group::Other, cx, |document, a, b| {
                replace(document, a, b, &text, &markup)
            });
            return true;
        }
        let mut set = true;
        self.anchor = from;
        self.header = until;
        self.styles(cx, |document, from, until| {
            set = sd::set_link(document, from, until, target);
        });
        set
    }

    // ----- Movement ------------------------------------------------------

    fn block_text(&self, block: usize) -> Option<&ComposeBlock> {
        self.document.blocks.get(block)
    }

    fn next_position(&self, position: Position) -> Position {
        let Some(block) = self.block_text(position.block) else {
            return position;
        };
        let block_len = length(block);
        if position.byte < block_len {
            if block.is_preserved() {
                return Position::new(position.block, 1);
            }
            let text = block.text();
            let further = text[position.byte..]
                .chars()
                .next()
                .map_or(block_len, |chars| position.byte + chars.len_utf8());
            return Position::new(position.block, further);
        }
        if position.block + 1 < self.document.blocks.len() {
            Position::new(position.block + 1, 0)
        } else {
            position
        }
    }

    fn previous(&self, position: Position) -> Position {
        if position.byte > 0 {
            let Some(block) = self.block_text(position.block) else {
                return position;
            };
            if block.is_preserved() {
                return Position::new(position.block, 0);
            }
            let text = block.text();
            let back = text[..position.byte.min(text.len())]
                .chars()
                .next_back()
                .map_or(0, |chars| position.byte - chars.len_utf8());
            return Position::new(position.block, back);
        }
        if position.block > 0 {
            let block = position.block - 1;
            Position::new(block, length(&self.document.blocks[block]))
        } else {
            position
        }
    }

    fn word_right(&self, position: Position) -> Position {
        let Some(block) = self.block_text(position.block) else {
            return position;
        };
        if block.is_preserved() || position.byte >= length(block) {
            return self.next_position(position);
        }
        let text = block.text();
        let rest = &text[position.byte..];
        let mut positions = rest.char_indices().peekable();
        // First over separators, then over the word.
        while let Some((_, chars)) = positions.peek() {
            if is_word_char(*chars) {
                break;
            }
            positions.next();
        }
        while let Some((_, chars)) = positions.peek() {
            if !is_word_char(*chars) {
                break;
            }
            positions.next();
        }
        let further = positions.peek().map_or(rest.len(), |(i, _)| *i);
        Position::new(position.block, position.byte + further)
    }

    fn word_left(&self, position: Position) -> Position {
        let Some(block) = self.block_text(position.block) else {
            return position;
        };
        if block.is_preserved() || position.byte == 0 {
            return self.previous(position);
        }
        let text = block.text();
        let preceding = &text[..position.byte.min(text.len())];
        let mut positions = preceding.char_indices().rev().peekable();
        while let Some((_, chars)) = positions.peek() {
            if is_word_char(*chars) {
                break;
            }
            positions.next();
        }
        let mut start = 0;
        while let Some((i, chars)) = positions.peek() {
            if !is_word_char(*chars) {
                start = i + chars.len_utf8();
                break;
            }
            start = *i;
            positions.next();
        }
        Position::new(position.block, start)
    }

    /// The word around the position (double click).
    fn word_at(&self, position: Position) -> (Position, Position) {
        let Some(block) = self.block_text(position.block) else {
            return (position, position);
        };
        if block.is_preserved() {
            return (
                Position::new(position.block, 0),
                Position::new(position.block, 1),
            );
        }
        let text = block.text();
        let byte = position.byte.min(text.len());
        let start = text[..byte]
            .char_indices()
            .rev()
            .take_while(|(_, chars)| is_word_char(*chars))
            .last()
            .map_or(byte, |(i, _)| i);
        let doc_end = text[byte..]
            .char_indices()
            .take_while(|(_, chars)| is_word_char(*chars))
            .last()
            .map_or(byte, |(i, chars)| byte + i + chars.len_utf8());
        (
            Position::new(position.block, start),
            Position::new(position.block, doc_end),
        )
    }

    /// Where the caret is on the screen: top left and height.
    fn mark_place(&self, position: Position) -> Option<(Point<Pixels>, Pixels)> {
        let geometry = self.geometry.borrow();
        let block = self.document.blocks.get(position.block)?;
        if block.is_preserved() {
            let line = *geometry.lines.get(position.block)?;
            let x = if position.byte == 0 {
                line.left()
            } else {
                line.right()
            };
            return Some((point(x, line.top()), line.size.height));
        }
        match geometry.paginate.get(&(position.block as u64)) {
            Some(sheet) => {
                let caret = Caret {
                    index: position.byte.min(sheet.len()),
                    affinity: self.page,
                };
                // The font sits in the middle of the line; if the line is taller
                // (an image in it), the caret would otherwise float above the text.
                let height = sheet.caret_height();
                let place = sheet.position_for_caret(caret);
                let gap = ((sheet.line_height() - height) / 2.0).max(px(0.0));
                Some((point(place.x, place.y + gap), height))
            }
            None => {
                let line = *geometry.lines.get(position.block)?;
                Some((line.origin, px(NORMAL * 1.2)))
            }
        }
    }

    /// The position under a point in the window.
    fn position_at(&self, dot: Point<Pixels>) -> Position {
        let geometry = self.geometry.borrow();
        let count = self.document.blocks.len().min(geometry.lines.len());
        if count == 0 {
            return Position::default();
        }
        let block = geometry.lines[..count]
            .iter()
            .position(|line| dot.y < line.bottom())
            .unwrap_or(count - 1);
        let b = &self.document.blocks[block];
        if b.is_preserved() {
            let line = geometry.lines[block];
            return Position::new(block, usize::from(dot.x >= line.center().x));
        }
        match geometry.paginate.get(&(block as u64)) {
            Some(sheet) => Position::new(block, sheet.index_for_position(dot).min(length(b))),
            None => Position::new(block, 0),
        }
    }

    /// One line up or down, in the same column.
    fn vertical(&mut self, direction: f32, lines: f32) -> Position {
        let Some((place, height)) = self.mark_place(self.header) else {
            return self.header;
        };
        let x = *self.column.get_or_insert(place.x);
        // Half a line beyond the caret hits the line above or below, even
        // across paragraph spacing.
        let line = height.max(px(10.0)) * 1.3;
        let further = line * (lines - 1.0).max(0.0) + line * 0.6;
        let target_y = if direction < 0.0 {
            place.y - further
        } else {
            place.y + height + further
        };
        let target = self.position_at(point(x, target_y));
        // At the very top or bottom: to the start or the end.
        if target == self.header {
            return if direction < 0.0 {
                if self.header.block == 0 {
                    Position::default()
                } else {
                    self.header
                }
            } else if self.header.block + 1 >= self.document.blocks.len() {
                end(&self.document)
            } else {
                self.header
            };
        }
        target
    }

    /// Start or end of the visible line the caret is on.
    fn line_margin(&self, to_end: bool) -> Position {
        let position = self.header;
        let Some(block) = self.block_text(position.block) else {
            return position;
        };
        if block.is_preserved() {
            return Position::new(position.block, usize::from(to_end));
        }
        let geometry = self.geometry.borrow();
        let Some(sheet) = geometry.paginate.get(&(position.block as u64)) else {
            return Position::new(position.block, if to_end { length(block) } else { 0 });
        };
        let caret = Caret {
            index: position.byte.min(sheet.len()),
            affinity: self.page,
        };
        let place = sheet.position_for_caret(caret);
        let middle = place.y + sheet.caret_height() * 0.5;
        let margin = sheet.bounds();
        let x = if to_end {
            margin.right() + px(1000.0)
        } else {
            margin.left() - px(1000.0)
        };
        let index = sheet.caret_for_position(point(x, middle)).index;
        Position::new(position.block, index.min(length(block)))
    }

    // ----- Actions -------------------------------------------------------

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.has_selection() {
            self.ordered().0
        } else {
            self.previous(self.header)
        };
        self.column = None;
        self.move_cursor(target, false, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.has_selection() {
            self.ordered().1
        } else {
            self.next_position(self.header)
        };
        self.column = None;
        self.move_cursor(target, false, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(-1.0, 1.0);
        self.move_vertically(target, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(1.0, 1.0);
        self.move_vertically(target, false, cx);
    }

    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        let lines = self.page_rows();
        let target = self.vertical(-1.0, lines);
        self.move_vertically(target, false, cx);
    }

    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        let lines = self.page_rows();
        let target = self.vertical(1.0, lines);
        self.move_vertically(target, false, cx);
    }

    /// A wheel or touchpad scroll over the text stays here when the text has
    /// room to scroll (#1978). GPUI hands the event on to every scroll area
    /// below the pointer: without this the settings page or the compose
    /// form scrolled along and pulled the editor away under the pointer.
    /// This listener runs after the editor's own scrolling, so stopping
    /// here only stops the areas around it.
    fn keep_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        if keeps_scroll(delta, self.scroll.max_offset()) {
            cx.stop_propagation();
        }
        // The wheel while dragging: the pointer now stands over other text.
        if self.drag.is_some() {
            cx.on_next_frame(window, |field, _, cx| field.follow_pointer(cx));
        }
    }

    fn page_rows(&self) -> f32 {
        let height = self.scroll.bounds().size.height;
        (height / px(NORMAL * 1.5)).max(1.0) - 1.0
    }

    fn move_vertically(&mut self, target: Position, select: bool, cx: &mut Context<Self>) {
        let column = self.column;
        self.move_cursor(target, select, cx);
        self.column = column;
    }

    fn word_left_(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.word_left(self.header);
        self.column = None;
        self.move_cursor(target, false, cx);
    }

    fn word_right_(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.word_right(self.header);
        self.column = None;
        self.move_cursor(target, false, cx);
    }

    fn line_start(&mut self, _: &LineStart, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_margin(false);
        self.column = None;
        self.move_cursor(target, false, cx);
    }

    fn line_end(&mut self, _: &LineEnd, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_margin(true);
        self.column = None;
        self.move_cursor(target, false, cx);
        self.page = CaretAffinity::Upstream;
    }

    fn start(&mut self, _: &Start, _: &mut Window, cx: &mut Context<Self>) {
        self.column = None;
        self.move_cursor(Position::default(), false, cx);
    }

    fn end_(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.column = None;
        let target = end(&self.document);
        self.move_cursor(target, false, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.previous(self.header);
        self.column = None;
        self.move_cursor(target, true, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.next_position(self.header);
        self.column = None;
        self.move_cursor(target, true, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(-1.0, 1.0);
        self.move_vertically(target, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(1.0, 1.0);
        self.move_vertically(target, true, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.word_left(self.header);
        self.column = None;
        self.move_cursor(target, true, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.word_right(self.header);
        self.column = None;
        self.move_cursor(target, true, cx);
    }

    fn select_to_line_start(
        &mut self,
        _: &SelectToLineStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.line_margin(false);
        self.column = None;
        self.move_cursor(target, true, cx);
    }

    fn select_to_line_end(&mut self, _: &SelectToLineEnd, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_margin(true);
        self.column = None;
        self.move_cursor(target, true, cx);
        self.page = CaretAffinity::Upstream;
    }

    fn select_to_start(&mut self, _: &SelectToStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(Position::default(), true, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, _: &mut Window, cx: &mut Context<Self>) {
        let target = end(&self.document);
        self.move_cursor(target, true, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_everything(cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() {
            self.change(Group::Delete, cx, delete);
            return;
        }
        let header = self.header;
        if header.byte == 0 {
            self.change(Group::Delete, cx, |document, _, _| {
                backspace_at_start(document, header.block)
            });
            return;
        }
        let from = self.previous(header);
        self.change(Group::Delete, cx, |document, _, _| {
            delete(document, from, header)
        });
    }

    fn remove(&mut self, _: &Remove, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() {
            self.change(Group::Delete, cx, delete);
            return;
        }
        let header = self.header;
        let at_end = self
            .block_text(header.block)
            .is_some_and(|block| header.byte >= length(block));
        if at_end {
            self.change(Group::Delete, cx, |document, _, _| {
                remove_at_end(document, header.block)
            });
            return;
        }
        let until = self.next_position(header);
        self.change(Group::Delete, cx, |document, _, _| {
            delete(document, header, until)
        });
    }

    fn delete_word_back(
        &mut self,
        _: &DeleteWordBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_selection() || self.header.byte == 0 {
            return self.backspace(&Backspace, window, cx);
        }
        let header = self.header;
        let from = self.word_left(header);
        self.change(Group::Other, cx, |document, _, _| {
            delete(document, from, header)
        });
    }

    fn delete_word(&mut self, _: &DeleteWord, window: &mut Window, cx: &mut Context<Self>) {
        let at_end = self
            .block_text(self.header.block)
            .is_some_and(|block| self.header.byte >= length(block));
        if self.has_selection() || at_end {
            return self.remove(&Remove, window, cx);
        }
        let header = self.header;
        let until = self.word_right(header);
        self.change(Group::Other, cx, |document, _, _| {
            delete(document, header, until)
        });
    }

    fn split_paragraph(&mut self, cx: &mut Context<Self>) {
        self.change(Group::Other, cx, |document, from, until| {
            let position = delete(document, from, until);
            split(document, position)
        });
    }

    fn input(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        self.split_paragraph(cx);
    }

    fn line_break(&mut self, _: &LineBreak, _: &mut Window, cx: &mut Context<Self>) {
        if self.plain_text {
            return self.split_paragraph(cx);
        }
        let markup = typing_style(&self.document, self.ordered().0);
        self.change(Group::Other, cx, |document, from, until| {
            replace(document, from, until, "\n", &markup)
        });
    }

    fn indent_(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.indent(1, cx) {
            cx.propagate();
        }
    }

    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.indent(-1, cx) {
            cx.propagate();
        }
    }

    fn undo_(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.undo(cx);
    }

    fn redo_(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.redo(cx);
    }

    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        self.feature(StyleFlag::Bold, cx);
    }

    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        self.feature(StyleFlag::Italic, cx);
    }

    fn underline(&mut self, _: &Underline, _: &mut Window, cx: &mut Context<Self>) {
        self.feature(StyleFlag::Underline, cx);
    }

    fn link(&mut self, _: &Link, window: &mut Window, cx: &mut Context<Self>) {
        self.open_link(window, cx);
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        self.dropdown = None;
        self.focus(window, cx);
        cx.notify();
    }

    // ----- Drawing -------------------------------------------------------

    /// The rendered node of a block, from the cache if the block has not
    /// changed.
    fn node(&self, index: usize, block: &ComposeBlock) -> BlockNode {
        let mut store = self.node.borrow_mut();
        if store.len() <= index {
            store.resize_with(index + 1, || None);
        }
        if let Some(node) = &store[index]
            && node.block == *block
        {
            return node.node.clone();
        }
        let node = block_node(block, index as u64);
        store[index] = Some(Node {
            block: block.clone(),
            node: node.clone(),
        });
        node
    }

    fn lines(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let frame = theme.border;
        let quiet = theme.muted_foreground;
        let reason = RenderContext::from_app(cx).on_link_click(|_, _, _, _| {});
        let image_source = self.image_source.clone();
        let reason = reason.with_image_source(move |uri| image_source_for(&image_source, uri));
        let numbers = self.document.numbers();
        let count = self.document.blocks.len();
        {
            let mut store = self.node.borrow_mut();
            store.truncate(count);
        }
        let empty = self.document.is_empty() && count == 1;
        let mut lines = Vec::with_capacity(count);
        for (index, block) in self.document.blocks.iter().enumerate() {
            let size = px(block.size.pixel().map_or(NORMAL, |px| px as f32));
            let mut content = div().flex_1().min_w_0();
            if let BlockKind::Preserved { html } = &block.kind {
                let image_source = self.image_source.clone();
                content = content.child(
                    div()
                        .id(("bewahrt", index))
                        .border_1()
                        .border_dashed()
                        .border_color(frame)
                        .rounded_sm()
                        .p_1()
                        .child(
                            gpui_kit::base::text::TextView::html(
                                ("bewahrt-inhalt", index),
                                html.clone(),
                            )
                            .image_source(move |uri| image_source_for(&image_source, uri))
                            // Without a handler `TextView` opens the link itself
                            // — without asking, with any scheme (Bug #1899).
                            // The editor is for writing, not browsing: a click
                            // opens nothing here, as with the own links above.
                            // The original, with the prompt, is in the reading
                            // view.
                            .on_link_click(|_, _, _, _| {})
                            .selectable(false),
                        )
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                mail_texts::preserved_block_tooltip(),
                            )
                            .build(window, cx)
                        }),
                );
            } else {
                let node = self.node(index, block);
                let mut context = reason.clone().with_body_font_size(size);
                let colors = color_ranges(block);
                if !colors.is_empty() {
                    context = context.with_foreground_ranges(index as u64, colors);
                }
                let flow = FlowPosition::at(&[&node], 0, true);
                content = content.child(node.render(index, flow, &context, window, cx));
                if empty {
                    content = content.relative().child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .text_size(size)
                            .text_color(quiet)
                            .child(self.placeholder.clone()),
                    );
                }
            }
            let mut line = div().flex().flex_row().w_full();
            for _ in 0..block.quote.min(8) {
                line = line.child(div().w(px(3.0)).mr(px(9.0)).flex_none().bg(frame));
            }
            if let Some(level) = block.kind.list_level() {
                let chars: SharedString = match (&block.kind, numbers.get(index).copied().flatten())
                {
                    (BlockKind::Numbered { .. }, Some(num)) => format!("{num}.").into(),
                    _ => ["•", "◦", "▪"][level as usize % 3].into(),
                };
                line = line.child(
                    div()
                        .flex_none()
                        .w(px(INDENT * (level + 1) as f32))
                        .pr(px(6.0))
                        .flex()
                        .justify_end()
                        .text_size(size)
                        .line_height(relative(1.5))
                        .child(chars),
                );
            }
            lines.push(line.child(content).into_any_element());
        }
        lines
    }
}

impl Focusable for ComposeField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ComposeField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.input_since.is_some() {
            self.draw_since = Some(Instant::now());
        }
        let lines = self.lines(window, cx);
        // Own text, signature, quote: the order of the sent mail (#11800).
        let (children, extra) = self.arrange(lines, cx);
        let geometry = self.geometry.clone();
        let column = v_flex()
            .w_full()
            .gap(px(2.0))
            .text_size(px(NORMAL))
            .on_children_prepainted(move |bounds, _, _| {
                geometry.borrow_mut().lines = boundary::rows_only(bounds, &extra);
            })
            .children(children);
        let menu_for = cx.entity().downgrade();
        let context = if self.dropdown.is_some() {
            "ComposeFrame Dropdown"
        } else {
            "ComposeFrame"
        };
        v_flex()
            .size_full()
            .key_context(context)
            .on_action(cx.listener(Self::close))
            // Escape in the link field is the input's own action. In the
            // mailbox the main view would take it (it ends a search with it)
            // before `Close` has its turn.
            .on_action(cx.listener(|field, _: &Escape, window, cx| {
                if field.dropdown.is_some() {
                    field.close(&Close, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .when(!self.plain_text, |this| {
                this.child(self.toolbar(window, cx))
            })
            .when(self.plain_text, |this| {
                this.children(self.plain_toolbar(cx))
            })
            .children(self.dropdown_row(window, cx))
            .children(self.panel_slot.clone())
            .child(
                div()
                    .id("schreibfeld-rahmen")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("schreibfeld")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .on_scroll(cx.listener(Self::keep_scroll))
                            .track_focus(&self.focus_handle)
                            // The keys apply only here, not in the link field above:
                            // Enter there must not put a paragraph into the text.
                            .key_context(CONTEXT)
                            .on_action(cx.listener(Self::left))
                            .on_action(cx.listener(Self::right))
                            .on_action(cx.listener(Self::up))
                            .on_action(cx.listener(Self::down))
                            .on_action(cx.listener(Self::page_up))
                            .on_action(cx.listener(Self::page_down))
                            .on_action(cx.listener(Self::word_left_))
                            .on_action(cx.listener(Self::word_right_))
                            .on_action(cx.listener(Self::line_start))
                            .on_action(cx.listener(Self::line_end))
                            .on_action(cx.listener(Self::start))
                            .on_action(cx.listener(Self::end_))
                            .on_action(cx.listener(Self::select_left))
                            .on_action(cx.listener(Self::select_right))
                            .on_action(cx.listener(Self::select_up))
                            .on_action(cx.listener(Self::select_down))
                            .on_action(cx.listener(Self::select_word_left))
                            .on_action(cx.listener(Self::select_word_right))
                            .on_action(cx.listener(Self::select_to_line_start))
                            .on_action(cx.listener(Self::select_to_line_end))
                            .on_action(cx.listener(Self::select_to_start))
                            .on_action(cx.listener(Self::select_to_end))
                            .on_action(cx.listener(Self::select_all))
                            .on_action(cx.listener(Self::backspace))
                            .on_action(cx.listener(Self::remove))
                            .on_action(cx.listener(Self::delete_word_back))
                            .on_action(cx.listener(Self::delete_word))
                            .on_action(cx.listener(Self::input))
                            .on_action(cx.listener(Self::line_break))
                            .on_action(cx.listener(Self::indent_))
                            .on_action(cx.listener(Self::outdent))
                            .on_action(cx.listener(Self::copy))
                            .on_action(cx.listener(Self::cut))
                            .on_action(cx.listener(Self::paste))
                            .on_action(cx.listener(Self::paste_as_text))
                            .on_action(cx.listener(Self::undo_))
                            .on_action(cx.listener(Self::redo_))
                            .on_action(cx.listener(Self::bold))
                            .on_action(cx.listener(Self::italic))
                            .on_action(cx.listener(Self::underline))
                            .on_action(cx.listener(Self::link))
                            .cursor(CursorStyle::IBeam)
                            .px_3()
                            .py_2()
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                            .on_mouse_down(MouseButton::Right, cx.listener(Self::secondary_down))
                            .map(|this| {
                                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                                let this = this.on_mouse_down(
                                    MouseButton::Middle,
                                    cx.listener(Self::middle_down),
                                );
                                this
                            })
                            // Moving and releasing: `Surface::paint`, for the whole window.
                            .child(surface::Surface::new(
                                cx.entity(),
                                column.into_any_element(),
                            )),
                    )
                    .vertical_scrollbar(&self.scroll)
                    .context_menu(move |menu, _, cx| pointer::text_menu(&menu_for, menu, cx)),
            )
    }
}

/// Whether a scroll by `delta` belongs to the editor and not to the areas
/// around it: the text overflows (`max_offset` of its scroll handle) and the
/// gesture moves mostly vertically. Like the text areas of gpui-kit, text
/// with room to scroll keeps the scroll even at its end, so reaching the
/// end does not start moving the page; a gesture's start or end (no delta)
/// stays too. Text that fits leaves every scroll to the page.
fn keeps_scroll(delta: Point<Pixels>, max_offset: Point<Pixels>) -> bool {
    max_offset.y > px(0.0) && delta.y.abs() >= delta.x.abs()
}

/// The paragraph as a node for gpui-base, with the block number as its key.
fn block_node(block: &ComposeBlock, key: u64) -> BlockNode {
    let mut paragraph = Paragraph::default();
    for run in &block.runs {
        if let Some(image) = &run.image {
            let mut node = ImageNode::default();
            node.url = format!("cid:{}", image.content_id).into();
            if image.width > 0 && image.height > 0 {
                let (width, height) = sd::display_size(image.width, image.height);
                node.width = Some(px(width as f32).into());
                node.height = Some(px(height as f32).into());
            }
            if !image.old.is_empty() {
                node.alt = Some(image.old.clone().into());
            }
            if let Some(target) = &run.link {
                node.link = Some(LinkMark {
                    url: target.clone().into(),
                    ..Default::default()
                });
            }
            paragraph.push(InlineNode::image(node));
            continue;
        }
        if run.text.is_empty() {
            continue;
        }
        let mark = TextMark {
            bold: run.bold,
            italic: run.italic,
            underline: run.underline,
            strikethrough: run.strikethrough,
            link: run.link.as_ref().map(|target| LinkMark {
                url: target.clone().into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let block_len = run.text.len();
        paragraph.push(InlineNode::new(run.text.clone()).marks(vec![(0..block_len, mark)]));
    }
    let paragraph = paragraph.with_leaf_key(key);
    let inner = match block.kind {
        BlockKind::Heading { level: step } => BlockNode::Heading {
            level: step.clamp(1, 3) as u8,
            children: paragraph,
            span: None,
        },
        _ => BlockNode::Paragraph(paragraph),
    };
    let align = match block.align {
        TextAlign::Left => None,
        TextAlign::Center => Some(gpui_kit::TextAlign::Center),
        TextAlign::Right => Some(gpui_kit::TextAlign::Right),
    };
    BlockNode::Root {
        children: vec![inner],
        align,
        indent: false,
        span: None,
    }
}

/// A block's text colors as ranges for gpui-base.
fn color_ranges(block: &ComposeBlock) -> Vec<(Range<usize>, Hsla)> {
    let mut off = Vec::new();
    for (start, run) in block.runs_with_start() {
        if let Some(color) = run.color.as_deref().and_then(read_color) {
            off.push((start..start + run.text.len(), color));
        }
    }
    off
}

fn read_color(color: &str) -> Option<Hsla> {
    let hex = color.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(rgb(value).into())
}

fn image_source_for(images: &HashMap<String, Arc<Image>>, uri: &SharedUri) -> ImageSource {
    let cid = uri.trim_start_matches("cid:");
    match images.get(cid) {
        Some(image) => ImageSource::Image(image.clone()),
        // The editor fetches nothing from the network: a foreign image (from
        // an imported signature) stays an empty area until "Bilder übernehmen"
        // embeds it.
        None => ImageSource::Image(Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new()))),
    }
}

fn image_format(media_type: &str) -> Option<ImageFormat> {
    Some(match media_type.trim().to_ascii_lowercase().as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::Webp,
        "image/bmp" => ImageFormat::Bmp,
        "image/svg+xml" => ImageFormat::Svg,
        "image/tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

fn is_word_char(chars: char) -> bool {
    chars.is_alphanumeric() || chars == '_'
}

/// The document without formatting, ">" as a character: this is how "Nur Text" looks.
fn to_plain_text(document: &ComposeDocument) -> ComposeDocument {
    ComposeDocument::from_plain_text(&document.as_text())
}

// ----- Input method (IME) ------------------------------------------------
//
// The platform counts in UTF-16 over the whole text. Here that is the text
// of all blocks, each separated by a line break; a preserved block counts as
// one character.

impl ComposeField {
    fn block_utf16(&self, block: &ComposeBlock) -> usize {
        if block.is_preserved() {
            1
        } else {
            block
                .runs
                .iter()
                .map(|run| run.text.encode_utf16().count())
                .sum()
        }
    }

    fn linear(&self, position: Position) -> usize {
        let mut sum = 0;
        for (index, block) in self.document.blocks.iter().enumerate() {
            if index == position.block {
                if block.is_preserved() {
                    return sum + position.byte.min(1);
                }
                let text = block.text();
                let byte = position.byte.min(text.len());
                return sum + text[..byte].encode_utf16().count();
            }
            sum += self.block_utf16(block) + 1;
        }
        sum.saturating_sub(1)
    }

    fn position_from_linear(&self, mut position: usize) -> Position {
        for (index, block) in self.document.blocks.iter().enumerate() {
            let block_len = self.block_utf16(block);
            if position <= block_len {
                if block.is_preserved() {
                    return Position::new(index, position.min(1));
                }
                let text = block.text();
                let mut units = 0;
                for (byte, chars) in text.char_indices() {
                    if units >= position {
                        return Position::new(index, byte);
                    }
                    units += chars.len_utf16();
                }
                return Position::new(index, text.len());
            }
            position -= block_len + 1;
        }
        end(&self.document)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> (Position, Position) {
        (
            self.position_from_linear(range.start),
            self.position_from_linear(range.end),
        )
    }
}

impl EntityInputHandler for ComposeField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (from, until) = self.range_from_utf16(&range);
        let mut text = String::new();
        for index in from.block..=until.block {
            let block = self.document.blocks.get(index)?;
            if index > from.block {
                text.push('\n');
            }
            if block.is_preserved() {
                text.push(sd::IMAGE_CHAR);
                continue;
            }
            let content = block.text();
            let start = if index == from.block { from.byte } else { 0 };
            let doc_end = if index == until.block {
                until.byte
            } else {
                content.len()
            };
            text.push_str(content.get(start.min(doc_end)..doc_end.min(content.len()))?);
        }
        *adjusted = Some(self.linear(from)..self.linear(until));
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (from, until) = self.ordered();
        Some(UTF16Selection {
            range: self.linear(from)..self.linear(until),
            reversed: self.header < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (from, until) = self.flagged?;
        Some(self.linear(from)..self.linear(until))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.flagged = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((from, until)) = range
            .map(|range| self.range_from_utf16(&range))
            .or(self.flagged)
        {
            self.anchor = from;
            self.header = until;
        }
        self.flagged = None;
        self.input_since = Some(Instant::now());
        self.type_text(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        new_selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((from, until)) = range
            .map(|range| self.range_from_utf16(&range))
            .or(self.flagged)
        {
            self.anchor = from;
            self.header = until;
        }
        let start = self.ordered().0;
        let start_linear = self.linear(start);
        self.type_text(text, cx);
        if text.is_empty() {
            self.flagged = None;
            return;
        }
        self.flagged = Some((start, self.header));
        if let Some(selection) = new_selection {
            let from = self.position_from_linear(start_linear + selection.start);
            let until = self.position_from_linear(start_linear + selection.end);
            self.anchor = from;
            self.header = until;
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let position = self.position_from_linear(range.start);
        let (place, height) = self.mark_place(position)?;
        Some(Bounds::new(place, size(px(2.0), height)))
    }

    fn character_index_for_point(
        &mut self,
        dot: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.linear(self.position_at(dot)))
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.linear(end(&self.document)))
    }
}

#[cfg(test)]
mod tests;
