//! The net under the sync (#2006). The server of these tests never names new
//! mail on its own: whatever is added later is missed by the sync, for
//! whatever reason.

use super::first_hole;
use crate::backfill::tests::mail;
use crate::job_queue::tests::{Moves, Phone, SPAM};

impl Phone {
    fn arrives_unnoticed(&self, number: u32) {
        self.server.spam.lock().unwrap().push(mail(number));
    }

    /// As after a start of the app, or a day later.
    fn check_is_due(&self) {
        self.core.gap_check.lock().unwrap().clear();
    }

    fn id_questions(&self) -> usize {
        *self.server.id_questions.lock().unwrap()
    }
}

#[tokio::test]
async fn a_missed_mail_is_found_and_fetched() {
    let phone = Phone::new(5).await;
    phone.arrives_unnoticed(6);
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 2, 3, 4, 5]);
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(phone.id_questions(), 1);
}

/// The count from the sync answers it.
#[tokio::test]
async fn a_folder_without_gap_costs_no_question() {
    let phone = Phone::new(5).await;
    for _ in 0..3 {
        phone.check_is_due();
        phone.sync().await;
    }
    assert_eq!(phone.id_questions(), 0);
}

/// Older mail that is not backfilled yet is no gap.
#[tokio::test]
async fn what_is_not_backfilled_yet_stays_at_the_server() {
    let phone = Phone::new(0).await;
    *phone.server.spam.lock().unwrap() = [10, 12].map(mail).to_vec();
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.shown(), [10, 12]);
    phone.sql("UPDATE folders SET complete = 0");
    phone.arrives_unnoticed(5);
    phone.arrives_unnoticed(11);
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.shown(), [10, 11, 12]);
}

/// #2005: at the server, but deleted here.
#[tokio::test]
async fn a_delete_on_its_way_is_no_gap() {
    let phone = Phone::new(4).await;
    *phone.server.moves.lock().unwrap() = Moves::Refused;
    phone.delete(&[2]).await;
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.id_questions(), 0, "nothing is missing");
    phone.arrives_unnoticed(5);
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 3, 4, 5]);
}

/// GreenMail with several senders: UIDNEXT already counts a mail that cannot
/// be seen yet. The next sync has it, and it is new.
#[tokio::test]
async fn a_mail_that_becomes_visible_late_comes_with_the_next_sync() {
    let phone = Phone::new(3).await;
    let old = phone.server.state();
    let changes = mail_proto::Changes {
        headers: vec![mail(1001)],
        sync_state: mail_proto::SyncState {
            uidnext: Some(1002),
            ..old
        },
        ..Default::default()
    };
    let hole = first_hole(1000, &changes);
    assert_eq!(hole, Some(1000));
    assert_eq!(first_hole(1001, &changes), None);

    phone.core.look_again("k1/j", 3).expect("noted");
    phone.arrives_unnoticed(4);
    phone.arrives_unnoticed(2000);
    phone.sync().await;
    // 2000 lies beyond the state: the next sync brings it as new mail.
    assert_eq!(phone.shown(), [1, 2, 3, 4]);
    assert_eq!(phone.id_questions(), 1);
    phone.sync().await;
    assert_eq!(phone.id_questions(), 1, "once is enough");
}

/// After a long absence the full sync brings only the newest window. The
/// block between it and what was here before must not stay out.
#[tokio::test]
async fn a_block_behind_the_newest_window_is_fetched_too() {
    let phone = Phone::new(3).await;
    phone.sql("UPDATE folders SET uidnext = 4, server_count = 3");
    *phone.server.window.lock().unwrap() = Some(2);
    for number in 4..=9 {
        phone.arrives_unnoticed(number);
    }
    phone.sync().await;
    assert_eq!(phone.shown(), (1..=9).collect::<Vec<_>>());
}

/// The same through the whole sync, on a day the check has already been done.
#[tokio::test]
async fn a_uid_the_server_only_counted_is_asked_for_again() {
    let phone = Phone::new(3).await;
    *phone.server.counted_ahead.lock().unwrap() = 1;
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 2, 3]);
    phone.arrives_unnoticed(1000);
    phone.sync().await;
    assert_eq!(phone.shown(), [1, 2, 3, 1000]);
}

/// More than one window is open. The rest comes with the next sync, even if
/// something newer is noted in between.
#[tokio::test]
async fn the_rest_of_a_big_block_is_not_forgotten() {
    let phone = Phone::new(3).await;
    phone.sql("UPDATE folders SET uidnext = 4, server_count = 3");
    *phone.server.window.lock().unwrap() = Some(2);
    for number in 4..=300 {
        phone.arrives_unnoticed(number);
    }
    phone.sync().await;
    assert_eq!(phone.shown().len(), 3 + 2 + 200);
    phone.sync().await;
    assert_eq!(phone.shown(), (1..=300).collect::<Vec<_>>());
}

/// "Too many requests" at the wrong moment: what was open stays open.
#[tokio::test]
async fn a_check_that_failed_is_made_again() {
    for noted in [Some(3), None] {
        let phone = Phone::new(3).await;
        phone.arrives_unnoticed(4);
        match noted {
            Some(uid) => phone.core.look_again("k1/j", uid).expect("noted"),
            None => phone.check_is_due(),
        }
        *phone.server.ids_withheld.lock().unwrap() = true;
        phone.sync().await;
        assert_eq!(phone.shown(), [1, 2, 3]);
        phone.sync().await;
        assert_eq!(phone.shown(), [1, 2, 3, 4], "{noted:?}");
    }
}

impl Phone {
    /// Mails 1 to 3 are here. Then the app is off, and 4 to `last` arrive,
    /// unread. The server gives out two at a time.
    pub(crate) async fn after_a_long_absence(last: u32) -> Self {
        let phone = Phone::new(3).await;
        *phone.server.batch.lock().unwrap() = Some(2);
        phone.sql("UPDATE folders SET uidnext = 4, server_count = 3");
        for number in 4..=last {
            let mut new = mail(number);
            new.flags.clear();
            phone.server.spam.lock().unwrap().push(new);
        }
        phone
    }

    fn state(&self) -> mail_store::FolderSyncState {
        let store = self.core.store().unwrap();
        store.folder_sync_state(SPAM).unwrap().expect("state")
    }
}

/// #11978: one sync brings all of it, in batches.
#[tokio::test]
async fn a_big_block_comes_with_one_sync() {
    let phone = Phone::after_a_long_absence(12).await;
    phone.sync().await;
    assert_eq!(phone.shown(), (1..=12).collect::<Vec<_>>());
    assert_eq!(phone.state().uidnext, Some(13));
}

/// The newest are there at once, and what was saved leads to the rest: a new
/// start knows no more than the database.
#[tokio::test]
async fn a_block_cut_off_goes_on_from_the_last_batch() {
    let phone = Phone::after_a_long_absence(12).await;
    *phone.server.dies_after.lock().unwrap() = Some(2);
    let cut_off = phone.core.sync(SPAM.into()).await;
    assert!(cut_off.is_err());
    assert_eq!(phone.shown(), [1, 2, 3, 4, 5, 6, 7, 11, 12]);
    assert_eq!(phone.state().uidnext, Some(8));

    *phone.server.dies_after.lock().unwrap() = None;
    phone.check_is_due();
    phone.sync().await;
    assert_eq!(phone.shown(), (1..=12).collect::<Vec<_>>());
}

/// One notification for all batches. On the first sync since the start none
/// at all, not even for the later batches.
#[tokio::test]
async fn a_big_block_rings_once_or_not_at_all() {
    for since_start in [true, false] {
        let phone = Phone::after_a_long_absence(12).await;
        phone.core.new_mail_ledger.remember_inbox("k1", SPAM);
        if since_start {
            phone.core.new_mail_ledger.forget(SPAM);
            *phone.server.dies_after.lock().unwrap() = Some(2);
            assert!(phone.core.sync(SPAM.into()).await.is_err());
            *phone.server.dies_after.lock().unwrap() = None;
        }
        phone.sync().await;
        let expected: &[usize] = if since_start { &[] } else { &[9] };
        assert_eq!(phone.rang(), expected);
    }
}

/// Everything archived, so there is nothing here to ask from; and JMAP after
/// an absence longer than the server's log. The pages down to the last sync
/// come, mail from before it stays at the server.
#[tokio::test]
async fn without_a_change_log_the_time_of_the_last_sync_counts() {
    for forgetful in [true, false] {
        let phone = Phone::after_a_long_absence(20).await;
        *phone.server.forgetful.lock().unwrap() = forgetful;
        phone.sql("DELETE FROM messages");
        if forgetful {
            phone.sql("UPDATE folders SET uidnext = NULL, uidvalidity = NULL, state = 'old'");
        }
        // Mail 10 was sent on day 10; a day of tolerance.
        let day = 24 * 60 * 60 * 1000_i64;
        phone.sql(&format!("UPDATE folders SET synced_at = {}", 12 * day));
        phone.sync().await;
        assert_eq!(phone.shown(), (11..=20).collect::<Vec<_>>());
        phone.sync().await;
        assert_eq!(phone.shown(), (11..=20).collect::<Vec<_>>());
    }
}

/// Cut off there, the old state stays, and the next sync begins again.
#[tokio::test]
async fn cut_off_without_a_change_log_the_state_stays() {
    let phone = Phone::after_a_long_absence(20).await;
    *phone.server.forgetful.lock().unwrap() = true;
    phone.sql("UPDATE folders SET uidnext = NULL, state = 'old', synced_at = 0");
    *phone.server.pages_left.lock().unwrap() = Some(3);
    assert!(phone.core.sync(SPAM.into()).await.is_err());
    assert_eq!(phone.state().state.as_deref(), Some("old"));
    assert_eq!(phone.shown().len(), 3 + 6);
    *phone.server.pages_left.lock().unwrap() = None;
    phone.sync().await;
    assert_eq!(phone.shown(), (1..=20).collect::<Vec<_>>());
    assert_eq!(phone.state().state.as_deref(), Some("20"));
}
