//! Die Fläche des Editors: ein Element um die gerenderten Blöcke, das beim
//! Vorbereiten die Geometrie jedes Absatzes einsammelt (`editor_host`),
//! die Auswahl hinter den Text legt, die Schreibmarke zeichnet und die
//! Tastatureingabe der Plattform (samt Eingabemethode) annimmt.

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
        let mut kind = self.kind.take().expect("einmal gezeichnet");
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
        let (decoration, preserved_selection) = {
            let field = self.field.read(cx);
            selection_as_decoration(field, selection_color)
        };
        let (_, paginate) = collect_leaf_geometry(decoration, || kind.prepaint(window, cx));
        let field = self.field.read(cx);
        field.geometry.borrow_mut().paginate = paginate;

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

        // Die Marke in Sicht bringen, wenn sie sich bewegt hat.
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
        kind.paint(window, cx);
        for quad in prepared.preserved.drain(..) {
            window.paint_quad(quad);
        }
        if let Some(mark) = prepared.mark.take() {
            window.paint_quad(mark);
        }
        // Bis hier sind Layout und Vorbereitung des ganzen Fensters fertig;
        // was danach noch gemalt wird, kostet kaum etwas.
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
        // `duration`: vom Tastendruck an, samt Warten auf das nächste Bild des
        // Compositors; `work`: nur Rendern, Layout und Malen des Editors.
        if let Some((duration, work, blocks)) = measured {
            tracing::debug!(
                target: "rustymail::editor",
                duration_us = duration.as_micros() as u64,
                work_us = work.as_micros() as u64,
                blocks,
                "Tastendruck bis gezeichnet"
            );
        }
    }
}

/// Hervorhebungen je Absatz (Schlüssel des Blatts), wie
/// `collect_leaf_geometry` sie nimmt.
type Decoration = HashMap<u64, Vec<(Range<usize>, Hsla)>>;

/// Die Auswahl als Bereiche je Absatz für `collect_leaf_geometry`, dazu die
/// ganz ausgewählten bewahrten Blöcke (die malt die Fläche selbst).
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
        // Ein ausgewählter Zeilenwechsel zeigt sich als ein Leerzeichen
        // breit am Ende; ein leerer Absatz sonst gar nicht.
        let range = if start == end && index != until.block {
            continue;
        } else {
            start..end
        };
        decoration.insert(index as u64, vec![(range, color)]);
    }
    (decoration, preserved)
}
