//! The tasks: lists at the left, the tasks of one list in the middle, the
//! selected task at the right.
//!
//! What is shown stands in [`TaskBoard`]; what a click changes goes to the
//! [`TaskWorker`], which talks to the Wabe on a thread of its own. Nothing
//! here waits for it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{Datelike, Days, Local, NaiveDate};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, tooltip::Tooltip, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_tasks::{
    AreaFilter, Capabilities, Purpose, Request, SpaceState, TaskBoard, TaskChange, TaskList,
    TaskOrder, TaskState, TaskView, TaskWorker, Update, labels,
};

use crate::area_switch::area_switch;
use crate::pane_widths::{self, Edge, PaneWidths, Paned};
use crate::text_field::text_field;
use crate::wabe_install::{self, Outcome, SetUp};
use crate::{HEADER_HEIGHT, Symbol, color_scheme, data_dir, quiet, with_scrollbar};

/// Height of a row; all are the same.
const ROW_HEIGHT: f32 = 40.0;
/// A note is saved this long after the last key.
const NOTES_PAUSE: Duration = Duration::from_millis(1500);
/// What nobody can do for the person: the Wabe takes a login only from a
/// terminal.
const LOGIN: &str = "wabe login"; // i18n: keep — a command

/// What the window around it has to do.
pub(crate) enum TasksEvent {
    AreaChosen(AreaFilter),
    OpenSettings,
}

impl EventEmitter<TasksEvent> for TasksView {}

/// The way to the Wabe.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Connection {
    Connecting,
    Online(Capabilities),
    Offline(TaskState),
}

/// The small form in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ListForm {
    Closed,
    /// Private or business? Asked before the name, every time.
    WhichArea,
    New(Purpose),
    Rename(Purpose, String),
}

pub(crate) struct TasksView {
    pub(crate) worker: TaskWorker,
    pub(crate) board: TaskBoard,
    connection: Connection,
    /// Spaces of a newer Wabe, by their purpose: named, not guessed at.
    unknown_spaces: Vec<String>,
    set_up: SetUp,
    /// The lists ordered by hand; every other one is ordered by urgency.
    by_hand: BTreeSet<String>,
    /// The list and order the worker was last told.
    asked: Option<(String, TaskOrder)>,
    /// A list just made: it opens as soon as it is there.
    new_list: Option<String>,
    list_form: ListForm,
    list_name: Entity<InputState>,
    new_task: Entity<InputState>,
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
    due: Entity<InputState>,
    due_wrong: bool,
    /// The task as the fields at the right were filled from it. What differs
    /// from it, someone has typed.
    filled: Option<TaskView>,
    /// The breakdown is open, with the task it was read for.
    breakdown_open: bool,
    explained: Option<TaskView>,
    finished_open: bool,
    hint: Option<String>,
    scroll: UniformListScrollHandle,
    pane_widths: PaneWidths,
    drags: bool,
    window_width: f32,
    _notes_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// A row in the middle.
#[derive(Debug, PartialEq, Eq)]
enum Row<'a> {
    Task(&'a TaskView),
    NoneOpen,
    /// The finished ones, folded away or not.
    Finished(usize),
}

fn rows<'a>(open: &'a [TaskView], finished: &'a [TaskView], unfolded: bool) -> Vec<Row<'a>> {
    let mut rows: Vec<Row> = open.iter().map(Row::Task).collect();
    if rows.is_empty() {
        rows.push(Row::NoneOpen);
    }
    if !finished.is_empty() {
        rows.push(Row::Finished(finished.len()));
        if unfolded {
            rows.extend(finished.iter().map(Row::Task));
        }
    }
    rows
}

fn orders_file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("task_order")
}

fn widths_file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("task_panes")
}

/// One id per line. The Wabe keeps no order per list, so the device does.
fn read_orders(target: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(target)
        .unwrap_or_default()
        .lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

fn save_orders(by_hand: &BTreeSet<String>, target: &Path) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let content: String = by_hand.iter().map(|id| format!("{id}\n")).collect();
    std::fs::write(target, content)
}

/// How the Wabe writes a day.
const ISO: &str = "%Y-%m-%d";

/// The day someone typed: as a German writes it, with or without the year, or
/// as the Wabe does. Without a year it is the next such day.
fn read_day(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim();
    if let Ok(day) = NaiveDate::parse_from_str(text, ISO) {
        return Some(day);
    }
    let mut parts = text.trim_end_matches('.').split('.').map(str::trim);
    let day: u32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let year = match parts.next() {
        None => None,
        // "27" is 2027.
        Some(year) if year.len() == 2 => Some(2000 + year.parse::<i32>().ok()?),
        Some(year) if year.len() == 4 => Some(year.parse().ok()?),
        Some(_) => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    match year {
        Some(year) => NaiveDate::from_ymd_opt(year, month, day),
        None => (today.year()..=today.year() + 8)
            .filter_map(|year| NaiveDate::from_ymd_opt(year, month, day))
            .find(|found| *found >= today),
    }
}

/// A due date as the field shows it. What is no plain day stays as it is.
fn day_in_field(due: &str) -> String {
    match NaiveDate::parse_from_str(due, ISO) {
        Ok(day) => match mail_texts::language() {
            mail_texts::Language::German => day.format("%d.%m.%Y").to_string(),
            mail_texts::Language::English => due.to_owned(),
        },
        Err(_) => due.to_owned(),
    }
}

/// A due date at a row, short.
fn day_at_row(due: &str, today: NaiveDate) -> String {
    let Ok(day) = NaiveDate::parse_from_str(due, ISO) else {
        return due.to_owned();
    };
    if day == today {
        mail_texts::today().to_owned()
    } else if Some(day) == today.checked_add_days(Days::new(1)) {
        mail_texts::task_tomorrow().to_owned()
    } else {
        day_in_field(due)
    }
}

/// What a field holds now and what it was filled with. `Some`: someone typed.
fn typed(now: &str, filled: &str) -> Option<String> {
    (now != filled).then(|| now.to_owned())
}

/// Which button stands below a state, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Install,
    Update,
    Retry,
    CopyLogin,
}

/// Sentence and button for a Wabe that shows no tasks.
fn offline(state: &TaskState, set_up: &SetUp) -> (String, Option<Way>) {
    if *set_up == SetUp::Running {
        return (mail_texts::wabe_setting_up().into(), None);
    }
    let retry = Some(Way::Retry);
    // The installer knows more about a Wabe nobody hears than the socket.
    if matches!(
        state,
        TaskState::NotRunning | TaskState::NotAnswering | TaskState::TooOld
    ) && let SetUp::Over { outcome, update } = set_up
    {
        let button = Some(if *update { Way::Update } else { Way::Install });
        match outcome {
            Outcome::Failed(reason) => {
                let need = mail_texts::tasks_need_wabe();
                let why = labels::state(&TaskState::Failed(reason.clone()));
                return (format!("{need}\n{why}"), button);
            }
            Outcome::Missing | Outcome::Outdated => {
                return (mail_texts::tasks_need_wabe().into(), button);
            }
            Outcome::NotHere => {
                let need = mail_texts::tasks_need_wabe();
                let why = mail_texts::wabe_not_here();
                return (format!("{need}\n{why}"), None);
            }
            Outcome::OfPackageManager if *state == TaskState::TooOld => {
                return (mail_texts::wabe_of_package_manager().into(), retry);
            }
            Outcome::Foreign(path) if *state == TaskState::TooOld => {
                return (mail_texts::wabe_elsewhere(path), retry);
            }
            Outcome::OfPackageManager
            | Outcome::Foreign(_)
            | Outcome::NotAnswering
            | Outcome::Ready => {}
        }
    }
    let way = match state {
        TaskState::NotLoggedIn => Some(Way::CopyLogin),
        TaskState::Forbidden => None,
        _ => retry,
    };
    let sentence = match (state, set_up) {
        // Nobody can tell a missing one from a stopped one here.
        (TaskState::NotRunning, SetUp::NoBundle) => format!(
            "{}\n{}",
            mail_texts::tasks_need_wabe(),
            mail_texts::tasks_not_running()
        ),
        _ => labels::state(state),
    };
    (sentence, way)
}

/// Sentence in the place of the business lists of a Wabe up to 0.14.0, and
/// whether a button can update it.
fn no_business(set_up: &SetUp) -> (String, bool) {
    let missing = || mail_texts::tasks_business_missing().to_owned();
    match set_up {
        SetUp::Running => (mail_texts::wabe_setting_up().to_owned(), false),
        SetUp::NoBundle => (missing(), false),
        SetUp::Over { outcome, .. } => match outcome {
            Outcome::OfPackageManager => (mail_texts::wabe_of_package_manager().to_owned(), false),
            Outcome::Foreign(path) => (mail_texts::wabe_elsewhere(path), false),
            Outcome::Ready | Outcome::NotHere => (missing(), false),
            Outcome::Missing | Outcome::Outdated | Outcome::NotAnswering => (missing(), true),
            Outcome::Failed(reason) => {
                let why = labels::state(&TaskState::Failed(reason.clone()));
                (format!("{}\n{why}", missing()), true)
            }
        },
    }
}

impl TasksView {
    pub(crate) fn new(
        socket: PathBuf,
        filter: AreaFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (heard, mut updates) = tokio::sync::mpsc::unbounded_channel();
        let worker = TaskWorker::start(socket, move |update| {
            let _ = heard.send(update);
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(update) = updates.recv().await {
                let done = this.update_in(cx, |this, window, cx| this.hear(update, window, cx));
                if done.is_err() {
                    return;
                }
            }
        })
        .detach();

        let field = |hint: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(hint))
        };
        let new_task = field(mail_texts::task_new(), window, cx);
        let list_name = field(mail_texts::task_list_name(), window, cx);
        let title = field(mail_texts::task_title(), window, cx);
        let due = field(mail_texts::task_due_format(), window, cx);
        let notes =
            cx.new(|cx| TextareaState::new(window, cx).placeholder(mail_texts::task_notes()));
        let subscriptions = vec![
            cx.subscribe_in(&new_task, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.create_task(window, cx);
                }
            }),
            cx.subscribe_in(&list_name, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.name_list(window, cx);
                }
            }),
            cx.subscribe_in(&title, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.leave_fields(cx);
                }
            }),
            cx.subscribe_in(&due, window, |this, _, event, _, cx| match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.leave_fields(cx),
                InputEvent::Change => {
                    this.due_wrong = false;
                    cx.notify();
                }
                InputEvent::Focus => {}
            }),
            cx.subscribe_in(&notes, window, |this, _, event, window, cx| match event {
                InputEvent::Blur => this.leave_fields(cx),
                InputEvent::Change => this.save_notes_soon(window, cx),
                _ => {}
            }),
        ];
        let mut board = TaskBoard::new(
            SpaceState::Unavailable(TaskState::NotRunning),
            SpaceState::Missing,
        );
        board.set_filter(filter);
        let mut view = Self {
            worker,
            board,
            connection: Connection::Connecting,
            unknown_spaces: Vec::new(),
            set_up: SetUp::NoBundle,
            by_hand: read_orders(&orders_file(&data_dir())),
            asked: None,
            new_list: None,
            list_form: ListForm::Closed,
            list_name,
            new_task,
            title,
            notes,
            due,
            due_wrong: false,
            filled: None,
            breakdown_open: false,
            explained: None,
            finished_open: false,
            hint: None,
            scroll: UniformListScrollHandle::new(),
            pane_widths: pane_widths::read_from(&widths_file(&data_dir())),
            drags: false,
            window_width: f32::from(window.viewport_size().width),
            _notes_timer: None,
            _subscriptions: subscriptions,
        };
        view.set_up_wabe(cx);
        view
    }

    /// Without a click at every start, and again with the button.
    fn set_up_wabe(&mut self, cx: &mut Context<Self>) {
        let Some(bundle) = wabe_install::bundle() else {
            return;
        };
        if self.set_up == SetUp::Running {
            return;
        }
        self.set_up = SetUp::Running;
        let run = cx
            .background_executor()
            .spawn(async move { wabe_install::set_up(&bundle) });
        cx.spawn(async move |this, cx| {
            let over = run.await;
            let _ = this.update(cx, |this, cx| {
                this.set_up = over;
                this.worker.send(Request::Retry);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Online {
                capabilities,
                unknown,
            } => {
                self.connection = Connection::Online(capabilities);
                self.unknown_spaces = unknown;
                self.hint = None;
            }
            Update::Offline(state) => self.connection = Connection::Offline(state),
            Update::Space(purpose, state) => {
                self.board.set_space(purpose, state);
                if let Some(id) = self
                    .new_list
                    .take_if(|id| self.board.visible_lists().any(|list| list.id == *id))
                {
                    self.board.select_list(&id);
                }
                self.follow_list();
            }
            Update::Tasks {
                list_id,
                open,
                finished,
            } => {
                self.board.set_tasks(&list_id, open, finished);
                self.explain();
            }
            Update::Confirmed { number, task } => self.board.confirm(number, *task),
            Update::Refused {
                number,
                task_id,
                why,
            } => {
                let sentence = labels::state(&why);
                if !self.board.refuse(number, &task_id, why) {
                    self.hint = Some(sentence);
                }
                // What was typed stays in the fields, and counts as typed.
                if let Some(task) = self.board.selected_task()
                    && task.id == task_id
                {
                    self.filled = Some(task.clone());
                }
            }
            Update::TaskCreated(_) => self.hint = None,
            Update::TaskNotCreated { title, why } => {
                self.hint = Some(labels::state(&why));
                if self.new_task.read(cx).value().is_empty() {
                    self.new_task
                        .update(cx, |field, cx| field.set_value(title, window, cx));
                }
            }
            Update::ListCreated { list_id } => self.new_list = Some(list_id),
            Update::Explained(task) => self.explained = Some(*task),
            Update::Failed(why) => self.hint = Some(labels::state(&why)),
        }
        self.fill_fields(window, cx);
        cx.notify();
    }

    pub(crate) fn capabilities(&self) -> Capabilities {
        match self.connection {
            Connection::Online(capabilities) => capabilities,
            _ => Capabilities::default(),
        }
    }

    /// Whether the open list has an urgency to order by.
    fn urgency(&self) -> Option<bool> {
        let list = self.board.selected_list()?;
        match self.board.space(list.purpose) {
            SpaceState::Ready { urgency, .. } => *urgency,
            _ => None,
        }
    }

    fn order_of(&self, list_id: &str) -> TaskOrder {
        if self.by_hand.contains(list_id) {
            TaskOrder::Manual
        } else {
            TaskOrder::Urgency
        }
    }

    /// Tells the worker which list is open, once for each.
    fn follow_list(&mut self) {
        let Some(list) = self.board.selected_list() else {
            self.asked = None;
            return;
        };
        let wanted = (list.id.clone(), self.order_of(&list.id));
        if self.asked.as_ref() == Some(&wanted) {
            return;
        }
        self.worker.send(Request::Open {
            purpose: list.purpose,
            list_id: wanted.0.clone(),
            order: wanted.1,
        });
        self.asked = Some(wanted);
    }

    pub(crate) fn set_area(
        &mut self,
        filter: AreaFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_fields(cx);
        self.board.set_filter(filter);
        self.list_form = ListForm::Closed;
        self.follow_list();
        self.fill_fields(window, cx);
        cx.notify();
    }

    fn select_list(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_fields(cx);
        self.board.select_list(id);
        self.hint = None;
        self.follow_list();
        self.fill_fields(window, cx);
        cx.notify();
    }

    fn select_task(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_fields(cx);
        self.board.select_task(Some(id));
        self.explained = None;
        self.explain();
        self.fill_fields(window, cx);
        cx.notify();
    }

    pub(crate) fn change(&mut self, task_id: &str, change: TaskChange, cx: &mut Context<Self>) {
        let Some(purpose) = self.board.selected_list().map(|list| list.purpose) else {
            return;
        };
        if let Some(number) = self.board.begin(task_id, &change) {
            self.worker.send(Request::Change {
                number,
                purpose,
                task_id: task_id.to_owned(),
                change,
            });
        }
        cx.notify();
    }

    fn change_selected(&mut self, change: TaskChange, cx: &mut Context<Self>) {
        if let Some(id) = self.board.selected_task().map(|task| task.id.clone()) {
            self.change(&id, change, cx);
        }
    }

    fn create_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.new_task.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return;
        }
        let Some(purpose) = self.board.space_for_new_tasks() else {
            return;
        };
        let list = self.board.selected_list();
        self.worker.send(Request::CreateTask {
            purpose,
            list_id: list.map(|list| list.id.clone()),
            title,
        });
        self.new_task
            .update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }

    fn open_list_form(&mut self, form: ListForm, window: &mut Window, cx: &mut Context<Self>) {
        let name = match &form {
            ListForm::Rename(_, id) => self
                .board
                .visible_lists()
                .find(|list| list.id == *id)
                .map(|list| list.name.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let typing = matches!(form, ListForm::New(_) | ListForm::Rename(..));
        self.list_form = form;
        self.list_name.update(cx, |field, cx| {
            field.set_value(name, window, cx);
            if typing {
                field.focus(window, cx);
            }
        });
        cx.notify();
    }

    fn name_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.list_name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        match std::mem::replace(&mut self.list_form, ListForm::Closed) {
            ListForm::New(purpose) => {
                // Otherwise the new list would be there and nowhere to be seen.
                if !self.board.filter.shows(purpose) {
                    cx.emit(TasksEvent::AreaChosen(AreaFilter::All));
                }
                self.worker.send(Request::CreateList { purpose, name });
            }
            ListForm::Rename(purpose, list_id) => self.worker.send(Request::RenameList {
                purpose,
                list_id,
                name,
            }),
            ListForm::Closed | ListForm::WhichArea => {}
        }
        self.list_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }

    fn choose_order(&mut self, order: TaskOrder, cx: &mut Context<Self>) {
        let Some(id) = self.board.selected_list().map(|list| list.id.clone()) else {
            return;
        };
        match order {
            TaskOrder::Manual => self.by_hand.insert(id),
            TaskOrder::Urgency => self.by_hand.remove(&id),
        };
        if let Err(error) = save_orders(&self.by_hand, &orders_file(&data_dir())) {
            tracing::warn!(%error, "order of the lists not saved");
        }
        self.follow_list();
        cx.notify();
    }

    fn explain(&mut self) {
        if !self.breakdown_open {
            return;
        }
        if let (Some(list), Some(task)) = (self.board.selected_list(), self.board.selected_task()) {
            self.worker.send(Request::Explain {
                purpose: list.purpose,
                task_id: task.id.clone(),
            });
        }
    }

    // ------------------------------------------------ the fields at the right

    fn save_notes_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._notes_timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(NOTES_PAUSE).await;
            let _ = this.update(cx, |this, cx| this.save_notes(cx));
        }));
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        let now = self.notes.read(cx).value().to_string();
        if let Some(filled) = &mut self.filled
            && let Some(notes) = typed(&now, &filled.notes)
        {
            filled.notes.clone_from(&notes);
            let id = filled.id.clone();
            self.change(&id, TaskChange::Notes(notes), cx);
        }
    }

    /// Sends what was typed and not sent yet. Before another task, another
    /// list or the mail comes, and when a field loses the focus.
    pub(crate) fn leave_fields(&mut self, cx: &mut Context<Self>) {
        self.save_notes(cx);
        let Some(filled) = self.filled.clone() else {
            return;
        };
        let title = self.title.read(cx).value().trim().to_owned();
        // A task keeps its title if someone empties the field.
        if !title.is_empty()
            && let Some(title) = typed(&title, &filled.title)
        {
            if let Some(filled) = &mut self.filled {
                filled.title.clone_from(&title);
            }
            self.change(&filled.id, TaskChange::Title(title), cx);
        }
        let before = filled.due.as_deref().map(day_in_field).unwrap_or_default();
        if let Some(due) = typed(self.due.read(cx).value().trim(), &before) {
            if due.is_empty() {
                self.set_due(None, cx);
            } else {
                match read_day(&due, Local::now().date_naive()) {
                    Some(day) => self.set_due(Some(day), cx),
                    None => {
                        self.due_wrong = true;
                        cx.notify();
                    }
                }
            }
        }
    }

    fn set_due(&mut self, day: Option<NaiveDate>, cx: &mut Context<Self>) {
        let due = day.map(|day| day.format(ISO).to_string());
        self.due_wrong = false;
        let Some(filled) = &mut self.filled else {
            return;
        };
        filled.due.clone_from(&due);
        let id = filled.id.clone();
        self.change(&id, TaskChange::Due(due), cx);
    }

    /// A due date from one of the buttons: the field follows.
    fn choose_due(&mut self, day: Option<NaiveDate>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_due(day, cx);
        let shown = self
            .filled
            .as_ref()
            .and_then(|task| task.due.as_deref())
            .map(day_in_field)
            .unwrap_or_default();
        self.due
            .update(cx, |field, cx| field.set_value(shown, window, cx));
    }

    /// Fills the fields from the selected task. Where someone has typed, the
    /// typed text stays.
    fn fill_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.board.selected_task().cloned();
        let same = match (&task, &self.filled) {
            (Some(task), Some(filled)) => task.id == filled.id,
            (None, None) => return,
            _ => false,
        };
        let new = task.clone().unwrap_or_default();
        let old = if same {
            self.filled.clone().unwrap_or_default()
        } else {
            self.due_wrong = false;
            self._notes_timer = None;
            TaskView::default()
        };
        let due = |task: &TaskView| task.due.as_deref().map(day_in_field).unwrap_or_default();
        let mut kept = new.clone();
        for (field, was, now) in [
            (&self.title, old.title.clone(), new.title.clone()),
            (&self.due, due(&old), due(&new)),
        ] {
            let value = field.read(cx).value().to_string();
            if !same || (value == was && was != now) {
                field.update(cx, |field, cx| field.set_value(now, window, cx));
            }
        }
        let value = self.notes.read(cx).value().to_string();
        if !same || (value == old.notes && old.notes != new.notes) {
            let notes = new.notes.clone();
            self.notes
                .update(cx, |field, cx| field.set_value(notes, window, cx));
        } else if value != old.notes {
            // Still being typed: what it is compared with stays.
            kept.notes = old.notes;
        }
        self.filled = task.map(|_| kept);
    }

    // ------------------------------------------------------------- the columns

    fn sidebar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let switch = area_switch(
            self.board.filter,
            move |filter, _, cx| {
                let _ = view.update(cx, |_, cx| cx.emit(TasksEvent::AreaChosen(filter)));
            },
            cx,
        );
        let online = matches!(self.connection, Connection::Online(_));
        let new = Button::new("task-list-new") // i18n: keep — element id
            .primary()
            .w_full()
            .icon(Symbol::Plus)
            .label(mail_texts::task_list_new())
            .disabled(!online)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_list_form(ListForm::WhichArea, window, cx)
            }));
        let mut groups = v_flex().gap_4().px_2().pb_3();
        for purpose in Purpose::ALL {
            if online && self.board.filter.shows(purpose) {
                groups = groups.child(self.group(purpose, cx));
            }
        }
        if online && self.board.filter == AreaFilter::All {
            groups = groups.children(self.unknown_spaces.iter().map(|purpose| {
                let sentence = quiet(mail_texts::tasks_unknown_space(), cx);
                group_heading(purpose.clone(), cx).child(sentence.px_2().whitespace_normal())
            }));
        }
        let settings = h_flex()
            .id("task-settings") // i18n: keep — element id
            .role(Role::Button)
            .aria_label(mail_texts::settings())
            .h(px(30.0))
            .px_2()
            .gap_2p5()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .hover(|style| style.bg(cx.theme().list_hover))
            .child(
                Icon::new(Symbol::Settings)
                    .small()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(mail_texts::settings())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(TasksEvent::OpenSettings)));
        v_flex()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(v_flex().p_3().gap_2().child(switch).child(new))
            .children(self.list_form(cx))
            .child(
                div()
                    .id("task-lists") // i18n: keep — element id
                    .flex_1()
                    .overflow_y_scroll()
                    .child(groups),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(settings),
            )
            .child(pane_widths::divider(Edge::Sidebar, cx))
    }

    /// Heading and lists of one space, or why there are none.
    fn group(&self, purpose: Purpose, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = match purpose {
            Purpose::Private => mail_texts::area_private(),
            Purpose::Business => mail_texts::area_business(),
        };
        let group = group_heading(name, cx);
        let mut update = false;
        let sentence = match self.board.space(purpose) {
            SpaceState::Ready { .. } => {
                let lists: Vec<TaskList> = self
                    .board
                    .visible_lists()
                    .filter(|list| list.purpose == purpose)
                    .cloned()
                    .collect();
                if !lists.is_empty() {
                    return group.children(
                        lists
                            .into_iter()
                            .enumerate()
                            .map(|(index, list)| self.list_row(index, list, cx)),
                    );
                }
                // The first task makes the base list.
                mail_texts::tasks_none_open().to_owned()
            }
            SpaceState::Missing => {
                let (sentence, button) = no_business(&self.set_up);
                update = button;
                sentence
            }
            SpaceState::Unavailable(state) => labels::state(state),
        };
        group
            .child(quiet(sentence, cx).px_2().whitespace_normal())
            .when(update, |group| {
                group.child(
                    h_flex().px_2().pt_1().child(
                        Button::new("tasks-update-wabe") // i18n: keep — element id
                            .outline()
                            .xsmall()
                            .icon(Symbol::Download)
                            .label(mail_texts::wabe_update())
                            .on_click(cx.listener(|this, _, _, cx| this.set_up_wabe(cx))),
                    ),
                )
            })
    }

    fn list_row(
        &self,
        index: usize,
        list: TaskList,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let chosen = self
            .board
            .selected_list()
            .is_some_and(|open| open.id == list.id);
        let id = list.id.clone();
        let row = h_flex()
            .id(SharedString::from(format!("task-list-{id}")))
            .role(Role::Button)
            .aria_label(list.name.clone())
            .h(px(30.0))
            .px_2()
            .gap_2p5()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .when(chosen, |row| {
                row.bg(theme.list_active).text_color(theme.foreground)
            })
            .when(!chosen, |row| row.hover(|style| style.bg(theme.list_hover)))
            .child(
                Icon::new(if list.is_base {
                    Symbol::Inbox
                } else {
                    Symbol::List
                })
                .small()
                .text_color(if chosen {
                    color_scheme::accent_text(theme)
                } else {
                    theme.muted_foreground
                }),
            )
            .child(div().flex_1().truncate().child(list.name.clone()))
            .when(chosen && self.capabilities().edit_lists, |row| {
                let (purpose, id) = (list.purpose, list.id.clone());
                row.child(
                    Button::new("task-list-rename") // i18n: keep — element id
                        .ghost()
                        .xsmall()
                        .icon(Symbol::Pencil)
                        .tooltip(mail_texts::task_list_rename())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_list_form(ListForm::Rename(purpose, id.clone()), window, cx)
                        })),
                )
            })
            .when(list.open > 0, |row| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(list.open.to_string()),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| this.select_list(&id, window, cx)));
        self.draggable_list(row, index, &list, cx)
    }

    fn list_form(&self, cx: &mut Context<Self>) -> Option<Div> {
        let cancel =
            Button::new("task-list-cancel") // i18n: keep — element id
                .ghost()
                .xsmall()
                .label(mail_texts::cancel())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_list_form(ListForm::Closed, window, cx)
                }));
        let form = v_flex().px_3().pb_3().gap_2();
        match &self.list_form {
            ListForm::Closed => None,
            ListForm::WhichArea => {
                let choice = |id, purpose, name: &'static str, cx: &mut Context<Self>| {
                    Button::new(id)
                        .outline()
                        .xsmall()
                        .label(name)
                        .disabled(!matches!(
                            self.board.space(purpose),
                            SpaceState::Ready { .. }
                        ))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_list_form(ListForm::New(purpose), window, cx)
                        }))
                };
                // With the business lists in view the sentence stands there already.
                let business = *self.board.space(Purpose::Business) == SpaceState::Missing
                    && !self.board.filter.shows(Purpose::Business);
                Some(
                    form.child(div().text_sm().child(mail_texts::task_list_which_area()))
                        .child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .child(choice(
                                    "task-list-private", // i18n: keep — element id
                                    Purpose::Private,
                                    mail_texts::area_private(),
                                    cx,
                                ))
                                .child(choice(
                                    "task-list-business", // i18n: keep — element id
                                    Purpose::Business,
                                    mail_texts::area_business(),
                                    cx,
                                ))
                                .child(cancel),
                        )
                        .when(business, |form| {
                            form.child(
                                quiet(mail_texts::tasks_business_missing(), cx).whitespace_normal(),
                            )
                        }),
                )
            }
            ListForm::New(_) | ListForm::Rename(..) => Some(
                form.child(text_field(
                    &self.list_name,
                    Input::new(&self.list_name).small(),
                ))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("task-list-save") // i18n: keep — element id
                                .primary()
                                .xsmall()
                                .label(mail_texts::save())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.name_list(window, cx)),
                                ),
                        )
                        .child(cancel),
                ),
            ),
        }
    }

    fn list(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = self.board.selected_list().cloned();
        let details = self.capabilities().details;
        // Why a space is not there stands in the sidebar.
        let takes_tasks = self.board.space_for_new_tasks().is_some();
        let count = rows(
            self.board.open_tasks(),
            self.board.finished_tasks(),
            self.finished_open,
        )
        .len();
        let header = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_4()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(list.as_ref().map_or_else(
                        || mail_texts::module_tasks().to_owned(),
                        |list| list.name.clone(),
                    )),
            );
        let tasks = uniform_list(
            "task-rows", // i18n: keep — element id
            count,
            cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                let rows = rows(
                    this.board.open_tasks(),
                    this.board.finished_tasks(),
                    this.finished_open,
                );
                range
                    .filter_map(|index| Some((index, rows.get(index)?)))
                    .map(|(index, row)| this.row(index, row, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        .into_any_element();
        v_flex()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .child(header)
            .when_some(list.filter(|_| details), |column, list| {
                column.child(self.order_bar(&list, cx))
            })
            .when(takes_tasks, |column| {
                column.child(div().flex_shrink_0().px_3().py_2().child(text_field(
                    &self.new_task,
                    Input::new(&self.new_task).prefix(Icon::new(Symbol::Plus).small()),
                )))
            })
            .when(!details, |column| {
                column.child(
                    quiet(mail_texts::tasks_old_wabe(), cx)
                        .px_4()
                        .pb_2()
                        .whitespace_normal(),
                )
            })
            .when_some(self.hint.clone(), |column, hint| {
                column.child(
                    div()
                        .px_4()
                        .pb_2()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .whitespace_normal()
                        .child(hint),
                )
            })
            .when(takes_tasks, |column| {
                column.child(with_scrollbar("task-scrollbar", tasks, &self.scroll)) // i18n: keep — element id
            })
            .child(pane_widths::divider(Edge::List, cx))
    }

    /// How the list is ordered, and the switch for urgency.
    fn order_bar(&self, list: &TaskList, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.urgency().unwrap_or(true);
        let purpose = list.purpose;
        let shown = if on {
            self.order_of(&list.id)
        } else {
            TaskOrder::Manual
        };
        let choice = |id, order, name: &'static str, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .xsmall()
                .label(name)
                .selected(shown == order)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_order(order, cx)))
        };
        v_flex()
            .flex_shrink_0()
            .px_4()
            .pt_2()
            .gap_1p5()
            .when(on, |bar| {
                bar.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(quiet(mail_texts::task_order(), cx))
                        .child(choice(
                            "task-order-urgency", // i18n: keep — element id
                            TaskOrder::Urgency,
                            mail_texts::task_order_urgency(),
                            cx,
                        ))
                        .child(choice(
                            "task-order-manual", // i18n: keep — element id
                            TaskOrder::Manual,
                            mail_texts::task_order_manual(),
                            cx,
                        )),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Switch::new("task-urgency") // i18n: keep — element id
                            .small()
                            .checked(on)
                            .label(mail_texts::task_urgency())
                            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                this.worker
                                    .send(Request::SwitchUrgency { purpose, on: *on });
                                cx.notify();
                            })),
                    )
                    .child(quiet(
                        match purpose {
                            Purpose::Private => mail_texts::task_urgency_private(),
                            Purpose::Business => mail_texts::task_urgency_business(),
                        },
                        cx,
                    )),
            )
    }

    fn row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let line = h_flex()
            .id(("task-row", index)) // i18n: keep — element id
            .h(px(ROW_HEIGHT))
            .w_full()
            .px_4()
            .gap_2()
            .items_center()
            .text_sm();
        let task = match row {
            Row::NoneOpen => {
                return line
                    .text_color(theme.muted_foreground)
                    .child(mail_texts::tasks_none_open())
                    .into_any_element();
            }
            Row::Finished(count) => {
                return line
                    .role(Role::Button)
                    .aria_expanded(self.finished_open)
                    .cursor_pointer()
                    .text_color(theme.muted_foreground)
                    .hover(|style| style.bg(theme.list_hover))
                    .child(
                        Icon::new(if self.finished_open {
                            Symbol::ChevronDown
                        } else {
                            Symbol::ChevronRight
                        })
                        .xsmall(),
                    )
                    .child(mail_texts::tasks_finished(*count as u64))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.finished_open = !this.finished_open;
                        cx.notify();
                    }))
                    .into_any_element();
            }
            Row::Task(task) => *task,
        };
        let chosen = self
            .board
            .selected_task()
            .is_some_and(|selected| selected.id == task.id);
        let today = Local::now().date_naive();
        let refusal = self.board.refusal(&task.id).map(labels::state);
        let late = !task.done
            && task
                .due
                .as_deref()
                .and_then(|due| NaiveDate::parse_from_str(due, ISO).ok())
                .is_some_and(|day| day < today);
        let word = |text: String| {
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let (click, tick) = (task.id.clone(), task.id.clone());
        let line = line
            .cursor_pointer()
            .when(chosen, |row| row.bg(theme.list_active))
            .when(!chosen, |row| row.hover(|style| style.bg(theme.list_hover)))
            .child(
                Checkbox::new(("task-done", index)) // i18n: keep — element id
                    .checked(task.done)
                    .disabled(task.read_only)
                    .accessibility_label(task.title.clone())
                    .on_click(cx.listener(move |this, done: &bool, _, cx| {
                        cx.stop_propagation();
                        this.change(&tick, TaskChange::Done(*done), cx)
                    })),
            )
            .when_some(task.urgency.filter(|_| !task.done), |row, urgency| {
                row.child(
                    div()
                        .w(px(36.0))
                        .flex_shrink_0()
                        .text_right()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color_scheme::accent_text(theme))
                        .child(labels::tenths(urgency)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(task.done, |title| {
                        title.line_through().text_color(theme.muted_foreground)
                    })
                    .child(task.title.clone()),
            )
            .map(|row| match refusal {
                Some(why) => row.child(
                    div()
                        .id(("task-refused", index)) // i18n: keep — element id
                        .max_w(relative(0.5))
                        .truncate()
                        .text_xs()
                        .text_color(theme.warning)
                        .child(why.clone())
                        .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx)),
                ),
                None => row
                    .when_some(task.priority.clone().filter(|_| !task.done), |row, key| {
                        row.child(word(labels::priority(&key).to_owned()))
                    })
                    .when(!matches!(task.status.as_str(), "open" | "done"), |row| {
                        row.child(word(labels::status(&task.status).to_owned()))
                    })
                    .when_some(task.due.clone().filter(|_| !task.done), |row, due| {
                        row.child(
                            word(day_at_row(&due, today))
                                .when(late, |due| due.text_color(theme.danger)),
                        )
                    }),
            })
            .on_click(
                cx.listener(move |this, _, window, cx| this.select_task(click.clone(), window, cx)),
            );
        self.draggable_task(line, index, task, cx)
            .into_any_element()
    }

    fn details(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(task) = self.board.selected_task().cloned() else {
            return self.empty(Symbol::ListTodo, mail_texts::task_none_selected(), cx);
        };
        let locked = task.read_only;
        let label = |text: &'static str, cx: &App| quiet(text, cx).w(px(90.0)).flex_shrink_0();
        let line = || h_flex().gap_2().items_center().min_h(px(32.0));
        let view = cx.entity().downgrade();
        let menu = |id, shown: String, offers: Vec<(String, bool, TaskChange)>| {
            let view = view.clone();
            Button::new(id)
                .outline()
                .small()
                .label(shown)
                .disabled(locked)
                .dropdown_menu(move |mut menu, _, _| {
                    for (name, checked, change) in offers.clone() {
                        let view = view.clone();
                        menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(
                            move |_, _, cx| {
                                let change = change.clone();
                                let _ =
                                    view.update(cx, |this, cx| this.change_selected(change, cx));
                            },
                        ));
                    }
                    menu
                })
        };
        let status = menu(
            "task-status", // i18n: keep — element id
            labels::status(&task.status).to_owned(),
            labels::STATUSES
                .into_iter()
                .map(|key| {
                    let change = TaskChange::Status(key.to_owned());
                    (labels::status(key).to_owned(), key == task.status, change)
                })
                .collect(),
        );
        let priority_name = |key: Option<&str>| {
            key.map_or(mail_texts::task_priority_none(), labels::priority)
                .to_owned()
        };
        let priority = menu(
            "task-priority", // i18n: keep — element id
            priority_name(task.priority.as_deref()),
            labels::PRIORITIES
                .into_iter()
                .map(Some)
                .chain([None])
                .map(|key| {
                    let change = TaskChange::Priority(key.map(str::to_owned));
                    (priority_name(key), key == task.priority.as_deref(), change)
                })
                .collect(),
        );
        let today = Local::now().date_naive();
        let day = |id, name: &'static str, day: Option<NaiveDate>, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .xsmall()
                .label(name)
                .disabled(locked)
                .on_click(cx.listener(move |this, _, window, cx| this.choose_due(day, window, cx)))
        };
        let due = line()
            .flex_wrap()
            .child(label(mail_texts::task_due(), cx))
            .child(div().w(px(130.0)).child(text_field(
                &self.due,
                Input::new(&self.due).small().disabled(locked),
            )))
            .child(day(
                "task-due-today", // i18n: keep — element id
                mail_texts::today(),
                Some(today),
                cx,
            ))
            .child(day(
                "task-due-tomorrow", // i18n: keep — element id
                mail_texts::task_tomorrow(),
                today.checked_add_days(Days::new(1)),
                cx,
            ))
            .when(task.due.is_some(), |line| {
                line.child(day(
                    "task-due-none", // i18n: keep — element id
                    mail_texts::remove(),
                    None,
                    cx,
                ))
            });
        let details = self.capabilities().details;
        let page = v_flex()
            .p_4()
            .gap_3()
            .max_w(px(640.0))
            .when(locked, |page| {
                page.child(quiet(mail_texts::tasks_read_only(), cx).whitespace_normal())
            })
            .child(text_field(
                &self.title,
                Input::new(&self.title).disabled(locked),
            ))
            .when_some(self.board.refusal(&task.id), |page, why| {
                page.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .whitespace_normal()
                        .child(labels::state(why)),
                )
            })
            .when(details, |page| {
                page.child(
                    line()
                        .child(label(mail_texts::task_status(), cx))
                        .child(status),
                )
                .child(
                    line()
                        .child(label(mail_texts::task_priority(), cx))
                        .child(priority),
                )
            })
            .child(due)
            .when(self.due_wrong, |page| {
                page.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .child(mail_texts::task_due_not_a_date()),
                )
            })
            .child(Textarea::new(&self.notes).h(px(160.0)).disabled(locked))
            .children(self.breakdown(&task, cx));
        div()
            .id("task-details") // i18n: keep — element id
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(page)
            .into_any_element()
    }

    /// The number, and on a click what it is made of.
    fn breakdown(&self, task: &TaskView, cx: &mut Context<Self>) -> Option<Div> {
        let urgency = task.urgency?;
        let button = Button::new("task-breakdown") // i18n: keep — element id
            .ghost()
            .small()
            .icon(if self.breakdown_open {
                Symbol::ChevronDown
            } else {
                Symbol::ChevronRight
            })
            .label(format!(
                "{} {}",
                mail_texts::task_urgency(),
                labels::tenths(urgency)
            ))
            .tooltip(mail_texts::task_breakdown())
            .on_click(cx.listener(|this, _, _, cx| {
                this.breakdown_open = !this.breakdown_open;
                this.explain();
                cx.notify();
            }));
        let parts = self
            .explained
            .as_ref()
            .filter(|explained| self.breakdown_open && explained.id == task.id)
            .and_then(|explained| explained.breakdown.clone())
            .unwrap_or_default();
        Some(
            v_flex()
                .gap_1()
                .child(h_flex().child(button))
                .children(parts.into_iter().map(|part| {
                    h_flex()
                        .pl_8()
                        .gap_3()
                        .text_sm()
                        .child(
                            div()
                                .w(px(48.0))
                                .text_right()
                                .child(labels::tenths(part.value)),
                        )
                        .child(quiet(labels::factor(&part.factor).to_owned(), cx))
                })),
        )
    }

    fn empty(&self, symbol: Symbol, text: &'static str, cx: &App) -> AnyElement {
        v_flex()
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(symbol)
                    .with_size(px(40.0))
                    .text_color(cx.theme().border),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(text),
            )
            .into_any_element()
    }

    /// In the place of list and task: why there are none, and the way out.
    fn no_tasks(&self, sentence: String, way: Option<Way>, cx: &mut Context<Self>) -> AnyElement {
        let button = way.map(|way| {
            let (name, symbol) = match way {
                Way::Install => (mail_texts::wabe_install(), Symbol::Download),
                Way::Update => (mail_texts::wabe_update(), Symbol::Download),
                Way::Retry => (mail_texts::retry(), Symbol::RefreshCw),
                Way::CopyLogin => (mail_texts::copy(), Symbol::Copy),
            };
            Button::new("tasks-way-out") // i18n: keep — element id
                .outline()
                .icon(symbol)
                .label(name)
                .on_click(cx.listener(move |this, _, _, cx| match way {
                    Way::Install | Way::Update => this.set_up_wabe(cx),
                    Way::Retry => this.worker.send(Request::Retry),
                    Way::CopyLogin => {
                        cx.write_to_clipboard(ClipboardItem::new_string(LOGIN.to_owned()));
                    }
                }))
        });
        v_flex()
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(Symbol::ListTodo)
                    .with_size(px(40.0))
                    .text_color(cx.theme().border),
            )
            .children(sentence.lines().map(|line| {
                div()
                    .max_w(px(480.0))
                    .text_sm()
                    .text_center()
                    .child(line.to_owned())
            }))
            .when(way == Some(Way::CopyLogin), |page| {
                page.child(
                    div()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_sm()
                        .child(LOGIN),
                )
            })
            .children(button)
            .into_any_element()
    }
}

/// A group in the sidebar with its heading.
fn group_heading(name: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().gap_px().child(
        div()
            .px_2()
            .pb_1()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(name.into()),
    )
}

impl Paned for TasksView {
    fn panes(&mut self) -> (&mut PaneWidths, &mut bool) {
        (&mut self.pane_widths, &mut self.drags)
    }

    fn save_pane_widths(&mut self, cx: &mut Context<Self>) {
        self.drags = false;
        if let Err(error) = pane_widths::save_to(&self.pane_widths, &widths_file(&data_dir())) {
            tracing::warn!(%error, "pane widths of the tasks not saved");
        }
        cx.notify();
    }
}

impl Render for TasksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window_width = f32::from(window.viewport_size().width) - crate::module_rail::WIDTH;
        let widths = self.pane_widths.widths(self.window_width);
        let columns = pane_widths::follow_drag(h_flex(), self.drags, cx)
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.sidebar(widths.sidebar, cx));
        match &self.connection {
            Connection::Connecting => {
                let sentence = if self.set_up == SetUp::Running {
                    mail_texts::wabe_setting_up()
                } else {
                    mail_texts::tasks_connecting()
                };
                columns.child(self.no_tasks(sentence.to_owned(), None, cx))
            }
            Connection::Offline(state) => {
                let (sentence, way) = offline(state, &self.set_up);
                columns.child(self.no_tasks(sentence, way, cx))
            }
            Connection::Online(_) => columns
                .child(self.list(widths.list, cx))
                .child(self.details(cx)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, ISO).unwrap()
    }

    fn task(id: &str) -> TaskView {
        TaskView {
            id: id.into(),
            ..TaskView::default()
        }
    }

    #[test]
    fn a_day_is_read_as_people_write_it() {
        let today = day("2026-12-31");
        for (text, expected) in [
            ("4.1.2027", "2027-01-04"),
            ("04.01.27", "2027-01-04"),
            (" 2027-01-04 ", "2027-01-04"),
            // Without a year the next one, today included.
            ("4.1.", "2027-01-04"),
            ("31.12", "2026-12-31"),
            ("29.2.", "2028-02-29"),
        ] {
            assert_eq!(read_day(text, today), Some(day(expected)), "{text}");
        }
        for text in ["", "morgen", "31.2.2027", "1.2.3.4", "4.1.207", "4"] {
            assert_eq!(read_day(text, today), None, "{text}");
        }
    }

    #[test]
    fn a_day_at_a_row_says_today_and_tomorrow() {
        let today = day("2026-12-31");
        assert_eq!(day_at_row("2026-12-31", today), "Heute");
        assert_eq!(day_at_row("2027-01-01", today), "Morgen");
        assert_eq!(day_at_row("2027-01-04", today), "04.01.2027");
        assert_eq!(day_at_row("irgendwann", today), "irgendwann");
    }

    #[test]
    fn what_the_field_shows_is_read_back_as_the_same_day() {
        let due = "2027-01-04";
        let read = read_day(&day_in_field(due), day("2026-12-31"));
        assert_eq!(read, Some(day(due)));
    }

    #[test]
    fn the_finished_ones_are_folded_below_the_open_ones() {
        let (open, finished) = (vec![task("a")], vec![task("x"), task("y")]);
        assert_eq!(
            rows(&open, &finished, false),
            [Row::Task(&open[0]), Row::Finished(2)]
        );
        assert_eq!(rows(&open, &finished, true).len(), 4);
        assert_eq!(rows(&[], &[], true), [Row::NoneOpen]);
    }

    #[test]
    fn the_order_of_each_list_survives() {
        let folder =
            std::env::temp_dir().join(format!("rustymail-task-order-{}", std::process::id()));
        let file = orders_file(folder.to_str().unwrap());
        assert!(read_orders(&file).is_empty());
        let by_hand = BTreeSet::from(["a".to_owned(), "b".to_owned()]);
        save_orders(&by_hand, &file).unwrap();
        assert_eq!(read_orders(&file), by_hand);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn over(outcome: Outcome, update: bool) -> SetUp {
        SetUp::Over { outcome, update }
    }

    #[test]
    fn a_failed_installer_leaves_the_button_with_its_word() {
        let failed = Outcome::Failed("Kein Platz".into());
        let (sentence, way) = offline(&TaskState::NotRunning, &over(failed.clone(), false));
        assert!(
            sentence.contains("braucht RustyMail die Wabe"),
            "{sentence}"
        );
        assert!(sentence.contains("Kein Platz"), "{sentence}");
        assert_eq!(way, Some(Way::Install));
        let (_, way) = offline(&TaskState::TooOld, &over(failed, true));
        assert_eq!(way, Some(Way::Update));
    }

    #[test]
    fn while_it_is_set_up_there_is_nothing_to_press() {
        let (sentence, way) = offline(&TaskState::NotRunning, &SetUp::Running);
        assert_eq!(sentence, "Wabe wird eingerichtet …");
        assert_eq!(way, None);
    }

    #[test]
    fn without_a_wabe_in_the_package_nobody_offers_to_install() {
        for state in [TaskState::NotRunning, TaskState::TooOld] {
            assert_eq!(offline(&state, &SetUp::NoBundle).1, Some(Way::Retry));
        }
        let not_here = over(Outcome::NotHere, false);
        assert_eq!(offline(&TaskState::NotRunning, &not_here).1, None);
    }

    #[test]
    fn an_error_the_wabe_reports_is_no_reason_to_install_it() {
        let state = TaskState::from(&mail_tasks::LinkError::Refused {
            // As it comes over the wire.
            code: serde_json::from_str("\"internal\"").unwrap(),
            message: "interner Fehler".into(),
        });
        for set_up in [
            SetUp::NoBundle,
            over(Outcome::Missing, false),
            over(Outcome::Outdated, true),
            over(Outcome::Failed("Kein Platz".into()), false),
            over(Outcome::NotHere, false),
            over(Outcome::Ready, false),
        ] {
            let (sentence, way) = offline(&state, &set_up);
            assert!(sentence.contains("interner Fehler"), "{sentence}");
            assert!(!sentence.contains("antwortet nicht"), "{sentence}");
            assert_eq!(way, Some(Way::Retry), "{set_up:?}");
        }
    }

    #[test]
    fn a_login_is_a_matter_of_the_terminal_even_after_installing() {
        let (sentence, way) = offline(&TaskState::NotLoggedIn, &over(Outcome::Ready, false));
        assert!(sentence.contains("Terminal"), "{sentence}");
        assert_eq!(way, Some(Way::CopyLogin));
    }

    #[test]
    fn the_package_manager_is_named_only_if_its_wabe_is_too_old() {
        let set_up = over(Outcome::OfPackageManager, false);
        let (sentence, _) = offline(&TaskState::TooOld, &set_up);
        assert!(sentence.contains("Paketverwaltung"), "{sentence}");
        let (sentence, _) = offline(&TaskState::NotRunning, &set_up);
        assert_eq!(sentence, "Die Wabe läuft nicht.");
    }

    #[test]
    fn a_wabe_from_elsewhere_is_named_only_if_it_is_too_old() {
        let set_up = over(Outcome::Foreign("/opt/wabe".into()), false);
        let (sentence, way) = offline(&TaskState::TooOld, &set_up);
        assert!(sentence.contains("/opt/wabe"), "{sentence}");
        assert_eq!(way, Some(Way::Retry), "nothing here can update it");
        let (sentence, _) = offline(&TaskState::NotRunning, &set_up);
        assert_eq!(sentence, "Die Wabe läuft nicht.");
    }

    #[test]
    fn business_tasks_offer_an_update_only_where_one_can_help() {
        let missing = "Geschäftliche Aufgaben brauchen eine neuere Wabe.";
        for (set_up, expected, button) in [
            (SetUp::NoBundle, missing, false),
            (SetUp::Running, "Wabe wird eingerichtet …", false),
            (over(Outcome::NotAnswering, true), missing, true),
            (over(Outcome::Ready, false), missing, false),
        ] {
            assert_eq!(no_business(&set_up), (expected.to_owned(), button));
        }
        let (sentence, button) = no_business(&over(Outcome::Foreign("/opt/wabe".into()), false));
        assert!(sentence.contains("/opt/wabe") && !button, "{sentence}");
        let (sentence, button) = no_business(&over(Outcome::Failed("Platte voll".into()), true));
        assert!(sentence.starts_with(missing) && button, "{sentence}");
        assert!(sentence.ends_with("Platte voll"), "{sentence}");
    }

    #[test]
    fn only_what_someone_typed_is_sent() {
        assert_eq!(typed("Brot", "Brot"), None);
        assert_eq!(
            typed("Brot und Milch", "Brot"),
            Some("Brot und Milch".into())
        );
    }
}
