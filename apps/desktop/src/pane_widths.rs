//! The widths of the folder sidebar and the mail list (#11748): dragged with
//! the mouse at the divider, a double click restores the default. The
//! reading view takes the rest.
//!
//! Like the appearance, this belongs to the device, not to the account and
//! not to the core: a small file next to the database, no migration. One
//! edge and its width in points per line (`leiste 260`). If a line is
//! missing, the default applies there.
//!
//! What is saved is the wish, not what fits right now: if the window gets
//! narrower, both columns move closer (`PaneWidths::widths`), and when it
//! gets wide again, they stand as before.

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
/// Dragging never makes the reading view narrower than this. Only a window
/// in which even the narrowest columns leave no room for it gives it less.
pub(crate) const READING_MIN: f32 = 400.0;

/// Without a dragged width the list grows with the window, as before #11748:
/// on a wide screen longer subjects fit, on a narrow one enough room is left
/// for reading.
const LIST_SHARE: f32 = 0.26;
const LIST_DEFAULT_MIN: f32 = 340.0;
const LIST_DEFAULT_MAX: f32 = 540.0;

/// Which divider is being dragged — also the payload of the drag, by which
/// GPUI tells the two apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    /// Right of the folder sidebar.
    Sidebar,
    /// Right of the mail list (also of the search hits).
    List,
}

/// The wanted widths. `None` is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaneWidths {
    pub(crate) sidebar: Option<f32>,
    pub(crate) list: Option<f32>,
}

/// What is actually drawn in a window of a given width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Widths {
    pub(crate) sidebar: f32,
    pub(crate) list: f32,
}

impl PaneWidths {
    /// The widths for a window of `window` points.
    ///
    /// If the reading view is left less than `READING_MIN`, both columns give
    /// up a proportional share of what they have above their minimum — until
    /// both are at their minimum. Nothing is cut off: the columns always fit,
    /// only the reading view gets narrower then.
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
        // Whole points: a divider on a half point gets blurry.
        Widths {
            sidebar: sidebar.round(),
            list: list.round(),
        }
    }

    /// While `edge` is dragged, the pointer is at `x` (from the left edge of
    /// the sidebar). The new width stays within its bounds and leaves the
    /// reading view `READING_MIN`, as far as the window allows; the other
    /// column stays as it is.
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

    /// The double click on the divider.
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

/// No file (first start) or something unreadable means: the default. A line
/// someone broke by hand only costs its edge.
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

/// Writes through a temporary file: if writing breaks off, the old widths
/// remain instead of half of them.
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
    let temporary = target.with_extension("neu"); // i18n: keep — a stored name
    std::fs::write(&temporary, content)?;
    std::fs::rename(temporary, target)
}

/// What hangs on the pointer while dragging: nothing. The column itself
/// follows it.
pub(crate) struct DragImage;

impl Render for DragImage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

/// A view with a sidebar and a list, both with a divider.
pub(crate) trait Paned: Sized + 'static {
    /// The widths, and whether a divider is being dragged right now.
    fn panes(&mut self) -> (&mut PaneWidths, &mut bool);
    /// The dragging is over: save.
    fn save_pane_widths(&mut self, cx: &mut Context<Self>);
}

/// The divider at the right edge of a column. The column must carry it as
/// its last child and has no right border of its own: the hairline of
/// the divider is its border.
///
/// Drawn by gpui-kit (column cursor, hairline, when grabbed the pill in
/// the colors of the scheme); what dragging changes is handled by the
/// view itself (`follow_drag`).
pub(crate) fn divider<V: Paned>(edge: Edge, cx: &mut Context<V>) -> impl IntoElement + use<V> {
    let id = match edge {
        Edge::Sidebar => "trennlinie-leiste",
        Edge::List => "trennlinie-liste",
    };
    resize_handle::<Edge, DragImage>(id, Axis::Horizontal)
        .inside(HandleEdge::Trailing)
        .on_drag(edge, |_, _, _, cx| cx.new(|_| DragImage))
        .on_double_click(cx.listener(move |this: &mut V, _, _, cx| {
            this.panes().0.reset(edge);
            this.save_pane_widths(cx);
        }))
}

/// For the element that holds the columns, the sidebar at its left edge:
/// follows the pointer while a divider is dragged, and saves the widths on
/// release — even if the pointer is no longer over any column by then.
pub(crate) fn follow_drag<V: Paned>(columns: Div, drags: bool, cx: &mut Context<V>) -> Div {
    let columns = columns.on_drag_move(cx.listener(
        |this: &mut V, event: &DragMoveEvent<Edge>, _window, cx| {
            let edge = *event.drag(cx);
            let x = f32::from(event.event.position.x - event.bounds.left());
            let (pane_widths, drags) = this.panes();
            let before = *pane_widths;
            pane_widths.drag(edge, x, f32::from(event.bounds.size.width));
            *drags = true;
            if *pane_widths != before {
                cx.notify();
            }
        },
    ));
    if !drags {
        return columns;
    }
    let view = cx.entity().downgrade();
    columns.cursor_col_resize().child(
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        let _ = view.update(cx, |this, cx| this.save_pane_widths(cx));
                    }
                });
            },
        )
        .absolute(),
    )
}

impl Mailbox {
    /// The widths in the window, as `render` last measured it.
    pub(crate) fn widths(&self) -> Widths {
        self.pane_widths.widths(self.window_width)
    }
}

impl Paned for Mailbox {
    fn panes(&mut self) -> (&mut PaneWidths, &mut bool) {
        (&mut self.pane_widths, &mut self.drags)
    }

    fn save_pane_widths(&mut self, cx: &mut Context<Self>) {
        self.drags = false;
        if let Err(error) = save_to(&self.pane_widths, &file(&data_dir())) {
            tracing::warn!(%error, "pane widths not saved");
            self.hint = Some(mail_texts::pane_widths_not_saved(error));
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

    // `gpui_kit::*` brings along a macro `test` (see main.rs).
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
        // The list as before: 26 % of the window, between 340 and 540.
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
            save_to(&pane_widths, &target).expect("saved");
            assert_eq!(read_from(&target), pane_widths);
        }
        assert!(
            !target.with_extension("neu").exists(),
            "temporary file was left behind"
        );
    }

    #[test]
    fn broken_lines_only_cost_their_edge() {
        let target = folder("kaputt").join("bereiche");
        std::fs::create_dir_all(target.parent().expect("folder")).expect("folder");
        std::fs::write(
            &target,
            "leiste breit\nliste 420\nliste\nfoo 3\nleiste NaN\n",
        )
        .expect("written");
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

        // The list measures from the sidebar.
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
        // 1280: sidebar 232, list at most 1280 - 400 - 232 = 648.
        pane_widths.drag(Edge::List, 1200.0, 1280.0);
        assert_eq!(pane_widths.list, Some(648.0));
        let widths = pane_widths.widths(1280.0);
        assert_eq!(1280.0 - widths.sidebar - widths.list, READING_MIN);
        // And the sidebar must not push the list aside then.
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
        // 1280: 220 + 420 of play, 220 too much → a good third from each.
        let widths = pane_widths.widths(1280.0);
        assert_eq!(widths.sidebar + widths.list + READING_MIN, 1280.0);
        assert!(widths.sidebar > SIDEBAR_MIN && widths.list > LIST_MIN);
        assert!(widths.list - LIST_MIN > widths.sidebar - SIDEBAR_MIN);
        // Very narrow: both at their minimum, nothing below.
        assert_eq!(
            pane_widths.widths(700.0),
            Widths {
                sidebar: SIDEBAR_MIN,
                list: LIST_MIN
            }
        );
        // Wide again: the wish still stands.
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
