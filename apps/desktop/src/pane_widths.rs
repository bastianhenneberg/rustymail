//! Die Breiten der Ordnerleiste und der Mail-Liste (#11748): an der
//! Trennlinie mit der Maus gezogen, ein Doppelklick stellt die Vorgabe
//! wieder her. Die Leseansicht nimmt den Rest.
//!
//! Wie die Darstellung Sache des Geräts, nicht des Kontos und nicht des
//! Kerns: eine kleine Datei neben der Datenbank, keine Wanderung. Je Zeile
//! ein Rand und seine Breite in Punkten (`sidebar 260`). Fehlt eine Zeile,
//! gilt dort die Vorgabe.
//!
//! Gespeichert wird der Wunsch, nicht was gerade passt: Wird das Fenster
//! schmaler, rücken beide Spalten zusammen (`PaneWidths::widths`), und
//! wird es wieder breit, stehen sie wie zuvor.

use std::path::{Path, PathBuf};

use gpui_kit::component::InteractiveElementExt;
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::{
    AppContext, Axis, Context, Div, DragMoveEvent, InteractiveElement, IntoElement, MouseUpEvent,
    ParentElement, Render, Styled, Window, canvas,
};

use crate::{Mailbox, data_dir};

pub(crate) const SIDEBAR_DEFAULT: f32 = 232.0;
pub(crate) const SIDEBAR_MIN: f32 = 180.0;
pub(crate) const SIDEBAR_MAX: f32 = 400.0;
pub(crate) const LIST_MIN: f32 = 280.0;
pub(crate) const LIST_MAX: f32 = 700.0;
/// So schmal wird die Leseansicht durch Ziehen nie. Nur ein Fenster, in
/// dem selbst die schmalsten Spalten keinen Platz dafür lassen, gibt ihr
/// weniger.
pub(crate) const READING_MIN: f32 = 400.0;

/// Ohne gezogene Breite wächst die Liste mit dem Fenster, wie vor #11748:
/// Auf einem breiten Schirm passen längere Betreffs, auf einem schmalen
/// bleibt dem Lesen genug Platz.
const LIST_SHARE: f32 = 0.26;
const LIST_DEFAULT_MIN: f32 = 340.0;
const LIST_DEFAULT_MAX: f32 = 540.0;

/// Welche Trennlinie gezogen wird — zugleich die Last des Ziehens, an der
/// GPUI die beiden auseinanderhält.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    /// Rechts der Ordnerleiste.
    Sidebar,
    /// Rechts der Mail-Liste (auch der Suchtreffer).
    List,
}

/// Die gewünschten Breiten. `None` ist die Vorgabe.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaneWidths {
    pub(crate) sidebar: Option<f32>,
    pub(crate) list: Option<f32>,
}

/// Was in einem Fenster gegebener Breite tatsächlich gezeichnet wird.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Widths {
    pub(crate) sidebar: f32,
    pub(crate) list: f32,
}

impl PaneWidths {
    /// Die Breiten für ein Fenster von `window` Punkten.
    ///
    /// Bleiben der Leseansicht keine `READING_MIN`, geben beide Spalten
    /// anteilig an dem ab, was sie über ihrem Mindestmaß haben — bis
    /// beide beim Mindestmaß sind. Abgeschnitten wird nichts: Die Spalten
    /// passen immer, nur die Leseansicht wird dann schmaler.
    pub(crate) fn widths(&self, window: f32) -> Widths {
        let mut sidebar = self
            .sidebar
            .unwrap_or(SIDEBAR_DEFAULT)
            .clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        let mut list = self
            .list
            .unwrap_or_else(|| list_default(window))
            .clamp(LIST_MIN, LIST_MAX);
        let too_much = sidebar + list + READING_MIN - window;
        if too_much > 0.0 {
            let play_bar = sidebar - SIDEBAR_MIN;
            let play_list = list - LIST_MIN;
            let play = play_bar + play_list;
            if play > 0.0 {
                let share = (too_much / play).min(1.0);
                sidebar -= play_bar * share;
                list -= play_list * share;
            }
        }
        // Ganze Punkte: Eine Trennlinie auf halbem Punkt wird unscharf.
        Widths {
            sidebar: sidebar.round(),
            list: list.round(),
        }
    }

    /// Der Zeiger steht beim Ziehen von `edge` bei `x` (vom linken
    /// Fensterrand). Die neue Breite bleibt in ihren Grenzen und lässt
    /// der Leseansicht `READING_MIN`, soweit das Fenster es hergibt; die
    /// andere Spalte bleibt, wie sie ist.
    pub(crate) fn drag(&mut self, edge: Edge, x: f32, window: f32) {
        let now = self.widths(window);
        match edge {
            Edge::Sidebar => {
                let max = (window - READING_MIN - now.list).min(SIDEBAR_MAX);
                self.sidebar = Some(x.min(max).max(SIDEBAR_MIN).round());
            }
            Edge::List => {
                let max = (window - READING_MIN - now.sidebar).min(LIST_MAX);
                let width = x - now.sidebar;
                self.list = Some(width.min(max).max(LIST_MIN).round());
            }
        }
    }

    /// Der Doppelklick auf die Trennlinie.
    pub(crate) fn reset(&mut self, edge: Edge) {
        match edge {
            Edge::Sidebar => self.sidebar = None,
            Edge::List => self.list = None,
        }
    }
}

fn list_default(window: f32) -> f32 {
    (window * LIST_SHARE).clamp(LIST_DEFAULT_MIN, LIST_DEFAULT_MAX)
}

pub(crate) fn file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("bereiche")
}

/// Keine Datei (erster Start) oder Unlesbares heisst: die Vorgabe. Eine
/// Zeile, die jemand von Hand verdorben hat, kostet nur ihren Rand.
pub(crate) fn read_from(target: &Path) -> PaneWidths {
    let mut pane_widths = PaneWidths::default();
    let Ok(content) = std::fs::read_to_string(target) else {
        return pane_widths;
    };
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(value), None) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Some(width) = value.parse::<f32>().ok().filter(|width| width.is_finite()) else {
            continue;
        };
        match name {
            "leiste" => pane_widths.sidebar = Some(width),
            "liste" => pane_widths.list = Some(width),
            _ => {}
        }
    }
    pane_widths
}

/// Schreibt über eine Zwischendatei: Bricht das Schreiben ab, bleiben die
/// alten Breiten stehen statt halber.
pub(crate) fn save_to(pane_widths: &PaneWidths, target: &Path) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut content = String::new();
    if let Some(width) = pane_widths.sidebar {
        content.push_str(&format!("leiste {width}\n"));
    }
    if let Some(width) = pane_widths.list {
        content.push_str(&format!("liste {width}\n"));
    }
    let temporary = target.with_extension("neu");
    std::fs::write(&temporary, content)?;
    std::fs::rename(temporary, target)
}

/// Was beim Ziehen am Zeiger hängt: nichts. Die Spalte selbst folgt ihm.
pub(crate) struct DragImage;

impl Render for DragImage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

impl Mailbox {
    /// Die Breiten im Fenster, wie `render` es zuletzt gemessen hat.
    pub(crate) fn widths(&self) -> Widths {
        self.pane_widths.widths(self.window_width)
    }

    /// Die Trennlinie am rechten Rand einer Spalte. Die Spalte muss sie als
    /// letztes Kind tragen und hat selbst keinen rechten Rahmen: Die
    /// Haarlinie der Trennlinie ist ihr Rand.
    ///
    /// Gezeichnet von gpui-kit (Spaltenzeiger, Haarlinie, beim Anfassen die
    /// Pille in Farben des Schemas); was das Ziehen verändert, führt das
    /// Postfach selbst (`follow_drag`).
    pub(crate) fn divider(&self, edge: Edge, cx: &mut Context<Self>) -> impl IntoElement {
        let id = match edge {
            Edge::Sidebar => "trennlinie-leiste",
            Edge::List => "trennlinie-liste",
        };
        resize_handle::<Edge, DragImage>(id, Axis::Horizontal)
            .inside(HandleEdge::Trailing)
            .on_drag(edge, |_, _, _, cx| cx.new(|_| DragImage))
            .on_double_click(cx.listener(move |this, _, _, cx| {
                this.pane_widths.reset(edge);
                this.save_pane_widths(cx);
            }))
    }

    /// Für die Wurzel des Fensters: folgt dem Zeiger, solange eine
    /// Trennlinie gezogen wird, und merkt die Breiten beim Loslassen —
    /// auch wenn der Zeiger dabei über keiner Spalte mehr steht.
    pub(crate) fn follow_drag(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = root.on_drag_move(cx.listener(
            |this, event: &DragMoveEvent<Edge>, _window, cx| {
                let edge = *event.drag(cx);
                let x = f32::from(event.event.position.x - event.bounds.left());
                let before = this.pane_widths;
                this.pane_widths
                    .drag(edge, x, f32::from(event.bounds.size.width));
                this.drags = true;
                if this.pane_widths != before {
                    cx.notify();
                }
            },
        ));
        if !self.drags {
            return root;
        }
        let mailbox = cx.entity().downgrade();
        root.cursor_col_resize().child(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.bubble() {
                            let _ = mailbox.update(cx, |this, cx| this.save_pane_widths(cx));
                        }
                    });
                },
            )
            .absolute(),
        )
    }

    fn save_pane_widths(&mut self, cx: &mut Context<Self>) {
        self.drags = false;
        if let Err(error) = save_to(&self.pane_widths, &file(&data_dir())) {
            tracing::warn!(%error, "Spaltenbreiten nicht gespeichert");
            self.hint = Some(format!(
                "Spaltenbreite gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Edge, LIST_MAX, LIST_MIN, PaneWidths, READING_MIN, SIDEBAR_DEFAULT, SIDEBAR_MAX,
        SIDEBAR_MIN, Widths, file, read_from, save_to,
    };

    // `gpui_kit::*` bringt ein Makro `test` mit (siehe main.rs).
    use core::prelude::v1::test;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("rustymail-bereiche-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn without_file_everything_stands_as_before_dragging() {
        let pane_widths = read_from(&folder("leer").join("bereiche"));
        assert_eq!(pane_widths, PaneWidths::default());
        // Die Liste wie bisher: 26 % des Fensters, zwischen 340 und 540.
        assert_eq!(
            pane_widths.widths(1280.0),
            Widths {
                sidebar: SIDEBAR_DEFAULT,
                list: 340.0
            }
        );
        assert_eq!(pane_widths.widths(1920.0).list, 499.0);
        assert_eq!(pane_widths.widths(2560.0).list, 540.0);
    }

    #[test]
    fn widths_survive_save_and_read() {
        let target = file(folder("rund").join("tief").to_str().expect("utf8"));
        for pane_widths in [
            PaneWidths {
                sidebar: Some(260.0),
                list: Some(512.0),
            },
            PaneWidths {
                sidebar: None,
                list: Some(300.0),
            },
            PaneWidths::default(),
        ] {
            save_to(&pane_widths, &target).expect("gespeichert");
            assert_eq!(read_from(&target), pane_widths);
        }
        assert!(
            !target.with_extension("neu").exists(),
            "Zwischendatei blieb"
        );
    }

    #[test]
    fn broken_lines_only_cost_their_edge() {
        let target = folder("kaputt").join("bereiche");
        std::fs::create_dir_all(target.parent().expect("ordner")).expect("ordner");
        std::fs::write(
            &target,
            "leiste breit\nliste 420\nliste\nfoo 3\nleiste NaN\n",
        )
        .expect("geschrieben");
        assert_eq!(
            read_from(&target),
            PaneWidths {
                sidebar: None,
                list: Some(420.0)
            }
        );
    }

    #[test]
    fn dragging_stays_within_bounds() {
        let mut pane_widths = PaneWidths::default();
        pane_widths.drag(Edge::Sidebar, 50.0, 1920.0);
        assert_eq!(pane_widths.sidebar, Some(SIDEBAR_MIN));
        pane_widths.drag(Edge::Sidebar, 900.0, 1920.0);
        assert_eq!(pane_widths.sidebar, Some(SIDEBAR_MAX));
        pane_widths.drag(Edge::Sidebar, 300.4, 1920.0);
        assert_eq!(pane_widths.sidebar, Some(300.0));

        // Die Liste misst ab der Leiste.
        pane_widths.drag(Edge::List, 300.0 + 100.0, 1920.0);
        assert_eq!(pane_widths.list, Some(LIST_MIN));
        pane_widths.drag(Edge::List, 300.0 + 2000.0, 1920.0);
        assert_eq!(pane_widths.list, Some(LIST_MAX));
        pane_widths.drag(Edge::List, 300.0 + 450.0, 1920.0);
        assert_eq!(pane_widths.list, Some(450.0));
    }

    #[test]
    fn dragging_leaves_the_reading_view_its_room() {
        let mut pane_widths = PaneWidths::default();
        // 1280: Leiste 232, Liste höchstens 1280 - 400 - 232 = 648.
        pane_widths.drag(Edge::List, 1200.0, 1280.0);
        assert_eq!(pane_widths.list, Some(648.0));
        let widths = pane_widths.widths(1280.0);
        assert_eq!(1280.0 - widths.sidebar - widths.list, READING_MIN);
        // Und die Leiste darf die Liste dann nicht verdrängen.
        pane_widths.drag(Edge::Sidebar, 380.0, 1280.0);
        assert_eq!(pane_widths.sidebar, Some(SIDEBAR_DEFAULT));
        assert_eq!(pane_widths.widths(1280.0).list, 648.0);
    }

    #[test]
    fn a_narrow_window_shrinks_both_proportionally() {
        let pane_widths = PaneWidths {
            sidebar: Some(SIDEBAR_MAX),
            list: Some(LIST_MAX),
        };
        assert_eq!(
            pane_widths.widths(1920.0),
            Widths {
                sidebar: SIDEBAR_MAX,
                list: LIST_MAX
            }
        );
        // 1280: 220 + 420 Spiel, 220 zu viel → je ein gutes Drittel.
        let widths = pane_widths.widths(1280.0);
        assert_eq!(widths.sidebar + widths.list + READING_MIN, 1280.0);
        assert!(widths.sidebar > SIDEBAR_MIN && widths.list > LIST_MIN);
        assert!(widths.list - LIST_MIN > widths.sidebar - SIDEBAR_MIN);
        // Ganz schmal: beide beim Mindestmaß, nichts darunter.
        assert_eq!(
            pane_widths.widths(700.0),
            Widths {
                sidebar: SIDEBAR_MIN,
                list: LIST_MIN
            }
        );
        // Wieder breit: der Wunsch steht noch.
        assert_eq!(pane_widths.widths(1920.0).list, LIST_MAX);
    }

    #[test]
    fn double_click_restores_the_default() {
        let mut pane_widths = PaneWidths {
            sidebar: Some(300.0),
            list: Some(500.0),
        };
        pane_widths.reset(Edge::List);
        assert_eq!(pane_widths.list, None);
        assert_eq!(pane_widths.sidebar, Some(300.0));
        pane_widths.reset(Edge::Sidebar);
        assert_eq!(pane_widths, PaneWidths::default());
    }
}
