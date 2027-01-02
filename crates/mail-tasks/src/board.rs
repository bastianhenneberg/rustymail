//! What the task view shows, as pure state: lists, the tasks of the open one,
//! and the changes that are still under way. No input, no output, no clock.
//!
//! A click shows at once and is sent at the same time. Until the Wabe has
//! answered, the task as it was stands beside it: if the Wabe refuses, that
//! one comes back, with the reason at its row.

use std::collections::HashMap;

use wabe_core::records::{ListView, Sort, TaskPage, TaskView};

use crate::session::{Neighbour, TaskChange, TaskOrder};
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
    /// `lists` in the order of the Wabe. It marks the base list; up to 0.14.0
    /// it does not, and the first one is it.
    pub fn ready(
        purpose: Purpose,
        lists: Vec<ListView>,
        open: &HashMap<String, usize>,
        urgency: Option<bool>,
    ) -> Self {
        let marked = lists.iter().any(|list| list.base);
        let lists = lists
            .into_iter()
            .enumerate()
            .map(|(position, list)| TaskList {
                open: open.get(&list.id).copied().unwrap_or_default(),
                id: list.id,
                name: list.name,
                purpose,
                is_base: if marked { list.base } else { position == 0 },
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
    /// For one that was dragged.
    dragged: Option<Dragged>,
}

/// Where a dragged task went and came from.
#[derive(Clone, Debug)]
struct Dragged {
    /// [`TaskChange::Reorder`] or [`TaskChange::ToList`].
    to: TaskChange,
    /// The task it stood behind. `None`: it was the first.
    behind: Option<String>,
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
        // The same for the places of dragged tasks, in the order they were
        // dragged.
        let mut dragged: Vec<(u64, String, TaskChange)> = self
            .pending
            .iter()
            .flat_map(|(id, changes)| {
                changes.iter().filter_map(|change| {
                    let to = change.dragged.as_ref()?.to.clone();
                    Some((change.number, id.clone(), to))
                })
            })
            .collect();
        dragged.sort_by_key(|(number, ..)| *number);
        for (_, id, to) in dragged {
            self.drag(&id, &to);
        }
        let there: Vec<String> = self.tasks().map(|task| task.id.clone()).collect();
        // The Wabe just answered: that it did not is no longer true.
        self.refused
            .retain(|id, why| there.contains(id) && !why.is_of_the_connection());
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

    /// Why the last change of this task did not go through. That the Wabe was
    /// away is said only until it answers again.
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
        let dragged = match change {
            TaskChange::Reorder(_) | TaskChange::ToList(_) => {
                // Finished ones are not ordered by anyone.
                let place = self.open.iter().position(|task| task.id == task_id)?;
                Some(Dragged {
                    to: change.clone(),
                    behind: place
                        .checked_sub(1)
                        .map(|above| self.open[above].id.clone()),
                })
            }
            _ => None,
        };
        let mut after = before.clone();
        apply(&mut after, change);
        let number = self.next_number;
        self.next_number += 1;
        self.refused.remove(task_id);
        self.pending
            .entry(task_id.to_owned())
            .or_default()
            .push(Pending {
                number,
                before,
                dragged,
            });
        self.replace(after);
        self.drag(task_id, change);
        Some(number)
    }

    /// The neighbour a task gets that is dropped on the row of another one: it
    /// takes that place, and the other one makes room towards where it came
    /// from. `None`: nothing would change, or one of them is not here.
    pub fn neighbour(&self, task_id: &str, dropped_on: &str) -> Option<Neighbour> {
        neighbour(self.open.iter().map(|task| &task.id), task_id, dropped_on)
    }

    /// The same for a list among those of its space.
    pub fn list_neighbour(&self, list_id: &str, dropped_on: &str) -> Option<Neighbour> {
        [&self.private, &self.business]
            .into_iter()
            .find_map(|space| {
                neighbour(
                    space.lists().iter().map(|list| &list.id),
                    list_id,
                    dropped_on,
                )
            })
    }

    /// Moves the row of a dragged task; the other changes move none.
    fn drag(&mut self, task_id: &str, change: &TaskChange) {
        let Some(from) = self.open.iter().position(|task| task.id == task_id) else {
            return;
        };
        match change {
            TaskChange::ToList(list) if self.selected_list.as_ref() != Some(list) => {
                self.open.remove(from);
            }
            TaskChange::Reorder(neighbour) => {
                let task = self.open.remove(from);
                let place = |id: &String| self.open.iter().position(|task| task.id == *id);
                let to = match neighbour {
                    Neighbour::After(id) => place(id).map(|above| above + 1),
                    Neighbour::Before(id) => place(id),
                };
                self.open.insert(to.unwrap_or(from), task);
            }
            _ => {}
        }
    }

    /// Takes a drag back: the row returns behind the one it stood behind.
    fn put_back(&mut self, task: TaskView, behind: Option<&str>) {
        let task = match self.open.iter().position(|known| known.id == task.id) {
            // As it looks now: a change after the drag may be under way.
            Some(here) => self.open.remove(here),
            None => task,
        };
        let to = match behind {
            None => 0,
            Some(behind) => self
                .open
                .iter()
                .position(|known| known.id == behind)
                .map_or(self.open.len(), |above| above + 1),
        };
        self.open.insert(to, task);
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

    /// The Wabe refused it: the task goes back to how it was before, and to
    /// where it stood. `false`: it is not in sight any more, because another
    /// list is open, so nobody reads the reason at its row.
    pub fn refuse(&mut self, number: u64, task_id: &str, why: TaskState) -> bool {
        let Some(changes) = self.pending.get_mut(task_id) else {
            return false;
        };
        let Some(position) = changes.iter().position(|change| change.number == number) else {
            return false;
        };
        let failed = changes.remove(position);
        // A later drag stays; if that one fails, it goes back to this start.
        let back = failed.dragged.and_then(|dragged| {
            let later = changes[position..]
                .iter_mut()
                .find_map(|change| change.dragged.as_mut());
            match later {
                Some(later) => {
                    later.behind = dragged.behind;
                    None
                }
                None => Some((failed.before.clone(), dragged.behind)),
            }
        });
        if let Some(later) = changes.get_mut(position) {
            later.before = failed.before;
        } else {
            if changes.is_empty() {
                self.pending.remove(task_id);
            }
            self.replace(failed.before);
        }
        if let Some((task, behind)) = back {
            self.put_back(task, behind.as_deref());
        }
        self.refused.insert(task_id.to_owned(), why);
        true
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

fn neighbour<'a>(
    mut ids: impl Iterator<Item = &'a String>,
    dragged: &str,
    dropped_on: &str,
) -> Option<Neighbour> {
    let first = ids.find(|id| *id == dragged || *id == dropped_on)?;
    let second = ids.find(|id| *id == dragged || *id == dropped_on)?;
    Some(if first == dragged {
        Neighbour::After(second.clone())
    } else {
        Neighbour::Before(first.clone())
    })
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
        TaskChange::ToList(list) => task.list_id = Some(list.clone()),
        // Only the Wabe knows the key of a place.
        TaskChange::Reorder(_) => {}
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
            base: false,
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
    fn the_wabe_says_which_list_is_the_base_list() {
        let mut lists = vec![list("p1"), list("p2")];
        lists[1].base = true;
        let space = SpaceState::ready(Purpose::Private, lists, &HashMap::new(), None);
        let base: Vec<bool> = space.lists().iter().map(|list| list.is_base).collect();
        assert_eq!(base, [false, true], "also where someone dragged it down");
    }

    #[test]
    fn of_an_older_wabe_the_first_list_of_each_space_is_its_base_list() {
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
    fn a_wabe_that_answers_again_takes_its_silence_from_the_row() {
        for silence in [
            TaskState::NotRunning,
            TaskState::NotAnswering,
            TaskState::TooOld,
            TaskState::NotLoggedIn,
        ] {
            let mut board = by_hand();
            let drag = drop_on(&mut board, "a", "c");
            let tick = board.begin("b", &TaskChange::Done(true)).unwrap();
            board.refuse(drag, "a", silence.clone());
            board.refuse(tick, "b", silence.clone());
            assert_eq!(board.refusal("a"), Some(&silence));
            board.set_tasks("p1", four(), page(vec![]));
            assert_eq!(board.refusal("a"), None, "{silence:?}");
            assert_eq!(board.refusal("b"), None, "{silence:?}");
        }
    }

    #[test]
    fn what_the_wabe_said_of_a_change_stays_at_its_row() {
        for said in [
            TaskState::ReadOnly,
            TaskState::Internal("interner Fehler".into()),
            TaskState::Failed("Zu lang".into()),
        ] {
            let mut board = board();
            let number = board.begin("a", &TaskChange::Done(true)).unwrap();
            board.refuse(number, "a", said.clone());
            board.set_tasks("p1", page(vec![task("a")]), page(vec![]));
            assert_eq!(board.refusal("a"), Some(&said));
        }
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

    /// Open is p1 with the tasks a, b, c and d, ordered by hand.
    fn by_hand() -> TaskBoard {
        let mut board = board();
        board.set_tasks("p1", four(), page(vec![]));
        board
    }

    fn four() -> TaskPage {
        let mut four = page(["a", "b", "c", "d"].map(task).to_vec());
        four.sort = Sort::Manual;
        four
    }

    /// Drops `dragged` on the row of `on`, as the window does.
    fn drop_on(board: &mut TaskBoard, dragged: &str, on: &str) -> u64 {
        let neighbour = board.neighbour(dragged, on).unwrap();
        board
            .begin(dragged, &TaskChange::Reorder(neighbour))
            .unwrap()
    }

    #[test]
    fn a_dropped_task_takes_the_place_it_was_dropped_on() {
        for (dragged, on, expected) in [
            ("a", "c", ["b", "c", "a", "d"]),
            ("a", "d", ["b", "c", "d", "a"]),
            ("d", "a", ["d", "a", "b", "c"]),
            ("c", "b", ["a", "c", "b", "d"]),
        ] {
            let mut board = by_hand();
            drop_on(&mut board, dragged, on);
            assert_eq!(ids(board.open_tasks()), expected, "{dragged} on {on}");
        }
        assert_eq!(by_hand().neighbour("a", "a"), None);
        assert_eq!(by_hand().neighbour("a", "elsewhere"), None);
    }

    #[test]
    fn a_refused_drag_puts_the_task_back_where_it_was() {
        for (dragged, on) in [("a", "c"), ("d", "a"), ("b", "d")] {
            let mut board = by_hand();
            let number = drop_on(&mut board, dragged, on);
            assert!(board.refuse(number, dragged, why()));
            assert_eq!(ids(board.open_tasks()), ["a", "b", "c", "d"], "{dragged}");
            assert_eq!(board.refusal(dragged), Some(&why()));
            assert!(!board.is_waiting());
        }
    }

    #[test]
    fn an_old_reading_does_not_undo_a_drag() {
        let mut board = by_hand();
        let number = drop_on(&mut board, "a", "c");
        board.set_tasks("p1", four(), page(vec![]));
        assert_eq!(ids(board.open_tasks()), ["b", "c", "a", "d"]);
        board.confirm(number, task("a"));
        assert_eq!(ids(board.open_tasks()), ["b", "c", "a", "d"]);
        board.set_tasks("p1", four(), page(vec![]));
        assert_eq!(
            ids(board.open_tasks()),
            ["a", "b", "c", "d"],
            "now the Wabe says it"
        );
    }

    #[test]
    fn of_two_drags_that_fail_the_second_goes_back_to_the_very_start() {
        let mut board = by_hand();
        let first = drop_on(&mut board, "a", "b");
        let second = drop_on(&mut board, "a", "d");
        board.refuse(first, "a", why());
        assert_eq!(ids(board.open_tasks()), ["b", "c", "d", "a"]);
        board.refuse(second, "a", why());
        assert_eq!(ids(board.open_tasks()), ["a", "b", "c", "d"]);
    }

    #[test]
    fn a_drag_that_fails_leaves_a_title_typed_after_it() {
        let mut board = by_hand();
        let drag = drop_on(&mut board, "a", "c");
        board.begin("a", &TaskChange::Title("Neu".into())).unwrap();
        board.refuse(drag, "a", why());
        assert_eq!(ids(board.open_tasks()), ["a", "b", "c", "d"]);
        assert_eq!(board.open_tasks()[0].title, "Neu");
    }

    #[test]
    fn a_task_dragged_to_another_list_leaves_and_comes_back_if_refused() {
        let mut board = by_hand();
        let away = TaskChange::ToList("p2".into());
        let number = board.begin("b", &away).unwrap();
        assert_eq!(ids(board.open_tasks()), ["a", "c", "d"]);
        board.set_tasks("p1", four(), page(vec![]));
        assert_eq!(ids(board.open_tasks()), ["a", "c", "d"], "an old reading");
        board.refuse(number, "b", why());
        assert_eq!(ids(board.open_tasks()), ["a", "b", "c", "d"]);
        assert!(board.open_tasks()[1].list_id.is_none(), "as it was");
    }

    #[test]
    fn a_refusal_nobody_can_see_at_its_row_is_said() {
        let mut board = by_hand();
        let number = board.begin("b", &TaskChange::ToList("p2".into())).unwrap();
        board.select_list("p2");
        assert!(!board.refuse(number, "b", why()));
    }

    #[test]
    fn a_list_takes_its_place_among_those_of_its_space() {
        let board = board();
        assert_eq!(
            board.list_neighbour("p1", "p2"),
            Some(Neighbour::After("p2".into()))
        );
        assert_eq!(
            board.list_neighbour("p2", "p1"),
            Some(Neighbour::Before("p1".into()))
        );
        assert_eq!(board.list_neighbour("p1", "b1"), None, "the other space");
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
