//! The **original view** of an HTML mail: the way the sender meant it
//! — table layout, colours, fonts, embedded images.
//!
//! Painted with **Blitz** (DioxusLabs: Stylo for CSS, Taffy for
//! layout, Parley for text) and rasterised on the CPU (`vello_cpu`). What
//! comes out is finished pixels in tiles; every UI shows them as an image. So
//! this crate depends on no graphics API and on no
//! platform toolchain — `cargo test` runs here as everywhere in the core.
//!
//! **No network.** Blitz fetches images, stylesheets and fonts through a
//! `NetProvider`. The one used here knows no network: it answers a
//! request only from the bytes the UI hands it (`cid:` images
//! from the mail, remote images only after consent), and records everything
//! else as "missing". So even a forgotten guard in the
//! UI cannot leak anything to the outside: the path does not exist.
//!
//! **No script, no forms.** Blitz has no script runtime, and
//! events from the UI never go into the document — a click is
//! only checked against the layout here (`link_at`) and returned as a
//! target. So a form cannot submit anything. The HTML is still
//! sanitised beforehand in the core; this crate only sees sanitised HTML.

mod default_font;
mod hinting;
mod selection;

pub use default_font::{DefaultFont, GenericFamily};
mod line_height;

/// What the UI waits on for every request to the [`Renderer`].
pub use futures_channel::oneshot::Receiver as Pending;
pub use selection::{HitTarget, Link, Selected, SelectionStep};

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use futures_channel::oneshot;

use anyrender::{ImageRenderer, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::CopyStyleGetters;
use blitz_dom::{
    BaseDocument, DocumentConfig, FontContext, LocalName, NodeId, QualName, UserAgentStylesheet, ns,
};
use blitz_html::DocumentHtmlParser;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use style::values::computed::Display;

/// Height of a tile in pixels. A long newsletter is easily
/// 10 000 pixels tall; as ONE image it would blow the texture limit of the
/// graphics card (often 8192 or 16384) and the `u16` limit of `vello_cpu`.
pub const TILE_HEIGHT: u32 = 1024;

/// We paint no more than this. Anything beyond it is no longer a mail,
/// but an attack on memory.
pub const MAX_HEIGHT: u32 = 60_000;

/// Margin between the mail and the edge of the reading column, all round, in logical points —
/// like the webmailer (`p-4` around the mail's frame). Without it the
/// mail sticks to the top and left edge of the column.
pub const MARGIN: f32 = 16.0;

/// What the UI passes in for painting.
#[derive(Clone)]
pub struct RenderRequest {
    /// Sanitised HTML from the core.
    pub html: Arc<str>,
    /// Width of the column in logical points.
    pub width: f32,
    /// Screen scaling (1.0, 1.5, 2.0 …).
    pub scale: f32,
    /// Images that MAY be shown, by their address in the HTML
    /// (`cid:logo@x` or `https://…`). Everything else stays empty.
    pub images: HashMap<String, Arc<Vec<u8>>>,
    /// The UI is dark. Still, painting is only dark
    /// if the mail itself brings a dark version
    /// ([`has_dark_version`]); otherwise it stays light, on its own
    /// white paper — the way it was written.
    pub dark: bool,
    /// Margin all round in logical points ([`MARGIN`] in the reading view,
    /// 0 for a preview that has a frame of its own). The mail's
    /// background still reaches the edges; only its content is indented.
    /// If the mail does not fit into the column with the full margin, it gets
    /// smaller on the left and right until it fits ([`Page::fit_margin`]) — a margin should
    /// never be the reason for horizontal scrolling.
    pub margin: f32,
    /// The font for mails that name none (setting, #11585).
    pub default_font: DefaultFont,
}

/// A strip of finished pixels.
#[derive(Clone)]
pub struct Tile {
    /// Top edge in pixels (not logical).
    pub top: u32,
    pub width: u32,
    pub height: u32,
    /// RGBA, 8 bits per channel, opaque (the background is filled: white, or
    /// [`DARK_BACKGROUND`] in the dark version).
    pub rgba: Vec<u8>,
}

/// The result: pixels, dimensions and what was missing.
#[derive(Clone)]
pub struct Rendering {
    /// Logical height of the whole document.
    pub height: f32,
    /// Logical width it was painted for.
    pub width: f32,
    pub scale: f32,
    pub tiles: Vec<Tile>,
    /// Addresses the document wanted to load and did not get — in
    /// request order, without duplicates. From this the UI knows
    /// which `cid:` images it can supply later and whether there are remote ones.
    pub missing: Vec<String>,
    /// How long parsing (if needed), layout and rasterising took.
    pub duration: Duration,
    /// Painted in the mail's dark version. False means: light, on a
    /// white background — even if `RenderRequest::dark` was set.
    pub dark: bool,
}

/// Tiles rasterised again after a change of the selection — only those
/// in which something may have changed. The UI replaces its
/// tiles with the same top edge.
#[derive(Clone)]
pub struct Refresh {
    pub scale: f32,
    pub tiles: Vec<Tile>,
    /// Text is selected afterwards.
    pub selection: bool,
}

/// The background of the dark version: the background of the dark reading column.
/// A mail with its own dark rules usually puts its own surfaces on top;
/// where it does not, it should sit seamlessly in the column.
pub const DARK_BACKGROUND: [u8; 3] = [0x1b, 0x1c, 0x1f];

/// Whether a mail brings its own dark version: colours for the dark
/// (`@media (prefers-color-scheme: dark)` or `light-dark()`), not only the
/// word `color-scheme`. The same rule as on iOS and Android.
///
/// `color-scheme` alone, in CSS or as `<meta>`, only announces a dark
/// version: the page would turn dark under the dark text the mail names
/// itself, and nothing could be read (#2034).
///
/// Only mails with a dark version are painted dark. All others are written for
/// white: inverting their colours (Thunderbird, Outlook) quickly turns
/// dark text on its own light surface into dark text on a
/// dark surface, and logos with a white border stand there as light boxes.
/// So they stay light, as Apple Mail does it.
///
/// The search runs on the raw HTML, without whitespace and lower-cased: a
/// match inside a comment counts too. That is deliberately simple — the
/// worst it causes is a mail that sits on Blitz's defaults in the dark
/// instead of on paper.
pub fn has_dark_version(html: &str) -> bool {
    let flat: String = html
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    flat.contains("prefers-color-scheme:dark") || flat.contains("light-dark(")
}

/// The renderer runs on a **thread of its own** and keeps the documents.
///
/// Two reasons: Blitz's document is not `Send` (it holds `Rc`-like
/// providers), so it cannot move between UI and background.
/// And a click on a link needs the laid-out document — Blitz's
/// hit test knows every line of text, including the second line of a
/// wrapped link. A width change only lays out the existing document
/// again instead of parsing it again.
#[derive(Clone)]
pub struct Renderer {
    commands: mpsc::Sender<Command>,
}

enum Command {
    Paint {
        key: String,
        request: RenderRequest,
        reply: oneshot::Sender<Rendering>,
    },
    LinkAt {
        key: String,
        x: f32,
        y: f32,
        reply: oneshot::Sender<Option<Link>>,
    },
    HitTarget {
        key: String,
        x: f32,
        y: f32,
        reply: oneshot::Sender<HitTarget>,
    },
    Select {
        key: String,
        step: SelectionStep,
        reply: oneshot::Sender<Option<Refresh>>,
    },
    Selection {
        key: String,
        reply: oneshot::Sender<Option<Selected>>,
    },
    Forget {
        key: String,
    },
}

/// This many documents stay laid out. A conversation rarely has
/// more open HTML messages; anything beyond that is parsed again.
const CACHE_SIZE: usize = 16;

impl Renderer {
    pub fn spawn() -> Self {
        let (commands, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("mail-html".to_owned())
            .spawn(move || run_worker(receiver))
            .expect("thread for the mail view");
        Self { commands }
    }

    /// Paints a message. `key` is the message id;
    /// the document stays under it for hits and new widths.
    ///
    /// If several requests for the same key arrive faster than
    /// they are painted (window being dragged), only the last counts; the
    /// reply of the skipped ones is cancelled (`Canceled`).
    pub fn paint(&self, key: String, request: RenderRequest) -> oneshot::Receiver<Rendering> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::Paint {
            key,
            request,
            reply,
        });
        pending
    }

    /// The target of a link at a position (logical points, relative
    /// to the top left corner of the rendering) — or nothing.
    pub fn link_at(&self, key: String, x: f32, y: f32) -> oneshot::Receiver<Option<Link>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::LinkAt { key, x, y, reply });
        pending
    }

    /// What lies under the mouse pointer. If requests arrive faster than the
    /// thread works through them, only the last counts; the others are cancelled.
    pub fn hit_target(&self, key: String, x: f32, y: f32) -> oneshot::Receiver<HitTarget> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::HitTarget { key, x, y, reply });
        pending
    }

    /// Selecting with the mouse. The reply carries the tiles that were
    /// rasterised again (nothing if the document is not there). While
    /// dragging, only the last of several waiting steps counts.
    pub fn select(&self, key: String, step: SelectionStep) -> oneshot::Receiver<Option<Refresh>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::Select { key, step, reply });
        pending
    }

    /// What is selected: as text, paragraphs on lines of their own, and as
    /// HTML with its formatting (for copying).
    pub fn selection(&self, key: String) -> oneshot::Receiver<Option<Selected>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::Selection { key, reply });
        pending
    }

    /// Release the document, e.g. when the conversation is closed.
    pub fn forget(&self, key: String) {
        let _ = self.commands.send(Command::Forget { key });
    }
}

fn run_worker(receiver: mpsc::Receiver<Command>) {
    let mut pages: HashMap<String, Page> = HashMap::new();
    let mut counter: u64 = 0;
    while let Ok(first_command) = receiver.recv() {
        // Fetch everything that is waiting by now, and drop superseded
        // requests: dragging the window sends dozens of widths
        // in a row; only the last one has to be painted.
        let mut batch = vec![first_command];
        while let Ok(next_command) = receiver.try_recv() {
            batch.push(next_command);
        }
        // Per kind and key the last position: painting, mouse pointer position
        // and dragging the selection supersede themselves.
        let mut latest_index: HashMap<(u8, String), usize> = HashMap::new();
        for (pos, command) in batch.iter().enumerate() {
            if let Some(slot) = command.supersede_key() {
                latest_index.insert(slot, pos);
            }
        }
        let superseded = |command: &Command, pos: usize| {
            command
                .supersede_key()
                .is_some_and(|slot| latest_index.get(&slot) != Some(&pos))
        };
        for (pos, command) in batch.into_iter().enumerate() {
            if superseded(&command, pos) {
                continue;
            }
            match command {
                Command::Paint {
                    key,
                    request,
                    reply,
                } => {
                    if reply.is_canceled() {
                        continue;
                    }
                    counter += 1;
                    let started = Instant::now();
                    let page = match pages.remove(&key) {
                        Some(page) if page.fits(&request) => page,
                        _ => Page::new(&request),
                    };
                    let mut page = page;
                    page.last_used = counter;
                    let mut rendering = page.render(&request);
                    rendering.duration = started.elapsed();
                    pages.insert(key, page);
                    if pages.len() > CACHE_SIZE
                        && let Some(oldest) = pages
                            .iter()
                            .min_by_key(|(_, page)| page.last_used)
                            .map(|(key, _)| key.clone())
                    {
                        pages.remove(&oldest);
                    }
                    let _ = reply.send(rendering);
                }
                Command::LinkAt { key, x, y, reply } => {
                    let target = pages
                        .get(&key)
                        .and_then(|page| selection::link_at(&page.document, x, y));
                    let _ = reply.send(target);
                }
                Command::HitTarget { key, x, y, reply } => {
                    let hit_target = pages
                        .get(&key)
                        .map(|page| selection::hit_target(&page.document, x, y))
                        .unwrap_or_default();
                    let _ = reply.send(hit_target);
                }
                Command::Select { key, step, reply } => {
                    let refresh = pages.get_mut(&key).map(|page| page.select(step));
                    let _ = reply.send(refresh);
                }
                Command::Selection { key, reply } => {
                    let selected = pages
                        .get(&key)
                        .and_then(|page| selection::selected(&page.document));
                    let _ = reply.send(selected);
                }
                Command::Forget { key } => {
                    pages.remove(&key);
                }
            }
        }
    }
}

impl Command {
    /// Kind and key of a command that is superseded by a later one of the same
    /// kind. A skipped one cancels its reply.
    fn supersede_key(&self) -> Option<(u8, String)> {
        match self {
            Command::Paint { key, .. } => Some((0, key.clone())),
            Command::HitTarget { key, .. } => Some((1, key.clone())),
            Command::Select {
                key,
                step: SelectionStep::Extend { .. },
                ..
            } => Some((2, key.clone())),
            _ => None,
        }
    }
}

/// The margin a [`Page`] is built with: at top and bottom the
/// requested one, left and right the fitted one ([`Page::fit_margin`]).
#[derive(Clone, Copy)]
struct Margins {
    requested: f32,
    sides: f32,
}

/// What the UI wants for a page ([`RenderRequest::dark`],
/// [`RenderRequest::default_font`]).
struct Preferences {
    dark: bool,
    default_font: DefaultFont,
    /// Without the sheet [`wrapping`]: a word then only breaks where a browser
    /// would break it. Only for measuring ([`Page::min_widths`]).
    whole_words: bool,
}

/// A parsed, laid-out document together with what it was made from.
struct Page {
    document: BaseDocument,
    html: Arc<str>,
    images: HashMap<String, Arc<Vec<u8>>>,
    width_px: u32,
    scale: f32,
    /// Built in the dark version (wish of the UI AND offer
    /// of the mail).
    dark: bool,
    /// What the UI wanted — if it changes, the page is rebuilt.
    requested_dark: bool,
    /// The margin left and right it was built with: the requested one,
    /// or less if the mail would otherwise not fit into the column. At top
    /// and bottom the requested one always applies.
    margin: f32,
    /// What the UI wanted ([`RenderRequest::margin`]).
    requested_margin: f32,
    /// The font for mails without a font declaration ([`RenderRequest::default_font`]).
    default_font: DefaultFont,
    missing: Vec<String>,
    /// Height of the last rendering in pixels (0: none yet).
    height_px: u32,
    /// Width of the last rendering in pixels: the column, or more
    /// if the mail is wider (0: none yet).
    painted_px: u32,
    last_used: u64,
    /// What the checks (`check_tables`, `check_heights`,
    /// `check_widths`) had marked. A marked document
    /// is no good for checking (the marking overrides what the mail
    /// wants), so it is built fresh at a new width.
    marked: Vec<Mark>,
}

impl Page {
    fn new(request: &RenderRequest) -> Self {
        let scale = scale(request.scale);
        let margin = margin_width(request.margin);
        let mut page = Self::build(
            request.html.clone(),
            request.images.clone(),
            width_px(request.width, scale),
            scale,
            Preferences {
                dark: request.dark,
                default_font: request.default_font.clone(),
                whole_words: false,
            },
            Vec::new(),
            Margins {
                requested: margin,
                sides: margin,
            },
        );
        page.rescue();
        page.fit_margin();
        page
    }

    /// The same document built fresh and checked, with a different margin.
    fn with_margin(&self, margin: f32) -> Self {
        let mut new = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            self.wanted(),
            Vec::new(),
            Margins {
                requested: self.requested_margin,
                sides: margin,
            },
        );
        new.rescue();
        new.last_used = self.last_used;
        new
    }

    /// How wide the mail is including the margin on the left AND right. The
    /// `scroll_width` of the root is not enough on its own: it is never smaller
    /// than the column and does not count the right padding — a
    /// mail that reaches into it would sit at the right edge. Hence the
    /// right edge of the children (`body`) plus the right margin.
    fn required_width(&self) -> f32 {
        let root = self.document.root_element();
        let children = root
            .children
            .iter()
            .filter_map(|&child| self.document.get_node(child))
            .filter(|child| child.is_element())
            .map(|child| child.absolute_position(0.0, 0.0).x + child.scroll_width())
            .fold(0.0, f32::max);
        (children + self.margin).max(root.scroll_width())
    }

    /// Wider than the column (one point of slack like [`paint_width`]).
    fn too_wide(&self) -> bool {
        self.required_width() > self.width_px as f32 / self.scale + 1.0
    }

    /// Choose the margin so that it causes no horizontal scrolling.
    ///
    /// A mail with a fixed width (600 points) in a column of 610
    /// fitted without a margin; with 16 left and right it no longer does. Then
    /// the sides get the margin that still has room. If it does not fit even
    /// without one, it stays at 0 there: scrolling then happens as before, just not
    /// because of the margin.
    ///
    /// The margin lives in a UA sheet; changing it means rebuilding. That
    /// only affects mails that narrowly do not fit.
    fn fit_margin(&mut self) {
        if self.margin != self.requested_margin {
            *self = self.with_margin(self.requested_margin);
        }
        if self.margin == 0.0 || !self.too_wide() {
            return;
        }
        // The mail is this much too wide with the full margin; left and
        // right each get half of it less.
        let column = self.width_px as f32 / self.scale;
        let excess = self.required_width() - column;
        let without_margin = self.with_margin(0.0);
        if without_margin.too_wide() {
            *self = without_margin;
            return;
        }
        let margin = (self.margin - (excess / 2.0).ceil()).clamp(0.0, self.requested_margin);
        if margin < 1.0 {
            *self = without_margin;
            return;
        }
        let with = self.with_margin(margin);
        *self = if with.too_wide() {
            without_margin
        } else {
            with
        };
    }

    /// A fresh document, if requested already marked BEFORE the first
    /// layout. Before, because Blitz does not cleanly turn a table that has
    /// been laid out as a table into blocks (in a debug build it checks
    /// this itself: "layout_parent … does not point at its layout container").
    fn build(
        html: Arc<str>,
        images: HashMap<String, Arc<Vec<u8>>>,
        width_px: u32,
        scale: f32,
        wanted: Preferences,
        marked: Vec<Mark>,
        margins: Margins,
    ) -> Self {
        let Preferences {
            dark: requested_dark,
            default_font: preset,
            whole_words,
        } = wanted;
        let Margins {
            requested: requested_margin,
            sides: margin,
        } = margins;
        let dark = requested_dark && has_dark_version(&html);
        let provider = Arc::new(NoNetwork::new(&images));
        let mut sheets = vec![
            UserAgentStylesheet::default_sheet(),
            default_font::sheet(&preset),
            table_sheet().clone(),
            alignment().clone(),
            dark_defaults().clone(),
            border_lines().clone(),
        ];
        if !whole_words {
            sheets.push(wrapping().clone());
        }
        if requested_margin > 0.0 {
            sheets.push(margin_sheet(requested_margin, margin));
        }
        let config = DocumentConfig {
            viewport: Some(Viewport::new(
                width_px,
                TILE_HEIGHT,
                scale,
                color_scheme(dark),
            )),
            // Relative addresses must not resolve to anywhere that exists.
            base_url: Some("about:blank".to_owned()),
            net_provider: Some(provider.clone() as Arc<dyn NetProvider>),
            font_ctx: Some(font_context()),
            ua_stylesheets: sheets,
            ..DocumentConfig::default()
        };

        let mut document = parse_as_html(&html, config);
        inline_background_colors(&mut document);
        mark_placeholders(&mut document, &images);
        if !marked.is_empty() {
            let mut mutator = document.mutate();
            for (node, attribute, value) in &marked {
                mutator.set_attribute(*node, attr_name(attribute), value);
            }
        }
        // The provider answers immediately; the answers then sit in the
        // document's queue, and `resolve` works through them.
        // Line heights as in Thunderbird: the styles are enough for that (font
        // and size per element); the layout afterwards already uses them.
        document.resolve_stylist(0.0);
        // Font as in Thunderbird: lists without a generic family end sans-serif.
        // The line height depends on the font, so recompute before.
        if default_font::fill_in_generic_family(&mut document, &preset) {
            document.resolve_stylist(0.0);
        }
        line_height::set_like_gecko(&mut document, scale);
        document.resolve_at_time_origin();
        Self {
            document,
            html,
            images,
            width_px,
            scale,
            dark,
            requested_dark,
            margin,
            requested_margin,
            default_font: preset,
            missing: provider.missing(),
            height_px: 0,
            painted_px: 0,
            last_used: 0,
            marked,
        }
    }

    /// What the UI wanted, for a rebuild.
    fn wanted(&self) -> Preferences {
        Preferences {
            dark: self.requested_dark,
            default_font: self.default_font.clone(),
            whole_words: false,
        }
    }

    /// The same HTML with the same images: then laying out again is enough.
    fn fits(&self, request: &RenderRequest) -> bool {
        (Arc::ptr_eq(&self.html, &request.html) || *self.html == *request.html)
            && image_keys(&self.images) == image_keys(&request.images)
            && self.requested_dark == request.dark
            && self.requested_margin == margin_width(request.margin)
            && self.default_font == request.default_font
    }

    /// Checks the (unmarked) document and, if needed, rebuilds it
    /// marked. The same HTML parse yields the same node numbers; this
    /// is still verified against the name of every marked node.
    ///
    /// First what the styles already say; then what only the finished
    /// layout shows: tables whose content is wider than they are. A
    /// grown inner table can burst the outer one — hence in
    /// rounds, at most three.
    fn rescue(&mut self) {
        debug_assert!(self.marked.is_empty());
        let mut to_mark = check_tables(&self.document);
        to_mark.extend(check_heights(&self.document));
        let minimums = self.min_widths(&to_mark);
        to_mark.extend(check_widths(&self.document, &minimums));
        if !to_mark.is_empty() && !self.build_marked(to_mark) {
            return;
        }
        for _ in 0..3 {
            let mut more = check_overflow(&self.document);
            more.extend(check_floats(&self.document));
            if more.is_empty() {
                break;
            }
            let mut all = self.marked.clone();
            all.extend(more);
            if !self.build_marked(all) {
                break;
            }
        }
    }

    /// How wide each column must be at least so that no word falls apart:
    /// the longest word, the widest image, the inner table, including padding
    /// and border. Only for tables where [`check_widths`] needs it.
    ///
    /// Blitz tells us itself: in a second document these tables are
    /// one point wide and their cells have no width of their own. The columns
    /// do not get narrower than their content; what is there is the
    /// minimum width. (Blitz does not accept `width: min-content` for tables,
    /// it then computes without wrapping.) The sheet [`wrapping`] is missing there, because
    /// with `overflow-wrap: anywhere` every word would be as narrow as its
    /// widest letter.
    ///
    /// A table measured this way inside another counts only one point there.
    /// So its requirement is added afterwards, from the inside out.
    ///
    /// If the minimum widths together do not fit on the page, the
    /// table is missing from the reply: then a worm sits in it, and it gets
    /// wrapped (bug #1849) instead of stretching the mail.
    fn min_widths(&self, marked: &[Mark]) -> HashMap<NodeId, Vec<f32>> {
        let tables = tables_to_measure(&self.document);
        if tables.is_empty() {
            return HashMap::new();
        }
        let mut to_mark = marked.to_vec();
        for &table in &tables {
            to_mark.push((
                table,
                "style",
                style_with(
                    &self.document,
                    table,
                    "width: 1px !important; min-width: 0 !important",
                ),
            ));
            for cell in table_grid(&self.document, table).iter().flatten() {
                if cell.width != CellWidth::Unset {
                    to_mark.push((
                        cell.node,
                        "style",
                        style_with(&self.document, cell.node, "width: auto !important"),
                    ));
                }
            }
        }
        let measurement = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            Preferences {
                whole_words: true,
                ..self.wanted()
            },
            to_mark,
            Margins {
                requested: self.requested_margin,
                sides: self.margin,
            },
        );
        let room = self.width_px as f32 / self.scale - 2.0 * self.margin;
        let mut all: HashMap<NodeId, Vec<f32>> = HashMap::new();
        // Cell → what the measured tables in it need at least.
        let mut inner: HashMap<NodeId, f32> = HashMap::new();
        // Backwards in document order: inner tables before outer ones.
        for table in tables.into_iter().rev() {
            let mut widths: Vec<f32> = Vec::new();
            // The grid from our own document: in the measuring document the
            // widths of the cells are overridden, the nodes are the same.
            for cell in table_grid(&self.document, table)
                .iter()
                .flatten()
                .filter(|cell| cell.span == 1)
            {
                if widths.len() <= cell.column {
                    widths.resize(cell.column + 1, 0.0);
                }
                let measured = measurement
                    .document
                    .get_node(cell.node)
                    .map_or(0.0, |node| node.unrounded_layout().size.width);
                let required = measured.max(inner.get(&cell.node).copied().unwrap_or(0.0));
                // Rounded up: one hundredth too little, and the last
                // letter stands alone.
                widths[cell.column] = widths[cell.column].max(required.ceil());
            }
            // Pass the requirement on to every cell the table sits
            // in, including padding and border on the way there.
            let mut needed: f32 = widths.iter().sum();
            let mut node = Some(table);
            while let Some(current) = node.and_then(|node| measurement.document.get_node(node)) {
                let layout = current.unrounded_layout();
                needed += layout.padding.left
                    + layout.padding.right
                    + layout.border.left
                    + layout.border.right;
                if matches!(
                    tagname(&measurement.document, current.id).as_deref(),
                    Some("td" | "th")
                ) {
                    let so_far = inner.entry(current.id).or_default();
                    *so_far = so_far.max(needed);
                }
                node = current.parent;
            }
            all.insert(table, widths);
        }
        all.retain(|_, widths| widths.iter().sum::<f32>() <= room);
        all
    }

    /// Rebuilds the document with these marks. False if the
    /// nodes are no longer the same — then everything stays as it was.
    fn build_marked(&mut self, to_mark: Vec<Mark>) -> bool {
        let names: Vec<Option<String>> = to_mark
            .iter()
            .map(|(node, _, _)| tagname(&self.document, *node))
            .collect();
        let last_used = self.last_used;
        let new = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            self.wanted(),
            to_mark.clone(),
            Margins {
                requested: self.requested_margin,
                sides: self.margin,
            },
        );
        let same = to_mark
            .iter()
            .zip(&names)
            .all(|((node, _, _), name)| tagname(&new.document, *node) == *name);
        if same {
            *self = new;
            self.last_used = last_used;
        }
        same
    }

    fn render(&mut self, request: &RenderRequest) -> Rendering {
        let started = Instant::now();
        let scale = scale(request.scale);
        let width_px = width_px(request.width, scale);
        if width_px != self.width_px || scale != self.scale {
            if self.marked.is_empty() {
                self.document.set_viewport(Viewport::new(
                    width_px,
                    TILE_HEIGHT,
                    scale,
                    color_scheme(self.dark),
                ));
                self.width_px = width_px;
                self.scale = scale;
                self.document
                    .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
                self.document.resolve_at_frame_time();
            } else {
                // The media queries change with the width — what could just be
                // rescued may no longer be. Check afresh.
                let last_used = self.last_used;
                *self = Self::build(
                    self.html.clone(),
                    self.images.clone(),
                    width_px,
                    scale,
                    self.wanted(),
                    Vec::new(),
                    Margins {
                        requested: self.requested_margin,
                        sides: self.requested_margin,
                    },
                );
                self.last_used = last_used;
            }
            if self.marked.is_empty() {
                self.rescue();
            }
            self.fit_margin();
        }
        self.document
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        self.document.resolve_at_frame_time();

        let content = self
            .document
            .root_element()
            .final_layout()
            .size
            .height
            .max(1.0);
        let height_px = ((content * scale).ceil() as u32).clamp(1, MAX_HEIGHT);
        let painted_px = paint_width(&self.document, width_px, scale);

        self.height_px = height_px;
        self.painted_px = painted_px;
        let mut tiles = Vec::new();
        let mut top = 0;
        while top < height_px {
            let height = TILE_HEIGHT.min(height_px - top);
            tiles.push(tile(
                &mut self.document,
                painted_px,
                top,
                height,
                scale,
                self.dark,
            ));
            top += height;
        }
        self.document
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });

        Rendering {
            height: height_px as f32 / scale,
            width: painted_px as f32 / scale,
            scale,
            tiles,
            missing: self.missing.clone(),
            duration: started.elapsed(),
            dark: self.dark,
        }
    }
}

impl Page {
    /// One step of selecting; the tiles the selection touches before or
    /// after are rasterised again.
    fn select(&mut self, step: SelectionStep) -> Refresh {
        let before_extent = selection::extent(&self.document);
        let changed = selection::step(&mut self.document, step);
        let after = selection::extent(&self.document);
        let mut tiles = Vec::new();
        let extent = match (before_extent, after) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
        if changed && let Some((top, bottom)) = extent {
            let top_px = (top * self.scale).floor().max(0.0) as u32;
            let bottom_px = (bottom * self.scale).ceil().max(0.0) as u32;
            let mut tile_top = 0;
            while tile_top < self.height_px {
                let height = TILE_HEIGHT.min(self.height_px - tile_top);
                if tile_top <= bottom_px && top_px < tile_top + height {
                    tiles.push(tile(
                        &mut self.document,
                        self.painted_px,
                        tile_top,
                        height,
                        self.scale,
                        self.dark,
                    ));
                }
                tile_top += height;
            }
            self.document
                .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        }
        Refresh {
            scale: self.scale,
            tiles,
            selection: self.document.has_text_selection(),
        }
    }
}

/// Blitz loses table cells whose `display` is not `table-cell`
/// as long as their row stays a table row — a browser would wrap them
/// in an anonymous cell. That is exactly what responsive newsletters do in narrow
/// windows (`td { display:block !important }` in a media query), and
/// then their content was missing entirely.
///
/// Returns what to mark; the marking works through a
/// UA stylesheet with `!important` that beats every rule of the mail:
/// - If ALL visible cells in a table are switched like this, the
///   table, row groups and rows become blocks — the columns stack
///   as in a browser.
/// - Otherwise the switched cell stays a cell: the content is there, just
///   not stacked.
fn check_tables(document: &BaseDocument) -> Vec<Mark> {
    let children = |node: NodeId| {
        document
            .get_node(node)
            .map(|node| node.children.to_vec())
            .unwrap_or_default()
    };
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        // With `border-collapse: collapse` Blitz (0.3.0-beta.7) does not paint the
        // table's left border and does not paint the cells' borders at
        // all; Mailchimp sets it on every table (#11530). Separated and
        // without spacing, all borders are there. Where two adjacent cells
        // have borders, they lie side by side instead of on top of each other — closer
        // to the browser than none at all.
        let collapsed = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
            .is_some_and(|styles| {
                styles.clone_border_collapse()
                    == style::computed_values::border_collapse::T::Collapse
            });
        if collapsed {
            to_mark.push((table, SEPARATE, String::new()));
        }
        let mut groups = Vec::new();
        let mut rows = Vec::new();
        for child in children(table) {
            match tagname(document, child).as_deref() {
                Some("tr") => rows.push(child),
                Some("thead" | "tbody" | "tfoot") => {
                    groups.push(child);
                    rows.extend(children(child).into_iter().filter(|grandchild| {
                        tagname(document, *grandchild).as_deref() == Some("tr")
                    }));
                }
                _ => {}
            }
        }
        let mut visible = 0;
        let mut lost = Vec::new();
        for &row in &rows {
            for cell in children(row) {
                if !matches!(tagname(document, cell).as_deref(), Some("td" | "th")) {
                    continue;
                }
                let Some(display) = document
                    .get_node(cell)
                    .and_then(|node| node.primary_styles().map(|styles| styles.clone_display()))
                else {
                    continue;
                };
                if display == Display::None {
                    continue;
                }
                visible += 1;
                if display != Display::TableCell {
                    lost.push(cell);
                }
            }
        }
        if lost.is_empty() {
            continue;
        }
        if lost.len() == visible {
            to_mark.push((table, STACK, String::new()));
            to_mark.extend(groups.iter().map(|&group| (group, STACK, String::new())));
            to_mark.extend(rows.iter().map(|&row| (row, STACK, String::new())));
        } else {
            to_mark.extend(lost.iter().map(|&cell| (cell, CELL, String::new())));
        }
    }
    to_mark
}

/// Parses the mail as **HTML**, always.
///
/// `blitz_html::HtmlDocument::from_html` sniffs: if there is an
/// XHTML doctype at the top or `<html>` carries the XHTML namespace, it uses the
/// XML parser. With mails that is the rule (templates from UPS, Mailchimp &
/// co.) — and their markup is not valid XML: `<br>` and `<hr>` stay
/// open and swallow everything that follows. A browser and every mail program
/// parse `text/html` as HTML, whatever the doctype says. The
/// settings are the same as in blitz-html.
fn parse_as_html(html: &str, config: DocumentConfig) -> BaseDocument {
    use html5ever::tendril::TendrilSink;
    use html5ever::tree_builder::{QuirksMode, TreeBuilderOpts};
    let mut document = BaseDocument::new(config);
    {
        let mut mutator = document.mutate();
        let sink = DocumentHtmlParser::new(&mut mutator);
        let options = html5ever::ParseOpts {
            tree_builder: TreeBuilderOpts {
                scripting_enabled: false,
                drop_doctype: true,
                quirks_mode: QuirksMode::NoQuirks,
                ..TreeBuilderOpts::default()
            },
            ..html5ever::ParseOpts::default()
        };
        // Reading from a byte slice does not fail.
        let _ = html5ever::parse_document(sink, options)
            .from_utf8()
            .read_from(&mut html.as_bytes());
    }
    document
}

/// Percentage heights that a browser treats as `auto`, but Blitz does not.
///
/// A height in percent refers to the height of the parent — but only
/// if that is fixed. If it is not fixed (the parent sizes itself
/// by its content), CSS says `auto` applies. Mails like to write `height:100%`
/// on `html`, `body` and every table of the chain; in the browser that has
/// no effect, because there is no fixed height at the start of the chain.
///
/// Blitz (0.3.0-beta.7) resolves them in table cells anyway, against the
/// stretched height of the cell: the first table becomes as tall as the whole
/// mail, everything below slides down by that height, and all you see
/// is the header (#11523, the UPS shipping notification).
///
/// Returns the elements whose percentage height points into nothing. The
/// chain starts indefinite: a mail has no window height, it is as
/// tall as its content — `html { height:100% }` fills nothing here.
fn check_heights(document: &BaseDocument) -> Vec<Mark> {
    use style::values::computed::Size;
    let mut to_mark = Vec::new();
    // (node, is the parent's height fixed?)
    let mut to_visit = vec![(document.root_node().id, false)];
    while let Some((node, definite)) = to_visit.pop() {
        let Some(current) = document.get_node(node) else {
            continue;
        };
        let mut for_children = definite;
        if current.is_element() {
            for_children = match current
                .primary_styles()
                .map(|styles| styles.get_position().height.clone())
            {
                Some(Size::LengthPercentage(value)) if value.0.has_percentage() => {
                    if !definite {
                        to_mark.push((node, HEIGHT, String::new()));
                    }
                    definite
                }
                Some(Size::LengthPercentage(_)) => true,
                _ => false,
            };
        }
        to_visit.extend(current.children.iter().map(|&child| (child, for_children)));
    }
    to_mark
}

/// Column widths in tables with automatic layout, the way a browser
/// reads them.
///
/// Blitz (0.3.0-beta.7, `layout/table.rs`) deviates in three places:
///
/// 1. **Only the first row counts.** Blitz takes the width of a column
///    from the first row alone; what later cells say is dropped. A
///    browser takes the largest a cell of the column asks for. In
///    Postmark there is a header row without widths at the top, below it "Gesamt" with
///    80 % — Blitz distributed by content, and "Gesamt" sat 80 points too
///    far left (#11530).
/// 2. **Percentages are dropped.** Blitz discards percentage widths of cells in
///    automatic layout. `calc()`, on the other hand, it passes through to layout,
///    resolved against the width of the table. So the mark writes
///    the same width as `calc(40% + 0.01px)` into the style attribute; without the
///    tiny length part, Stylo would fold it back into a plain 40 %.
/// 3. **Fixed widths do not shrink.** A cell with `width:150pt` becomes
///    a track of exactly that width in Blitz. A browser reads it in
///    a table without a width of its own as a wish: if the column is narrower,
///    the table shrinks (Word, Outlook). The mark gives the table
///    `min(sum, 100%)` and the cells their share of it in percent —
///    the same width where there is room, and proportionally less where not.
///
/// 4. **Fixed widths also hold against the content.** `width:24px` is a wish in
///    the browser; a column never gets narrower than its longest word.
///    GitHub gives the column "Status" 24 points plus 16 points of padding — in
///    Blitz there was one letter per line (#11620). The width is raised to
///    the minimum width from [`Page::min_widths`].
/// 5. **`width:100%` on a cell** means in the browser: all the rest. The
///    other columns get as narrow as their content allows. Blitz
///    distributed by content instead (GitHub, column "Job").
/// 6. **The table has the last word.** If it says `width:580px` and its cell
///    564 plus twice 16 points of padding, the browser stays at 580; the cell
///    gives way. In Blitz it became 596 (Foundation template from Hetzner,
///    bug #1911); the same applies to a table with `width:100%`. Every column
///    gives way proportionally, none below its minimum width.
///
/// In each case the cell of the FIRST row is set; Blitz reads only that one.
/// Left alone is whatever a browser would resolve differently than Blitz
/// can with a fixed track: cells with `nowrap` and percent (the trick
/// "1 % and no wrap" means: as narrow as the content), columns whose
/// percentages add up to more than 100, percentages in tables without a width of their
/// own, and a first row with `colspan` at that position.
fn check_widths(document: &BaseDocument, minimums: &HashMap<NodeId, Vec<f32>>) -> Vec<Mark> {
    use style::computed_values::table_layout::T as TableLayout;
    use style::values::computed::Size;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(styles) = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
        else {
            continue;
        };
        if styles.clone_table_layout() != TableLayout::Auto {
            continue;
        }
        let own_width = match styles.get_position().width {
            Size::LengthPercentage(_) => true,
            Size::Auto => false,
            _ => continue,
        };
        let raster = table_grid(document, table);
        let Some(first) = raster.first() else {
            continue;
        };
        let columns = raster
            .iter()
            .flatten()
            .map(|cell| cell.column + cell.span)
            .max()
            .unwrap_or(0);
        // Per column: largest percentage, largest fixed width, and whether a
        // cell with a percentage forbids wrapping.
        let mut percents = vec![0.0f32; columns];
        let mut lengths = vec![0.0f32; columns];
        let mut locked = vec![false; columns];
        for cell in raster.iter().flatten().filter(|cell| cell.span == 1) {
            match cell.width {
                CellWidth::Percent(share) => {
                    percents[cell.column] = percents[cell.column].max(share);
                    locked[cell.column] |= cell.no_wrap || share >= 1.0;
                }
                CellWidth::Length(px) => lengths[cell.column] = lengths[cell.column].max(px),
                CellWidth::Unset => {}
            }
        }
        // In the browser percentages refer to the width WITHOUT the spacing
        // between the columns; Taffy computes them against the width including
        // spacing. Subtracted as in Blitz's fixed layout:
        // `calc(p% - p · spacings)`.
        let spacings = match styles.clone_border_collapse() {
            style::computed_values::border_collapse::T::Separate => {
                styles.clone_border_spacing().0.width.px() * columns.saturating_sub(1) as f32
            }
            style::computed_values::border_collapse::T::Collapse => 0.0,
        };
        let first_cell = |column: usize| {
            first
                .iter()
                .find(|cell| cell.column == column && cell.span == 1)
        };

        let minimums = minimums
            .get(&table)
            .filter(|widths| widths.len() == columns);
        // One column that wants all the rest, and no other percentages.
        let rest_column = percents
            .iter()
            .position(|&share| share >= 1.0)
            .filter(|_| percents.iter().filter(|&&share| share > 0.0).count() == 1);
        if let (true, Some(rest), Some(minimums)) = (own_width, rest_column, minimums)
            && columns > 1
            && (0..columns).all(|column| first_cell(column).is_some())
        {
            let others: f32 = minimums.iter().sum::<f32>() - minimums[rest];
            for cell in first {
                let width = if cell.column == rest {
                    format!(
                        "width: max({:.2}px, calc(100% - {:.2}px)) !important",
                        minimums[rest],
                        others + spacings
                    )
                } else {
                    fixed_width(cell, minimums[cell.column])
                };
                to_mark.push((cell.node, "style", style_with(document, cell.node, &width)));
            }
            continue;
        }

        // Fixed columns that are narrower than their content.
        if let Some(minimums) = minimums {
            for cell in first.iter().filter(|cell| cell.span == 1) {
                let required = minimums[cell.column];
                if matches!(cell.width, CellWidth::Length(px) if px > 0.0 && px + cell.extra + 0.5 < required)
                {
                    lengths[cell.column] = lengths[cell.column].max(required - cell.extra);
                    to_mark.push((
                        cell.node,
                        "style",
                        style_with(document, cell.node, &fixed_width(cell, required)),
                    ));
                }
            }
        }

        // Fixed columns that together want more than the table allows itself.
        if let Some(minimums) = minimums
            && own_width
            && percents.iter().all(|&share| share == 0.0)
            && first.len() == columns
            && first
                .iter()
                .all(|cell| matches!(cell.width, CellWidth::Length(px) if px > 0.0))
        {
            let wanted: Vec<f32> = first
                .iter()
                .map(|cell| (lengths[cell.column] + cell.extra).max(minimums[cell.column]))
                .collect();
            let total: f32 = wanted.iter().sum();
            let min_total: f32 = minimums.iter().sum();
            let inner = available_width(document, table) - spacings;
            if inner > 0.0 && total > inner + 0.5 && min_total <= inner && total > min_total {
                let part = (inner - min_total) / (total - min_total);
                for (cell, wanted) in first.iter().zip(&wanted) {
                    let col_min = minimums[cell.column];
                    let share = (col_min + (wanted - col_min) * part) / inner;
                    let width = percent_width(share, spacings);
                    to_mark.push((cell.node, "style", style_with(document, cell.node, &width)));
                }
                continue;
            }
        }

        if own_width && percents.iter().any(|&share| share > 0.0) {
            // If the largest values per column exceed 100 %, the first row alone
            // counts as before, if it adds up on its own.
            let total: f32 = percents.iter().sum();
            let shares: Vec<(usize, f32)> = if total <= 1.005 {
                percents
                    .iter()
                    .enumerate()
                    .map(|(column, &share)| (column, share))
                    .collect()
            } else {
                let own: Vec<(usize, f32)> = first
                    .iter()
                    .filter_map(|cell| match cell.width {
                        CellWidth::Percent(share) => Some((cell.column, share)),
                        _ => None,
                    })
                    .collect();
                if own.iter().map(|(_, share)| share).sum::<f32>() > 1.005 {
                    continue;
                }
                own
            };
            for (column, share) in shares {
                if share <= 0.0 || locked[column] {
                    continue;
                }
                let Some(cell) = first_cell(column) else {
                    continue;
                };
                if matches!(cell.width, CellWidth::Length(_)) {
                    continue;
                }
                to_mark.push((
                    cell.node,
                    "style",
                    style_with(document, cell.node, &percent_width(share, spacings)),
                ));
            }
        } else if !own_width
            // A table with `display:inline-block` (buttons at UPS) is
            // no longer a table; its cells have nothing against which
            // percentages could be resolved.
            && styles.clone_display() == Display::Table
            && columns > 0
            && percents.iter().all(|&share| share == 0.0)
            && lengths.iter().all(|&px| px > 0.0)
            && first.len() == columns
            && first.iter().all(|cell| cell.span == 1)
        {
            // The outer width per column: content plus padding and border of the
            // cell in the first row.
            let outer: Vec<(NodeId, f32)> = first
                .iter()
                .map(|cell| (cell.node, lengths[cell.column] + cell.extra))
                .collect();
            let total: f32 = outer.iter().map(|(_, px)| px).sum();
            if total <= 0.0 {
                continue;
            }
            to_mark.push((
                table,
                "style",
                style_with(
                    document,
                    table,
                    &format!("width: min({total:.2}px, 100%) !important"),
                ),
            ));
            for (node, px) in outer {
                to_mark.push((
                    node,
                    "style",
                    style_with(document, node, &percent_width(px / total, spacings)),
                ));
            }
        }
    }
    to_mark
}

/// The tables for which [`check_widths`] needs minimum widths:
/// automatic layout, and in the first row a fixed width or
/// somewhere a column with 100 %.
fn tables_to_measure(document: &BaseDocument) -> Vec<NodeId> {
    use style::computed_values::table_layout::T as TableLayout;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    tables.retain(|&table| {
        let Some(styles) = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
        else {
            return false;
        };
        if styles.clone_table_layout() != TableLayout::Auto
            || styles.clone_display() != Display::Table
        {
            return false;
        }
        let raster = table_grid(document, table);
        let multi_column = raster
            .iter()
            .flatten()
            .any(|cell| cell.column + cell.span > 1);
        let fixed = raster.first().is_some_and(|row| {
            row.iter()
                .any(|cell| matches!(cell.width, CellWidth::Length(px) if px > 0.0))
        });
        let whole = raster
            .iter()
            .flatten()
            .any(|cell| matches!(cell.width, CellWidth::Percent(share) if share >= 1.0));
        fixed || (multi_column && whole)
    });
    tables
}

/// How wide the content of a table may be, seen from outside.
///
/// The layout alone does not tell: if a table with `width:100%` sits in
/// one with 580 points and its cell asks for 596, Blitz has already stretched
/// both. So on the way up every fixed width counts too,
/// minus padding and border in between. A cell next to others is where
/// it stops: their width depends on the neighbours' content.
fn available_width(document: &BaseDocument, table: NodeId) -> f32 {
    use style::values::computed::Size;
    let mut narrowest = f32::INFINITY;
    let mut extra = 0.0;
    let mut next_node = Some(table);
    while let Some(node) = next_node.and_then(|node| document.get_node(node)) {
        let layout = node.unrounded_layout();
        extra +=
            layout.padding.left + layout.padding.right + layout.border.left + layout.border.right;
        let name = tagname(document, node.id);
        // Rows, row groups and the document node have no size of their own
        // in Blitz (0).
        if layout.size.width > 0.0 {
            narrowest = narrowest.min(layout.size.width - extra);
        }
        let width = node
            .primary_styles()
            .map(|styles| styles.get_position().width.clone());
        match (name.as_deref(), width) {
            (Some("td" | "th"), _) => {
                let alone = node
                    .parent
                    .and_then(|row| document.get_node(row))
                    .is_some_and(|row| {
                        row.children
                            .iter()
                            .filter(|&&child| {
                                document.get_node(child).is_some_and(|k| k.is_element())
                            })
                            .count()
                            == 1
                    });
                if !alone {
                    break;
                }
            }
            // The default for tables is `border-box`: padding and border
            // are inside the width.
            (Some("table"), Some(Size::LengthPercentage(value))) => {
                if let Some(lengths) = value.0.to_length() {
                    narrowest = narrowest.min(lengths.px() - extra);
                    break;
                }
            }
            // A table without a width sizes itself by its content.
            (Some("table"), _) => break,
            _ => {}
        }
        next_node = node.parent;
    }
    narrowest
}

/// `width` for a cell that should be this wide on the outside.
fn fixed_width(cell: &GridCell, outer: f32) -> String {
    format!("width: {:.2}px !important", (outer - cell.extra).max(0.0))
}

/// Tables that have no room next to a floated table.
///
/// `<table align="left" width="100%">` floats; what follows slides
/// below it in the browser as soon as it does not fit beside it. Blitz (taffy 0.16.1,
/// `fits_in_slot`) considers a table without its own width arbitrarily narrow
/// and puts it into the remaining 0 points: to the right of the page. With
/// GitHub the space between heading and box vanished this way (#11620).
///
/// Measured on the finished layout: if such a table sticks out to the right of its
/// parent and a floating sibling precedes it at the same height
/// to its left, it gets `clear: both`.
fn check_floats(document: &BaseDocument) -> Vec<Mark> {
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let floats = |node: &blitz_dom::Node| {
        node.primary_styles()
            .is_some_and(|styles| styles.clone_float().is_floating())
    };
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(node) = document.get_node(table) else {
            continue;
        };
        let Some(parent) = node.parent.and_then(|parent| document.get_node(parent)) else {
            continue;
        };
        if floats(node) {
            continue;
        }
        let position = node.absolute_position(0.0, 0.0);
        let right = position.x + node.final_layout().size.width;
        let inner = parent.final_layout();
        let limit = parent.absolute_position(0.0, 0.0).x + inner.size.width
            - inner.padding.right
            - inner.border.right;
        if right <= limit + 1.0 {
            continue;
        }
        let beside = parent
            .children
            .iter()
            .take_while(|&&child| child != table)
            .filter_map(|&child| document.get_node(child))
            .filter(|child| child.is_element() && floats(child))
            .any(|child| {
                let top = child.absolute_position(0.0, 0.0);
                let dimensions = child.final_layout().size;
                dimensions.width > 0.0
                    && top.x + dimensions.width <= position.x + 1.0
                    && top.y + dimensions.height > position.y
            });
        if beside {
            to_mark.push((
                table,
                "style",
                style_with(document, table, "clear: both !important"),
            ));
        }
    }
    to_mark
}

/// Tables with their own width whose content is wider than they are.
///
/// A browser reads the width of a table as a minimum: if
/// its content asks for more, it gets wider. Blitz (0.3.0-beta.7) holds it fixed,
/// and the content runs over the edge. At Mailchimp a table with
/// `width="600"` sits in one with `width="600"` and a border: the right border
/// lay under the content (#11530). At UPS the fixed 600 table sits in
/// one with 100 %: in a narrow column the outer one becomes as wide as
/// the inner one, and the mail scrolls horizontally instead of being cut off.
///
/// Measured on the finished layout: where the cells stick out to the right beyond the
/// content box, the table gets the width it
/// needs. Below one point it stays as it is — rounding.
fn check_overflow(document: &BaseDocument) -> Vec<Mark> {
    use style::values::computed::Size;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(node) = document.get_node(table) else {
            continue;
        };
        let own_width = node.primary_styles().is_some_and(|styles| {
            matches!(&styles.get_position().width, Size::LengthPercentage(_))
        });
        if !own_width {
            continue;
        }
        let layout = node.final_layout();
        let left = node.absolute_position(0.0, 0.0).x;
        let right = table_rows(document, table)
            .into_iter()
            .filter_map(|row| document.get_node(row))
            .flat_map(|row| row.children.to_vec())
            .filter(|&cell| matches!(tagname(document, cell).as_deref(), Some("td" | "th")))
            .filter_map(|cell| document.get_node(cell))
            .map(|cell| cell.absolute_position(0.0, 0.0).x + cell.final_layout().size.width)
            .fold(f32::NEG_INFINITY, f32::max);
        if !right.is_finite() {
            continue;
        }
        let required = right - left + layout.padding.right + layout.border.right;
        if required > layout.size.width + 1.0 {
            to_mark.push((
                table,
                "style",
                style_with(
                    document,
                    table,
                    &format!("width: {}px !important", required.ceil()),
                ),
            ));
        }
    }
    to_mark
}

/// `width: calc(p% + 0.01px)`, see [`check_widths`]; minus the
/// share of the spacing between the columns.
fn percent_width(share: f32, spacings: f32) -> String {
    format!(
        "width: calc({}% + {}px) !important",
        share * 100.0,
        0.01 - share * spacings
    )
}

/// The style attribute of an element with one more declaration.
fn style_with(document: &BaseDocument, node: NodeId, extra_style: &str) -> String {
    let so_far = document
        .get_node(node)
        .and_then(|node| node.element_data())
        .and_then(|element| element.attr(attr_name("style").local))
        .unwrap_or_default()
        .trim()
        .trim_end_matches(';')
        .to_owned();
    if so_far.is_empty() {
        extra_style.to_owned()
    } else {
        format!("{so_far}; {extra_style}")
    }
}

/// What a cell says about its width.
#[derive(Clone, Copy, PartialEq)]
enum CellWidth {
    Unset,
    /// Share, 0.4 for 40 %.
    Percent(f32),
    /// Content width in points.
    Length(f32),
}

/// A visible cell in the grid of its table.
struct GridCell {
    node: NodeId,
    column: usize,
    span: usize,
    width: CellWidth,
    no_wrap: bool,
    /// Padding and border left and right — what comes on top of the content width
    /// (0 with `box-sizing: border-box`).
    extra: f32,
}

/// The cells of a table, row by row, with their column — the way
/// a browser places them: `colspan` occupies several columns, `rowspan`
/// occupies the column in the following rows too.
fn table_grid(document: &BaseDocument, table: NodeId) -> Vec<Vec<GridCell>> {
    use style::computed_values::box_sizing::T as BoxSizing;
    use style::values::computed::Size;
    use style::values::specified::text::TextWrapMode;
    let mut occupied: Vec<usize> = Vec::new();
    let mut raster = Vec::new();
    for row in table_rows(document, table) {
        for rest in occupied.iter_mut() {
            *rest = rest.saturating_sub(1);
        }
        let mut cells = Vec::new();
        let mut column = 0;
        let children = document
            .get_node(row)
            .map(|node| node.children.to_vec())
            .unwrap_or_default();
        for cell in children {
            if !matches!(tagname(document, cell).as_deref(), Some("td" | "th")) {
                continue;
            }
            let Some(node) = document.get_node(cell) else {
                continue;
            };
            let Some(styles) = node.primary_styles() else {
                continue;
            };
            if styles.clone_display() == Display::None {
                continue;
            }
            let number = |name: &str, max: usize| {
                node.element_data()
                    .and_then(|element| element.attr(attr_name(name).local))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .map_or(1, |value| value.clamp(1, max))
            };
            let span = number("colspan", 1000);
            let rows = number("rowspan", 65534);
            while occupied.get(column).is_some_and(|&rest| rest > 0) {
                column += 1;
            }
            let width = match &styles.get_position().width {
                Size::LengthPercentage(value) => {
                    if let Some(share) = value.0.to_percentage() {
                        CellWidth::Percent(share.0)
                    } else if let Some(lengths) = value.0.to_length() {
                        CellWidth::Length(lengths.px())
                    } else {
                        CellWidth::Unset
                    }
                }
                _ => CellWidth::Unset,
            };
            let extra = if styles.get_position().box_sizing == BoxSizing::BorderBox {
                0.0
            } else {
                let padding = styles.get_padding();
                let border = styles.get_border();
                let px = |value: &style::values::computed::LengthPercentage| {
                    value.to_length().map_or(0.0, |lengths| lengths.px())
                };
                let left = if border.border_left_style.none_or_hidden() {
                    0.0
                } else {
                    border.border_left_width.0.to_f32_px()
                };
                let right = if border.border_right_style.none_or_hidden() {
                    0.0
                } else {
                    border.border_right_width.0.to_f32_px()
                };
                px(&padding.padding_left.0) + px(&padding.padding_right.0) + left + right
            };
            cells.push(GridCell {
                node: cell,
                column,
                span,
                width,
                no_wrap: styles.get_inherited_text().text_wrap_mode == TextWrapMode::Nowrap,
                extra,
            });
            if occupied.len() < column + span {
                occupied.resize(column + span, 0);
            }
            for rest in &mut occupied[column..column + span] {
                *rest = rows;
            }
            column += span;
        }
        raster.push(cells);
    }
    raster
}

/// The rows of a table: directly inside it or in `thead`/`tbody`/`tfoot`.
fn table_rows(document: &BaseDocument, table: NodeId) -> Vec<NodeId> {
    let children = |node: NodeId| {
        document
            .get_node(node)
            .map(|node| node.children.to_vec())
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    for child in children(table) {
        match tagname(document, child).as_deref() {
            Some("tr") => rows.push(child),
            Some("thead" | "tbody" | "tfoot") => rows.extend(
                children(child)
                    .into_iter()
                    .filter(|grandchild| tagname(document, *grandchild).as_deref() == Some("tr")),
            ),
            _ => {}
        }
    }
    rows
}

/// Node, attribute name, value. Set before the first layout.
type Mark = (NodeId, &'static str, String);

const STACK: &str = "data-rustymail-stapel";
const CELL: &str = "data-rustymail-zelle";
const HEIGHT: &str = "data-rustymail-hoehe";
const NO_IMAGE: &str = "data-rustymail-ohne-bild"; // i18n: keep — HTML attribute
const ALT_TEXT: &str = "data-rustymail-alt-text";
const REPLACED: &str = "data-rustymail-ersetzt";
const SEPARATE: &str = "data-rustymail-getrennt";

/// The UA stylesheet for `Page::rescue`. UA rules with `!important`
/// stand above everything the mail itself says in the cascade.
fn table_sheet() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(&format!(
            "[{STACK}] {{ display: block !important; }}\n\
             [{CELL}] {{ display: table-cell !important; }}\n\
             [{HEIGHT}] {{ height: auto !important; }}\n\
             img[{NO_IMAGE}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; }}\n\
             img[{REPLACED}] {{ display: none !important; }}\n\
             table[{SEPARATE}] {{ border-collapse: separate !important; border-spacing: 0 !important; }}\n\
             [{ALT_TEXT}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; \
                 height: auto !important; min-height: 0 !important; \
                 padding: 0 2px !important; overflow: hidden !important; white-space: nowrap !important; \
                 text-align: center !important; text-decoration: none !important; }}"
        ))
    });
    &SHEET
}

/// Writes out every `bgcolor` as `#rrggbb` before Blitz reads it.
///
/// Blitz (blitz-dom 0.3.0-beta.7, `parse_color_attr`) only gets the long
/// form right: with `#eef` it takes 0x0e instead of 0xee and paints almost
/// black; colour names and values without `#` it skips entirely.
fn inline_background_colors(document: &mut BaseDocument) {
    let name = attr_name("bgcolor");
    let mut to_visit = vec![document.root_node().id];
    let mut hits = Vec::new();
    while let Some(node) = to_visit.pop() {
        let Some(current) = document.get_node(node) else {
            continue;
        };
        to_visit.extend(&current.children);
        if let Some(color) = current
            .element_data()
            .and_then(|element| element.attr(name.local.clone()))
            .and_then(legacy_color)
        {
            hits.push((node, color));
        }
    }
    if hits.is_empty() {
        return;
    }
    let mut mutator = document.mutate();
    for (node, [red, green, blue]) in hits {
        mutator.set_attribute(
            node,
            name.clone(),
            &format!("#{red:02x}{green:02x}{blue:02x}"),
        );
    }
}

/// Images that are not shown (remote ones before consent, missing
/// `cid:`) keep the space the mail gives them — as in every
/// mail program. Without a frame a nameless white area would remain there;
/// Chromium and Outlook paint a box. Marked is whatever itself
/// names a width and height of 16 points or more.
///
/// An image without a height has no such box and would collapse to
/// nothing. If it has alt text, a framed box with this text, as wide as
/// the image and one line tall, takes its place — as in
/// Chromium (#11530). Tracking pixels (a dimension under 16) and images without alt text
/// stay invisible instead of appearing as a dot.
fn mark_placeholders(document: &mut BaseDocument, images: &HashMap<String, Arc<Vec<u8>>>) {
    let mut found = Vec::new();
    elements_with(document, document.root_node().id, "img", &mut found);
    let dimension = |element: &blitz_dom::ElementData, name: &str| {
        element
            .attr(attr_name(name).local)
            .and_then(|value| value.trim().trim_end_matches("px").parse::<f32>().ok())
    };
    // The browsers' aspect ratio rule: `width`/`height` becomes
    // `aspect-ratio: auto w / h`. Without it an image with `style=
    // "height:auto"` (Cerberus, many templates) without content collapses into a
    // line; Chromium keeps the box at full size.
    let mut boxes: Vec<(NodeId, String)> = Vec::new();
    // Image, alt text, style of the replacement.
    let mut texts: Vec<(NodeId, String, String)> = Vec::new();
    for image in found {
        let Some(element) = document
            .get_node(image)
            .and_then(|node| node.element_data())
        else {
            continue;
        };
        let source = element
            .attr(attr_name("src").local)
            .unwrap_or_default()
            .trim();
        if source.starts_with("data:") || images.contains_key(source) {
            continue;
        }
        let styles = element.attr(attr_name("style").local).unwrap_or_default();
        let (width, height) = (dimension(element, "width"), dimension(element, "height"));
        if width.is_some_and(|value| value < 16.0) || height.is_some_and(|value| value < 16.0) {
            continue;
        }
        match (width, height) {
            (Some(width), Some(height)) => {
                boxes.push((image, format!("{styles}; aspect-ratio: {width} / {height}")));
            }
            (width, None) => {
                let alt = element
                    .attr(attr_name("alt").local)
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if alt.is_empty() {
                    continue;
                }
                // The width from the attribute first, so that a `width` in the
                // mail's style (87.5 %, `max-width`) beats it — as with the
                // image itself.
                let prefix = width
                    .map(|px| format!("width: {px}px; "))
                    .unwrap_or_default();
                texts.push((
                    image,
                    alt,
                    format!("display: inline-block; max-width: 100%; {prefix}{styles}"),
                ));
            }
            (None, Some(_)) => {}
        }
    }
    if boxes.is_empty() && texts.is_empty() {
        return;
    }
    let mut mutator = document.mutate();
    for (image, styles) in boxes {
        mutator.set_attribute(image, attr_name(NO_IMAGE), "");
        mutator.set_attribute(image, attr_name("style"), &styles);
    }
    for (image, alt, styles) in texts {
        let substitute = mutator.create_element(
            QualName::new(None, ns!(html), LocalName::from("span")),
            vec![
                blitz_dom::Attribute {
                    name: attr_name(ALT_TEXT),
                    value: String::new(),
                },
                blitz_dom::Attribute {
                    name: attr_name("style"),
                    value: styles,
                },
            ],
        );
        let text = mutator.create_text_node(&alt);
        mutator.append_children(substitute, &[text]);
        mutator.insert_nodes_after(image, &[substitute]);
        mutator.set_attribute(image, attr_name(REPLACED), "");
    }
}

/// A colour by the legacy HTML rules ("rules for parsing a legacy colour
/// value"). They accept almost anything: whatever is not a hex digit counts as 0.
/// <https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-a-legacy-colour-value>
fn legacy_color(value: &str) -> Option<[u8; 3]> {
    if value.is_empty() {
        return None;
    }
    let value = value.trim_matches([' ', '\t', '\n', '\r', '\x0c']);
    if value.eq_ignore_ascii_case("transparent") {
        return None;
    }
    // Only pure letters are a name — `parse_color` would otherwise also read
    // `rgb(…)`, which a browser does not do here.
    if !value.is_empty()
        && value
            .bytes()
            .all(|character| character.is_ascii_alphabetic())
        && let Ok(color) = peniko::color::parse_color(&value.to_ascii_lowercase())
    {
        let color = color.to_alpha_color::<peniko::color::Srgb>().to_rgba8();
        return Some([color.r, color.g, color.b]);
    }
    let hex_digit = |character: char| character.to_digit(16).unwrap_or(0) as u8;
    if let Some(short) = value.strip_prefix('#')
        && short.len() == 3
        && short.bytes().all(|character| character.is_ascii_hexdigit())
    {
        let mut channels = short.chars().map(|character| hex_digit(character) * 17);
        return Some([channels.next()?, channels.next()?, channels.next()?]);
    }

    let mut digits: Vec<u8> = Vec::new();
    for character in value.chars() {
        // Characters beyond U+FFFF count double (two UTF-16 units).
        digits.extend(std::iter::repeat_n(
            hex_digit(character),
            character.len_utf16(),
        ));
    }
    digits.truncate(128);
    if value.starts_with('#') {
        digits.remove(0);
    }
    while digits.is_empty() || !digits.len().is_multiple_of(3) {
        digits.push(0);
    }
    let mut lengths = digits.len() / 3;
    let mut shares: Vec<&[u8]> = digits.chunks(lengths).collect();
    if lengths > 8 {
        shares
            .iter_mut()
            .for_each(|part| *part = &part[lengths - 8..]);
        lengths = 8;
    }
    while lengths > 2 && shares.iter().all(|part| part[0] == 0) {
        shares.iter_mut().for_each(|part| *part = &part[1..]);
        lengths -= 1;
    }
    let value_of = |part: &[u8]| part.iter().take(2).fold(0, |total, pos| total * 16 + pos);
    Some([
        value_of(shares[0]),
        value_of(shares[1]),
        value_of(shares[2]),
    ])
}

fn color_scheme(dark: bool) -> ColorScheme {
    if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

/// What a browser changes by itself in the dark and Blitz does not: the
/// default for text and links. A mail with dark rules often
/// only sets its surfaces and relies on the browser for the rest —
/// without these lines its body text would be black on [`DARK_BACKGROUND`].
/// Without `!important`: what the mail itself says applies. Only takes effect when
/// painting dark; light changes nothing.
fn dark_defaults() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "@media (prefers-color-scheme: dark) {\n\
             html { color: #e6e7ea; }\n\
             a:link, a:visited { color: #6ea4ff; }\n\
             }",
        )
    });
    &SHEET
}

/// Like a mail program, not like a browser: a string without a
/// break opportunity (long address, "YYYY…") is wrapped. A browser would let
/// it run out and offer horizontal scrolling; the reading column
/// does not have that, and Blitz would cut it off at the edge (#1849).
///
/// `anywhere` instead of `break-word`: only `anywhere` counts when sizing.
/// Otherwise a table cell with a long address would stretch the table beyond the
/// column, and it would be cut off anyway. Without `!important`:
/// what the mail itself says applies.
/// `<hr>` as in Chromium (#11530). Blitz paints the default `inset` in
/// grey almost black at the top (#2c2c2c) and grey at the bottom; Chromium #9a9a9a at the top
/// and #eeeeee at the bottom — a fine light line instead of a dark one. Rules
/// of the mail take precedence (UA sheet).
///
/// `size="1"` with `color` or `noshade` means per the HTML standard: borders
/// of 0.5 px each. Stylo rounds them up to 1 px, and the fine line
/// becomes two rows. Chromium paints one; for that the rule sits with
/// `!important` above the presentational attribute.
fn border_lines() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "hr:not([color]):not([noshade]) { border-style: solid; border-color: #9a9a9a #eeeeee #eeeeee #9a9a9a; }\n\
             hr[size=\"1\"][color], hr[size=\"1\"][noshade] { border-width: 1px 1px 0 1px !important; }",
        )
    });
    &SHEET
}

/// `<table align="center">` centred, as the HTML standard prescribes
/// (section "Tables" of the rendering rules: `margin-inline: auto`). Blitz
/// only brings `left` and `right` in its default sheet; a mail centred
/// this way sat at the left edge. Without `!important`: if the
/// mail sets a margin itself, that applies — in Chromium and Gecko it beats
/// the attribute too. Case does not matter (`ALIGN=CENTER`).
fn alignment() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "table[align=\"center\" i] { margin-left: auto; margin-right: auto; }",
        )
    });
    &SHEET
}

/// The margin as padding of the root element, at top and bottom always
/// the full one, left and right the one that still has room
/// ([`Page::fit_margin`]). The background of the root element
/// (or that of `body`) fills the whole area per CSS, the content is
/// indented. The width for media queries stays that of the column. `!important`,
/// because many mails set `html, body { padding: 0 }`; `border-box`, so that
/// an `html { width: 100% }` does not get too wide by the margin.
fn margin_sheet(vertical: f32, horizontal: f32) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!(
        "html {{ padding: {vertical}px {horizontal}px !important; box-sizing: border-box !important; }}"
    ))
}

/// A margin one can compute with: finite, not negative, whole
/// points.
fn margin_width(margin: f32) -> f32 {
    if margin.is_finite() {
        margin.clamp(0.0, 64.0).round()
    } else {
        0.0
    }
}

fn wrapping() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> =
        LazyLock::new(|| UserAgentStylesheet::parse("html { overflow-wrap: anywhere; }"));
    &SHEET
}

fn attr_name(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}

fn tagname(document: &BaseDocument, node: NodeId) -> Option<String> {
    document
        .get_node(node)?
        .element_data()
        .map(|element| element.name.local.to_string())
}

fn elements_with(document: &BaseDocument, node: NodeId, name: &str, hits: &mut Vec<NodeId>) {
    let Some(current) = document.get_node(node) else {
        return;
    };
    if current
        .element_data()
        .is_some_and(|element| &*element.name.local == name)
    {
        hits.push(node);
    }
    for &child in &current.children {
        elements_with(document, child, name, hits);
    }
}

fn image_keys(images: &HashMap<String, Arc<Vec<u8>>>) -> Vec<&String> {
    let mut key: Vec<&String> = images.keys().collect();
    key.sort();
    key
}

fn scale(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.min(4.0)
    } else {
        1.0
    }
}

/// How wide to paint: the column, or the mail if it is wider
/// (a fixed 600 points in a narrow column). A browser does not cut off
/// there but scrolls horizontally; the UI does too.
/// At most what [`width_px`] allows (4000 points).
fn paint_width(document: &BaseDocument, width_px: u32, scale: f32) -> u32 {
    // `scrollWidth` of the root element, as a browser measures it.
    let content = document.root_element().scroll_width();
    let column = width_px as f32 / scale;
    // One point of slack: rounding should not create a scroll bar.
    if content <= column + 1.0 {
        return width_px;
    }
    width_px.max(self::width_px(content.ceil(), scale))
}

fn width_px(width: f32, scale: f32) -> u32 {
    (width.clamp(80.0, 4000.0) * scale).round() as u32
}

fn tile(
    document: &mut BaseDocument,
    width: u32,
    top: u32,
    height: u32,
    scale: f32,
    dark: bool,
) -> Tile {
    document.set_viewport_scroll(blitz_dom::Point {
        x: 0.0,
        y: f64::from(top) / f64::from(scale),
    });
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut renderer = VelloCpuImageRenderer::new(width, height);
    renderer.render(
        |scene| {
            // White background: mails without their own background colour are written for
            // white, and the UI needs opaque pixels
            // anyway (vello delivers premultiplied alpha). The dark
            // version of a mail is written for a dark background.
            let [red, green, blue] = DARK_BACKGROUND;
            scene.fill(
                peniko::Fill::NonZero,
                kurbo::Affine::IDENTITY,
                if dark {
                    peniko::Color::from_rgb8(red, green, blue)
                } else {
                    peniko::Color::WHITE
                },
                None,
                &kurbo::Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                anyrender::AntiAliasing::default(),
            );
            // Glyphs like FreeType with `hintslight`, see `hinting`.
            let mut surface = hinting::LikeFreetype::new(scene);
            blitz_paint::paint_scene(
                &mut surface,
                document,
                f64::from(scale),
                width,
                height,
                0,
                0,
            );
        },
        &mut rgba,
    );
    Tile {
        top,
        width,
        height,
        rgba,
    }
}

/// The system's fonts, searched once. Searching takes time; searching
/// again per mail would mean waiting every time one is opened.
fn font_context() -> FontContext {
    static FONTS: OnceLock<Mutex<FontContext>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut context = FontContext::default();
            let mut names: Vec<String> = context
                .collection
                .family_names()
                .map(str::to_owned)
                .collect();
            names.sort_by_key(|name| name.to_lowercase());
            names.dedup();
            let _ = INSTALLED.set(names);
            fallback_fonts(&mut context.collection);
            Mutex::new(context)
        })
        .lock()
        .map(|context| context.clone())
        .unwrap_or_default()
}

static INSTALLED: OnceLock<Vec<String>> = OnceLock::new();

/// The family names of the installed fonts, in alphabetical order — for
/// choosing the [`DefaultFont`]. Without the substitute names (Arial, Calibri …)
/// that only exist in the mail view.
pub fn installed_fonts() -> &'static [String] {
    drop(font_context());
    INSTALLED.get().map_or(&[], Vec::as_slice)
}

/// Fonts that mails name and that usually do not exist on Linux
/// — by their generic family. A mail often writes only `font-family:
/// Arial` without `sans-serif` after it. A browser asks fontconfig and
/// gets Liberation Sans; Blitz (fontique) does not know these substitution rules
/// and takes the default, a serif font. Then a
/// newsletter that is sans-serif in Thunderbird and Outlook shows up in Times.
///
/// Per generic family: the names that get a substitute, and common free
/// fonts of that family as a fallback in case the system reports nothing for the
/// family itself. Only fonts of the same family — an Arial is
/// better not replaced at all than replaced by a serif font.
type FallbackRule = (
    parley::fontique::GenericFamily,
    &'static [&'static str],
    &'static [&'static str],
);
const FALLBACK_RULES: [FallbackRule; 3] = {
    use parley::fontique::GenericFamily;
    [
        (
            GenericFamily::SansSerif,
            &[
                "Arial",
                "Helvetica",
                "Helvetica Neue", // i18n: keep — a font
                "Verdana",
                "Tahoma",
                "Segoe UI",
                "Calibri",
                "Aptos",
                "Trebuchet MS",
                "Lucida Grande",
                "Lucida Sans Unicode",
                "Geneva",
                "Candara",
                "Corbel",
                "Century Gothic",
                "Franklin Gothic Medium",
                "Gill Sans",
                "-apple-system",
                "BlinkMacSystemFont",
            ],
            &[
                "Liberation Sans",
                "Arimo",
                "DejaVu Sans",
                "Noto Sans",
                "Cantarell",
                "Ubuntu",
                "Roboto",
                "Open Sans",
                "Inter",
                "FreeSans",
            ],
        ),
        (
            GenericFamily::Serif,
            &[
                "Times New Roman",
                "Times",
                "Georgia",
                "Cambria",
                "Garamond",
                "Palatino",
                "Palatino Linotype",
                "Book Antiqua",
                "Baskerville",
            ],
            &[
                "Liberation Serif",
                "Tinos",
                "DejaVu Serif",
                "Noto Serif",
                "FreeSerif",
            ],
        ),
        (
            GenericFamily::Monospace,
            &[
                "Courier New",
                "Courier",
                "Consolas",
                "Lucida Console",
                "Monaco",
                "Menlo",
            ],
            &[
                "Liberation Mono",
                "Cousine",
                "DejaVu Sans Mono",
                "Noto Sans Mono",
                "FreeMono",
            ],
        ),
    ]
};

/// Registers every missing font from [`FALLBACK_RULES`] under its name, with the
/// files of an existing font of its generic family — as fontconfig does
/// for a browser. What is installed stays untouched.
fn fallback_fonts(collection: &mut parley::fontique::Collection) {
    fallback_fonts_with(collection, |collection, generic_family| {
        collection.generic_families(generic_family).collect()
    });
}

/// [`fallback_fonts`] with its own answer to "which fonts does the
/// generic family have?" — the test uses it to play a system that reports nothing.
fn fallback_fonts_with(
    collection: &mut parley::fontique::Collection,
    report_generic: impl Fn(
        &mut parley::fontique::Collection,
        parley::fontique::GenericFamily,
    ) -> Vec<parley::fontique::FamilyId>,
) {
    use parley::fontique::FontInfoOverride;
    for (generic_family, names, fallback) in FALLBACK_RULES {
        let unmatched: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| collection.family_id(name).is_none())
            .collect();
        if unmatched.is_empty() {
            continue;
        }
        // First what the system reports for the generic family, then the known
        // free fonts. The first one with readable files is taken.
        let mut candidates = report_generic(collection, generic_family);
        candidates.extend(
            fallback
                .iter()
                .filter_map(|name| collection.family_id(name)),
        );
        let Some(files) = candidates
            .into_iter()
            .map(|family_id| font_files(collection, family_id))
            .find(|files| !files.is_empty())
        else {
            continue;
        };
        for name in unmatched {
            for data in &files {
                collection.register_fonts(
                    data.clone(),
                    Some(FontInfoOverride {
                        family_name: Some(name),
                        ..FontInfoOverride::default()
                    }),
                );
            }
        }
    }
}

/// The files of a font family, each read once.
fn font_files(
    collection: &mut parley::fontique::Collection,
    family_id: parley::fontique::FamilyId,
) -> Vec<parley::fontique::Blob<u8>> {
    use parley::fontique::{Blob, SourceKind};
    let Some(family) = collection.family(family_id) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for face in family.fonts() {
        let source = face.source();
        if !seen.insert(source.id) {
            continue;
        }
        match source.kind() {
            SourceKind::Memory(data) => files.push(data.clone()),
            SourceKind::Path(path) => {
                if let Ok(data) = std::fs::read(path) {
                    files.push(Blob::new(Arc::new(data)));
                }
            }
        }
    }
    files
}

/// A `NetProvider` without network.
struct NoNetwork {
    images: HashMap<String, Bytes>,
    missing: Mutex<(Vec<String>, HashSet<String>)>,
}

impl NoNetwork {
    fn new(images: &HashMap<String, Arc<Vec<u8>>>) -> Self {
        Self {
            images: images
                .iter()
                .map(|(address, content)| (address.clone(), Bytes::from(content.as_ref().clone())))
                .collect(),
            missing: Mutex::new((Vec::new(), HashSet::new())),
        }
    }

    fn missing(&self) -> Vec<String> {
        self.missing
            .lock()
            .map(|css_list| css_list.0.clone())
            .unwrap_or_default()
    }
}

impl NetProvider for NoNetwork {
    fn fetch(&self, _doc_id: usize, net_request: Request, reply: Box<dyn NetHandler>) {
        let address = net_request.url.as_str().to_owned();
        // `cid:` has no path part that a URL library could rewrite;
        // so the address is the same as in the HTML.
        if let Some(content) = self.images.get(&address) {
            reply.bytes(address, content.clone());
            return;
        }
        if let Ok(mut css_list) = self.missing.lock()
            && css_list.1.insert(address.clone())
        {
            css_list.0.push(address.clone());
        }
        // i18n: keep-start — goes to Blitz's net callback, which drops it
        reply.error(address, "Kein Netz in der Mailansicht".to_owned());
        // i18n: keep-end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_with(
        html: &str,
        width: f32,
        images: HashMap<String, Arc<Vec<u8>>>,
    ) -> (Page, Rendering) {
        let request = RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images,
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request);
        let rendering = page.render(&request);
        (page, rendering)
    }

    fn render(html: &str, width: f32) -> Rendering {
        render_with(html, width, HashMap::new()).1
    }

    fn pixel(rendering: &Rendering, x: u32, y: u32) -> [u8; 4] {
        let tile = rendering
            .tiles
            .iter()
            .find(|tile| y >= tile.top && y < tile.top + tile.height)
            .expect("tile");
        let pos = (((y - tile.top) * tile.width + x) * 4) as usize;
        tile.rgba[pos..pos + 4].try_into().unwrap()
    }

    #[test]
    fn color_and_dimensions_arrive() {
        let rendering = render(
            r#"<body style="margin:0"><div style="background:#ff0000;width:100px;height:300px"></div></body>"#,
            400.0,
        );
        assert_eq!(rendering.tiles[0].width, 400);
        assert!(rendering.height >= 300.0, "{}", rendering.height);
        assert_eq!(pixel(&rendering, 50, 150), [255, 0, 0, 255]);
        // Next to it the white background.
        assert_eq!(pixel(&rendering, 300, 150), [255, 255, 255, 255]);
    }

    /// `bgcolor` follows the legacy HTML rules, not CSS: three digits
    /// are doubled, the `#` may be missing, names count.
    #[test]
    fn bgcolor_is_read_like_in_a_browser() {
        for (value, color) in [
            ("#eef", [0xee, 0xee, 0xff]),
            ("#EEF", [0xee, 0xee, 0xff]),
            ("eef", [0x0e, 0x0e, 0x0f]),
            ("#eeeeff", [0xee, 0xee, 0xff]),
            ("eeeeff", [0xee, 0xee, 0xff]),
            (" #eef ", [0xee, 0xee, 0xff]),
            ("yellow", [0xff, 0xff, 0x00]),
            ("LightBlue", [0xad, 0xd8, 0xe6]),
            // No value: the white background remains.
            ("", [0xff, 0xff, 0xff]),
            ("transparent", [0xff, 0xff, 0xff]),
        ] {
            let rendering = render(
                &format!(
                    r#"<body style="margin:0"><table width="100%" height="80" bgcolor="{value}"><tr><td>&nbsp;</td></tr></table></body>"#
                ),
                400.0,
            );
            let [red, green, blue, _] = pixel(&rendering, 300, 10);
            assert_eq!([red, green, blue], color, "bgcolor={value:?}");
        }
    }

    #[test]
    fn a_color_in_the_style_beats_bgcolor() {
        let rendering = render(
            r##"<body style="margin:0"><table width="100%" height="80" bgcolor="#eef" style="background:#ff0000"><tr><td>&nbsp;</td></tr></table></body>"##,
            400.0,
        );
        assert_eq!(pixel(&rendering, 300, 10), [255, 0, 0, 255]);
    }

    #[test]
    fn long_mails_are_cut_into_tiles() {
        let rendering = render(
            r#"<body style="margin:0"><div style="height:2500px;background:#00ff00"></div><div style="height:100px;background:#0000ff"></div></body>"#,
            200.0,
        );
        assert_eq!(rendering.tiles.len(), 3, "{}", rendering.height);
        assert_eq!(pixel(&rendering, 10, 2000), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 10, 2550), [0, 0, 255, 255]);
    }

    #[test]
    fn table_layout_adapts_to_the_width() {
        let html = r#"<body style="margin:0"><table width="100%" cellspacing="0" cellpadding="0"><tr>
            <td style="background:#ff0000;height:50px">&nbsp;</td>
            <td style="background:#0000ff;height:50px">&nbsp;</td></tr></table></body>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(300.0));
        // The same page, only laid out again — as when dragging the window.
        for width in [300.0, 900.0, 500.0] {
            let rendering = page.render(&request(width));
            let b = width as u32;
            assert_eq!(rendering.tiles[0].width, b);
            assert_eq!(pixel(&rendering, b / 4, 25), [255, 0, 0, 255], "{width}");
            assert_eq!(
                pixel(&rendering, b * 3 / 4, 25),
                [0, 0, 255, 255],
                "{width}"
            );
        }
    }

    fn red_and_blue(rendering: &Rendering) -> (bool, bool) {
        let has = |color: [u8; 4]| {
            rendering
                .tiles
                .iter()
                .any(|tile| tile.rgba.as_chunks::<4>().0.contains(&color))
        };
        (has([255, 0, 0, 255]), has([0, 0, 255, 255]))
    }

    #[test]
    fn responsive_columns_stack_instead_of_vanishing() {
        // The pattern from almost every newsletter: two columns that slide
        // below each other in narrow windows via a media query.
        let html = r#"<html><head><style>
            .spalte { width: 50%; }
            @media (max-width: 500px) { .spalte { display: block !important; width: 100% !important; } }
            </style></head><body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0"><tr>
            <td class="spalte"><div style="background:#ff0000;height:40px">a</div></td>
            <td class="spalte"><div style="background:#0000ff;height:40px">b</div></td>
            </tr></table></body></html>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(300.0));
        let narrow = page.render(&request(300.0));
        assert_eq!(
            red_and_blue(&narrow),
            (true, true),
            "narrow: a column is missing"
        );
        // Stacked: red on top, blue below, both across the full width.
        assert_eq!(pixel(&narrow, 250, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&narrow, 50, 60), [0, 0, 255, 255]);

        // Wide again: side by side, the rescue from before must not
        // stick.
        let wide = page.render(&request(800.0));
        assert_eq!(pixel(&wide, 100, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&wide, 700, 20), [0, 0, 255, 255]);
    }

    #[test]
    fn a_single_restacked_cell_keeps_its_content() {
        let (_, rendering) = render_with(
            r#"<body style="margin:0"><table width="100%"><tr>
               <td style="display:inline-block"><div style="background:#ff0000;height:40px;width:40px">a</div></td>
               <td><div style="background:#0000ff;height:40px">b</div></td></tr></table></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(red_and_blue(&rendering), (true, true));
    }

    #[test]
    fn nothing_is_loaded_that_was_not_supplied() {
        let rendering = render(
            r#"<html><head><link rel="stylesheet" href="https://tracker.example/a.css">
               <style>@import url("https://tracker.example/b.css"); body{background:url(https://tracker.example/hg.png)}</style></head>
               <body><img src="https://tracker.example/pixel.gif" width="1" height="1"><img src="cid:logo@x"></body></html>"#,
            400.0,
        );
        for expected in [
            "https://tracker.example/pixel.gif",
            "cid:logo@x",
            "https://tracker.example/hg.png",
        ] {
            assert!(
                rendering.missing.iter().any(|address| address == expected),
                "{expected} missing in {:?}",
                rendering.missing
            );
        }
    }

    #[test]
    fn supplied_cid_image_is_painted() {
        // A 2×2 PNG in pure red.
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[255, 0, 0, 255].repeat(4))
                .unwrap();
        }
        let mut images = HashMap::new();
        images.insert("cid:logo@x".to_owned(), Arc::new(png));
        let (_, rendering) = render_with(
            r#"<body style="margin:0"><img src="cid:logo@x" width="100" height="100" style="display:block"></body>"#,
            300.0,
            images,
        );
        assert!(rendering.missing.is_empty(), "{:?}", rendering.missing);
        assert_eq!(pixel(&rendering, 50, 50), [255, 0, 0, 255]);
    }

    fn link_at(document: &BaseDocument, x: f32, y: f32) -> Option<String> {
        selection::link_at(document, x, y).map(|link| link.target)
    }

    #[test]
    fn link_is_found_at_its_position_even_far_down() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:20px"><p style="margin:0;height:30px">Davor</p>
               <a href="https://example.org/ziel" style="display:block;height:40px">Hier</a>
               <div style="height:3000px"></div>
               <p style="margin:0">Text mit <a href="https://example.org/unten">Verweis</a> drin</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(
            link_at(&page.document, 20.0, 45.0).as_deref(),
            Some("https://example.org/ziel")
        );
        assert_eq!(link_at(&page.document, 20.0, 5.0), None);
        // In the body text, about 3070 points down: to its left "Text mit",
        // which is not a link.
        assert_eq!(link_at(&page.document, 5.0, 3080.0), None);
        let hit = (60..250)
            .step_by(5)
            .find_map(|x| link_at(&page.document, x as f32, 3080.0));
        assert_eq!(hit.as_deref(), Some("https://example.org/unten"));
    }

    /// #1849: a string without a break opportunity is wrapped instead of
    /// cut off at the right edge — in the paragraph, in the link and in the
    /// table cell, which would otherwise stretch the table beyond the column.
    #[test]
    fn worms_are_wrapped_instead_of_cut_off() {
        let worm = "Y".repeat(400);
        let address = format!("https://example.org/{}", "a".repeat(380));
        for (case, html) in [
            (
                "paragraph",
                format!(
                    r#"<body style="margin:0;font-size:16px"><p style="margin:0">{worm}</p></body>"#
                ),
            ),
            (
                "link",
                format!(
                    r#"<body style="margin:0;font-size:16px"><a href="{address}">{address}</a></body>"#
                ),
            ),
            (
                "cell",
                format!(
                    r#"<body style="margin:0;font-size:16px"><table><tr><td>{address}</td></tr></table></body>"#
                ),
            ),
        ] {
            let rendering = render(&html, 300.0);
            // Four hundred characters of about ten points each are more than ten
            // lines at 300 points.
            assert!(
                rendering.height > 150.0,
                "{case}: only {} tall",
                rendering.height
            );
            // The whole width is written on, nothing lies beyond it.
            let ink = |x: u32| {
                (0..rendering.height as u32).any(|y| {
                    let [r, g, b, _] = pixel(&rendering, x, y);
                    u32::from(r) + u32::from(g) + u32::from(b) < 600
                })
            };
            assert!(ink(20) && ink(250), "{case}: lines not full");
        }
    }

    #[test]
    fn the_mails_own_break_rule_applies() {
        // Without `!important`: whoever writes `overflow-wrap: normal` gets it.
        let worm = "Y".repeat(400);
        let rendering = render(
            &format!(
                r#"<body style="margin:0;font-size:16px;overflow-wrap:normal"><p style="margin:0">{worm}</p></body>"#
            ),
            300.0,
        );
        assert!(rendering.height < 60.0, "{}", rendering.height);
    }

    /// The colour blitz-paint puts behind selected text.
    const SELECTED: [u8; 4] = [180, 213, 255, 255];

    fn marked(tile: &Tile) -> bool {
        tile.rgba.as_chunks::<4>().0.contains(&SELECTED)
    }

    #[test]
    fn dragging_selects_across_paragraphs_and_copies_with_line_break() {
        let (mut page, rendering) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px">
               <p style="margin:0">Erster Absatz hier</p>
               <p style="margin:0">Zweiter Absatz dort</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert!(!rendering.tiles.iter().any(marked));
        let start = page.select(SelectionStep::Start {
            x: 1.0,
            y: 15.0,
            clicks: 1,
        });
        assert!(!start.selection, "a click alone selects nothing");
        let dragged = page.select(SelectionStep::Extend { x: 60.0, y: 45.0 });
        assert!(dragged.selection);
        assert_eq!(dragged.tiles.len(), 1);
        assert!(marked(&dragged.tiles[0]), "no highlight painted");
        let text = selection::text(&page.document).expect("selected text");
        assert!(text.starts_with("Erster Absatz hier\nZweit"), "{text:?}");

        let cleared = page.select(SelectionStep::Clear);
        assert!(!cleared.selection);
        assert!(!marked(&cleared.tiles[0]), "highlight stays");
        assert_eq!(selection::text(&page.document), None);
    }

    /// #11971: copying takes the formatting along — bold (as a tag and as a
    /// style), italic, a link and a list — and still the plain text.
    #[test]
    fn selection_as_html_keeps_bold_links_and_lists() {
        let (mut page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px">
               <p style="margin:0">Ein <b>fetter</b> und <span style="font-weight:700">starker</span> Satz mit <a href="https://example.org/x?a=1&amp;b=2">Verweis</a> und <i>schief</i>.</p>
               <ul style="margin:0"><li>Erster Punkt</li><li>Zweiter Punkt</li></ul>
               <p style="margin:0">Schluss</p></body>"#,
            800.0,
            HashMap::new(),
        );
        page.select(SelectionStep::Start {
            x: 0.0,
            y: 1.0,
            clicks: 1,
        });
        page.select(SelectionStep::Extend { x: 790.0, y: 115.0 });
        let selected = selection::selected(&page.document).expect("selection");
        assert_eq!(
            selected.text,
            "Ein fetter und starker Satz mit Verweis und schief.\nErster Punkt\nZweiter Punkt\nSchluss"
        );
        assert_eq!(
            selected.html,
            "<p>Ein <b>fetter</b> und <b>starker</b> Satz mit \
             <a href=\"https://example.org/x?a=1&amp;b=2\">Verweis</a> und <i>schief</i>.</p>\
             <ul><li>Erster Punkt</li><li>Zweiter Punkt</li></ul><p>Schluss</p>"
        );
    }

    /// #11905: whoever drags lets go anywhere, often between two paragraphs or
    /// beside the text; and begins there, too.
    #[test]
    fn beside_the_text_the_nearest_text_counts() {
        let (mut page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px">
               <p style="margin:0 40px 60px">Erster Absatz hier</p>
               <p style="margin:0 40px 60px">Zweiter Absatz dort</p></body>"#,
            400.0,
            HashMap::new(),
        );
        let mut drag = |from: (f32, f32), to: (f32, f32)| {
            page.select(SelectionStep::Start {
                x: from.0,
                y: from.1,
                clicks: 1,
            });
            page.select(SelectionStep::Extend { x: to.0, y: to.1 });
            selection::text(&page.document)
        };
        let first = Some("Erster Absatz hier".to_owned());
        let both = Some("Erster Absatz hier\nZweiter Absatz dort".to_owned());
        // Begun in the text, let go in the gap, closer to the first one.
        assert_eq!(drag((41.0, 15.0), (390.0, 40.0)), first);
        // Begun in the left margin, let go in the right one.
        assert_eq!(drag((5.0, 15.0), (395.0, 105.0)), both);
        // Let go far below the last line, and dragged upwards above the first.
        assert_eq!(drag((5.0, 15.0), (395.0, 170.0)), both);
        assert_eq!(drag((395.0, 105.0), (2.0, 0.0)), both);
        // A click alone still selects nothing, a double click in the gap neither.
        let click = page.select(SelectionStep::Start {
            x: 200.0,
            y: 60.0,
            clicks: 1,
        });
        assert!(!click.selection);
        let double = page.select(SelectionStep::Start {
            x: 200.0,
            y: 60.0,
            clicks: 2,
        });
        assert!(!double.selection);
    }

    #[test]
    fn double_click_selects_the_word_triple_click_the_paragraph() {
        let (mut page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Hallo Ziegelstein und mehr</p><p>Nächster</p></body>"#,
            400.0,
            HashMap::new(),
        );
        // Into the second word: to the right of "Hallo ".
        let x = (40..200).step_by(4).map(|x| x as f32).find(|&x| {
            page.select(SelectionStep::Start {
                x,
                y: 15.0,
                clicks: 2,
            });
            selection::text(&page.document).as_deref() == Some("Ziegelstein")
        });
        assert!(x.is_some(), "word not selected");
        page.select(SelectionStep::Start {
            x: x.unwrap(),
            y: 15.0,
            clicks: 3,
        });
        assert_eq!(
            selection::text(&page.document).as_deref(),
            Some("Hallo Ziegelstein und mehr")
        );
    }

    #[test]
    fn refresh_rasterizes_only_the_touched_tiles() {
        let (mut page, rendering) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><div style="height:2500px"></div><p style="margin:0">Ganz unten steht Text</p></body>"#,
            300.0,
            HashMap::new(),
        );
        assert_eq!(rendering.tiles.len(), 3);
        page.select(SelectionStep::Start {
            x: 1.0,
            y: 2515.0,
            clicks: 3,
        });
        let refresh = page.select(SelectionStep::Extend {
            x: 200.0,
            y: 2515.0,
        });
        assert!(refresh.selection);
        let top: Vec<u32> = refresh.tiles.iter().map(|k| k.top).collect();
        assert_eq!(top, [2048]);
    }

    #[test]
    fn hit_target_knows_link_with_text_and_selectable_text() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Nur Text</p><a href="https://boese.example/x" style="display:block">www.bank.example</a><div style="height:60px"></div></body>"#,
            300.0,
            HashMap::new(),
        );
        let text = selection::hit_target(&page.document, 5.0, 15.0);
        assert!(text.text && text.link.is_none());
        let link = selection::hit_target(&page.document, 5.0, 45.0);
        assert_eq!(
            link.link,
            Some(Link {
                target: "https://boese.example/x".to_owned(),
                text: "www.bank.example".to_owned()
            })
        );
        let empty = selection::hit_target(&page.document, 5.0, 80.0);
        assert_eq!(empty, HitTarget::default());
    }

    fn render_dark(html: &str, dark: bool) -> Rendering {
        let request = RenderRequest {
            html: Arc::from(html),
            width: 300.0,
            scale: 1.0,
            images: HashMap::new(),
            dark,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        Page::new(&request).render(&request)
    }

    #[test]
    fn only_a_mail_with_its_own_dark_version_goes_dark() {
        for yes in [
            "<style>@media (prefers-color-scheme: dark) { body { background:#000 } }</style>",
            "<style>@media (PREFERS-COLOR-SCHEME:Dark){.a{color:#fff}}</style>",
            r#"<p style="color:light-dark(#111, #eee)">a</p>"#,
        ] {
            assert!(has_dark_version(yes), "{yes}");
        }
        for no in [
            "<p>Ganz normale Mail über dark chocolate</p>",
            "<style>@media (prefers-color-scheme: light) { .a { color: red } } .dark { color: #000 }</style>",
            "<style>:root { color-scheme: light only; } .darkmode {}</style>",
            r#"<meta name="color-scheme" content="light"><p>dark</p>"#,
            // Only announced, no dark colours (#2034).
            r#"<meta name="color-scheme" content="light dark">"#,
            r#"<meta name="supported-color-schemes" content="light dark">"#,
            "<style>:root { color-scheme: light dark; }</style>",
        ] {
            assert!(!has_dark_version(no), "{no}");
        }
    }

    #[test]
    fn mail_with_dark_rules_is_painted_dark_in_the_dark() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div>
            <div style="height:40px"></div></body></html>"#;
        let dark = render_dark(html, true);
        assert!(dark.dark);
        assert_eq!(pixel(&dark, 10, 20), [0, 0, 255, 255]);
        // Where the mail says nothing: the dark background.
        let [r, g, b] = DARK_BACKGROUND;
        assert_eq!(pixel(&dark, 10, 60), [r, g, b, 255]);

        // The same mail in a light UI: its light version.
        let light = render_dark(html, false);
        assert!(!light.dark);
        assert_eq!(pixel(&light, 10, 20), [0, 255, 0, 255]);
        assert_eq!(pixel(&light, 10, 60), [255, 255, 255, 255]);
    }

    #[test]
    fn mail_without_dark_rules_stays_light_in_the_dark() {
        let html = r#"<body style="margin:0"><div style="background:#ff0000;height:40px"></div>
            <div style="height:40px"></div></body>"#;
        let rendering = render_dark(html, true);
        assert!(!rendering.dark);
        assert_eq!(pixel(&rendering, 10, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 10, 60), [255, 255, 255, 255]);
    }

    /// #2034: `color-scheme` without dark colours, and dark text of the
    /// mail's own. Painted dark, that text was unreadable.
    #[test]
    fn mail_that_only_announces_dark_stays_light_in_the_dark() {
        let html = r#"<html><head><style>:root { color-scheme: light dark; }</style></head>
            <body style="margin:0"><div style="background:#17181a;height:40px"></div>
            <div style="height:40px"></div></body></html>"#;
        let rendering = render_dark(html, true);
        assert!(!rendering.dark);
        assert_eq!(pixel(&rendering, 10, 20), [0x17, 0x18, 0x1a, 255]);
        assert_eq!(pixel(&rendering, 10, 60), [255, 255, 255, 255]);
    }

    /// `light-dark()` counts as a dark version, so Blitz has to choose the
    /// dark colour there, with and without `color-scheme`.
    #[test]
    fn light_dark_colors_are_painted_dark_in_the_dark() {
        for scheme in ["", "<style>:root { color-scheme: light dark; }</style>"] {
            let html = format!(
                r#"<html><head>{scheme}</head><body style="margin:0">
                <div style="background:light-dark(#00ff00, #0000ff);height:40px"></div></body></html>"#
            );
            let dark = render_dark(&html, true);
            assert!(dark.dark);
            assert_eq!(pixel(&dark, 10, 20), [0, 0, 255, 255], "{scheme}");
            let light = render_dark(&html, false);
            assert_eq!(pixel(&light, 10, 20), [0, 255, 0, 255], "{scheme}");
        }
    }

    #[test]
    fn uncolored_text_is_light_in_the_dark() {
        // Only the surface is switched for dark, the text is not: the
        // browser would use its light default for that, so we do here too.
        let html = r#"<html><head><style>
            @media (prefers-color-scheme: dark) { body { background:#000000; } }
            </style></head><body style="margin:0;font-size:40px;line-height:60px">██████</body></html>"#;
        let rendering = render_dark(html, true);
        assert!(rendering.dark);
        let brightest = rendering.tiles[0]
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
            .max()
            .unwrap();
        assert!(brightest > 600, "no light text found: {brightest}");
    }

    #[test]
    fn toggling_rebuilds_the_page() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div></body></html>"#;
        let request = |dark| RenderRequest {
            html: Arc::from(html),
            width: 200.0,
            scale: 1.0,
            images: HashMap::new(),
            dark,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let page = Page::new(&request(false));
        assert!(page.fits(&request(false)));
        assert!(!page.fits(&request(true)));
    }

    /// #11523, the UPS shipping notification: all you saw was the header,
    /// white below it. The sample is an invented replica with
    /// the same structure (XHTML, `height:100%` along the whole chain).
    #[test]
    fn shipping_notification_shows_its_content() {
        let rendering = render(
            include_str!("../proben/versandbenachrichtigung.html"),
            800.0,
        );
        // Right below the brown header (up to y=70) the grey area
        // with the shipment details starts — not 1000 points further down.
        assert_eq!(pixel(&rendering, 400, 75), [0xe8, 0xe8, 0xe6, 255]);
        assert_eq!(pixel(&rendering, 400, 260), [0xe8, 0xe8, 0xe6, 255]);
        // As tall as in the browser (293 there), not as tall as the window.
        assert!(
            (280.0..320.0).contains(&rendering.height),
            "{}",
            rendering.height
        );
    }

    /// A mail with an XHTML doctype is parsed as HTML: `<br>` and `<hr>`
    /// stay empty instead of swallowing everything that follows as children.
    #[test]
    fn xhtml_is_parsed_as_html() {
        let (page, _) = render_with(
            r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"><html xmlns="http://www.w3.org/1999/xhtml"><body><p>a<br>b</p><hr><p>c</p></body></html>"#,
            400.0,
            HashMap::new(),
        );
        for name in ["br", "hr"] {
            let mut hits = Vec::new();
            elements_with(
                &page.document,
                page.document.root_node().id,
                name,
                &mut hits,
            );
            assert_eq!(hits.len(), 1, "{name}");
            let children = &page.document.get_node(hits[0]).unwrap().children;
            assert!(
                children.is_empty(),
                "{name} has {} children",
                children.len()
            );
        }
    }

    /// Percentage heights without a fixed height in the chain are `auto` — even in
    /// a table cell. With a fixed height above, they apply.
    #[test]
    fn percent_heights_apply_only_with_a_fixed_chain() {
        let rendering = render(
            r#"<body style="margin:0;height:100%"><table height="100%" width="100%" cellpadding="0" cellspacing="0"><tr><td>
               <table height="100%" width="100%" cellpadding="0" cellspacing="0" style="background:#ff0000"><tr><td style="height:20px"></td></tr></table>
               <div style="background:#0000ff;height:20px"></div></td></tr></table>
               <div style="height:200px"><div style="height:50%;background:#00ff00"></div></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&rendering, 150, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 150, 30), [0, 0, 255, 255]);
        // 50 % of 200: green down to 140, white below.
        assert_eq!(pixel(&rendering, 150, 135), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 150, 145), [255, 255, 255, 255]);
        assert!(rendering.height < 260.0, "{}", rendering.height);
    }

    /// A cell with `width:40%` gets 40 % of the table, even in
    /// automatic table layout — as in the browser.
    #[test]
    fn percent_widths_of_cells_apply() {
        let rendering = render(
            r#"<body style="margin:0"><table width="600" cellpadding="0" cellspacing="0"><tr>
               <td style="width:40%;background:#ff0000;height:20px">&nbsp;</td><td style="background:#0000ff">&nbsp;</td></tr></table>
               <table style="width:100%" cellpadding="0" cellspacing="0"><tr>
               <td width="80%" valign="top" style="background:#ff0000;height:50px;font-size:12px">Gesamt</td><td valign="top" style="background:#0000ff;font-size:12px">{{summe}}</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&rendering, 235, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 245, 10), [0, 0, 255, 255]);
        // Below the text line of the second table (y 20 … 70).
        assert_eq!(pixel(&rendering, 475, 60), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 485, 60), [0, 0, 255, 255]);
    }

    /// The trick "1 % and no wrap" means in the browser: as narrow as the
    /// content. This cell is left alone, its text does not overflow.
    #[test]
    fn narrow_nowrap_cell_stays_as_wide_as_its_content() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:16px"><table width="100%"><tr>
               <td width="1%" nowrap>Bezeichnung:</td><td>Wert</td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(
            page.marked
                .iter()
                .all(|(_, attribute, _)| *attribute != "style"),
            "nowrap cell was changed"
        );
    }

    /// An unloaded image with a size shows as a box, not as an
    /// empty area; a tracking pixel stays invisible.
    #[test]
    fn unloaded_image_shows_a_frame() {
        // The second image says `height:auto` (Cerberus): without an aspect ratio
        // from the attributes it would be a line.
        let rendering = render(
            r#"<body style="margin:0"><img src="https://fremd.example/held.jpg" width="200" height="100" style="display:block"><img src="https://fremd.example/logo.png" width="200" height="50" style="display:block;height:auto"><img src="https://fremd.example/zaehler.gif" width="1" height="1"></body>"#,
            300.0,
        );
        let [r, g, b, _] = pixel(&rendering, 100, 0);
        assert!(
            r < 230 && r == g && g == b,
            "no border at the top: {r} {g} {b}"
        );
        assert_eq!(pixel(&rendering, 100, 50), [255, 255, 255, 255]);
        let [r, _, _, _] = pixel(&rendering, 199, 50);
        assert!(r < 230, "no border on the right");
        assert!(
            (140..=160).any(|y| pixel(&rendering, 100, y)[0] < 230),
            "the logo is not a full rectangle"
        );
        assert_eq!(pixel(&rendering, 100, 125), [255, 255, 255, 255]);
    }

    /// Mails name Arial, Helvetica, Verdana — mostly without `sans-serif`
    /// after it. Without a substitute Blitz painted them in a serif font.
    #[test]
    fn common_fonts_have_a_fallback() {
        let mut context = font_context();
        for name in [
            "Arial",
            "Helvetica",
            "Verdana",
            "Times New Roman",
            "Courier New",
        ] {
            assert!(
                context.collection.family_id(name).is_some(),
                "{name} unknown"
            );
        }
    }

    /// Per set word the font file it is set in — from the
    /// glyph runs of the layout, i.e. what gets painted.
    fn font_per_word(page: &Page) -> HashMap<String, Vec<u8>> {
        use parley::layout::PositionedLayoutItem;
        let mut font_context = HashMap::new();
        for (_, node) in page.document.tree().iter() {
            let Some(text) = node
                .element_data()
                .and_then(|element| element.inline_layout_data.as_ref())
            else {
                continue;
            };
            for row in text.layout.lines() {
                for part in row.items() {
                    let PositionedLayoutItem::GlyphRun(glyph_run) = part else {
                        continue;
                    };
                    let glyph_run = glyph_run.run();
                    let Some(piece) = text.text.get(glyph_run.text_range()) else {
                        continue;
                    };
                    for word in piece.split_whitespace() {
                        font_context.insert(word.to_owned(), glyph_run.font().data.data().to_vec());
                    }
                }
            }
        }
        font_context
    }

    /// If a mail names no font, or only fonts that do not exist,
    /// it shows up sans-serif — as in Thunderbird (`font.default` is
    /// `sans-serif` there), not in Times as Blitz does on its own (#11585).
    /// An explicit `serif` stays serif, `monospace` and `<pre>` monospaced.
    #[test]
    fn without_font_sans_serif_like_thunderbird() {
        let (page, _) = render_with(
            r#"<html><head><style>.k { font-family: "Gibt Es Nicht" !important; }</style></head>
               <body><div><p>Ohneangabe</p>
               <p style="font-family:'Hausschrift Unbekannt'">Unbekannt</p>
               <p style="font-family:Hausschrift, &quot;sans-serif&quot;">Gequotet</p>
               <p class="k" style="font-family:sans-serif">Wichtig</p>
               <font face="Nirgends">Fontface</font>
               <p style="font-family:sans-serif">Gattungsans</p>
               <p style="font-family:serif">Gattungserif</p>
               <p style="font-family:Hausschrift, serif">Hausserif</p>
               <p style="font-family:monospace">Gattungmono</p>
               <pre>Vorformatiert</pre></div></body></html>"#,
            600.0,
            HashMap::new(),
        );
        let font_context = font_per_word(&page);
        let font = |word: &str| {
            font_context
                .get(word)
                .unwrap_or_else(|| panic!("{word} not set"))
        };
        let sans = font("Gattungsans");
        let serif = font("Gattungserif");
        let mono = font("Gattungmono");
        assert!(
            sans != serif && sans != mono,
            "the system has only one font"
        );
        for word in ["Ohneangabe", "Unbekannt", "Gequotet", "Wichtig", "Fontface"] {
            assert!(font(word) == sans, "{word} not sans-serif");
        }
        // Counter-check: what the mail itself says as generic family stays.
        assert!(font("Hausserif") == serif, "Hausserif not serif");
        assert!(font("Vorformatiert") == mono, "pre not monospace");
    }

    /// The choice from the settings arrives (#11585): "With serifs"
    /// sets mails without a font declaration in serif, a chosen font takes
    /// precedence. What the mail itself names stays.
    #[test]
    fn default_font_from_the_request() {
        use parley::fontique::GenericFamily;
        let html = r#"<body><p>Ohneangabe</p><p style="font-family:Unbekannt">Unbekannt</p>
            <p style="font-family:sans-serif">Gattungsans</p>
            <p style="font-family:serif">Gattungserif</p>
            <p style="font-family:monospace">Gattungmono</p></body>"#;
        let with = |preset: DefaultFont| {
            let request = RenderRequest {
                html: Arc::from(html),
                width: 600.0,
                scale: 1.0,
                images: HashMap::new(),
                dark: false,
                margin: 0.0,
                default_font: preset,
            };
            let mut page = Page::new(&request);
            page.render(&request);
            font_per_word(&page)
        };
        let serif = with(DefaultFont {
            generic_family: crate::GenericFamily::Serif,
            font: None,
        });
        assert!(serif["Ohneangabe"] == serif["Gattungserif"]);
        assert!(serif["Unbekannt"] == serif["Gattungserif"]);
        assert!(serif["Gattungsans"] != serif["Gattungserif"]);

        // A specific font: the system's monospace one, so that it
        // differs from both generic families.
        let mut context = font_context();
        let family_id = context
            .collection
            .generic_families(GenericFamily::Monospace)
            .next()
            .expect("a monospace font");
        let name = context
            .collection
            .family_name(family_id)
            .expect("name")
            .to_owned();
        assert!(installed_fonts().contains(&name));
        let chosen = with(DefaultFont {
            generic_family: crate::GenericFamily::SansSerif,
            font: Some(name),
        });
        assert!(chosen["Ohneangabe"] == chosen["Gattungmono"]);
        assert!(chosen["Unbekannt"] == chosen["Gattungmono"]);
        assert!(chosen["Gattungsans"] != chosen["Gattungmono"]);
    }

    /// If only the default font changes, the page is rebuilt — the
    /// open mail follows the setting immediately.
    #[test]
    fn new_default_font_rebuilds() {
        let request = RenderRequest {
            html: Arc::from("<p>x</p>"),
            width: 200.0,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let page = Page::new(&request);
        assert!(page.fits(&request));
        assert!(!page.fits(&RenderRequest {
            default_font: DefaultFont {
                generic_family: GenericFamily::Serif,
                font: None,
            },
            ..request.clone()
        }));
    }

    /// Lines with `line-height: normal` are as tall as in Thunderbird
    /// (#11545): with Liberation Sans (substitute for Arial) 19 instead of
    /// 18 pixels at 16 px, 13 instead of 11 at 10 px. An empty line made of a
    /// bare `<br>` counts the same way — it has no text, only its font.
    #[test]
    fn line_height_normal_like_thunderbird() {
        let rendering = render(
            r#"<body style="margin:0">
               <div style="font-family:Arial;font-size:16px">eins<br>zwei<br><br>drei</div>
               <div style="font-family:Arial;font-size:10px">eins<br>zwei</div>
               <p style="margin:0;font-family:Arial;font-size:13.333px">zehn Punkt</p></body>"#,
            400.0,
        );
        let arial = line_height::metrics_for("Arial").expect("Arial has a fallback");
        let row = |size| line_height::normal_like_gecko(&arial, size);
        let expected = 4.0 * row(16.0) + 2.0 * row(10.0) + row(13.333);
        assert_eq!(rendering.height, expected);
    }

    /// Glyphs are hinted as in Thunderbird with `hintslight` (#11545):
    /// FreeType uses the autohinter there, not the font's bytecode.
    /// At 10 pt a "P" in Liberation Sans is then 9 pixels tall; with the
    /// bytecode it was 10, and the font looked like a different one.
    #[test]
    fn glyphs_hinted_like_thunderbird() {
        // Measured on Liberation Sans, the substitute for Arial on Linux.
        let Some(arial) = line_height::metrics_for("Arial") else {
            return;
        };
        if arial.hhea != [1854, -434, 67] {
            return;
        }
        let rendering = render(
            r#"<body style="margin:0"><div style="font-family:Arial;font-size:13.333px;padding:4px 8px">P</div></body>"#,
            60.0,
        );
        let dark_lines = (0..rendering.height as u32)
            .filter(|&y| (0..60).any(|x| pixel(&rendering, x, y)[0] < 60))
            .count();
        assert_eq!(dark_lines, 9);
    }

    /// If the system reports nothing for "sans-serif", the fallback takes another
    /// existing sans-serif font — never the serif font.
    #[test]
    fn fallback_without_generic_font_stays_sans_serif() {
        use parley::fontique::{Collection, CollectionOptions, GenericFamily};
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let serif = collection.generic_families(GenericFamily::Serif).next();
        let serif = serif
            .map(|family_id| font_files(&mut collection, family_id))
            .unwrap_or_default();
        fallback_fonts_with(&mut collection, |collection, generic_family| {
            if generic_family == GenericFamily::SansSerif {
                Vec::new()
            } else {
                collection.generic_families(generic_family).collect()
            }
        });
        let arial = collection.family_id("Arial").expect("Arial substituted");
        let substitute = font_files(&mut collection, arial);
        assert!(!substitute.is_empty());
        for file in &substitute {
            assert!(
                serif.iter().all(|s| s.data() != file.data()),
                "Arial maps to the serif font"
            );
        }
    }

    #[test]
    fn the_thread_paints_and_finds_links() {
        let renderer = Renderer::spawn();
        let request = RenderRequest {
            html: Arc::from(
                r#"<body style="margin:0"><a href="mailto:a@b.example" style="display:block;height:50px">x</a></body>"#,
            ),
            width: 300.0,
            scale: 2.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let rendering =
            futures_executor::block_on(renderer.paint("n1".to_owned(), request)).unwrap();
        assert_eq!(rendering.tiles[0].width, 600);
        let target =
            futures_executor::block_on(renderer.link_at("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(
            target,
            Some(Link {
                target: "mailto:a@b.example".to_owned(),
                text: "x".to_owned()
            })
        );
        renderer.forget("n1".to_owned());
        let cleared =
            futures_executor::block_on(renderer.link_at("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(cleared, None);
    }

    /// Postmark: header row without widths, below it "Gesamt" with 80 %. Blitz
    /// reads column widths only from the first row; a browser from all of them.
    #[test]
    fn column_widths_of_later_rows_apply() {
        let rendering = render(
            r#"<body style="margin:0;font-size:12px"><table width="600" cellpadding="0" cellspacing="0">
               <tr><th align="left">Beschreibung</th><th align="right">Betrag</th></tr>
               <tr><td width="80%" style="background:#ff0000;height:40px">&nbsp;</td><td width="20%" style="background:#0000ff">&nbsp;</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&rendering, 470, 40), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 490, 40), [0, 0, 255, 255]);
    }

    /// Mailchimp: inside a table with `width="600"` and a border sits a
    /// second one with `width="600"`. A browser reads the width of a table
    /// as a minimum and makes it as wide as its content; Blitz let
    /// the content run over the right border.
    #[test]
    fn table_grows_to_its_content() {
        let rendering = render(
            r#"<body style="margin:0"><table width="300" cellpadding="0" cellspacing="0" style="border:4px solid #ff0000"><tr><td>
               <table width="300" cellpadding="0" cellspacing="0"><tr><td style="background:#00ff00;height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            400.0,
        );
        // Like Chromium: border 0…3, content 4…303, border 304…307.
        assert_eq!(pixel(&rendering, 200, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 302, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 305, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 310, 10), [255, 255, 255, 255]);
    }

    /// `<hr>` as in Chromium: #9a9a9a at the top, #eeeeee at the bottom. With `color` and
    /// `size="1"` a single row in that colour.
    #[test]
    fn border_lines_like_in_a_browser() {
        let rendering = render(
            r##"<body style="margin:0;padding:10px"><hr style="margin:0"><div style="height:20px"></div><hr color="#565F73" size="1" noshade style="margin:0"></body>"##,
            200.0,
        );
        assert_eq!(pixel(&rendering, 100, 10), [0x9a, 0x9a, 0x9a, 255]);
        assert_eq!(pixel(&rendering, 100, 11), [0xee, 0xee, 0xee, 255]);
        assert_eq!(pixel(&rendering, 100, 32), [0x56, 0x5f, 0x73, 255]);
        assert_eq!(pixel(&rendering, 100, 33), [255, 255, 255, 255]);
    }

    /// An unloaded image without a height has no box from its dimensions.
    /// Instead of vanishing without a trace, its alt text shows (like Chromium).
    /// Without alt text it stays invisible.
    #[test]
    fn image_without_height_shows_its_alt_text() {
        let with = render(
            r#"<body style="margin:0;font-size:16px"><img src="https://fremd.example/held.png" width="200" alt="Bitte Bilder laden" style="display:block;color:#000000"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_ne!(
            pixel(&with, 100, 5),
            [0, 0, 255, 255],
            "no room for the alt text"
        );
        assert!(with.height >= 25.0, "{}", with.height);
        let dark = (0..20)
            .flat_map(|y| (2..198).map(move |x| (x, y)))
            .any(|(x, y)| pixel(&with, x, y)[0] < 100);
        assert!(dark, "no text in the box");

        let without_margin = render(
            r#"<body style="margin:0"><img src="https://fremd.example/z.gif" alt="" style="display:block"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&without_margin, 100, 5), [0, 0, 255, 255]);
    }

    /// Word table: cells with `width:150pt`, the table itself without a
    /// width. A browser shrinks it when the column is narrower; if there is
    /// room, it stays as wide as the cells say.
    #[test]
    fn fixed_cell_widths_shrink_with_the_column() {
        let html = r#"<body style="margin:0;font-size:12px"><table border="1" cellspacing="0" cellpadding="0" style="border-collapse:collapse;border:none"><tr>
            <td style="width:150pt;border:solid #000000 1pt;padding:0 5.4pt;background:#ff0000;height:20px">A</td>
            <td style="width:150pt;border:solid #000000 1pt;border-left:none;padding:0 5.4pt;background:#0000ff">B</td></tr></table></body>"#;
        let narrow = render(html, 300.0);
        assert_eq!(narrow.width, 300.0);
        // Two equal columns share the 300 points: boundary at ~150
        // (unshrunk it would be at 214, the second column would end at 428).
        assert_eq!(pixel(&narrow, 130, 12), [255, 0, 0, 255]);
        assert_eq!(pixel(&narrow, 175, 12), [0, 0, 255, 255]);
        let wide = render(html, 700.0);
        assert_eq!(pixel(&wide, 300, 12), [0, 0, 255, 255]);
        assert_eq!(pixel(&wide, 450, 12), [255, 255, 255, 255]);
    }

    /// UPS button: table with `display:inline-block`, one cell with a fixed
    /// width and centred text. That is no longer a table; it stays
    /// as it is (otherwise the text sat on the left).
    #[test]
    fn button_as_inline_table_stays_untouched() {
        let (page, _) = render_with(
            r#"<body style="margin:0"><table cellpadding="0" cellspacing="0" style="display:inline-block;background:#ffb500"><tr>
               <td align="center" style="width:182px;padding:15px 5px;text-align:center"><a href="https://x.example/" style="display:block">Weiter</a></td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(page.marked.is_empty(), "{} marks", page.marked.len());
    }

    /// UPS: a table with 100 % holds one with `width="600"`. In a
    /// narrow column the outer one becomes as wide as the inner one (Chromium:
    /// `scrollWidth` 600), and everything is painted.
    #[test]
    fn percent_table_grows_with_fixed_inner() {
        let rendering = render(
            r#"<body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0" style="background:#0000ff"><tr><td>
               <table width="600" cellpadding="0" cellspacing="0"><tr><td style="height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(rendering.width, 600.0);
        assert_eq!(pixel(&rendering, 550, 10), [0, 0, 255, 255]);
    }

    /// Left edge and width of every cell (`td`, `th`) in points.
    fn cells(page: &Page) -> Vec<(f32, f32)> {
        let mut hits = Vec::new();
        for name in ["th", "td"] {
            elements_with(
                &page.document,
                page.document.root_node().id,
                name,
                &mut hits,
            );
        }
        hits.sort_unstable();
        hits.into_iter()
            .map(|cell| {
                let node = page.document.get_node(cell).expect("cell");
                (
                    node.absolute_position(0.0, 0.0).x,
                    node.final_layout().size.width,
                )
            })
            .collect()
    }

    /// The job table from GitHub's "Run failed" (rebuilt): "Status" with
    /// `width:24px` plus 16 points of padding, "Job" with 100 %. Blitz set
    /// "Status" vertically, one letter per line (#11620).
    #[test]
    fn github_run_columns_like_in_a_browser() {
        let html = include_str!("../proben/github-lauf.html");
        for width in [1100.0, 420.0] {
            let (page, _) = render_with(html, width, HashMap::new());
            let mut header_cells = Vec::new();
            elements_with(
                &page.document,
                page.document.root_node().id,
                "th",
                &mut header_cells,
            );
            let dimensions: Vec<(f32, f32)> = header_cells
                .iter()
                .map(|&header_cell| {
                    let size = page
                        .document
                        .get_node(header_cell)
                        .unwrap()
                        .final_layout()
                        .size;
                    (size.width, size.height)
                })
                .collect();
            let [status, job, notes] = dimensions[..] else {
                panic!("{dimensions:?}");
            };
            // Chromium: 59 / rest / 98, one line (21 points) plus padding.
            assert!((58.0..=62.0).contains(&status.0), "{width}: {dimensions:?}");
            assert!((96.0..=102.0).contains(&notes.0), "{width}: {dimensions:?}");
            let inner = width.min(544.0) - 2.0 * 16.0 - 2.0;
            assert!(
                (status.0 + job.0 + notes.0 - inner).abs() <= 1.0,
                "{width}: {dimensions:?}"
            );
            assert!(status.1 <= 54.0, "„Status“ umbrochen: {dimensions:?}");
        }
    }

    /// A fixed width is a wish: a column does not get narrower than its
    /// longest word, with or without a width of the table's own.
    #[test]
    fn fixed_column_is_never_narrower_than_its_word() {
        for (case, table, cell) in [
            ("table with width", r#"width="100%""#, "width:40px"),
            ("table without width", "", "width:40px"),
            (
                "padding inside the width",
                r#"width="100%""#,
                "width:40px;box-sizing:border-box;padding-left:20px",
            ),
        ] {
            let html = format!(
                r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" {table}><tr>
                   <td style="{cell}">Bezeichnung</td><td>Wert</td></tr></table></body>"#
            );
            let (page, rendering) = render_with(&html, 500.0, HashMap::new());
            let cells = cells(&page);
            assert!(cells[0].1 > 80.0, "{case}: {cells:?}");
            assert!((cells[1].0 - cells[0].1).abs() <= 1.0, "{case}: {cells:?}");
            assert_eq!(rendering.height, 20.0, "{case}: word wrapped");
        }
    }

    /// It is raised to the longest WORD, not to the whole line: several
    /// words wrap within the fixed width, as in the browser. And next to a
    /// column with 100 % the others are as narrow as their longest word.
    #[test]
    fn fixed_column_breaks_between_words() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">viele kurze Worte stehen hier drin und brechen um</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(cells(&page)[0].1, 100.0);

        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td>kurz kurz kurz kurz</td><td style="width:100%">Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let width = cells(&page)[0].1;
        assert!((20.0..45.0).contains(&width), "{width}");
    }

    /// If the fixed column contains a table that is measured itself,
    /// its requirement including padding counts too.
    #[test]
    fn fixed_column_holds_an_inner_table() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:40px;padding:0 5px"><table cellpadding="0" cellspacing="0"><tr><td style="width:10px">Bezeichnung</td></tr></table></td>
               <td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let cells = cells(&page);
        assert!(cells[1].1 > 80.0, "{cells:?}");
        assert!(cells[0].1 >= cells[1].1 + 10.0, "{cells:?}");
    }

    /// Foundation (Hetzner): the table says 580, its cell 564 plus twice
    /// 16 points of padding. In the browser the table wins (bug #1911).
    #[test]
    fn fixed_cells_do_not_burst_the_fixed_table() {
        // Exactly as at Hetzner: 100 % in a cell that sits alone in
        // a table with 580 points.
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table style="width:580px;border:1px solid;border-collapse:collapse"><tr><td style="padding:0">
               <table style="width:100%;border-collapse:collapse"><tr><th style="width:564px;padding:16px">Wort</th></tr></table></td></tr></table></body>"#,
            700.0,
            HashMap::new(),
        );
        assert!(
            cells(&page).iter().all(|(_, width)| *width == 578.0),
            "{:?}",
            cells(&page)
        );
        for (table, cell_widths, expected) in [
            ("580px", &[564][..], &[580.0][..]),
            ("580px", &[400, 400], &[290.0, 290.0]),
            ("100%", &[564], &[580.0]),
        ] {
            let row: String = cell_widths
                .iter()
                .map(|width| format!(r#"<th style="width:{width}px;padding:16px">Wort</th>"#))
                .collect();
            let (page, _) = render_with(
                &format!(
                    r#"<body style="margin:0;font:16px/20px Arial"><div style="width:580px"><table style="width:{table};border-collapse:collapse"><tr>{row}</tr></table></div></body>"#
                ),
                700.0,
                HashMap::new(),
            );
            let widths: Vec<f32> = cells(&page).iter().map(|(_, width)| *width).collect();
            assert_eq!(widths, expected);
        }
    }

    /// A fixed width that its content fits into stays as it is.
    #[test]
    fn fixed_column_with_room_keeps_its_width() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:200px">kurz</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(cells(&page), [(0.0, 200.0), (200.0, 300.0)]);
    }

    /// A worm in a fixed column does not stretch the mail, it is
    /// wrapped (bug #1849).
    #[test]
    fn worm_in_fixed_column_keeps_wrapping() {
        let html = format!(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">{}</td><td>Wert</td></tr></table></body>"#,
            "Y".repeat(200)
        );
        let (page, rendering) = render_with(&html, 300.0, HashMap::new());
        assert_eq!(rendering.width, 300.0);
        assert_eq!(cells(&page)[0].1, 100.0);
        assert!(rendering.height > 100.0, "{}", rendering.height);
    }

    /// After a floating table with 100 % there is no room beside it: the
    /// next one sits below it. Blitz put it to the right of the page, and
    /// the space was missing (GitHub, #11620). If there is room, it stays beside it.
    #[test]
    fn table_drops_below_a_float_without_room_beside_it() {
        let html = |width: &str| {
            format!(
                r##"<body style="margin:0;font:16px/20px Arial"><table align="left" width="{width}" cellpadding="0" cellspacing="0"><tr><td style="background:#ff0000">Kopf</td></tr></table>
                   <table cellpadding="0" cellspacing="0"><tr><td height="16" style="font-size:16px;line-height:16px">&nbsp;</td></tr></table>
                   <div style="background:#0000ff;height:10px"></div></body>"##
            )
        };
        let full = render(&html("100%"), 400.0);
        assert_eq!(full.width, 400.0);
        assert_eq!(pixel(&full, 200, 10), [255, 0, 0, 255]);
        assert_eq!(
            pixel(&full, 200, 28),
            [255, 255, 255, 255],
            "spacing missing"
        );
        assert_eq!(pixel(&full, 200, 40), [0, 0, 255, 255]);
        let (page, _) = render_with(&html("100"), 400.0, HashMap::new());
        assert_eq!(cells(&page)[1].0, 100.0, "no longer beside it");
    }

    /// What is wider than the column is painted whole — the UI
    /// then scrolls horizontally (like Thunderbird) instead of cutting off.
    #[test]
    fn too_wide_mail_is_painted_whole() {
        let wide = render(
            r#"<body style="margin:0"><div style="width:600px;height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(wide.width, 600.0);
        assert_eq!(wide.tiles[0].width, 600);
        assert_eq!(pixel(&wide, 550, 10), [255, 0, 0, 255]);
        let fitting = render(
            r#"<body style="margin:0"><div style="height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(fitting.width, 300.0);
    }

    /// Blitz (0.3.0-beta.7) does not paint the table's left border with
    /// `border-collapse: collapse` and does not paint the cells' borders at all.
    /// Mailchimp sets `collapse` for all tables: the border around the
    /// content was missing (#11530).
    #[test]
    fn borders_of_collapsed_tables_are_painted() {
        let rendering = render(
            r#"<body style="margin:0;background:#ffffff"><table style="border-collapse:collapse;border:4px solid #ff0000;width:200px"><tr><td style="height:30px;background:#eeeeee;border-bottom:4px solid #0000ff">x</td><td style="background:#dddddd">y</td></tr><tr><td style="height:30px">z</td><td>w</td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(pixel(&rendering, 1, 20), [255, 0, 0, 255], "left border");
        let blue = (30..50).any(|y| pixel(&rendering, 40, y) == [0, 0, 255, 255]);
        assert!(blue, "border of the cell");
    }

    /// Left edge and row of the first red pixel (from the top).
    fn first_red(rendering: &Rendering) -> Option<(u32, u32)> {
        let width = rendering.tiles[0].width;
        let height: u32 = rendering.tiles.iter().map(|k| k.height).sum();
        (0..height).find_map(|y| {
            (0..width)
                .find(|&x| {
                    let [r, g, b, _] = pixel(rendering, x, y);
                    r > 200 && g < 60 && b < 60
                })
                .map(|x| (x, y))
        })
    }

    fn render_with_margin(html: &str, width: f32, margin: f32) -> (Page, Rendering) {
        let request = RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request);
        let rendering = page.render(&request);
        (page, rendering)
    }

    /// Every way mails centre their content, at the position
    /// where Chromium (headless, 600 wide) paints the content (#11580).
    /// Once each without DOCTYPE (quirks, like most mails) and with it.
    #[test]
    fn centered_content_sits_where_chromium_paints_it() {
        const BLOCK: &str = r#"<div style="width:200px;height:40px;background:#ff0000"></div>"#;
        const LINE: &str = r#"<span style="display:inline-block;width:200px;height:40px;background:#ff0000"></span>"#;
        let table = |font_attributes: &str| {
            format!(
                r#"<table {font_attributes} width="200" cellpadding="0" cellspacing="0"><tr><td style="height:40px;background:#ff0000"></td></tr></table>"#
            )
        };
        let outer = |cell: &str, content: &str| {
            format!(
                r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><td {cell}>{content}</td></tr></table>"#
            )
        };
        let t = table("");
        let cases: Vec<(&str, String, u32)> = vec![
            ("table align=center", table(r#"align="center""#), 200),
            ("TABLE ALIGN=CENTER", table(r#"ALIGN="CENTER""#), 200),
            (
                "table align=center, mail sets margin-left",
                table(r#"align="center" style="margin-left:0""#),
                0,
            ),
            (
                "table align=center in td align=left",
                outer(r#"align="left""#, &table(r#"align="center""#)),
                200,
            ),
            (
                "table align=center in 400 px div",
                format!(
                    r#"<div style="width:400px">{}</div>"#,
                    table(r#"align="center""#)
                ),
                100,
            ),
            ("table align=right", table(r#"align="right""#), 400),
            ("center > div", format!("<center>{BLOCK}</center>"), 200),
            ("center > table", format!("<center>{t}</center>"), 200),
            (
                "center > inline-block",
                format!("<center>{LINE}</center>"),
                200,
            ),
            (
                "center > div align=left > table",
                format!(r#"<center><div align="left">{t}</div></center>"#),
                0,
            ),
            (
                "div align=center > table",
                format!(r#"<div align="center">{t}</div>"#),
                200,
            ),
            (
                "div align=center > div",
                format!(r#"<div align="center">{BLOCK}</div>"#),
                200,
            ),
            (
                "div align=center > inline-block",
                format!(r#"<div align="center">{LINE}</div>"#),
                200,
            ),
            (
                "p align=center > inline-block",
                format!(r#"<p align="center" style="margin:0">{LINE}</p>"#),
                200,
            ),
            (
                "td align=center > table",
                outer(r#"align="center""#, &t),
                200,
            ),
            (
                "td align=center > div",
                outer(r#"align="center""#, BLOCK),
                200,
            ),
            (
                "td align=center > inline-block",
                outer(r#"align="center""#, LINE),
                200,
            ),
            ("td align=right > table", outer(r#"align="right""#, &t), 400),
            (
                "tr align=center > td > table",
                format!(
                    r#"<table width="100%" cellpadding="0" cellspacing="0"><tr align="center"><td>{t}</td></tr></table>"#
                ),
                200,
            ),
            (
                "th > table",
                format!(
                    r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><th>{t}</th></tr></table>"#
                ),
                0,
            ),
            (
                "table margin:0 auto",
                table(r#"style="margin:0 auto""#),
                200,
            ),
            (
                "div margin:0 auto",
                r#"<div style="width:200px;height:40px;background:#ff0000;margin:0 auto"></div>"#
                    .to_owned(),
                200,
            ),
            (
                "text-align:center > table",
                format!(r#"<div style="text-align:center">{t}</div>"#),
                0,
            ),
            (
                "text-align:center > inline-block",
                format!(r#"<div style="text-align:center">{LINE}</div>"#),
                200,
            ),
            (
                "td text-align:center > table",
                outer(r#"style="text-align:center""#, &t),
                0,
            ),
        ];
        let mut wrong = Vec::new();
        for (name, content, expected) in &cases {
            for doctype in ["", "<!DOCTYPE html>"] {
                let html = format!(
                    r#"{doctype}<html><body style="margin:0;background:#fff">{content}</body></html>"#
                );
                let left = first_red(&render(&html, 600.0)).map(|(x, _)| x);
                if left.is_none_or(|x| x.abs_diff(*expected) > 1) {
                    wrong.push(format!("{name} {doctype}: {left:?} instead of {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The content is indented all round, the mail's background reaches the
    /// edge — even if the mail sets its margins to 0.
    #[test]
    fn margin_indents_the_content_and_the_background_stays_at_the_edge() {
        let html = r#"<html><head><style>html, body { margin: 0; padding: 0; }</style></head>
            <body style="background:#00ff00"><div style="height:40px;background:#ff0000"></div></body></html>"#;
        let (_, rendering) = render_with_margin(html, 300.0, MARGIN);
        let green = [0, 255, 0, 255];
        let red = [255, 0, 0, 255];
        assert_eq!(rendering.width, 300.0);
        assert_eq!(rendering.height, 40.0 + 2.0 * MARGIN);
        assert_eq!(pixel(&rendering, 0, 0), green);
        assert_eq!(pixel(&rendering, 15, 16), green);
        assert_eq!(pixel(&rendering, 16, 15), green);
        assert_eq!(pixel(&rendering, 16, 16), red);
        assert_eq!(pixel(&rendering, 283, 55), red);
        assert_eq!(pixel(&rendering, 284, 55), green);
        assert_eq!(pixel(&rendering, 150, 56), green);
        assert_eq!(pixel(&rendering, 299, 71), green);
    }

    /// A margin is never the reason for horizontal scrolling: a mail with
    /// a fixed width that fits without a margin also fits with one — it gets
    /// smaller. If it does not fit anyway, it scrolls as before.
    #[test]
    fn margin_causes_no_horizontal_scrolling() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        for (column, width, left) in [
            (700.0, 700.0, 16),
            (632.0, 632.0, 16),
            (616.0, 616.0, 8),
            (601.0, 601.0, 0),
            (590.0, 600.0, 0),
        ] {
            // At the top the full margin stays, even if it gets tight at the sides.
            let (_, rendering) = render_with_margin(html, column, MARGIN);
            assert_eq!(rendering.width, width, "column {column}");
            assert_eq!(first_red(&rendering), Some((left, 16)), "column {column}");
        }
    }

    /// When the window gets wide again, the full margin comes back.
    #[test]
    fn margin_grows_back_with_the_column() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: MARGIN,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(610.0));
        assert_eq!(first_red(&page.render(&request(610.0))), Some((5, 16)));
        assert_eq!(first_red(&page.render(&request(800.0))), Some((16, 16)));
        assert!(!page.fits(&RenderRequest {
            margin: 0.0,
            ..request(800.0)
        }));
    }
}
