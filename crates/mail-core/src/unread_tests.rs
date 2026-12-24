use mail_proto::Flag;

use crate::backfill::tests::{INBOX, Setup, mail};

/// `total` mails, every tenth unread.
fn mailbox(total: u32) -> Setup {
    let mails = (1..=total).map(|n| {
        let mut mail = mail(n);
        if n % 10 == 0 {
            mail.flags.clear();
        }
        mail
    });
    Setup::new(mails.collect())
}

impl Setup {
    /// The number as every app reads it.
    async fn number(&self) -> u32 {
        self.core.count_unread("k1".into()).await.expect("count")[INBOX]
    }

    async fn thread_of(&self, subject: &str) -> String {
        let rows = self.list().await.rows;
        let row = rows.into_iter().find(|row| row.subject == subject);
        row.expect("in the list").thread_id
    }

    fn offline(&self, offline: bool) {
        *self.server.offline.lock().unwrap() = offline;
    }
}

/// 650 mails, 65 unread; after the first sync only 20 of those are here.
#[tokio::test]
async fn the_number_is_the_servers_and_backfill_does_not_change_it() {
    let setup = mailbox(650);
    setup.sync().await;
    assert_eq!(setup.number().await, 65);
    for _ in 0..3 {
        setup.backfill().await;
        assert_eq!(setup.number().await, 65);
    }
    assert_eq!(setup.here().len(), 650);
    setup.sync().await;
    assert_eq!(setup.number().await, 65);
}

#[tokio::test]
async fn reading_lowers_it_at_once_even_offline() {
    let setup = mailbox(650);
    setup.sync().await;
    setup.offline(true);

    let read = setup.thread_of("Mail 650").await;
    let core = &setup.core;
    core.set_seen(INBOX.into(), read.clone(), true)
        .await
        .expect("seen");
    assert_eq!(setup.server.unread_count(), 65, "the server knows nothing");
    assert_eq!(setup.number().await, 64);
    core.sync(INBOX.into()).await.expect_err("no network");
    assert_eq!(setup.number().await, 64, "a failed sync changes nothing");

    // Back again: the change is sent, both agree.
    setup.offline(false);
    setup.sync().await;
    assert_eq!(setup.server.unread_count(), 64);
    assert_eq!(setup.number().await, 64);

    core.set_seen(INBOX.into(), read, false)
        .await
        .expect("unread");
    assert_eq!(setup.number().await, 65);
}

/// Another device reads a mail that is not even here, and a new one arrives.
#[tokio::test]
async fn a_sync_brings_what_happened_elsewhere() {
    let setup = mailbox(650);
    setup.sync().await;
    {
        let mut mails = setup.server.mails.lock().unwrap();
        mails[9].flags = vec![Flag::Seen];
        mails[19].flags = vec![Flag::Seen];
        let mut new = mail(651);
        new.flags.clear();
        mails.push(new);
    }
    setup.sync().await;
    assert_eq!(setup.number().await, 64);
}

/// While a change waits in the queue, the server's number is the one from
/// before it. Taken over, it would undo the change on the screen.
#[tokio::test]
async fn a_waiting_change_is_not_overwritten() {
    let setup = mailbox(650);
    setup.sync().await;
    setup.offline(true);
    let read = setup.thread_of("Mail 650").await;
    setup
        .core
        .set_seen(INBOX.into(), read, true)
        .await
        .expect("seen");
    // Reachable again, the queue is not worked off yet.
    setup.offline(false);
    setup.core.refresh_unread("k1").await.expect("refresh");
    assert_eq!(setup.number().await, 64);
}

/// Marked while the server was counting: the answer is from before.
#[tokio::test]
async fn a_change_during_the_question_wins() {
    let setup = mailbox(650);
    setup.sync().await;
    let backend = setup.core.backend("k1").expect("backend");
    let folder = vec![(INBOX.to_owned(), "INBOX".to_owned())];
    let asked = setup.core.ask_unread(&*backend, "k1", folder).await;
    let store = setup.core.store().expect("store");
    store.save_seen("k1/INBOX/650", true).expect("seen");
    let valid = asked.expect("asked").still_valid(&store, "k1");
    assert_eq!(valid.expect("valid"), []);
}

/// A folder nobody has opened gets its number too, and the apps are told.
#[tokio::test]
async fn folders_never_opened_are_counted() {
    let setup = mailbox(650);
    let folders = [("k1/Rechnungen".to_owned(), "Rechnungen".to_owned(), '/')];
    setup
        .core
        .store()
        .expect("store")
        .save_listed_folders("k1", &folders)
        .expect("folder");
    setup.core.refresh_unread("k1").await.expect("refresh");
    let numbers = setup.core.count_unread("k1".into()).await.expect("count");
    assert_eq!(numbers["k1/Rechnungen"], 65);
}
