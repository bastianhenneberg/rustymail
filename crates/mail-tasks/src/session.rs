//! What RustyMail asks of the Wabe and tells it: one function per action.
//!
//! Nothing leaves here that the Wabe at the other end does not know; such a
//! call ends in [`LinkError::NotSupported`] before a line is written.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use wabe_client::Events;
use wabe_core::protocol::{Empty, LoginState, Op};
use wabe_core::records::{
    InSpace, ListCreate, ListQuery, ListUpdate, ListView, ListWritten, OneTask, SettingsUpdate,
    SettingsView, SettingsWritten, Sort, SpaceView, TaskCreate, TaskMove, TaskPage, TaskQuery,
    TaskUpdate, TaskView, TaskWritten, TextChange,
};

use crate::link::{LinkError, WabeLink};
use crate::{Capabilities, Purpose};

/// How a list is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskOrder {
    #[default]
    Urgency,
    Manual,
}

/// A place in an order, named by the one beside it. The Wabe finds the key
/// for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Neighbour {
    After(String),
    Before(String),
}

impl Neighbour {
    /// The fields `after` and `before`.
    fn fields(self) -> (Option<String>, Option<String>) {
        match self {
            Self::After(id) => (Some(id), None),
            Self::Before(id) => (None, Some(id)),
        }
    }
}

/// What changes in a task. Only what is set goes out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskChange {
    /// The checkbox.
    Done(bool),
    /// A key of the Wabe, such as `waiting`.
    Status(String),
    Title(String),
    Notes(String),
    /// `None` takes the due date away.
    Due(Option<String>),
    /// `None` takes the priority away.
    Priority(Option<String>),
    /// Another place in its list.
    Reorder(Neighbour),
    /// To the end of another list of the same space.
    ToList(String),
}

/// A connection to a Wabe that knows tasks, with someone logged in.
pub struct TaskSession {
    link: WabeLink,
    spaces: Vec<SpaceView>,
}

impl TaskSession {
    pub fn open(socket: &Path, time: Duration) -> Result<Self, LinkError> {
        let mut link = WabeLink::connect(socket, time)?;
        if !link.capabilities().tasks {
            return Err(LinkError::TooOld);
        }
        let login: LoginState = link.ask(Op::LoginState(Empty {}))?;
        if !login.logged_in {
            return Err(LinkError::NotLoggedIn);
        }
        let spaces = link.ask(Op::SpaceList(Empty {}))?;
        Ok(Self { link, spaces })
    }

    pub fn capabilities(&self) -> Capabilities {
        self.link.capabilities()
    }

    /// The space for private or for business tasks, if this Wabe has one.
    ///
    /// It is found by its purpose, never by its name: the name says where it
    /// lies and may change. Up to 0.14.0 no space says a purpose; there is one,
    /// on this machine only, and it is the private one.
    pub fn space(&self, purpose: Purpose) -> Option<&str> {
        let named = self.capabilities().spaces;
        self.spaces
            .iter()
            .find(|space| match purpose {
                Purpose::Private if !named => space.kind == "local",
                Purpose::Business if !named => false,
                _ => space.purpose == purpose.key(),
            })
            .map(|space| space.space.as_str())
    }

    /// The purposes of spaces this program knows nothing about, in the words
    /// of the Wabe.
    pub fn unknown_purposes(&self) -> Vec<String> {
        self.spaces
            .iter()
            .map(|space| &space.purpose)
            .filter(|purpose| !purpose.is_empty())
            .filter(|purpose| !Purpose::ALL.iter().any(|known| known.key() == *purpose))
            .cloned()
            .collect()
    }

    /// Turns the connection into the stream of changes of `space`.
    pub fn subscribe(self, space: &str) -> Result<Events, LinkError> {
        self.link.subscribe(space)
    }

    /// The lists in their order, without the trash.
    pub fn lists(&mut self, space: &str) -> Result<Vec<ListView>, LinkError> {
        #[derive(serde::Deserialize)]
        struct Lists {
            lists: Vec<ListView>,
        }
        let answer: Lists = self.link.ask(Op::TaskListList(ListQuery {
            space: space.into(),
            trashed: false,
        }))?;
        Ok(answer.lists)
    }

    pub fn create_list(&mut self, space: &str, name: &str) -> Result<ListView, LinkError> {
        let written: ListWritten = self.link.ask(Op::TaskListCreate(ListCreate {
            space: space.into(),
            name: name.into(),
            sort_key: None,
        }))?;
        Ok(written.list)
    }

    pub fn rename_list(
        &mut self,
        space: &str,
        list_id: &str,
        name: &str,
    ) -> Result<ListView, LinkError> {
        if !self.capabilities().edit_lists {
            return Err(LinkError::NotSupported);
        }
        let written: ListWritten = self.link.ask(Op::TaskListUpdate(ListUpdate {
            space: space.into(),
            list_id: list_id.into(),
            name: Some(name.into()),
            ..ListUpdate::default()
        }))?;
        Ok(written.list)
    }

    /// Puts a list next to another one of the same space.
    pub fn reorder_list(
        &mut self,
        space: &str,
        list_id: &str,
        neighbour: Neighbour,
    ) -> Result<ListView, LinkError> {
        if !self.capabilities().spaces {
            return Err(LinkError::NotSupported);
        }
        let (after, before) = neighbour.fields();
        let written: ListWritten = self.link.ask(Op::TaskListUpdate(ListUpdate {
            space: space.into(),
            list_id: list_id.into(),
            after,
            before,
            ..ListUpdate::default()
        }))?;
        Ok(written.list)
    }

    /// The first list, as the command line of a Wabe up to 0.14.0 takes it for
    /// the base list. If there is none yet, it is made.
    fn first_list(&mut self, space: &str) -> Result<ListView, LinkError> {
        match self.lists(space)?.into_iter().next() {
            Some(first) => Ok(first),
            None => self.create_list(space, mail_texts::task_list_base()),
        }
    }

    /// One page of a list, only open or only finished tasks. The page says how
    /// it is ordered: by hand while urgency is switched off, whatever was
    /// asked for.
    pub fn tasks(
        &mut self,
        space: &str,
        list_id: &str,
        done: bool,
        order: TaskOrder,
        after: Option<String>,
    ) -> Result<TaskPage, LinkError> {
        let sort = match order {
            // The word itself is unknown to a Wabe without `records_3`; there
            // every page is ordered by hand.
            TaskOrder::Urgency if self.capabilities().details => Some(Sort::Urgency),
            _ => None,
        };
        self.link.ask(Op::TaskQuery(TaskQuery {
            space: space.into(),
            list_id: Some(list_id.into()),
            done: Some(done),
            after,
            sort,
            ..TaskQuery::default()
        }))
    }

    /// How many open tasks each list of the space has.
    pub fn open_counts(&mut self, space: &str) -> Result<HashMap<String, usize>, LinkError> {
        let mut counts = HashMap::new();
        let mut after: Option<String> = None;
        loop {
            let page: TaskPage = self.link.ask(Op::TaskQuery(TaskQuery {
                space: space.into(),
                done: Some(false),
                after: after.clone(),
                ..TaskQuery::default()
            }))?;
            for list_id in page.tasks.into_iter().filter_map(|task| task.list_id) {
                *counts.entry(list_id).or_default() += 1;
            }
            if page.next.is_none() || page.next == after {
                return Ok(counts);
            }
            after = page.next;
        }
    }

    /// Every task of a list, page after page.
    pub fn all_tasks(
        &mut self,
        space: &str,
        list_id: &str,
        done: bool,
        order: TaskOrder,
    ) -> Result<TaskPage, LinkError> {
        let mut whole = self.tasks(space, list_id, done, order, None)?;
        while let Some(after) = whole.next.take() {
            let page = self.tasks(space, list_id, done, order, Some(after.clone()))?;
            whole.tasks.extend(page.tasks);
            // The same mark again would never end.
            whole.next = page.next.filter(|next| *next != after);
        }
        Ok(whole)
    }

    /// One task, with the parts of its urgency.
    pub fn task(&mut self, space: &str, task_id: &str) -> Result<TaskView, LinkError> {
        self.link.ask(Op::TaskGet(OneTask {
            space: space.into(),
            task_id: task_id.into(),
        }))
    }

    /// Without a list the task goes into the base list. The Wabe makes that
    /// one itself if it is missing, so that two programs that write the first
    /// task at the same moment meet in one list.
    pub fn create_task(
        &mut self,
        space: &str,
        list_id: Option<&str>,
        title: &str,
    ) -> Result<TaskView, LinkError> {
        let list_id = match list_id {
            Some(id) => Some(id.to_owned()),
            None if self.capabilities().spaces => None,
            None => Some(self.first_list(space)?.id),
        };
        let written: TaskWritten = self.link.ask(Op::TaskCreate(TaskCreate {
            space: space.into(),
            list_id,
            title: title.into(),
            ..TaskCreate::default()
        }))?;
        Ok(written.task)
    }

    pub fn change_task(
        &mut self,
        space: &str,
        task_id: &str,
        change: TaskChange,
    ) -> Result<TaskView, LinkError> {
        let can = self.capabilities();
        let known = match change {
            TaskChange::Status(_) | TaskChange::Priority(_) => can.details,
            // An older Wabe wants a finished sort key, and only the Wabe
            // knows how to reckon one.
            TaskChange::Reorder(_) | TaskChange::ToList(_) => can.spaces,
            _ => true,
        };
        if !known {
            return Err(LinkError::NotSupported);
        }
        let mut update = TaskUpdate {
            space: space.into(),
            task_id: task_id.into(),
            ..TaskUpdate::default()
        };
        // One change per request, so `done` and `status` never meet: the Wabe
        // refuses both together.
        match change {
            TaskChange::Done(done) => update.done = Some(done),
            TaskChange::Status(status) => update.status = Some(status),
            TaskChange::Title(title) => update.title = Some(title),
            TaskChange::Notes(notes) => update.notes = Some(notes),
            TaskChange::Due(due) => update.due = set_or_clear(due),
            TaskChange::Priority(priority) => update.priority = set_or_clear(priority),
            TaskChange::Reorder(neighbour) => {
                return self.move_task(space, task_id, None, Some(neighbour));
            }
            TaskChange::ToList(list_id) => {
                return self.move_task(space, task_id, Some(list_id), None);
            }
        }
        let written: TaskWritten = self.link.ask(Op::TaskUpdate(update))?;
        Ok(written.task)
    }

    fn move_task(
        &mut self,
        space: &str,
        task_id: &str,
        list_id: Option<String>,
        neighbour: Option<Neighbour>,
    ) -> Result<TaskView, LinkError> {
        let (after, before) = neighbour.map_or((None, None), Neighbour::fields);
        let written: TaskWritten = self.link.ask(Op::TaskMove(TaskMove {
            space: space.into(),
            task_id: task_id.into(),
            list_id,
            sort_key: None,
            after,
            before,
        }))?;
        Ok(written.task)
    }

    /// Whether tasks of this space have an urgency. `None`: this Wabe knows
    /// none.
    pub fn urgency_on(&mut self, space: &str) -> Result<Option<bool>, LinkError> {
        if !self.capabilities().details {
            return Ok(None);
        }
        let settings: SettingsView = self.link.ask(Op::TaskSettingsGet(InSpace {
            space: space.into(),
        }))?;
        Ok(Some(settings.urgency_enabled))
    }

    /// Switches it for every list of the space.
    pub fn switch_urgency(&mut self, space: &str, on: bool) -> Result<bool, LinkError> {
        if !self.capabilities().details {
            return Err(LinkError::NotSupported);
        }
        let written: SettingsWritten = self.link.ask(Op::TaskSettingsUpdate(SettingsUpdate {
            space: space.into(),
            urgency_enabled: Some(on),
        }))?;
        Ok(written.settings.urgency_enabled)
    }
}

fn set_or_clear(value: Option<String>) -> TextChange {
    value.map_or(TextChange::Clear, TextChange::Set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeWabe;
    use serde_json::{Value, json};

    const TIME: Duration = Duration::from_secs(5);
    const LIST: &str = "01a2bd68-ed68-75cb-8d03-f0e3e0dc1d80";
    const TASK: &str = "01a2bd69-0f3c-7a51-b1a6-5d0c2e4f8a90";

    /// The task of docs/protocol.md, "Status, priority, types and
    /// urgency".
    fn task() -> Value {
        json!({"id": TASK, "list_id": LIST, "sort_key": "a1", "title": "Belege holen",
            "notes": "", "due": "2027-01-04", "origin": null, "done": false, "trashed": false,
            "read_only": false, "updated_at": "2026-12-30T10:00:00Z", "heads": ["7a1d"],
            "status": "in_progress", "priority": "high", "parent_id": null, "type": null,
            "next": true, "depends_on": [], "created_at": "2026-12-30T10:00:00Z",
            "completed_at": null, "blocked": false, "blocking": true, "urgency": 31.4})
    }

    fn list() -> Value {
        json!({"id": LIST, "name": "Eingang", "sort_key": "a0", "trashed": false})
    }

    fn hello(features: &[&str]) -> String {
        json!({"wabe": 2, "daemon": "0.0.0", "features": features}).to_string()
    }

    /// A Wabe with the given features, someone logged in, and `more` for the
    /// requests of the test. What nobody answers is `not_found`.
    fn wabe(
        features: &[&str],
        more: impl Fn(&Value) -> Option<Value> + Send + Sync + 'static,
    ) -> FakeWabe {
        FakeWabe::with_hello(&hello(features), move |request| {
            let ok = more(request).or_else(|| match request["op"].as_str()? {
                "login.state" => Some(
                    json!({"logged_in": true, "person_id": null, "name": "Erika",
                    "since": null, "origin": "local", "registered": "Erika"}),
                ),
                "space.list" => Some(spaces()),
                _ => None,
            });
            vec![match ok {
                Some(ok) => json!({"id": request["id"], "ok": ok}).to_string(),
                None => json!({"id": request["id"],
                    "error": {"code": "not_found", "message": "Gibt es nicht"}})
                .to_string(),
            }]
        })
    }

    /// `space.list` of docs/protocol.md 0.15.0.
    fn spaces() -> Value {
        json!([{"space": "local", "kind": "local", "purpose": "private", "agents": "none"},
            {"space": "business", "kind": "local", "purpose": "business", "agents": "none"}])
    }

    const V12: &[&str] = &["connection", "records"];
    const V14: &[&str] = &["connection", "records", "records_2", "records_3"];
    const V15: &[&str] = &[
        "connection",
        "records",
        "records_2",
        "records_3",
        "spaces_2",
    ];

    fn written(request: &Value) -> Option<Value> {
        ["task.update", "task.move"]
            .contains(&request["op"].as_str()?)
            .then(|| json!({"task": task(), "changed": true}))
    }

    fn last(wabe: &FakeWabe) -> Value {
        wabe.received().pop().unwrap()
    }

    #[test]
    fn a_wabe_without_records_is_too_old() {
        let wabe = wabe(&["connection"], |_| None);
        let error = TaskSession::open(wabe.socket(), TIME).err();
        assert!(matches!(error, Some(LinkError::TooOld)), "{error:?}");
        assert_eq!(wabe.received().len(), 1, "only the hello went out");
    }

    #[test]
    fn nobody_logged_in_is_said_before_anything_is_asked() {
        let wabe = wabe(V14, |request| {
            (request["op"] == "login.state").then(|| {
                json!({"logged_in": false, "person_id": null,
                "name": null, "since": null, "origin": null, "registered": "Erika"})
            })
        });
        let error = TaskSession::open(wabe.socket(), TIME).err();
        assert!(matches!(error, Some(LinkError::NotLoggedIn)), "{error:?}");
        assert_eq!(last(&wabe)["op"], "login.state");
    }

    #[test]
    fn a_space_is_found_by_its_purpose_not_its_name() {
        // The names as they may be once a server joined, the worst case.
        let wabe = wabe(V15, |request| {
            (request["op"] == "space.list").then(|| {
                json!([{"space": "private", "kind": "team", "purpose": "club", "agents": "none"},
                    {"space": "local", "kind": "local", "purpose": "business", "agents": "none"},
                    {"space": "business", "kind": "personal", "purpose": "private",
                        "agents": "none", "mood": "new"}])
            })
        });
        let session = TaskSession::open(wabe.socket(), TIME).unwrap();
        assert_eq!(session.space(Purpose::Private), Some("business"));
        assert_eq!(session.space(Purpose::Business), Some("local"));
        assert_eq!(session.unknown_purposes(), ["club"], "said, not guessed");
    }

    #[test]
    fn up_to_0_14_there_is_no_space_for_business() {
        let wabe = wabe(V14, |request| {
            (request["op"] == "space.list")
                .then(|| json!([{"space": "local", "kind": "local", "agents": "none"}]))
        });
        let session = TaskSession::open(wabe.socket(), TIME).unwrap();
        assert_eq!(session.space(Purpose::Private), Some("local"));
        assert_eq!(session.space(Purpose::Business), None);
        assert!(session.unknown_purposes().is_empty());
    }

    /// What goes out for a task without a list.
    fn without_a_list(features: &[&str], lists: Value) -> Vec<Value> {
        let wabe = wabe(features, move |request| match request["op"].as_str()? {
            "task_list.list" => Some(json!({"lists": lists})),
            "task_list.create" => Some(json!({"list": list(), "changed": true})),
            "task.create" => Some(json!({"task": task(), "changed": true})),
            _ => None,
        });
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        let before = wabe.received().len();
        session.create_task("local", None, "Belege holen").unwrap();
        wabe.received().split_off(before)
    }

    #[test]
    fn the_wabe_itself_knows_the_base_list() {
        let sent = without_a_list(V15, json!([]));
        assert_eq!(sent.len(), 1, "never a first list of our own: {sent:?}");
        assert_eq!(sent[0]["op"], "task.create");
        assert!(sent[0].get("list_id").is_none(), "{}", sent[0]);
    }

    #[test]
    fn for_an_older_wabe_the_first_list_is_the_base_list_or_made() {
        let sent = without_a_list(V14, json!([list()]));
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1]["list_id"], LIST);

        let sent = without_a_list(V14, json!([]));
        assert_eq!(sent[1]["op"], "task_list.create");
        assert_eq!(sent[1]["name"], "Eingang");
        assert_eq!(sent[2]["list_id"], LIST);
    }

    #[test]
    fn a_dragged_task_names_its_neighbour_and_no_key() {
        let wabe = wabe(V15, written);
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        let mut sent = |change| {
            session.change_task("business", TASK, change).unwrap();
            last(&wabe)
        };
        let after = sent(TaskChange::Reorder(Neighbour::After("n".into())));
        assert_eq!(after["op"], "task.move");
        assert_eq!(after["space"], "business");
        assert_eq!(after["after"], "n");
        for field in ["before", "sort_key", "list_id"] {
            assert!(after.get(field).is_none(), "{after}");
        }
        let before = sent(TaskChange::Reorder(Neighbour::Before("n".into())));
        assert_eq!(before["before"], "n");
        assert!(before.get("after").is_none(), "{before}");
        let away = sent(TaskChange::ToList("l".into()));
        assert_eq!(away["list_id"], "l");
        for field in ["before", "after", "sort_key"] {
            assert!(away.get(field).is_none(), "{away}");
        }
    }

    #[test]
    fn a_dragged_list_names_its_neighbour_alone() {
        let wabe = wabe(V15, |request| {
            (request["op"] == "task_list.update").then(|| json!({"list": list(), "changed": true}))
        });
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        session
            .reorder_list("local", LIST, Neighbour::Before("n".into()))
            .unwrap();
        let sent = last(&wabe);
        assert_eq!(
            (&sent["list_id"], &sent["before"]),
            (&json!(LIST), &json!("n"))
        );
        assert!(
            sent.get("name").is_none() && sent.get("after").is_none(),
            "{sent}"
        );
    }

    #[test]
    fn an_older_wabe_never_hears_what_it_does_not_know() {
        let wabe = wabe(V12, |request| {
            (request["op"] == "task.list").then(|| json!({"tasks": [], "next": null}))
        });
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        let before = wabe.received().len();
        let refused = [
            session.rename_list("local", LIST, "Haushalt").err(),
            session.switch_urgency("local", false).err(),
            session
                .change_task("local", TASK, TaskChange::Status("waiting".into()))
                .err(),
            session
                .change_task("local", TASK, TaskChange::Priority(None))
                .err(),
            session
                .change_task("local", TASK, TaskChange::ToList(LIST.into()))
                .err(),
            session
                .change_task(
                    "local",
                    TASK,
                    TaskChange::Reorder(Neighbour::After("n".into())),
                )
                .err(),
            session
                .reorder_list("local", LIST, Neighbour::After("n".into()))
                .err(),
        ];
        for error in refused {
            assert!(matches!(error, Some(LinkError::NotSupported)), "{error:?}");
        }
        assert_eq!(session.urgency_on("local").unwrap(), None);
        assert_eq!(wabe.received().len(), before, "nothing went out");

        session
            .tasks("local", LIST, false, TaskOrder::Urgency, None)
            .unwrap();
        assert!(last(&wabe).get("sort").is_none(), "{}", last(&wabe));
    }

    #[test]
    fn the_checkbox_sends_done_and_the_status_goes_alone() {
        let wabe = wabe(V14, written);
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        session
            .change_task("local", TASK, TaskChange::Done(true))
            .unwrap();
        assert_eq!(last(&wabe)["done"], true);
        assert!(last(&wabe).get("status").is_none());
        session
            .change_task("local", TASK, TaskChange::Status("cancelled".into()))
            .unwrap();
        assert_eq!(last(&wabe)["status"], "cancelled");
        assert!(last(&wabe).get("done").is_none());
    }

    #[test]
    fn taking_the_due_date_away_sends_null_and_a_kept_one_nothing() {
        let wabe = wabe(V14, written);
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        session
            .change_task("local", TASK, TaskChange::Due(None))
            .unwrap();
        assert!(last(&wabe).get("due").is_some_and(Value::is_null));
        session
            .change_task("local", TASK, TaskChange::Title("Neu".into()))
            .unwrap();
        assert!(last(&wabe).get("due").is_none());
    }

    #[test]
    fn a_long_list_comes_whole_and_an_endless_one_ends() {
        let wabe = wabe(V14, |request| {
            if request["op"] != "task.list" {
                return None;
            }
            // The second page names itself as the next one.
            Some(json!({"tasks": [task()], "next": "page-2", "sort": "urgency"}))
        });
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        let whole = session
            .all_tasks("local", LIST, false, TaskOrder::Urgency)
            .unwrap();
        assert_eq!(whole.tasks.len(), 2);
        assert_eq!(last(&wabe)["after"], "page-2");
        assert_eq!(last(&wabe)["sort"], "urgency");
    }

    #[test]
    fn the_page_says_its_order_not_the_question() {
        let wabe = wabe(V14, |request| {
            (request["op"] == "task.list")
                .then(|| json!({"tasks": [], "next": null, "sort": "manual"}))
        });
        let mut session = TaskSession::open(wabe.socket(), TIME).unwrap();
        let page = session
            .tasks("local", LIST, false, TaskOrder::Urgency, None)
            .unwrap();
        assert_eq!(page.sort, Sort::Manual);
    }
}
