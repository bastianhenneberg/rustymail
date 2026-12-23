//! Ein Absatz der schlichten Ansicht, den man markieren kann (Idee #733).
//!
//! GPUI's `InteractiveText` kennt Klicks auf Bereiche, aber keine Auswahl.
//! Die Auswahl über mehrere Absätze hinweg führt gpui-base fensterweit
//! (`TextSelection`): Die Wurzel hängt die Ebene dafür ein und bindet Strg+C
//! an „markierten Text kopieren". Dieses Element nimmt daran teil wie
//! `gpui_base::SelectableText` — und kann zusätzlich, was `InteractiveText`
//! konnte: Verweise anklicken, mit Handzeiger darüber (Idee #734).
//!
//! Ein Klick auf einen Verweis zählt nur, wenn danach nichts markiert ist:
//! Wer in einem Verweis zu ziehen beginnt, will markieren, nicht öffnen.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{
    TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use gpui_kit::*;

type Click = dyn Fn(usize, &mut Window, &mut App);
type Hover = dyn Fn(Option<usize>, &mut Window, &mut App);

pub(crate) struct SelectableText {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    order: u64,
    selection_color: Hsla,
    links: Rc<[Range<usize>]>,
    on_click: Option<Rc<Click>>,
    on_hover: Option<Rc<Hover>>,
}

impl SelectableText {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
        selection_color: Hsla,
    ) -> Self {
        let text = text.into();
        Self {
            id: id.into(),
            styled: StyledText::new(text.clone()).with_highlights(highlights),
            text,
            order: 0,
            selection_color,
            links: Rc::from([]),
            on_click: None,
            on_hover: None,
        }
    }

    /// Stellung in der Lesereihenfolge: bestimmt, in welcher Folge markierte
    /// Absätze beim Kopieren aneinandergehängt werden.
    pub(crate) fn order(mut self, order: u64) -> Self {
        self.order = order;
        self
    }

    /// Die Bereiche, die Verweise sind; `click` bekommt die Nummer des
    /// angeklickten, `hover` die des Verweises unter dem Zeiger (oder
    /// nichts, wenn er einen verlässt).
    pub(crate) fn links(
        mut self,
        pane_widths: Vec<Range<usize>>,
        click: impl Fn(usize, &mut Window, &mut App) + 'static,
        hover: impl Fn(Option<usize>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.links = Rc::from(pane_widths);
        self.on_click = Some(Rc::new(click));
        self.on_hover = Some(Rc::new(hover));
        self
    }
}

/// Die Lesereihenfolge aus der Kennung eines Absatzes
/// (`block-{message}-{block}` oder `text-{message}-{group}`): erst die
/// Nachricht, dann der Absatz darin.
pub(crate) fn order_from(id: &ElementId) -> u64 {
    let text = id.to_string();
    let mut counts = text.rsplit('-').filter_map(|part| part.parse::<u64>().ok());
    let paragraph = counts.next().unwrap_or_default();
    let message = counts.next().unwrap_or_default();
    message * 1_000_000 + paragraph
}

/// Welcher Verweis an einer Stelle des Textes liegt.
fn link_at(layout: &TextLayout, links: &[Range<usize>], position: Point<Pixels>) -> Option<usize> {
    let index = layout.index_for_position(position).ok()?;
    links.iter().position(|range| range.contains(&index))
}

/// Was dieses Element zwischen den Bildern behält.
struct Keep {
    handle: TextSelectionHandle,
    // Ein Ziehen ändert die Auswahl ohne eigenes Bild.
    _refresh: Subscription,
    /// Der Verweis unter dem Zeiger, zuletzt gemeldet.
    over: Rc<Cell<Option<usize>>>,
}

pub(crate) struct State {
    handle: TextSelectionHandle,
    over: Rc<Cell<Option<usize>>>,
}

impl Element for SelectableText {
    type RequestLayoutState = State;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let status = window.with_element_state(
            global_id.expect("Lesetext braucht eine feste Kennung"),
            |keep: Option<Keep>, window| {
                let keep = keep.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.text.to_string(), cx);
                    let refresh = handle.refresh_window_on_change(window, cx);
                    Keep {
                        handle,
                        _refresh: refresh,
                        over: Rc::default(),
                    }
                });
                (
                    State {
                        handle: keep.handle.clone(),
                        over: keep.over.clone(),
                    },
                    keep,
                )
            },
        );
        let (layout_id, ()) = self
            .styled
            .request_layout(global_id, inspector_id, window, cx);
        (layout_id, status)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        status: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled
            .prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let login = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(&status.handle, window, cx);
        status.handle.register(login, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        status: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let projection = status.handle.update_runs(
            &[
                TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
                    .with_document_order(self.order),
            ],
            cx,
        );
        for range in projection.ranges().iter().flatten().cloned() {
            paint_selection(&layout, range, self.selection_color, window);
        }
        self.styled.paint(
            global_id,
            inspector_id,
            bounds,
            &mut (),
            &mut (),
            window,
            cx,
        );

        // Der Zeiger: Hand über einem Verweis, sonst die Schreibmarke — hier
        // lässt sich markieren.
        let under_pointer = hitbox
            .is_hovered(window)
            .then(|| link_at(&layout, &self.links, window.mouse_position()))
            .flatten();
        window.set_cursor_style(
            if under_pointer.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            },
            hitbox,
        );

        if self.links.is_empty() {
            return;
        }
        let over = status.over.clone();
        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let layout = layout.clone();
            let links = self.links.clone();
            let notify = self.on_hover.clone();
            move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let now = hitbox
                    .is_hovered(window)
                    .then(|| link_at(&layout, &links, event.position))
                    .flatten();
                if over.get() != now {
                    over.set(now);
                    if let Some(notify) = &notify {
                        notify(now, window, cx);
                    }
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let links = self.links.clone();
            let click = self.on_click.clone();
            move |event: &MouseUpEvent, phase, window, cx| {
                if !phase.bubble()
                    || event.button != MouseButton::Left
                    || !hitbox.is_hovered(window)
                    || TextSelection::has_selection(window, cx)
                {
                    return;
                }
                if let Some(index) = link_at(&layout, &links, event.position)
                    && let Some(click) = &click
                {
                    TextSelection::end(window, cx);
                    cx.stop_propagation();
                    click(index, window, cx);
                }
            }
        });
    }
}

/// Die Hervorhebung hinter markiertem Text, Zeile für Zeile.
fn paint_selection(layout: &TextLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return;
    };
    let bounds = layout.bounds();
    let line = layout.line_height();
    let mut surfaces = Vec::new();
    if start.y == end.y {
        surfaces.push(Bounds::from_corners(start, point(end.x, end.y + line)));
    } else {
        surfaces.push(Bounds::from_corners(
            start,
            point(bounds.right(), start.y + line),
        ));
        if end.y > start.y + line {
            surfaces.push(Bounds::from_corners(
                point(bounds.left(), start.y + line),
                point(bounds.right(), end.y),
            ));
        }
        surfaces.push(Bounds::from_corners(
            point(bounds.left(), end.y),
            point(end.x, end.y + line),
        ));
    }
    for surface in surfaces {
        window.paint_quad(fill(surface, color));
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::order_from;
    use gpui_kit::{ElementId, SharedString};

    #[test]
    fn order_first_message_then_paragraph() {
        let id = |text: &str| ElementId::from(SharedString::from(text.to_owned()));
        assert!(order_from(&id("block-0-12")) < order_from(&id("block-1-0")));
        assert!(order_from(&id("text-2-3")) < order_from(&id("text-2-4")));
    }
}
