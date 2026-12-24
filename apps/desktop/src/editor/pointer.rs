//! The mouse in the editor (#11905): placing the caret, dragging out a
//! selection, the context menu, and the primary selection of Linux.
//!
//! A drag belongs to the editor until the button is released, wherever the
//! pointer goes: the surface listens in the whole window while it lasts. At
//! the edge of the field the text scrolls along (gpui-base's `AutoScroll`
//! keeps the beat, how far is decided here), so a selection can become
//! longer than the field is high.

use std::time::{Duration, Instant};

use gpui_kit::base::AutoScroll;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;
use mail_core::ComposeBlock;
use mail_core::compose_document::{Position, clamp, end, length};

use super::{CaretAffinity, ComposeField, Copy, Cut, Paste, SelectAll};

/// What a drag extends by: after a double click whole words, after a triple
/// click whole paragraphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Character,
    Word,
    Paragraph,
}

/// A press of the left button in the text, while it lasts.
pub(super) struct Drag {
    /// What the press itself selected. It stays selected in either direction.
    origin: (Position, Position),
    unit: Unit,
    /// Where the pointer is, in the window — also outside the field.
    pointer: Point<Pixels>,
    scroll: AutoScroll,
    /// When the text last scrolled along.
    last_step: Option<Instant>,
}

/// Scrolling begins this close to the edge, still inside: where the field
/// ends at the edge of the screen, the pointer cannot get outside. Small, so
/// that selecting in the last visible line does not run away.
const EDGE: f32 = 4.0;
/// The beat of `AutoScroll`.
const STEP: Duration = Duration::from_millis(16);
/// Points per step right at the edge, and at most.
const SLOWEST: f32 = 2.0;
const FASTEST: f32 = 32.0;
/// This far outside, scrolling reaches its full speed.
const FULL_SPEED_AT: f32 = 100.0;

/// How far the text moves per step while the pointer is at `y`: positive
/// towards the end, `None` inside the field. The further out, the faster.
pub(crate) fn edge_scroll(y: Pixels, view: Bounds<Pixels>) -> Option<Pixels> {
    let speed = |beyond: Pixels| {
        let part = (f32::from(beyond) / FULL_SPEED_AT).clamp(0.0, 1.0);
        px(SLOWEST + part * (FASTEST - SLOWEST))
    };
    let (top, bottom) = (view.top() + px(EDGE), view.bottom() - px(EDGE));
    if y > bottom {
        Some(speed(y - bottom))
    } else if y < top {
        Some(-speed(top - y))
    } else {
        None
    }
}

/// How many steps have passed since the last one. A busy window misses beats;
/// counting them keeps the speed. Limited, so that a long pause does not jump.
pub(crate) fn steps_since(gap: Option<Duration>) -> f32 {
    gap.map_or(1.0, |gap| gap.as_secs_f32() / STEP.as_secs_f32())
        .clamp(1.0, 6.0)
}

/// Anchor and header of a drag that began with `origin` and has reached
/// `target`: both are selected whole, the header is on the side of the pointer.
pub(super) fn stretch(
    origin: (Position, Position),
    target: (Position, Position),
) -> (Position, Position) {
    if target.0 < origin.0 {
        (origin.1, target.0)
    } else {
        (origin.0, target.1.max(origin.1))
    }
}

/// The image that begins or ends at `byte`, as a byte range of its block.
pub(super) fn images_at(block: &ComposeBlock, byte: usize) -> Vec<(usize, usize)> {
    block
        .runs_with_start()
        .filter(|(_, run)| run.image.is_some())
        .map(|(start, run)| (start, start + run.text.len()))
        .filter(|(start, end)| (*start..=*end).contains(&byte))
        .collect()
}

impl ComposeField {
    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        let position = self.position_at(event.position);
        self.column = None;
        let image = self.image_under(position, event.position);
        let (origin, unit) = match (event.click_count, image) {
            (3.., _) => (self.paragraph_at(position), Unit::Paragraph),
            (_, Some(image)) if !event.modifiers.shift => (image, Unit::Character),
            (2, _) => (self.word_at(position), Unit::Word),
            _ if event.modifiers.shift => ((self.anchor, self.anchor), Unit::Character),
            _ => ((position, position), Unit::Character),
        };
        let (anchor, header) = if event.modifiers.shift && unit == Unit::Character {
            (self.anchor, position)
        } else {
            origin
        };
        self.page = self.page_at(position, event.position);
        self.set_selection(anchor, header, cx);
        self.show = false;
        self.drag = Some(Drag {
            origin,
            unit,
            pointer: event.position,
            scroll: AutoScroll::default(),
            last_step: None,
        });
    }

    /// The pointer moves somewhere in the window.
    pub(super) fn mouse_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // The release never arrived.
            self.end_drag(cx);
            return;
        }
        drag.pointer = event.position;
        let delta = edge_scroll(event.position.y, self.scroll.bounds());
        if delta.is_none() {
            drag.last_step = None;
        }
        drag.scroll.set(delta, cx, |delta, field: &mut Self, cx| {
            field.scroll_along(delta, cx)
        });
        self.follow_pointer(cx);
    }

    /// The left button was released somewhere in the window.
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.offer_selection(cx);
        }
    }

    /// One step of scrolling along.
    fn scroll_along(&mut self, delta: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let gap = drag
            .last_step
            .replace(Instant::now())
            .map(|at| at.elapsed());
        let mut offset = self.scroll.offset();
        offset.y =
            (offset.y - delta * steps_since(gap)).clamp(-self.scroll.max_offset().y, px(0.0));
        if offset != self.scroll.offset() {
            self.scroll.set_offset(offset);
            cx.notify();
        }
        self.follow_pointer(cx);
    }

    /// Selects from where the drag began to the pointer. Outside the field
    /// the nearest visible place counts; the rest follows by scrolling.
    pub(super) fn follow_pointer(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let view = self.scroll.bounds();
        let mut dot = drag.pointer;
        let lowest = (view.bottom() - px(1.0)).max(view.top());
        dot.y = dot.y.clamp(view.top(), lowest);
        // The geometry is that of the last frame; since then the text may have
        // been scrolled on.
        dot.y += self.geometry.borrow().scrolled - self.scroll.offset().y;
        let position = self.position_at(dot);
        let target = match drag.unit {
            Unit::Character => (position, position),
            Unit::Word => self.word_at(position),
            Unit::Paragraph => self.paragraph_at(position),
        };
        let (anchor, header) = stretch(drag.origin, target);
        let anchor = clamp(&self.document, anchor);
        let header = clamp(&self.document, header);
        if (anchor, header) != (self.anchor, self.header) {
            self.page = self.page_at(position, dot);
            self.anchor = anchor;
            self.header = header;
            self.tip = None;
            cx.notify();
        }
    }

    fn paragraph_at(&self, position: Position) -> (Position, Position) {
        let closing = self.document.blocks.get(position.block).map_or(0, length);
        (
            Position::new(position.block, 0),
            Position::new(position.block, closing),
        )
    }

    fn page_at(&self, position: Position, dot: Point<Pixels>) -> CaretAffinity {
        let geometry = self.geometry.borrow();
        geometry
            .paginate
            .get(&(position.block as u64))
            .map_or(CaretAffinity::Downstream, |sheet| {
                sheet.caret_for_position(dot).affinity
            })
    }

    /// The image under `dot`. `position` is the place in the text nearest to
    /// it: one of the two sides of the image.
    fn image_under(&self, position: Position, dot: Point<Pixels>) -> Option<(Position, Position)> {
        let block = self.document.blocks.get(position.block)?;
        if block.is_preserved() {
            return None;
        }
        let geometry = self.geometry.borrow();
        let sheet = geometry.paginate.get(&(position.block as u64))?;
        images_at(block, position.byte)
            .into_iter()
            .find(|(start, end)| {
                let place =
                    |index, affinity| sheet.position_for_caret(super::Caret { index, affinity });
                let left = place(*start, CaretAffinity::Downstream);
                let right = place(*end, CaretAffinity::Upstream);
                (left.x..right.x).contains(&dot.x)
                    && (left.y..left.y + sheet.line_height()).contains(&dot.y)
            })
            .map(|(start, end)| {
                (
                    Position::new(position.block, start),
                    Position::new(position.block, end),
                )
            })
    }

    /// The right button: inside the selection it stays, elsewhere the caret
    /// moves under the pointer (an image is selected), so that "Einfügen"
    /// inserts where one clicked.
    pub(super) fn secondary_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        let position = self.position_at(event.position);
        let (from, until) = self.ordered();
        if self.has_selection() && (from..=until).contains(&position) {
            return;
        }
        let (anchor, header) = self
            .image_under(position, event.position)
            .unwrap_or((position, position));
        self.page = self.page_at(position, event.position);
        self.column = None;
        self.set_selection(anchor, header, cx);
        self.show = false;
    }

    /// The middle button inserts what is selected elsewhere (Linux).
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    pub(super) fn middle_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        let position = self.position_at(event.position);
        self.page = self.page_at(position, event.position);
        self.column = None;
        self.set_selection(position, position, cx);
        self.show = false;
        self.paste_primary(window, cx);
    }

    pub(super) fn select_everything(&mut self, cx: &mut Context<Self>) {
        let doc_end = end(&self.document);
        self.set_selection(Position::default(), doc_end, cx);
        self.show = false;
        self.offer_selection(cx);
    }
}

/// What the right mouse button offers in the text. The entries act on the
/// field directly: the keyboard focus is in the menu while it is open.
pub(super) fn text_menu(
    field: &WeakEntity<ComposeField>,
    menu: PopupMenu,
    cx: &mut App,
) -> PopupMenu {
    let Some(open) = field.upgrade() else {
        return menu;
    };
    let selected = open.read(cx).has_selection();
    let focus_handle = open.read(cx).focus_handle.clone();
    let entry =
        |label: &'static str,
         action: Box<dyn Action>,
         run: fn(&mut ComposeField, &mut Window, &mut Context<ComposeField>)| {
            let field = field.clone();
            // The action only shows the shortcut; the click runs the handler.
            PopupMenuItem::new(label)
                .action(action)
                .on_click(move |_, window, cx| {
                    field.update(cx, |field, cx| run(field, window, cx)).ok();
                })
        };
    menu.action_context(focus_handle)
        .item(
            entry(
                mail_texts::field_cut(),
                Box::new(Cut),
                |field, window, cx| field.cut(&Cut, window, cx),
            )
            .disabled(!selected),
        )
        .item(
            entry(mail_texts::copy(), Box::new(Copy), |field, window, cx| {
                field.copy(&Copy, window, cx)
            })
            .disabled(!selected),
        )
        .item(entry(
            mail_texts::field_paste(),
            Box::new(Paste),
            |field, window, cx| field.paste(&Paste, window, cx),
        ))
        .separator()
        .item(entry(
            mail_texts::field_select_all(),
            Box::new(SelectAll),
            |field, _, cx| field.select_everything(cx),
        ))
}
