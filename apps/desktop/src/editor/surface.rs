//! The editor's surface: an element around the rendered blocks that, during
//! prepaint, collects the geometry of every paragraph (`editor_host`), puts
//! the selection behind the text, draws the caret and takes the platform's
//! keyboard input (input method included).

use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::base::text::editor_host::collect_leaf_geometry;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use mail_core::compose_document::length;

use super::ComposeField;

pub(super) struct Surface {
    field: Entity<ComposeField>,
    kind: Option<AnyElement>,
}

impl Surface {
    pub(super) fn new(field: Entity<ComposeField>, kind: AnyElement) -> Self {
        Self {
            field,
            kind: Some(kind),
        }
    }
}

pub(super) struct Prepared {
    mark: Option<PaintQuad>,
    preserved: Vec<PaintQuad>,
}

impl Element for Surface {
    type RequestLayoutState = AnyElement;
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut kind = self.kind.take().expect("drawn once");
        let layout = kind.request_layout(window, cx);
        (layout, kind)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        kind: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let selection_color = cx.theme().selection;
        let mark_color = cx.theme().caret;
        let gap_color = cx.theme().warning.opacity(0.35);
        let (decoration, preserved_selection) = {
            let field = self.field.read(cx);
            let (mut decoration, preserved) = selection_as_decoration(field, selection_color);
            field.mark_gaps(gap_color, &mut decoration);
            (decoration, preserved)
        };
        let (_, paginate) = collect_leaf_geometry(decoration, || kind.prepaint(window, cx));
        let field = self.field.read(cx);
        {
            let mut geometry = field.geometry.borrow_mut();
            geometry.paginate = paginate;
            geometry.scrolled = field.scroll.offset().y;
        }

        let focused = field.focus_handle.is_focused(window);
        let mark = (focused && !field.has_selection())
            .then(|| field.mark_place(field.header))
            .flatten()
            .map(|(place, height)| fill(Bounds::new(place, size(px(1.5), height)), mark_color));

        let lines = field.geometry.borrow().lines.clone();
        let preserved = preserved_selection
            .into_iter()
            .filter_map(|index| lines.get(index))
            .map(|line| fill(*line, selection_color))
            .collect();

        // Bring the caret into view when it has moved.
        let show = field.show;
        let place = field.mark_place(field.header);
        let scroll = field.scroll.clone();
        if show {
            self.field.update(cx, |field, _| field.show = false);
            if let Some((place, height)) = place {
                let view = scroll.bounds();
                let mut offset = scroll.offset();
                let margin = px(8.0);
                if place.y + height + margin > view.bottom() {
                    offset.y -= place.y + height + margin - view.bottom();
                } else if place.y - margin < view.top() {
                    offset.y += view.top() - (place.y - margin);
                }
                offset.y = offset.y.min(px(0.0)).max(-scroll.max_offset().y);
                if offset != scroll.offset() {
                    scroll.set_offset(offset);
                    // Not `window.refresh()`: it does nothing while the window
                    // draws, and this is the middle of drawing. The new offset
                    // then only showed with the next input, one step behind
                    // the caret (#1978). This asks for the next frame.
                    window.request_animation_frame();
                }
            }
        }
        Prepared { mark, preserved }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        kind: &mut AnyElement,
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.field.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        // Movement and release in the whole window: whoever selects drags
        // beyond the edge of the field, and may release there. Always, not
        // only once a drag has begun: a quick release comes before the frame
        // that would have hooked this in.
        window.on_mouse_event({
            let field = self.field.clone();
            move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && field.read(cx).drag.is_some() {
                    field.update(cx, |field, cx| field.mouse_moved(event, cx));
                }
            }
        });
        window.on_mouse_event({
            let field = self.field.clone();
            move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture()
                    && event.button == MouseButton::Left
                    && field.read(cx).drag.is_some()
                {
                    field.update(cx, |field, cx| field.end_drag(cx));
                }
            }
        });
        kind.paint(window, cx);
        for quad in prepared.preserved.drain(..) {
            window.paint_quad(quad);
        }
        if let Some(mark) = prepared.mark.take() {
            window.paint_quad(mark);
        }
        // By now layout and prepaint of the whole window are done; whatever
        // is painted after this costs next to nothing.
        let measured = self.field.update(cx, |field, _| {
            let draw = field.draw_since.take();
            field.input_since.take().map(|since| {
                (
                    since.elapsed(),
                    draw.map(|from_mark| from_mark.elapsed())
                        .unwrap_or_default(),
                    field.document().blocks.len(),
                )
            })
        });
        // `duration`: from the key press on, including the wait for the
        // compositor's next frame; `work`: only the editor's render, layout and paint.
        if let Some((duration, work, blocks)) = measured {
            tracing::debug!(
                target: "rustymail::editor",
                duration_us = duration.as_micros() as u64,
                work_us = work.as_micros() as u64,
                blocks,
                "key press to drawn"
            );
        }
    }
}

/// Highlights per paragraph (keyed by the leaf), as `collect_leaf_geometry`
/// takes them.
pub(super) type Decoration = HashMap<u64, Vec<(Range<usize>, Hsla)>>;

/// The selection as ranges per paragraph for `collect_leaf_geometry`, plus the
/// fully selected preserved blocks (the surface paints those itself).
fn selection_as_decoration(field: &ComposeField, color: Hsla) -> (Decoration, Vec<usize>) {
    let mut decoration = HashMap::new();
    let mut preserved = Vec::new();
    if !field.has_selection() {
        return (decoration, preserved);
    }
    let (from, until) = field.ordered();
    let range = field.document.blocks.iter().enumerate();
    for (index, block) in range.take(until.block + 1).skip(from.block) {
        let start = if index == from.block { from.byte } else { 0 };
        let end = if index == until.block {
            until.byte
        } else {
            length(block)
        };
        if block.is_preserved() {
            if start < end {
                preserved.push(index);
            }
            continue;
        }
        // A selected line break shows as one space wide at the end; an empty
        // paragraph would otherwise not show at all.
        let range = if start == end && index != until.block {
            continue;
        } else {
            start..end
        };
        decoration.insert(index as u64, vec![(range, color)]);
    }
    (decoration, preserved)
}
