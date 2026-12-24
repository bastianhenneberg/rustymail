//! The net under the sync (#2006). The server of these tests never names new
//! mail on its own: whatever is added later is missed by the sync, for
//! whatever reason.

use super::first_hole;
use crate::backfill::tests::mail;
use crate::job_queue::tests::{Moves, Phone};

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
