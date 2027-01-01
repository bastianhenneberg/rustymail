//! Dragging tasks and lists.
//!
//! - **A task in its list:** dropped on the row of another one it takes that
//!   place. Only where the list is ordered by hand.
//! - **A task to another list** of the same space, whatever the order: it goes
//!   to the end there.
//! - **A list** among those of its space.
//!
//! The Wabe finds the key for the new place (`spaces_2`); an older one cannot,
//! so nothing is draggable there. A task moves at once and comes back if the
//! Wabe refuses ([`mail_tasks::TaskBoard::refuse`]).

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_tasks::{Purpose, Request, TaskChange, TaskList, TaskOrder, TaskView};

use crate::Symbol;
use crate::drag::DragImage;
use crate::tasks_view::TasksView;

/// A task under way.
#[derive(Clone, Debug)]
struct DraggedTask {
    id: String,
    title: SharedString,
    purpose: Purpose,
    list_id: String,
    /// Its row, to show on which side of another one it would land.
    row: usize,
}

/// A list under way.
#[derive(Clone, Debug)]
struct DraggedList {
    id: String,
    name: SharedString,
    purpose: Purpose,
    /// Its place among the lists of its space.
    row: usize,
}

/// A line where the row would land: below this one if it comes from above.
fn landing(style: StyleRefinement, from: usize, here: usize, color: Hsla) -> StyleRefinement {
    if from < here {
        style.border_b_2().border_color(color)
    } else {
        style.border_t_2().border_color(color)
    }
}

/// Whether `list` takes what is dragged: a task of another list or another
/// list, both only from the same space.
fn takes(list: &TaskList, dragged: &dyn std::any::Any) -> bool {
    if let Some(task) = dragged.downcast_ref::<DraggedTask>() {
        task.purpose == list.purpose && task.list_id != list.id
    } else if let Some(other) = dragged.downcast_ref::<DraggedList>() {
        other.purpose == list.purpose && other.id != list.id
    } else {
        false
    }
}

impl TasksView {
    /// Makes the row of an open task draggable, and a place to drop another
    /// one on.
    pub(crate) fn draggable_task(
        &self,
        row: Stateful<Div>,
        index: usize,
        task: &TaskView,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !self.capabilities().spaces || task.done {
            return row;
        }
        let Some(list) = self.board.selected_list() else {
            return row;
        };
        let dragged = DraggedTask {
            id: task.id.clone(),
            title: task.title.clone().into(),
            purpose: list.purpose,
            list_id: list.id.clone(),
            row: index,
        };
        let line = cx.theme().primary;
        let (here, on) = (task.id.clone(), task.id.clone());
        row.when(!task.read_only, |row| {
            row.on_drag(dragged, |dragged, handle, _, cx| {
                cx.new(|_| DragImage::new(dragged.title.clone(), Symbol::ListTodo, handle))
            })
        })
        .when(self.board.order() == TaskOrder::Manual, |row| {
            row.can_drop(move |dragged, _, _| {
                dragged
                    .downcast_ref::<DraggedTask>()
                    .is_some_and(|dragged| dragged.id != here)
            })
            .drag_over::<DraggedTask>(move |style, dragged, _, _| {
                landing(style, dragged.row, index, line)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
                if let Some(neighbour) = this.board.neighbour(&dragged.id, &on) {
                    this.change(&dragged.id, TaskChange::Reorder(neighbour), cx);
                }
            }))
        })
    }

    /// Makes the row of a list draggable, and a place to drop a task or
    /// another list on. `index` is its place among those of its space.
    pub(crate) fn draggable_list(
        &self,
        row: Stateful<Div>,
        index: usize,
        list: &TaskList,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !self.capabilities().spaces {
            return row;
        }
        let theme = cx.theme();
        let (glow, margin, line) = (
            theme.primary.opacity(0.18),
            theme.list_active_border,
            theme.primary,
        );
        let dragged = DraggedList {
            id: list.id.clone(),
            name: list.name.clone().into(),
            purpose: list.purpose,
            row: index,
        };
        let (here, to, on, purpose) =
            (list.clone(), list.id.clone(), list.id.clone(), list.purpose);
        row.on_drag(dragged, |dragged, handle, _, cx| {
            cx.new(|_| DragImage::new(dragged.name.clone(), Symbol::List, handle))
        })
        .can_drop(move |dragged, _, _| takes(&here, dragged))
        .drag_over::<DraggedTask>(move |style, _, _, _| {
            style.bg(glow).border_1().border_color(margin)
        })
        .drag_over::<DraggedList>(move |style, dragged, _, _| {
            landing(style, dragged.row, index, line)
        })
        .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
            this.change(&dragged.id, TaskChange::ToList(to.clone()), cx);
        }))
        .on_drop(cx.listener(move |this, dragged: &DraggedList, _, cx| {
            if let Some(neighbour) = this.board.list_neighbour(&dragged.id, &on) {
                this.worker.send(Request::ReorderList {
                    purpose,
                    list_id: dragged.id.clone(),
                    neighbour,
                });
            }
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn list(id: &str, purpose: Purpose) -> TaskList {
        TaskList {
            id: id.into(),
            name: id.into(),
            purpose,
            is_base: false,
            open: 0,
        }
    }

    #[test]
    fn a_list_takes_only_what_comes_from_its_space_and_is_not_there_yet() {
        let task = DraggedTask {
            id: "t".into(),
            title: "t".into(),
            purpose: Purpose::Private,
            list_id: "p1".into(),
            row: 0,
        };
        let other = DraggedList {
            id: "p1".into(),
            name: "p1".into(),
            purpose: Purpose::Private,
            row: 0,
        };
        for (id, purpose, expected) in [
            ("p2", Purpose::Private, true),
            ("p1", Purpose::Private, false),
            ("b1", Purpose::Business, false),
        ] {
            assert_eq!(takes(&list(id, purpose), &task), expected, "task on {id}");
            assert_eq!(takes(&list(id, purpose), &other), expected, "list on {id}");
        }
        assert!(!takes(&list("p2", Purpose::Private), &"a mail"));
    }
}
