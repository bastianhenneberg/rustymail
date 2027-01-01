//! Against the real daemon of the Wabe, in directories of its own below the
//! temporary one. The stand-in in `src/fake.rs` answers what we believe the
//! Wabe answers; here the Wabe says it itself.
//!
//! The Wabe gives an agent nothing, and whoever starts these tests may well be
//! one. So each scene runs in a process of its own without an agent above it
//! and with a terminal, as a person sits at one (`wabe::test_support`): this
//! very test program, started again for the ignored test `the_person`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use mail_tasks::{LinkError, Neighbour, Purpose, TaskChange, TaskOrder, TaskSession, TaskView};
use wabe::daemon::Limits;
use wabe::paths::Paths;
use wabe::test_support::{TestDaemon, as_human};
use wabe_core::protocol::{ErrorCode, Login, Op};
use wabe_core::records::{Event, Sort};

const TIME: Duration = Duration::from_secs(10);
const DONE: &str = "scene played to its end";

/// Plays `scene` as a person at a fresh daemon.
fn play(scene: &str) {
    let dir = tempfile::tempdir().unwrap();
    let daemon = TestDaemon::start(Paths::under(dir.path()), Limits::default()).unwrap();
    let (ok, said) = as_human(
        dir.path(),
        &std::env::current_exe().unwrap(),
        &["--exact", "the_person", "--ignored", "--nocapture"],
        &[
            ("SCENE", PathBuf::from(scene)),
            ("SCENE_SOCKET", daemon.paths.socket()),
        ],
        "",
    );
    assert!(ok && said.contains(DONE), "{scene}: {said}");
}

#[test]
fn nobody_logged_in() {
    play("nobody_logged_in");
}

#[test]
fn a_task_from_its_title_to_its_checkbox() {
    play("task");
}

#[test]
fn the_switch_for_urgency() {
    play("urgency");
}

#[test]
fn two_spaces_that_share_nothing() {
    play("spaces");
}

#[test]
fn a_dragged_task_and_a_dragged_list_stay_where_they_were_dropped() {
    play("drag");
}

#[test]
fn a_change_of_another_program_is_heard() {
    play("events");
}

#[test]
#[ignore = "started by the other tests, as a person"]
fn the_person() {
    let (Some(scene), Some(socket)) = (std::env::var_os("SCENE"), std::env::var_os("SCENE_SOCKET"))
    else {
        return;
    };
    let socket = Path::new(&socket);
    if scene == "nobody_logged_in" {
        let error = TaskSession::open(socket, TIME).err();
        assert!(matches!(error, Some(LinkError::NotLoggedIn)), "{error:?}");
        println!("{DONE}");
        return;
    }
    let mut wabe = wabe_client::Client::connect(socket, "test", TIME).unwrap();
    wabe.ask(Op::Login(Login {
        new: Some("Erika Muster".into()),
        ..Login::default()
    }))
    .unwrap();
    let session = TaskSession::open(socket, TIME).unwrap();
    match scene.to_str().unwrap() {
        "task" => task(session),
        "urgency" => urgency(session),
        "spaces" => spaces(session),
        "drag" => drag(session),
        "events" => events(session, socket),
        other => panic!("no scene {other}"),
    }
    println!("{DONE}");
}

fn task(mut session: TaskSession) {
    assert!(session.capabilities().details);
    let space = session.space(Purpose::Private).unwrap().to_owned();
    assert!(session.lists(&space).unwrap().is_empty());

    let made = session.create_task(&space, None, "Belege holen").unwrap();
    session.create_task(&space, None, "Steuer").unwrap();
    let lists = session.lists(&space).unwrap();
    assert_eq!(lists.len(), 1, "the base list is made once");
    let base = &lists[0];
    assert!(base.base && base.name == "Eingang", "{base:?}");
    assert_eq!(made.list_id.as_ref(), Some(&base.id));
    let list = session.create_list(&space, "Haus").unwrap();
    let list = session.rename_list(&space, &list.id, "Haushalt").unwrap();
    assert_eq!(list.name, "Haushalt");

    let mut change = |change| session.change_task(&space, &made.id, change).unwrap();
    assert_eq!(
        change(TaskChange::Due(Some("2027-01-04".into())))
            .due
            .as_deref(),
        Some("2027-01-04")
    );
    assert_eq!(
        change(TaskChange::Priority(Some("high".into())))
            .priority
            .as_deref(),
        Some("high")
    );
    assert_eq!(
        change(TaskChange::Status("waiting".into())).status,
        "waiting"
    );
    assert_eq!(
        change(TaskChange::Notes("im Schrank".into())).notes,
        "im Schrank"
    );
    assert_eq!(change(TaskChange::Due(None)).due, None);
    let done = change(TaskChange::Done(true));
    assert!(done.done && done.status == "done", "{done:?}");
    assert!(!change(TaskChange::Done(false)).done, "a second click");
    assert!(
        change(TaskChange::Status("cancelled".into())).done,
        "cancelled counts as finished"
    );

    let open = session
        .all_tasks(&space, &base.id, false, TaskOrder::Urgency)
        .unwrap();
    assert_eq!(titles(&open.tasks), ["Steuer"]);
    let finished = session
        .all_tasks(&space, &base.id, true, TaskOrder::Urgency)
        .unwrap();
    assert_eq!(finished.tasks[0].title, "Belege holen");
}

fn titles(tasks: &[TaskView]) -> Vec<&str> {
    tasks.iter().map(|task| task.title.as_str()).collect()
}

fn spaces(mut session: TaskSession) {
    let [private, business] =
        Purpose::ALL.map(|purpose| session.space(purpose).unwrap().to_owned());
    assert!(session.unknown_purposes().is_empty());
    let offer = session.create_task(&business, None, "Angebot").unwrap();
    assert!(
        session.lists(&private).unwrap().is_empty(),
        "nothing of it is in the private one"
    );
    let bread = session.create_task(&private, None, "Brot").unwrap();
    assert!(session.switch_urgency(&private, true).unwrap());
    assert!(!session.switch_urgency(&business, false).unwrap());
    assert_eq!(session.urgency_on(&private).unwrap(), Some(true));
    assert_eq!(session.urgency_on(&business).unwrap(), Some(false));

    // Nothing goes from one to the other.
    let there = offer.list_id.unwrap();
    let error = session
        .change_task(&private, &bread.id, TaskChange::ToList(there))
        .unwrap_err();
    assert_eq!(error.code(), Some(ErrorCode::NotFound));
}

fn drag(mut session: TaskSession) {
    let space = session.space(Purpose::Business).unwrap().to_owned();
    let made = ["a", "b", "c"].map(|title| session.create_task(&space, None, title).unwrap());
    let [a, b, c] = made.map(|task| task.id);
    let base = session.lists(&space).unwrap().remove(0).id;
    let order = |session: &mut TaskSession| {
        let page = session
            .all_tasks(&space, &base, false, TaskOrder::Manual)
            .unwrap();
        titles(&page.tasks).concat()
    };
    assert_eq!(order(&mut session), "abc");
    for (task, neighbour, expected) in [
        (&a, Neighbour::After(c.clone()), "bca"),
        (&a, Neighbour::Before(c.clone()), "bac"),
        (&c, Neighbour::Before(b.clone()), "cba"),
    ] {
        session
            .change_task(&space, task, TaskChange::Reorder(neighbour))
            .unwrap();
        assert_eq!(order(&mut session), expected);
    }

    let other = session.create_list(&space, "Später").unwrap();
    let moved = session
        .change_task(&space, &b, TaskChange::ToList(other.id.clone()))
        .unwrap();
    assert_eq!(moved.list_id.as_ref(), Some(&other.id));
    assert_eq!(order(&mut session), "ca");

    session
        .reorder_list(&space, &other.id, Neighbour::Before(base.clone()))
        .unwrap();
    let lists = session.lists(&space).unwrap();
    assert_eq!([&lists[0].id, &lists[1].id], [&other.id, &base]);
    assert!(lists[1].base, "it stays the base list wherever it stands");
}

fn urgency(mut session: TaskSession) {
    let space = session.space(Purpose::Private).unwrap().to_owned();
    let task = session.create_task(&space, None, "Steuer").unwrap();
    let list = task.list_id.clone().unwrap();
    session
        .change_task(
            &space,
            &task.id,
            TaskChange::Priority(Some("urgent".into())),
        )
        .unwrap();
    assert_eq!(
        session.urgency_on(&space).unwrap(),
        Some(true),
        "on by default"
    );
    let shown = session.task(&space, &task.id).unwrap();
    assert!(shown.urgency.is_some());
    assert!(
        shown
            .breakdown
            .is_some_and(|parts| parts.iter().any(|p| p.factor == "priority"))
    );

    assert!(!session.switch_urgency(&space, false).unwrap());
    let shown = session.task(&space, &task.id).unwrap();
    assert!(shown.urgency.is_none() && shown.breakdown.is_none());
    let page = session
        .all_tasks(&space, &list, false, TaskOrder::Urgency)
        .unwrap();
    assert_eq!(page.sort, Sort::Manual);
}

fn events(mut session: TaskSession, socket: &Path) {
    let [private, business] =
        Purpose::ALL.map(|purpose| session.space(purpose).unwrap().to_owned());
    let mut events = TaskSession::open(socket, TIME)
        .unwrap()
        .subscribe(&business)
        .unwrap();
    session.create_task(&private, None, "Zu Hause").unwrap();
    let task = session.create_task(&business, None, "Von nebenan").unwrap();
    let heard = events.next().unwrap().unwrap();
    assert!(
        matches!(&heard, Event::Changed { space, documents, .. }
            if *space == business && documents.contains(&task.id)),
        "the first thing heard is of its own space: {heard:?}"
    );
}
