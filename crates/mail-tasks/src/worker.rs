//! The thread that talks to the Wabe, so that the window never waits for it.
//!
//! The app sends [`Request`]s and hears [`Update`]s. While the Wabe is away
//! the thread tries again by itself; a second one waits for the changes other
//! programs make.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use wabe_core::records::{TaskPage, TaskView};

use crate::link::{LinkError, Notice, Stopper};
use crate::session::{TaskChange, TaskOrder, TaskSession};
use crate::{Capabilities, Purpose, SpaceState, TaskState};

/// The limit for a single step with the Wabe.
const TIME: Duration = Duration::from_secs(10);
/// How long until it is tried again while the Wabe is away.
const AGAIN: Duration = Duration::from_secs(10);
/// A connection that ended sooner than this is not opened again at once.
const TOO_SHORT: Duration = Duration::from_secs(1);

const PURPOSES: [Purpose; 2] = [Purpose::Private, Purpose::Business];

/// What the app wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Do not wait any longer, try now.
    Retry,
    /// Show this list, and keep it up to date from now on.
    Open {
        purpose: Purpose,
        list_id: String,
        order: TaskOrder,
    },
    /// `number` is the one of [`crate::TaskBoard::begin`].
    Change {
        number: u64,
        purpose: Purpose,
        task_id: String,
        change: TaskChange,
    },
    /// Without a list: into the base list, which is made if there is none.
    CreateTask {
        purpose: Purpose,
        list_id: Option<String>,
        title: String,
    },
    CreateList {
        purpose: Purpose,
        name: String,
    },
    RenameList {
        purpose: Purpose,
        list_id: String,
        name: String,
    },
    /// The task with the parts of its urgency.
    Explain {
        purpose: Purpose,
        task_id: String,
    },
    SwitchUrgency {
        purpose: Purpose,
        on: bool,
    },
}

/// What the app hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    Online(Capabilities),
    /// No tasks at all, and why. The thread tries on by itself.
    Offline(TaskState),
    Space(Purpose, SpaceState),
    Tasks {
        list_id: String,
        open: TaskPage,
        finished: TaskPage,
    },
    Confirmed {
        number: u64,
        task: Box<TaskView>,
    },
    Refused {
        number: u64,
        task_id: String,
        why: TaskState,
    },
    TaskCreated(Box<TaskView>),
    /// The title comes back, so that nobody types it twice.
    TaskNotCreated {
        title: String,
        why: TaskState,
    },
    ListCreated {
        list_id: String,
    },
    Explained(Box<TaskView>),
    /// Something without a row of its own did not go through.
    Failed(TaskState),
}

enum Message {
    App(Request),
    /// Another program changed something.
    Changed,
    /// The stream of the connection with this number is over.
    StreamEnded(u64),
    Quit,
}

/// The thread. Dropping it ends it.
pub struct TaskWorker {
    messages: Sender<Message>,
}

impl TaskWorker {
    /// `heard` is called on the thread of the worker.
    pub fn start(socket: PathBuf, heard: impl Fn(Update) + Send + 'static) -> Self {
        Self::with_times(socket, TIME, AGAIN, heard)
    }

    fn with_times(
        socket: PathBuf,
        time: Duration,
        again: Duration,
        heard: impl Fn(Update) + Send + 'static,
    ) -> Self {
        let (messages, incoming) = channel();
        let run = Run {
            socket,
            time,
            again,
            heard: Box::new(heard),
            messages: messages.clone(),
            incoming,
            open: None,
            connection: 0,
            offline: None,
        };
        let thread = std::thread::Builder::new().name("rustymail-tasks".into());
        if let Err(error) = thread.spawn(move || run.until_the_end()) {
            tracing::error!(%error, "no thread for the tasks");
        }
        Self { messages }
    }

    pub fn send(&self, request: Request) {
        // The thread only ends with this value; without it there is nobody
        // to tell.
        let _ = self.messages.send(Message::App(request));
    }
}

impl Drop for TaskWorker {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Quit);
    }
}

/// The list the app shows.
struct Open {
    purpose: Purpose,
    list_id: String,
    order: TaskOrder,
}

/// How a connection ended.
enum End {
    Quit,
    /// The Wabe is away.
    Lost(LinkError),
    /// It is there, but everything has to be read again.
    Again,
}

struct Run {
    socket: PathBuf,
    time: Duration,
    again: Duration,
    heard: Box<dyn Fn(Update) + Send>,
    messages: Sender<Message>,
    incoming: Receiver<Message>,
    open: Option<Open>,
    connection: u64,
    /// What was said last, so that a state is not said every ten seconds.
    offline: Option<TaskState>,
}

/// Ends the threads that wait for changes.
struct Streams(Vec<Stopper>);

impl Drop for Streams {
    fn drop(&mut self) {
        for stopper in &self.0 {
            stopper.stop();
        }
    }
}

impl Run {
    fn until_the_end(mut self) {
        loop {
            let begun = Instant::now();
            let pause = match self.connected() {
                End::Quit => return,
                End::Again if begun.elapsed() >= TOO_SHORT => continue,
                End::Again => TOO_SHORT.min(self.again),
                End::Lost(error) => {
                    let state = TaskState::from(&error);
                    if self.offline.as_ref() != Some(&state) {
                        tracing::info!(%error, "no tasks");
                        self.offline = Some(state.clone());
                        (self.heard)(Update::Offline(state));
                    }
                    self.again
                }
            };
            if !self.wait(pause) {
                return;
            }
        }
    }

    /// Waits `pause` or until the app wants it sooner. `false`: it is over.
    fn wait(&mut self, pause: Duration) -> bool {
        let until = Instant::now() + pause;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.incoming.recv_timeout(left) {
                Err(RecvTimeoutError::Timeout) | Ok(Message::App(Request::Retry)) => return true,
                Err(RecvTimeoutError::Disconnected) | Ok(Message::Quit) => return false,
                Ok(Message::Changed | Message::StreamEnded(_)) => {}
                Ok(Message::App(request)) => {
                    let why = self.offline.clone().unwrap_or(TaskState::NotAnswering);
                    self.turn_down(request, why);
                }
            }
        }
    }

    /// Answers a request that could not be carried out.
    fn turn_down(&mut self, request: Request, why: TaskState) {
        match request {
            Request::Open {
                purpose,
                list_id,
                order,
            } => {
                self.open = Some(Open {
                    purpose,
                    list_id,
                    order,
                });
            }
            Request::Change {
                number, task_id, ..
            } => (self.heard)(Update::Refused {
                number,
                task_id,
                why,
            }),
            Request::CreateTask { title, .. } => {
                (self.heard)(Update::TaskNotCreated { title, why });
            }
            Request::CreateList { .. }
            | Request::RenameList { .. }
            | Request::SwitchUrgency { .. } => (self.heard)(Update::Failed(why)),
            Request::Explain { .. } | Request::Retry => {}
        }
    }

    /// One connection, from the hello to its end.
    fn connected(&mut self) -> End {
        let mut session = match TaskSession::open(&self.socket, self.time) {
            Ok(session) => session,
            Err(error) => return End::Lost(error),
        };
        self.connection += 1;
        // First listen, then read: what changes in between is not missed.
        let _streams = match self.listen(&session) {
            Ok(streams) => streams,
            Err(error) => return End::Lost(error),
        };
        (self.heard)(Update::Online(session.capabilities()));
        if let Err(error) = self.read(&mut session) {
            return End::Lost(error);
        }
        self.offline = None;

        while let Ok(first) = self.incoming.recv() {
            let mut read_again = false;
            let mut next = Some(first);
            while let Some(message) = next {
                match message {
                    Message::Quit => return End::Quit,
                    Message::StreamEnded(connection) if connection == self.connection => {
                        return End::Again;
                    }
                    Message::StreamEnded(_) => {}
                    Message::Changed => read_again = true,
                    Message::App(request) => match self.carry_out(&mut session, request) {
                        Ok(changed) => read_again |= changed,
                        Err(error) => return End::Lost(error),
                    },
                }
                // Ten changes in a row are read once.
                next = self.incoming.try_recv().ok();
            }
            if read_again && let Err(error) = self.read(&mut session) {
                return End::Lost(error);
            }
        }
        End::Quit
    }

    /// A thread for each space that waits for changes.
    fn listen(&self, session: &TaskSession) -> Result<Streams, LinkError> {
        let mut streams = Streams(Vec::new());
        for space in PURPOSES
            .into_iter()
            .filter_map(|purpose| session.space(purpose))
        {
            let mut stream = TaskSession::open(&self.socket, self.time)?.subscribe(space)?;
            streams.0.push(stream.stopper().map_err(LinkError::Io)?);
            let (messages, connection) = (self.messages.clone(), self.connection);
            std::thread::Builder::new()
                .name("rustymail-tasks-changes".into())
                .spawn(move || {
                    while let Ok(Notice::Changed { .. }) = stream.wait() {
                        if messages.send(Message::Changed).is_err() {
                            return;
                        }
                    }
                    let _ = messages.send(Message::StreamEnded(connection));
                })
                .map_err(LinkError::Io)?;
        }
        Ok(streams)
    }

    /// Reads the lists of every space and the tasks of the open list. An
    /// error comes back only if the connection is gone; one space that is
    /// damaged leaves the other.
    fn read(&mut self, session: &mut TaskSession) -> Result<(), LinkError> {
        for purpose in PURPOSES {
            let state = match session.space(purpose).map(str::to_owned) {
                None => SpaceState::Missing,
                Some(space) => match read_space(session, purpose, &space) {
                    Ok(state) => state,
                    Err(error) if is_gone(&error) => return Err(error),
                    Err(error) => SpaceState::Unavailable(TaskState::from(&error)),
                },
            };
            (self.heard)(Update::Space(purpose, state));
        }
        self.read_open(session)
    }

    fn read_open(&mut self, session: &mut TaskSession) -> Result<(), LinkError> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let Some(space) = session.space(open.purpose).map(str::to_owned) else {
            return Ok(());
        };
        let mut page = |done| session.all_tasks(&space, &open.list_id, done, open.order);
        match page(false).and_then(|first| Ok((first, page(true)?))) {
            Ok((first, finished)) => (self.heard)(Update::Tasks {
                list_id: open.list_id.clone(),
                open: first,
                finished,
            }),
            Err(error) if is_gone(&error) => return Err(error),
            // The list was thrown away meanwhile; the lists just read say so.
            Err(error) if error.code() == Some("not_found") => {}
            Err(error) => (self.heard)(Update::Failed(TaskState::from(&error))),
        }
        Ok(())
    }

    /// Does what the app wants. `true`: read again. An error comes back only
    /// if the connection is gone; the request is answered in any case.
    fn carry_out(
        &mut self,
        session: &mut TaskSession,
        request: Request,
    ) -> Result<bool, LinkError> {
        match self.try_out(session, &request) {
            Ok(changed) => Ok(changed),
            Err(error) => {
                self.turn_down(request, TaskState::from(&error));
                if is_gone(&error) {
                    Err(error)
                } else {
                    Ok(false)
                }
            }
        }
    }

    fn try_out(&mut self, session: &mut TaskSession, request: &Request) -> Result<bool, LinkError> {
        let space = |session: &TaskSession, purpose| {
            session
                .space(purpose)
                .map(str::to_owned)
                .ok_or(LinkError::NotSupported)
        };
        match request {
            Request::Retry => return Ok(true),
            Request::Open {
                purpose,
                list_id,
                order,
            } => {
                self.open = Some(Open {
                    purpose: *purpose,
                    list_id: list_id.clone(),
                    order: *order,
                });
                self.read_open(session)?;
                return Ok(false);
            }
            Request::Change {
                number,
                purpose,
                task_id,
                change,
            } => {
                let space = space(session, *purpose)?;
                let task = session.change_task(&space, task_id, change.clone())?;
                (self.heard)(Update::Confirmed {
                    number: *number,
                    task: Box::new(task),
                });
            }
            Request::CreateTask {
                purpose,
                list_id,
                title,
            } => {
                let space = space(session, *purpose)?;
                let list_id = match list_id {
                    Some(id) => id.clone(),
                    None => session.base_list(&space, mail_texts::task_list_base())?.id,
                };
                let task = session.create_task(&space, &list_id, title)?;
                (self.heard)(Update::TaskCreated(Box::new(task)));
            }
            Request::CreateList { purpose, name } => {
                let space = space(session, *purpose)?;
                let list_id = session.create_list(&space, name)?.id;
                (self.heard)(Update::ListCreated { list_id });
            }
            Request::RenameList {
                purpose,
                list_id,
                name,
            } => {
                let space = space(session, *purpose)?;
                session.rename_list(&space, list_id, name)?;
            }
            Request::Explain { purpose, task_id } => {
                let space = space(session, *purpose)?;
                let task = session.task(&space, task_id)?;
                (self.heard)(Update::Explained(Box::new(task)));
                return Ok(false);
            }
            Request::SwitchUrgency { purpose, on } => {
                let space = space(session, *purpose)?;
                session.switch_urgency(&space, *on)?;
            }
        }
        Ok(true)
    }
}

fn read_space(
    session: &mut TaskSession,
    purpose: Purpose,
    space: &str,
) -> Result<SpaceState, LinkError> {
    let lists = session.lists(space)?;
    let open: HashMap<String, usize> = session.open_counts(space)?;
    let urgency = match session.urgency_on(space) {
        // Settings nobody can read count as switched on.
        Err(error) if error.code() == Some("settings_unreadable") => Some(true),
        other => other?,
    };
    Ok(SpaceState::ready(purpose, lists, &open, urgency))
}

/// Whether the connection is of no more use. An error the Wabe itself sent
/// leaves it as it is.
fn is_gone(error: &LinkError) -> bool {
    match error {
        LinkError::Refused { .. } | LinkError::NotSupported => false,
        LinkError::NotRunning
        | LinkError::NotAnswering
        | LinkError::TooOld
        | LinkError::NotLoggedIn
        | LinkError::NotUnderstood
        | LinkError::OutsideTests(_)
        | LinkError::Io(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeWabe;
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    const LIST: &str = "01a2bd68-ed68-75cb-8d03-f0e3e0dc1d80";
    const TASK: &str = "01a2bd69-0f3c-7a51-b1a6-5d0c2e4f8a90";
    /// Nobody waits that long: what comes later than this never comes.
    const LONG: Duration = Duration::from_secs(20);
    const SOON: Duration = Duration::from_millis(50);

    fn task(done: bool) -> Value {
        json!({"id": TASK, "list_id": LIST, "sort_key": "a1", "title": "Belege holen",
            "notes": "", "due": null, "done": done, "trashed": false, "read_only": false,
            "updated_at": null, "heads": []})
    }

    /// A Wabe with one list and one task. `more` answers first.
    fn wabe(more: impl Fn(&Value) -> Option<Vec<Value>> + Send + Sync + 'static) -> FakeWabe {
        FakeWabe::start(move |request| {
            let id = request["id"].clone();
            if let Some(lines) = more(request) {
                return lines
                    .into_iter()
                    .map(|mut line| {
                        if line.get("event").is_none() {
                            line["id"] = id.clone();
                        }
                        line.to_string()
                    })
                    .collect();
            }
            let ok = match request["op"].as_str().unwrap_or_default() {
                "login.state" => json!({"logged_in": true, "person_id": null, "name": "Erika",
                    "since": null, "origin": "local", "registered": "Erika"}),
                "space.list" => json!([{"space": "local", "kind": "local", "agents": "none"}]),
                "task_list.list" => json!({"lists": [{"id": LIST, "name": "Eingang",
                    "sort_key": "a0", "trashed": false}]}),
                "task_settings.get" => json!({"urgency_enabled": true, "document": "x"}),
                "task.list" if request["done"] == true => json!({"tasks": [], "next": null}),
                "task.list" => json!({"tasks": [task(false)], "next": null, "sort": "urgency"}),
                "task.update" => json!({"task": task(true), "changed": true}),
                "events.subscribe" => json!({"seq": 1, "documents": [], "gap": false}),
                _ => {
                    return vec![
                        json!({"id": id, "error": {"code": "not_found", "message": "Fehlt"}})
                            .to_string(),
                    ];
                }
            };
            vec![json!({"id": id, "ok": ok}).to_string()]
        })
    }

    struct Ear(Receiver<Update>);

    impl Ear {
        /// The next update `wanted` says something to.
        fn until<T>(&self, wanted: impl Fn(&Update) -> Option<T>) -> T {
            loop {
                let update = self.0.recv_timeout(LONG).expect("no such update came");
                if let Some(found) = wanted(&update) {
                    return found;
                }
            }
        }
    }

    fn start(socket: PathBuf) -> (TaskWorker, Ear) {
        let (heard, ear) = channel();
        let worker = TaskWorker::with_times(socket, LONG, SOON, move |update| {
            let _ = heard.send(update);
        });
        (worker, Ear(ear))
    }

    fn open_list(worker: &TaskWorker) {
        worker.send(Request::Open {
            purpose: Purpose::Private,
            list_id: LIST.into(),
            order: TaskOrder::Urgency,
        });
    }

    fn tick() -> Request {
        Request::Change {
            number: 7,
            purpose: Purpose::Private,
            task_id: TASK.into(),
            change: TaskChange::Done(true),
        }
    }

    #[test]
    fn it_brings_the_lists_with_their_counts_and_the_open_list() {
        let wabe = wabe(|_| None);
        let (worker, ear) = start(wabe.socket().into());
        let space = ear.until(|update| match update {
            Update::Space(Purpose::Private, state) => Some(state.clone()),
            _ => None,
        });
        let SpaceState::Ready { lists, urgency } = space else {
            panic!("{space:?}");
        };
        assert_eq!((lists[0].name.as_str(), lists[0].open), ("Eingang", 1));
        assert_eq!(urgency, Some(true));
        ear.until(|update| {
            (*update == Update::Space(Purpose::Business, SpaceState::Missing)).then_some(())
        });
        open_list(&worker);
        let title = ear.until(|update| match update {
            Update::Tasks { open, .. } => Some(open.tasks[0].title.clone()),
            _ => None,
        });
        assert_eq!(title, "Belege holen");
    }

    #[test]
    fn a_wabe_that_comes_later_is_found_without_a_click() {
        let there = Arc::new(AtomicBool::new(false));
        let logged_in = Arc::clone(&there);
        let wabe = wabe(move |request| {
            (request["op"] == "login.state" && !logged_in.load(Ordering::SeqCst)).then(|| {
                vec![
                    json!({"ok": {"logged_in": false, "person_id": null, "name": null,
                    "since": null, "origin": null, "registered": null}}),
                ]
            })
        });
        let (_worker, ear) = start(wabe.socket().into());
        ear.until(|update| (*update == Update::Offline(TaskState::NotLoggedIn)).then_some(()));
        std::thread::sleep(SOON * 5);
        there.store(true, Ordering::SeqCst);
        let mut said_again = 0;
        loop {
            match ear.0.recv_timeout(LONG).unwrap() {
                Update::Offline(_) => said_again += 1,
                Update::Online(_) => break,
                _ => {}
            }
        }
        assert_eq!(said_again, 0, "the same state is said once");
    }

    #[test]
    fn no_wabe_answers_a_click_all_the_same() {
        let wabe = wabe(|_| None);
        let nobody = wabe.socket().with_file_name("nobody.sock");
        let (worker, ear) = start(nobody);
        worker.send(tick());
        worker.send(Request::CreateTask {
            purpose: Purpose::Private,
            list_id: None,
            title: "Brot".into(),
        });
        ear.until(|update| {
            (*update
                == Update::Refused {
                    number: 7,
                    task_id: TASK.into(),
                    why: TaskState::NotRunning,
                })
            .then_some(())
        });
        let title = ear.until(|update| match update {
            Update::TaskNotCreated { title, .. } => Some(title.clone()),
            _ => None,
        });
        assert_eq!(title, "Brot");
    }

    #[test]
    fn a_refused_change_keeps_the_connection() {
        let wabe = wabe(|request| {
            (request["op"] == "task.update")
                .then(|| vec![json!({"error": {"code": "read_only", "message": "Zu neu"}})])
        });
        let (worker, ear) = start(wabe.socket().into());
        worker.send(tick());
        let why = ear.until(|update| match update {
            Update::Refused { why, .. } => Some(why.clone()),
            _ => None,
        });
        assert_eq!(why, TaskState::ReadOnly);
        open_list(&worker);
        ear.until(|update| matches!(update, Update::Tasks { .. }).then_some(()));
        let hellos = wabe.received().iter().filter(|l| l["wabe"] == 2).count();
        assert_eq!(hellos, 2, "one connection to ask, one for the changes");
    }

    #[test]
    fn a_wabe_that_hangs_up_on_a_click_answers_it_and_is_found_again() {
        let once = Mutex::new(true);
        let wabe = FakeWabe::start({
            let inner = wabe(|_| None);
            move |request| {
                // Everything but the first tick is what the usual Wabe says.
                if request["op"] == "task.update" && std::mem::take(&mut *once.lock().unwrap()) {
                    return vec![FakeWabe::CLOSE.into()];
                }
                inner.answer(request)
            }
        });
        let (worker, ear) = start(wabe.socket().into());
        worker.send(tick());
        let why = ear.until(|update| match update {
            Update::Refused { why, .. } => Some(why.clone()),
            _ => None,
        });
        assert_eq!(why, TaskState::NotAnswering);
        ear.until(|update| matches!(update, Update::Online(_)).then_some(()));
        worker.send(tick());
        ear.until(|update| matches!(update, Update::Confirmed { number: 7, .. }).then_some(()));
    }

    #[test]
    fn a_change_of_another_program_reads_the_open_list_again() {
        let wabe = wabe(|request| {
            (request["op"] == "events.subscribe").then(|| {
                vec![
                    json!({"ok": {"seq": 1, "documents": [], "gap": false}}),
                    json!({"event": "records.changed", "space": "local", "seq": 2,
                        "documents": [TASK]}),
                ]
            })
        });
        let (_worker, ear) = start(wabe.socket().into());
        for _ in 0..2 {
            ear.until(|update| matches!(update, Update::Space(Purpose::Private, _)).then_some(()));
        }
    }

    #[test]
    fn one_damaged_space_is_said_at_that_space() {
        let wabe = wabe(|request| {
            (request["op"] == "task_list.list")
                .then(|| vec![json!({"error": {"code": "damaged", "message": "Kaputt"}})])
        });
        let (_worker, ear) = start(wabe.socket().into());
        let state = ear.until(|update| match update {
            Update::Space(Purpose::Private, state) => Some(state.clone()),
            _ => None,
        });
        assert_eq!(state, SpaceState::Unavailable(TaskState::Damaged));
    }
}
