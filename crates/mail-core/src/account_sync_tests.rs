use crate::CoreError;
use crate::backfill::tests::{INBOX, Setup, mail};

fn folder(path: &str, role: Option<&str>) -> mail_proto::Folder {
    mail_proto::Folder {
        path: path.into(),
        name: path.into(),
        delimiter: '/',
        parent: None,
        total: 0,
        unread: 0,
        role: role.map(str::to_owned),
        uidvalidity: None,
        highestmodseq: None,
    }
}

/// Inbox, Sent, two folders that were opened before and one never opened.
async fn account() -> Setup {
    let setup = Setup::new((1..=3).map(mail).collect());
    *setup.server.listed.lock().unwrap() = vec![
        folder("Archiv", None),
        folder("INBOX", Some("inbox")),
        folder("Kunden", None),
        folder("Nie", None),
        folder("Sent", Some("sent")),
    ];
    setup.core.folders("k1".into()).await.expect("folders");
    for opened in ["k1/Archiv", INBOX, "k1/Kunden"] {
        setup.core.sync(opened.into()).await.expect("sync");
    }
    setup.server.log.lock().unwrap().clear();
    setup
}

async fn press(setup: &Setup) -> crate::Result<()> {
    setup.core.sync_account("k1".into()).await
}

async fn mark_newest(setup: &Setup) {
    let thread = setup.list().await.rows[0].thread_id.clone();
    setup
        .core
        .set_flagged(INBOX.into(), thread, true)
        .await
        .expect("flagged");
}

fn log(setup: &Setup) -> Vec<String> {
    setup.server.log.lock().unwrap().clone()
}

/// The own changes first, then the inbox, then the rest. The folder nobody
/// opened stays empty.
#[tokio::test]
async fn the_queue_first_then_the_inbox_then_the_others() {
    let setup = account().await;
    // Without network the job stays in the queue.
    *setup.server.offline.lock().unwrap() = true;
    mark_newest(&setup).await;
    *setup.server.offline.lock().unwrap() = false;
    setup.server.log.lock().unwrap().clear();
    setup.server.mails.lock().unwrap().push(mail(4));

    press(&setup).await.expect("sync");
    assert_eq!(
        log(&setup),
        [
            "flag 3",
            "read INBOX",
            "read Archiv",
            "read Kunden",
            "read Sent"
        ]
    );
    assert_eq!(setup.here(), [1, 2, 3, 4]);
    assert_eq!(setup.core.pending_jobs("k1".into()).await.unwrap(), 0);
}

/// A job gives up after `MAX_ATTEMPTS`. One press is one attempt, no matter
/// how many folders the account has.
#[tokio::test]
async fn a_failing_job_costs_one_attempt_per_press() {
    let setup = account().await;
    *setup.server.offline.lock().unwrap() = true;
    mark_newest(&setup).await;
    *setup.server.offline.lock().unwrap() = false;
    *setup.server.flags_fail.lock().unwrap() = true;
    setup.server.log.lock().unwrap().clear();

    press(&setup).await.expect("sync");
    let attempts = log(&setup).iter().filter(|line| *line == "flag 3").count();
    assert_eq!(attempts, 1);
}

/// Marked while the inbox is being read, and not at the server yet: it goes
/// there before the next folder is read.
#[tokio::test]
async fn a_change_during_the_run_is_sent_before_the_next_folder() {
    let setup = account().await;
    let core = setup.core.clone();
    *setup.server.meanwhile.lock().unwrap() = Some(Box::new(move || {
        let action = mail_sync::PendingOperation::SetFlag {
            local_id: format!("{INBOX}/2"),
            flag: "markiert".into(),
            set: true,
        };
        let payload = serde_json::to_string(&action).expect("payload");
        let store = core.store().expect("store");
        store.create_job("k1", "flagge", &payload).expect("job");
    }));
    press(&setup).await.expect("sync");
    assert_eq!(
        log(&setup),
        [
            "read INBOX",
            "flag 2",
            "read Archiv",
            "read Kunden",
            "read Sent"
        ]
    );
}

#[tokio::test]
async fn one_broken_folder_does_not_hold_up_the_others_but_is_reported() {
    let setup = account().await;
    *setup.server.broken.lock().unwrap() = Some("Archiv");
    let error = press(&setup).await.expect_err("Archiv is broken");
    assert!(matches!(error, CoreError::Unexpected { .. }), "{error:?}");
    assert_eq!(
        log(&setup),
        ["read INBOX", "read Archiv", "read Kunden", "read Sent"]
    );
}

#[tokio::test]
async fn without_a_connection_it_stops_at_once_with_the_reason() {
    let setup = account().await;
    *setup.server.offline.lock().unwrap() = true;
    let error = press(&setup).await.expect_err("offline");
    assert!(matches!(error, CoreError::Unreachable { .. }), "{error:?}");
    assert!(log(&setup).is_empty());
}

/// Deleted from another device: gone from the list, not an error.
#[tokio::test]
async fn a_folder_deleted_at_the_server_is_left_out() {
    let setup = account().await;
    let mut listed = setup.server.listed.lock().unwrap().clone();
    listed.retain(|folder| folder.path != "Kunden");
    *setup.server.listed.lock().unwrap() = listed;
    press(&setup).await.expect("sync");
    assert!(!log(&setup).contains(&"read Kunden".to_owned()));
}
