//! Die Fläche des Editors: ein Element um die gerenderten Blöcke, das beim
//! Vorbereiten die Geometrie jedes Absatzes einsammelt (`editor_host`),
//! die Auswahl hinter den Text legt, die Schreibmarke zeichnet und die
//! Tastatureingabe der Plattform (samt Eingabemethode) annimmt.

use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::base::text::editor_host::collect_leaf_geometry;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use mail_core::schreibdokument::laenge;

use super::Schreibfeld;

pub(super) struct Flaeche {
    feld: Entity<Schreibfeld>,
    kind: Option<AnyElement>,
}

impl Flaeche {
    pub(super) fn new(feld: Entity<Schreibfeld>, kind: AnyElement) -> Self {
        Self {
            feld,
            kind: Some(kind),
        }
    }
}

pub(super) struct Vorbereitet {
    marke: Option<PaintQuad>,
    bewahrte: Vec<PaintQuad>,
}

impl Element for Flaeche {
    type RequestLayoutState = AnyElement;
    type PrepaintState = Vorbereitet;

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
    ) -> Vorbereitet {
        let auswahlfarbe = cx.theme().selection;
        let markenfarbe = cx.theme().caret;
        let (dekoration, bewahrte_auswahl) = {
            let feld = self.feld.read(cx);
            auswahl_als_dekoration(feld, auswahlfarbe)
        };
        let (_, blaetter) = collect_leaf_geometry(dekoration, || kind.prepaint(window, cx));
        let feld = self.feld.read(cx);
        feld.geometrie.borrow_mut().blaetter = blaetter;

        let fokussiert = feld.fokus.is_focused(window);
        let marke = (fokussiert && !feld.hat_auswahl())
            .then(|| feld.markenort(feld.kopf))
            .flatten()
            .map(|(ort, hoehe)| fill(Bounds::new(ort, size(px(1.5), hoehe)), markenfarbe));

        let zeilen = feld.geometrie.borrow().zeilen.clone();
        let bewahrte = bewahrte_auswahl
            .into_iter()
            .filter_map(|nummer| zeilen.get(nummer))
            .map(|zeile| fill(*zeile, auswahlfarbe))
            .collect();

        // Die Marke in Sicht bringen, wenn sie sich bewegt hat.
        let zeigen = feld.zeigen;
        let ort = feld.markenort(feld.kopf);
        let scroll = feld.scroll.clone();
        if zeigen {
            self.feld.update(cx, |feld, _| feld.zeigen = false);
            if let Some((ort, hoehe)) = ort {
                let sicht = scroll.bounds();
                let mut versatz = scroll.offset();
                let rand = px(8.0);
                if ort.y + hoehe + rand > sicht.bottom() {
                    versatz.y -= ort.y + hoehe + rand - sicht.bottom();
                } else if ort.y - rand < sicht.top() {
                    versatz.y += sicht.top() - (ort.y - rand);
                }
                versatz.y = versatz.y.min(px(0.0)).max(-scroll.max_offset().y);
                if versatz != scroll.offset() {
                    scroll.set_offset(versatz);
                    // Not `window.refresh()`: it does nothing while the window
                    // draws, and this is the middle of drawing. The new offset
                    // then only showed with the next input, one step behind
                    // the caret (#1978). This asks for the next frame.
                    window.request_animation_frame();
                }
            }
        }
        Vorbereitet { marke, bewahrte }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        grenzen: Bounds<Pixels>,
        kind: &mut AnyElement,
        vorbereitet: &mut Vorbereitet,
        window: &mut Window,
        cx: &mut App,
    ) {
        let fokus = self.feld.read(cx).fokus.clone();
        window.handle_input(
            &fokus,
            ElementInputHandler::new(grenzen, self.feld.clone()),
            cx,
        );
        kind.paint(window, cx);
        for quad in vorbereitet.bewahrte.drain(..) {
            window.paint_quad(quad);
        }
        if let Some(marke) = vorbereitet.marke.take() {
            window.paint_quad(marke);
        }
        // Bis hier sind Layout und Vorbereitung des ganzen Fensters fertig;
        // was danach noch gemalt wird, kostet kaum etwas.
        let gemessen = self.feld.update(cx, |feld, _| {
            let zeichnen = feld.zeichnen_seit.take();
            feld.eingabe_seit.take().map(|seit| {
                (
                    seit.elapsed(),
                    zeichnen.map(|ab| ab.elapsed()).unwrap_or_default(),
                    feld.dokument().bloecke.len(),
                )
            })
        });
        // `dauer`: vom Tastendruck an, samt Warten auf das nächste Bild des
        // Compositors; `arbeit`: nur Rendern, Layout und Malen des Editors.
        if let Some((dauer, arbeit, bloecke)) = gemessen {
            tracing::debug!(
                target: "rustymail::editor",
                dauer_us = dauer.as_micros() as u64,
                arbeit_us = arbeit.as_micros() as u64,
                bloecke,
                "Tastendruck bis gezeichnet"
            );
        }
    }
}

/// Hervorhebungen je Absatz (Schlüssel des Blatts), wie
/// `collect_leaf_geometry` sie nimmt.
type Dekoration = HashMap<u64, Vec<(Range<usize>, Hsla)>>;

/// Die Auswahl als Bereiche je Absatz für `collect_leaf_geometry`, dazu die
/// ganz ausgewählten bewahrten Blöcke (die malt die Fläche selbst).
fn auswahl_als_dekoration(feld: &Schreibfeld, farbe: Hsla) -> (Dekoration, Vec<usize>) {
    let mut dekoration = HashMap::new();
    let mut bewahrte = Vec::new();
    if !feld.hat_auswahl() {
        return (dekoration, bewahrte);
    }
    let (von, bis) = feld.geordnet();
    let bereich = feld.dokument.bloecke.iter().enumerate();
    for (nummer, block) in bereich.take(bis.block + 1).skip(von.block) {
        let anfang = if nummer == von.block { von.byte } else { 0 };
        let schluss = if nummer == bis.block {
            bis.byte
        } else {
            laenge(block)
        };
        if block.ist_bewahrt() {
            if anfang < schluss {
                bewahrte.push(nummer);
            }
            continue;
        }
        // Ein ausgewählter Zeilenwechsel zeigt sich als ein Leerzeichen
        // breit am Ende; ein leerer Absatz sonst gar nicht.
        let bereich = if anfang == schluss && nummer != bis.block {
            continue;
        } else {
            anfang..schluss
        };
        dekoration.insert(nummer as u64, vec![(bereich, farbe)]);
    }
    (dekoration, bewahrte)
}
