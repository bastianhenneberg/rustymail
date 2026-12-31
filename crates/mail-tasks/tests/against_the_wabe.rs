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

use mail_tasks::{LinkError, Notice, Purpose, TaskChange, TaskOrder, TaskSession};
use wabe::daemon::Limits;
use wabe::paths::Paths;
use wabe::test_support::{TestDaemon, as_human};
use wabe_core::protocol::{Login, Op};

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
        "events" => events(session, socket),
        other => panic!("no scene {other}"),
    }
    println!("{DONE}");
}

fn task(mut session: TaskSession) {
    assert!(session.capabilities().details);
    let space = session.space(Purpose::Private).unwrap().to_owned();
    assert!(session.space(Purpose::Business).is_none());
    assert!(session.lists(&space).unwrap().is_empty());

    let base = session.base_list(&space, "Eingang").unwrap();
    let again = session.base_list(&space, "Eingang").unwrap();
    assert_eq!(base.id, again.id, "the base list is made once");
    let list = session.create_list(&space, "Haus").unwrap();
    let list = session.rename_list(&space, &list.id, "Haushalt").unwrap();
    assert_eq!(list.name, "Haushalt");

    let made = session
        .create_task(&space, &base.id, "Belege holen")
        .unwrap();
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
    assert!(open.tasks.is_empty());
    let finished = session
        .all_tasks(&space, &base.id, true, TaskOrder::Urgency)
        .unwrap();
    assert_eq!(finished.tasks[0].title, "Belege holen");
}

fn urgency(mut session: TaskSession) {
    let space = session.space(Purpose::Private).unwrap().to_owned();
    let list = session.base_list(&space, "Eingang").unwrap();
    let task = session.create_task(&space, &list.id, "Steuer").unwrap();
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
        .all_tasks(&space, &list.id, false, TaskOrder::Urgency)
        .unwrap();
    assert_eq!(page.sort, wabe_core::records::Sort::Manual);
}

fn events(mut session: TaskSession, socket: &Path) {
    let space = session.space(Purpose::Private).unwrap().to_owned();
    let list = session.base_list(&space, "Eingang").unwrap();
    let mut stream = TaskSession::open(socket, TIME)
        .unwrap()
        .subscribe(&space)
        .unwrap();
    let task = session
        .create_task(&space, &list.id, "Von nebenan")
        .unwrap();
    let heard = stream.wait().unwrap();
    assert!(
        matches!(&heard, Notice::Changed { documents, .. } if documents.contains(&task.id)),
        "{heard:?}"
    );
}
