//! What the task view shows, as pure state: lists, the tasks of the open one,
//! and the changes that are still under way. No input, no output, no clock.
//!
//! A click shows at once and is sent at the same time. Until the Wabe has
//! answered, the task as it was stands beside it: if the Wabe refuses, that
//! one comes back, with the reason at its row.

use std::collections::HashMap;

use wabe_core::records::{ListView, Sort, TaskPage, TaskView};

use crate::session::{TaskChange, TaskOrder};
use crate::{AreaFilter, Purpose, TaskState};

/// A list in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskList {
    pub id: String,
    pub name: String,
    pub purpose: Purpose,
    /// The one list every space has; further ones are like folders.
    pub is_base: bool,
    /// How many open tasks it has.
    pub open: usize,
}

/// One space of the Wabe, or why it shows nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceState {
    Ready {
        lists: Vec<TaskList>,
        /// `None`: this Wabe knows no urgency.
        urgency: Option<bool>,
    },
    /// This Wabe has no such space yet.
    Missing,
    Unavailable(TaskState),
}

impl SpaceState {
    /// `lists` in the order of the Wabe: the first one is the base list.
    pub fn ready(
        purpose: Purpose,
        lists: Vec<ListView>,
        open: &HashMap<String, usize>,
        urgency: Option<bool>,
    ) -> Self {
        let lists = lists
            .into_iter()
            .enumerate()
            .map(|(position, list)| TaskList {
                open: open.get(&list.id).copied().unwrap_or_default(),
                id: list.id,
                name: list.name,
                purpose,
                is_base: position == 0,
            })
            .collect();
        Self::Ready { lists, urgency }
    }

    fn lists(&self) -> &[TaskList] {
        match self {
            Self::Ready { lists, .. } => lists,
            _ => &[],
        }
    }
}

/// A change that was sent and not answered yet.
#[derive(Clone, Debug)]
struct Pending {
    number: u64,
    before: TaskView,
}

#[derive(Debug)]
pub struct TaskBoard {
    private: SpaceState,
    business: SpaceState,
    pub filter: AreaFilter,
    selected_list: Option<String>,
    selected_task: Option<String>,
    open: Vec<TaskView>,
    finished: Vec<TaskView>,
    sort: Sort,
    pending: HashMap<String, Vec<Pending>>,
    refused: HashMap<String, TaskState>,
    next_number: u64,
}

impl TaskBoard {
    pub fn new(private: SpaceState, business: SpaceState) -> Self {
        let mut board = Self {
            private,
            business,
            filter: AreaFilter::All,
            selected_list: None,
            selected_task: None,
            open: Vec::new(),
            finished: Vec::new(),
            sort: Sort::Manual,
            pending: HashMap::new(),
            refused: HashMap::new(),
            next_number: 1,
        };
        board.settle_selection();
        board
    }

    pub fn space(&self, purpose: Purpose) -> &SpaceState {
        match purpose {
            Purpose::Private => &self.private,
            Purpose::Business => &self.business,
        }
    }

    /// The space a new task goes to: the one of the open list, otherwise the
    /// one shown. `None` if that space takes none, because it is not there.
    pub fn space_for_new_tasks(&self) -> Option<Purpose> {
        let purpose = match (self.selected_list(), self.filter) {
            (Some(list), _) => list.purpose,
            (None, AreaFilter::Business) => Purpose::Business,
            (None, _) => Purpose::Private,
        };
        matches!(self.space(purpose), SpaceState::Ready { .. }).then_some(purpose)
    }

    /// New lists of a space. The open list stays open if it is still there.
    pub fn set_space(&mut self, purpose: Purpose, state: SpaceState) {
        match purpose {
            Purpose::Private => self.private = state,
            Purpose::Business => self.business = state,
        }
        self.settle_selection();
    }

    pub fn set_filter(&mut self, filter: AreaFilter) {
        self.filter = filter;
        self.settle_selection();
    }

    /// The lists the filter shows, private ones first.
    pub fn visible_lists(&self) -> impl Iterator<Item = &TaskList> {
        [&self.private, &self.business]
            .into_iter()
            .flat_map(SpaceState::lists)
            .filter(|list| self.filter.shows(list.purpose))
    }

    pub fn selected_list(&self) -> Option<&TaskList> {
        let id = self.selected_list.as_deref()?;
        self.visible_lists().find(|list| list.id == id)
    }

    /// Opens a list. Its tasks come with [`TaskBoard::set_tasks`]; until then
    /// it shows none, never those of the list before.
    pub fn select_list(&mut self, id: &str) {
        if self.selected_list.as_deref() != Some(id) {
            self.selected_list = Some(id.to_owned());
            self.clear_tasks();
        }
    }

    /// A list the filter no longer shows, or that is gone, does not stay open.
    fn settle_selection(&mut self) {
        if self.selected_list().is_none() {
            let first = self.visible_lists().next().map(|list| list.id.clone());
            self.selected_list = first;
            self.clear_tasks();
        }
    }

    fn clear_tasks(&mut self) {
        self.open.clear();
        self.finished.clear();
        self.pending.clear();
        self.refused.clear();
        self.selected_task = None;
    }

    /// The tasks of `list_id`, open and finished. An answer for a list that is
    /// no longer open is dropped. A task with a change under way keeps how it
    /// looks here: the answer may be older than the click.
    pub fn set_tasks(&mut self, list_id: &str, open: TaskPage, finished: TaskPage) {
        if self.selected_list.as_deref() != Some(list_id) {
            return;
        }
        let shown: Vec<TaskView> = self
            .tasks()
            .filter(|task| self.pending.contains_key(&task.id))
            .cloned()
            .collect();
        self.sort = open.sort;
        self.open = open.tasks;
        self.finished = finished.tasks;
        for task in shown {
            self.replace(task);
        }
        let there: Vec<String> = self.tasks().map(|task| task.id.clone()).collect();
        self.refused.retain(|id, _| there.contains(id));
        if self
            .selected_task
            .as_ref()
            .is_some_and(|id| !there.contains(id))
        {
            self.selected_task = None;
        }
    }

    pub fn open_tasks(&self) -> &[TaskView] {
        &self.open
    }

    /// Done and cancelled ones.
    pub fn finished_tasks(&self) -> &[TaskView] {
        &self.finished
    }

    fn tasks(&self) -> impl Iterator<Item = &TaskView> {
        self.open.iter().chain(&self.finished)
    }

    /// How the page really is ordered, as the Wabe says.
    pub fn order(&self) -> TaskOrder {
        match self.sort {
            Sort::Urgency => TaskOrder::Urgency,
            Sort::Manual => TaskOrder::Manual,
        }
    }

    pub fn select_task(&mut self, id: Option<String>) {
        self.selected_task = id;
    }

    pub fn selected_task(&self) -> Option<&TaskView> {
        let id = self.selected_task.as_deref()?;
        self.tasks().find(|task| task.id == id)
    }

    /// Why the last change of this task did not go through.
    pub fn refusal(&self, task_id: &str) -> Option<&TaskState> {
        self.refused.get(task_id)
    }

    /// Shows `change` at once. The number goes with the request and comes back
    /// with its answer. `None`: there is no such task, or it is read-only.
    pub fn begin(&mut self, task_id: &str, change: &TaskChange) -> Option<u64> {
        let before = self.tasks().find(|task| task.id == task_id)?.clone();
        if before.read_only {
            return None;
        }
        let mut after = before.clone();
        apply(&mut after, change);
        let number = self.next_number;
        self.next_number += 1;
        self.refused.remove(task_id);
        self.pending
            .entry(task_id.to_owned())
            .or_default()
            .push(Pending { number, before });
        self.replace(after);
        Some(number)
    }

    /// The Wabe took it: `task` is how it stands there now. While a later
    /// change of the same task is under way, that one stays to be seen.
    pub fn confirm(&mut self, number: u64, task: TaskView) {
        let Some(changes) = self.pending.get_mut(&task.id) else {
            return;
        };
        let Some(position) = changes.iter().position(|change| change.number == number) else {
            return;
        };
        changes.remove(position);
        if let Some(later) = changes.get_mut(position) {
            // If the later one fails, this is what it goes back to.
            later.before = task;
        } else if changes.is_empty() {
            self.pending.remove(&task.id);
            self.replace(task);
        }
    }

    /// The Wabe refused it: the task goes back to how it was before.
    pub fn refuse(&mut self, number: u64, task_id: &str, why: TaskState) {
        let Some(changes) = self.pending.get_mut(task_id) else {
            return;
        };
        let Some(position) = changes.iter().position(|change| change.number == number) else {
            return;
        };
        let failed = changes.remove(position);
        if let Some(later) = changes.get_mut(position) {
            later.before = failed.before;
        } else {
            if changes.is_empty() {
                self.pending.remove(task_id);
            }
            self.replace(failed.before);
        }
        self.refused.insert(task_id.to_owned(), why);
    }

    /// Whether anything waits for an answer.
    pub fn is_waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Puts `task` in the place of the one with its id. If it changed between
    /// open and finished, it goes to the top there; where it belongs by
    /// urgency or by hand, the next reading says.
    fn replace(&mut self, task: TaskView) {
        let (here, there) = if task.done {
            (&mut self.finished, &mut self.open)
        } else {
            (&mut self.open, &mut self.finished)
        };
        if let Some(place) = here.iter_mut().find(|known| known.id == task.id) {
            *place = task;
        } else if let Some(position) = there.iter().position(|known| known.id == task.id) {
            there.remove(position);
            here.insert(0, task);
        }
    }
}

/// What the Wabe makes of a change, as far as it is certain here. The urgency
/// is reckoned there alone and comes with the answer.
fn apply(task: &mut TaskView, change: &TaskChange) {
    match change {
        TaskChange::Done(done) => {
            task.done = *done;
            task.status = if *done { "done" } else { "open" }.into();
        }
        TaskChange::Status(status) => {
            task.done = matches!(status.as_str(), "done" | "cancelled");
            task.status.clone_from(status);
        }
        TaskChange::Title(title) => task.title.clone_from(title),
        TaskChange::Notes(notes) => task.notes.clone_from(notes),
        TaskChange::Due(due) => task.due.clone_from(due),
        TaskChange::Priority(priority) => task.priority.clone_from(priority),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: &str) -> ListView {
        ListView {
            id: id.into(),
            name: id.to_uppercase(),
            sort_key: String::new(),
            trashed: false,
        }
    }

    fn space(purpose: Purpose, ids: &[&str]) -> SpaceState {
        let lists = ids.iter().map(|id| list(id)).collect();
        SpaceState::ready(purpose, lists, &HashMap::new(), Some(true))
    }

    fn task(id: &str) -> TaskView {
        TaskView {
            id: id.into(),
            title: id.into(),
            status: "open".into(),
            ..TaskView::default()
        }
    }

    fn page(tasks: Vec<TaskView>) -> TaskPage {
        TaskPage {
            tasks,
            next: None,
            sort: Sort::Urgency,
        }
    }

    /// Private: p1, p2; business: b1. Open is p1 with the tasks a and b.
    fn board() -> TaskBoard {
        let mut board = TaskBoard::new(
            space(Purpose::Private, &["p1", "p2"]),
            space(Purpose::Business, &["b1"]),
        );
        board.set_tasks("p1", page(vec![task("a"), task("b")]), page(vec![]));
        board
    }

    fn lists(board: &TaskBoard) -> Vec<&str> {
        board.visible_lists().map(|list| list.id.as_str()).collect()
    }

    fn ids(tasks: &[TaskView]) -> Vec<&str> {
        tasks.iter().map(|task| task.id.as_str()).collect()
    }

    fn why() -> TaskState {
        TaskState::NotAnswering
    }

    #[test]
    fn a_space_that_is_not_there_takes_no_new_task() {
        let mut board = TaskBoard::new(space(Purpose::Private, &[]), SpaceState::Missing);
        assert_eq!(board.space_for_new_tasks(), Some(Purpose::Private));
        board.set_filter(AreaFilter::Business);
        assert_eq!(board.space_for_new_tasks(), None);
        board.set_space(Purpose::Business, space(Purpose::Business, &["b"]));
        assert_eq!(board.space_for_new_tasks(), Some(Purpose::Business));
    }

    #[test]
    fn the_filter_decides_which_lists_are_there() {
        let mut board = board();
        assert_eq!(lists(&board), ["p1", "p2", "b1"]);
        board.set_filter(AreaFilter::Private);
        assert_eq!(lists(&board), ["p1", "p2"]);
        board.set_filter(AreaFilter::Business);
        assert_eq!(lists(&board), ["b1"]);
    }

    #[test]
    fn the_first_list_of_each_space_is_its_base_list() {
        let board = board();
        let base: Vec<&str> = board
            .visible_lists()
            .filter(|list| list.is_base)
            .map(|list| list.id.as_str())
            .collect();
        assert_eq!(base, ["p1", "b1"]);
    }

    #[test]
    fn a_list_the_filter_hides_does_not_stay_open() {
        let mut board = board();
        board.set_filter(AreaFilter::Business);
        assert_eq!(board.selected_list().unwrap().id, "b1");
        assert!(board.open_tasks().is_empty(), "never those of p1");
    }

    #[test]
    fn new_lists_keep_the_open_one_open() {
        let mut board = board();
        board.set_space(Purpose::Private, space(Purpose::Private, &["p0", "p1"]));
        assert_eq!(board.selected_list().unwrap().id, "p1");
        assert_eq!(ids(board.open_tasks()), ["a", "b"]);
        board.set_space(Purpose::Private, space(Purpose::Private, &["p0"]));
        assert_eq!(board.selected_list().unwrap().id, "p0");
    }

    #[test]
    fn one_space_out_of_order_leaves_the_other() {
        let mut board = board();
        board.set_space(
            Purpose::Business,
            SpaceState::Unavailable(TaskState::Damaged),
        );
        assert_eq!(lists(&board), ["p1", "p2"]);
        assert_eq!(ids(board.open_tasks()), ["a", "b"]);
    }

    #[test]
    fn a_late_answer_for_another_list_is_dropped() {
        let mut board = board();
        board.select_list("p2");
        board.set_tasks("p1", page(vec![task("a")]), page(vec![]));
        assert!(board.open_tasks().is_empty());
    }

    #[test]
    fn a_tick_shows_at_once_and_a_refusal_takes_it_back() {
        let mut board = board();
        let number = board.begin("a", &TaskChange::Done(true)).unwrap();
        assert_eq!(ids(board.open_tasks()), ["b"]);
        assert_eq!(ids(board.finished_tasks()), ["a"]);
        board.refuse(number, "a", why());
        assert_eq!(ids(board.finished_tasks()), [""; 0]);
        assert!(!board.open_tasks().iter().any(|task| task.done));
        assert_eq!(board.refusal("a"), Some(&why()));
        assert!(!board.is_waiting());
    }

    #[test]
    fn cancelled_stands_with_the_finished_ones() {
        let mut board = board();
        board
            .begin("a", &TaskChange::Status("cancelled".into()))
            .unwrap();
        assert_eq!(ids(board.finished_tasks()), ["a"]);
        assert_eq!(board.finished_tasks()[0].status, "cancelled");
    }

    #[test]
    fn an_old_reading_does_not_undo_a_click() {
        let mut board = board();
        let number = board.begin("a", &TaskChange::Title("Neu".into())).unwrap();
        board.set_tasks("p1", page(vec![task("a"), task("b")]), page(vec![]));
        assert_eq!(board.open_tasks()[0].title, "Neu");
        let mut answered = task("a");
        answered.title = "Neu".into();
        board.confirm(number, answered);
        assert!(!board.is_waiting());
        board.set_tasks("p1", page(vec![task("a")]), page(vec![]));
        assert_eq!(board.open_tasks()[0].title, "a", "now the Wabe says it");
    }

    #[test]
    fn of_two_changes_the_first_may_fail_alone() {
        let mut board = board();
        let first = board.begin("a", &TaskChange::Title("Eins".into())).unwrap();
        let second = board.begin("a", &TaskChange::Title("Zwei".into())).unwrap();
        board.refuse(first, "a", why());
        assert_eq!(board.open_tasks()[0].title, "Zwei");
        board.refuse(second, "a", why());
        assert_eq!(board.open_tasks()[0].title, "a", "back to the very start");
    }

    #[test]
    fn a_second_change_that_fails_goes_back_to_the_first() {
        let mut board = board();
        let first = board.begin("a", &TaskChange::Title("Eins".into())).unwrap();
        let second = board.begin("a", &TaskChange::Title("Zwei".into())).unwrap();
        let mut answered = task("a");
        answered.title = "Eins".into();
        board.confirm(first, answered);
        assert_eq!(board.open_tasks()[0].title, "Zwei");
        board.refuse(second, "a", why());
        assert_eq!(board.open_tasks()[0].title, "Eins");
    }

    #[test]
    fn what_a_newer_wabe_wrote_is_not_changed() {
        let mut board = board();
        let mut newer = task("n");
        newer.read_only = true;
        board.set_tasks("p1", page(vec![newer]), page(vec![]));
        assert_eq!(board.begin("n", &TaskChange::Done(true)), None);
        assert_eq!(ids(board.open_tasks()), ["n"]);
    }

    #[test]
    fn the_order_is_the_one_of_the_page() {
        let mut board = board();
        assert_eq!(board.order(), TaskOrder::Urgency);
        let mut by_hand = page(vec![task("a")]);
        by_hand.sort = Sort::Manual;
        board.set_tasks("p1", by_hand, page(vec![]));
        assert_eq!(board.order(), TaskOrder::Manual);
    }

    #[test]
    fn a_task_that_is_gone_is_no_longer_selected() {
        let mut board = board();
        board.select_task(Some("a".into()));
        assert_eq!(board.selected_task().unwrap().id, "a");
        board.set_tasks("p1", page(vec![task("b")]), page(vec![]));
        assert!(board.selected_task().is_none());
    }
}
