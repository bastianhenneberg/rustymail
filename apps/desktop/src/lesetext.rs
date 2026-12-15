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

type Klick = dyn Fn(usize, &mut Window, &mut App);
type Ueberfahren = dyn Fn(Option<usize>, &mut Window, &mut App);

pub(crate) struct Lesetext {
    id: ElementId,
    text: SharedString,
    gestaltet: StyledText,
    reihenfolge: u64,
    auswahlfarbe: Hsla,
    verweise: Rc<[Range<usize>]>,
    bei_klick: Option<Rc<Klick>>,
    beim_ueberfahren: Option<Rc<Ueberfahren>>,
}

impl Lesetext {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        hervorhebungen: Vec<(Range<usize>, HighlightStyle)>,
        auswahlfarbe: Hsla,
    ) -> Self {
        let text = text.into();
        Self {
            id: id.into(),
            gestaltet: StyledText::new(text.clone()).with_highlights(hervorhebungen),
            text,
            reihenfolge: 0,
            auswahlfarbe,
            verweise: Rc::from([]),
            bei_klick: None,
            beim_ueberfahren: None,
        }
    }

    /// Stellung in der Lesereihenfolge: bestimmt, in welcher Folge markierte
    /// Absätze beim Kopieren aneinandergehängt werden.
    pub(crate) fn reihenfolge(mut self, reihenfolge: u64) -> Self {
        self.reihenfolge = reihenfolge;
        self
    }

    /// Die Bereiche, die Verweise sind; `klick` bekommt die Nummer des
    /// angeklickten, `ueberfahren` die des Verweises unter dem Zeiger (oder
    /// nichts, wenn er einen verlässt).
    pub(crate) fn verweise(
        mut self,
        bereiche: Vec<Range<usize>>,
        klick: impl Fn(usize, &mut Window, &mut App) + 'static,
        ueberfahren: impl Fn(Option<usize>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.verweise = Rc::from(bereiche);
        self.bei_klick = Some(Rc::new(klick));
        self.beim_ueberfahren = Some(Rc::new(ueberfahren));
        self
    }
}

/// Die Lesereihenfolge aus der Kennung eines Absatzes
/// (`block-{nachricht}-{block}` oder `text-{nachricht}-{gruppe}`): erst die
/// Nachricht, dann der Absatz darin.
pub(crate) fn reihenfolge_aus(id: &ElementId) -> u64 {
    let text = id.to_string();
    let mut zahlen = text.rsplit('-').filter_map(|teil| teil.parse::<u64>().ok());
    let absatz = zahlen.next().unwrap_or_default();
    let nachricht = zahlen.next().unwrap_or_default();
    nachricht * 1_000_000 + absatz
}

/// Welcher Verweis an einer Stelle des Textes liegt.
fn verweis_bei(
    layout: &TextLayout,
    verweise: &[Range<usize>],
    stelle: Point<Pixels>,
) -> Option<usize> {
    let index = layout.index_for_position(stelle).ok()?;
    verweise.iter().position(|bereich| bereich.contains(&index))
}

/// Was dieses Element zwischen den Bildern behält.
struct Behalten {
    griff: TextSelectionHandle,
    // Ein Ziehen ändert die Auswahl ohne eigenes Bild.
    _auffrischen: Subscription,
    /// Der Verweis unter dem Zeiger, zuletzt gemeldet.
    ueber: Rc<Cell<Option<usize>>>,
}

pub(crate) struct Zustand {
    griff: TextSelectionHandle,
    ueber: Rc<Cell<Option<usize>>>,
}

impl Element for Lesetext {
    type RequestLayoutState = Zustand;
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
        let zustand = window.with_element_state(
            global_id.expect("Lesetext braucht eine feste Kennung"),
            |behalten: Option<Behalten>, window| {
                let behalten = behalten.unwrap_or_else(|| {
                    let griff = TextSelectionHandle::new(self.text.to_string(), cx);
                    let auffrischen = griff.refresh_window_on_change(window, cx);
                    Behalten {
                        griff,
                        _auffrischen: auffrischen,
                        ueber: Rc::default(),
                    }
                });
                (
                    Zustand {
                        griff: behalten.griff.clone(),
                        ueber: behalten.ueber.clone(),
                    },
                    behalten,
                )
            },
        );
        let (layout_id, ()) = self
            .gestaltet
            .request_layout(global_id, inspector_id, window, cx);
        (layout_id, zustand)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        zustand: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.gestaltet
            .prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let anmeldung = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.reihenfolge)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(&zustand.griff, window, cx);
        zustand.griff.register(anmeldung, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        zustand: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.gestaltet.layout().clone();
        let projektion = zustand.griff.update_runs(
            &[
                TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
                    .with_document_order(self.reihenfolge),
            ],
            cx,
        );
        for bereich in projektion.ranges().iter().flatten().cloned() {
            auswahl_malen(&layout, bereich, self.auswahlfarbe, window);
        }
        self.gestaltet.paint(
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
        let unter_zeiger = hitbox
            .is_hovered(window)
            .then(|| verweis_bei(&layout, &self.verweise, window.mouse_position()))
            .flatten();
        window.set_cursor_style(
            if unter_zeiger.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            },
            hitbox,
        );

        if self.verweise.is_empty() {
            return;
        }
        let ueber = zustand.ueber.clone();
        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let layout = layout.clone();
            let verweise = self.verweise.clone();
            let melden = self.beim_ueberfahren.clone();
            move |ereignis: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let jetzt = hitbox
                    .is_hovered(window)
                    .then(|| verweis_bei(&layout, &verweise, ereignis.position))
                    .flatten();
                if ueber.get() != jetzt {
                    ueber.set(jetzt);
                    if let Some(melden) = &melden {
                        melden(jetzt, window, cx);
                    }
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let verweise = self.verweise.clone();
            let klick = self.bei_klick.clone();
            move |ereignis: &MouseUpEvent, phase, window, cx| {
                if !phase.bubble()
                    || ereignis.button != MouseButton::Left
                    || !hitbox.is_hovered(window)
                    || TextSelection::has_selection(window, cx)
                {
                    return;
                }
                if let Some(nummer) = verweis_bei(&layout, &verweise, ereignis.position)
                    && let Some(klick) = &klick
                {
                    TextSelection::end(window, cx);
                    cx.stop_propagation();
                    klick(nummer, window, cx);
                }
            }
        });
    }
}

/// Die Hervorhebung hinter markiertem Text, Zeile für Zeile.
fn auswahl_malen(layout: &TextLayout, bereich: Range<usize>, farbe: Hsla, window: &mut Window) {
    let (Some(anfang), Some(ende)) = (
        layout.position_for_index(bereich.start),
        layout.position_for_index(bereich.end),
    ) else {
        return;
    };
    let grenzen = layout.bounds();
    let zeile = layout.line_height();
    let mut flaechen = Vec::new();
    if anfang.y == ende.y {
        flaechen.push(Bounds::from_corners(anfang, point(ende.x, ende.y + zeile)));
    } else {
        flaechen.push(Bounds::from_corners(
            anfang,
            point(grenzen.right(), anfang.y + zeile),
        ));
        if ende.y > anfang.y + zeile {
            flaechen.push(Bounds::from_corners(
                point(grenzen.left(), anfang.y + zeile),
                point(grenzen.right(), ende.y),
            ));
        }
        flaechen.push(Bounds::from_corners(
            point(grenzen.left(), ende.y),
            point(ende.x, ende.y + zeile),
        ));
    }
    for flaeche in flaechen {
        window.paint_quad(fill(flaeche, farbe));
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::reihenfolge_aus;
    use gpui_kit::{ElementId, SharedString};

    #[test]
    fn reihenfolge_erst_nachricht_dann_absatz() {
        let id = |text: &str| ElementId::from(SharedString::from(text.to_owned()));
        assert!(reihenfolge_aus(&id("block-0-12")) < reihenfolge_aus(&id("block-1-0")));
        assert!(reihenfolge_aus(&id("text-2-3")) < reihenfolge_aus(&id("text-2-4")));
    }
}
