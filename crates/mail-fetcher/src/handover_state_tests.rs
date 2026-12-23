use super::*;
use crate::test_mailbox::{Fault, TestMailbox};

fn mail(uid: u32) -> InboxMail {
    InboxMail {
        id: uid.to_string(),
        fingerprint: format!("m{uid}"),
    }
}

fn position(cursor: u32, pending: &[u32], known: &[u32]) -> InboxPosition {
    InboxPosition {
        path: "INBOX".into(),
        uidvalidity: Some(7),
        cursor: Some(cursor.to_string()),
        pending: pending.iter().map(|uid| mail(*uid)).collect(),
        known: known
            .iter()
            .map(|uid| (uid.to_string(), format!("m{uid}")))
            .collect(),
    }
}

fn uids(mails: &[InboxMail]) -> Vec<u32> {
    mails.iter().map(|m| m.id.parse().unwrap()).collect()
}

/// The value is stored at the server: its German field names stay.
#[test]
fn the_state_survives_the_way_through_the_server() {
    // 3 is missing from the inbox, 6 is done, 9 in flight.
    let old = position(10, &[2, 4, 5, 7, 8, 9], &[1, 6]);
    let state = HandoverState::from_position(&old, |id| id == "9").unwrap();
    assert_eq!(state.to_value(), "bestand=7 bis=10 offen=2:5,7:8 unklar=9");
    assert_eq!(HandoverState::from_value(&state.to_value()), Some(state));

    let empty = HandoverState::from_position(&position(1, &[], &[]), |_| false).unwrap();
    assert_eq!(HandoverState::from_value(&empty.to_value()), Some(empty));
    for broken in [
        "",
        "bestand=7",
        "bestand=7 bis=9 offen=2 unklar=",
        "bestand=7 bis=9 offen=",
    ] {
        assert_eq!(HandoverState::from_value(broken), None, "{broken}");
    }
}

/// Thousands of pending mails after a long outage fit into one line.
#[test]
fn many_pending_stay_small() {
    let pending: Vec<u32> = (100..20_000).collect();
    let known: Vec<u32> = (1..100).collect();
    let state =
        HandoverState::from_position(&position(20_000, &pending, &known), |_| false).unwrap();
    assert_eq!(state.pending, [(100, 19_999)]);
}

#[test]
fn without_uids_there_is_no_state() {
    let mut jmap = position(3, &[], &[]);
    jmap.uidvalidity = None;
    assert_eq!(HandoverState::from_position(&jmap, |_| false), None);
    assert_eq!(
        HandoverState::from_position(&InboxPosition::default(), |_| false),
        None
    );
}

#[test]
fn the_new_device_only_catches_up_on_what_stayed_pending() {
    let old = position(10, &[4, 5, 8, 9], &[1, 2, 6, 7]);
    let state = HandoverState::from_position(&old, |id| id == "8").unwrap();
    // The old one never saw 11 and 12. Someone has deleted 5 in the meantime.
    let mut new = position(13, &[], &[1, 2, 4, 6, 7, 8, 9, 11, 12]);
    let unclear = apply(&state, &mut new).unwrap();
    assert_eq!(uids(&new.pending), [4, 9, 11, 12]);
    assert_eq!(uids(&unclear), [8]);
    let mut done: Vec<u32> = new.known.keys().map(|k| k.parse().unwrap()).collect();
    done.sort_unstable();
    assert_eq!(done, [1, 2, 6, 7, 8]);
    assert_eq!(new.pending[0].fingerprint, "m4");
}

#[test]
fn a_state_for_other_uids_does_not_count() {
    let mut state = HandoverState::from_position(&position(3, &[], &[1]), |_| false).unwrap();
    state.uidvalidity = 8;
    let mut new = position(9, &[], &[1, 5]);
    let before = new.clone();
    assert_eq!(apply(&state, &mut new), None);
    assert_eq!(new, before);
}

/// B took over from A and did not get to fetch anything itself. Then what A
/// left counts for C.
#[tokio::test]
async fn the_youngest_predecessor_with_a_state_counts() {
    let mail = TestMailbox::new();
    let predecessors = ["b".to_owned(), "a".to_owned()];
    let inherit_from =
        async |position: &mut InboxPosition| inherit(&mail, &predecessors, position).await.unwrap();
    let mut new = position(6, &[], &[1, 2, 3, 4, 5]);
    assert_eq!(inherit_from(&mut new).await, Inheritance::NoState);

    let from_a = HandoverState::from_position(&position(4, &[], &[1, 2, 3]), |_| false).unwrap();
    store(&mail, "a", &from_a).await.unwrap();
    let caught_up = |pending| Inheritance::State {
        pending,
        unclear: Vec::new(),
    };
    assert_eq!(inherit_from(&mut new.clone()).await, caught_up(2));

    let from_b = HandoverState::from_position(&position(5, &[], &[1, 2, 3, 4]), |_| false).unwrap();
    store(&mail, "b", &from_b).await.unwrap();
    assert_eq!(inherit_from(&mut new).await, caught_up(1));
    assert_eq!(uids(&new.pending), [5]);
}

#[tokio::test]
async fn only_whoever_was_superseded_leaves_something() {
    let mail = TestMailbox::new();
    let state = HandoverState::from_position(&position(4, &[], &[1]), |_| false).unwrap();
    let there = async || mail.account_metadata("stand-a").await.unwrap() != AccountMetadata::Empty;
    store(&mail, "a", &state).await.unwrap();
    // Switched off: nobody inherits.
    hand_over(&mail, "a", Some(&state)).await.unwrap();
    assert!(!there().await);
    // Another device's claim, under the stored key.
    mail.set_account_metadata("abholer", Some("kennung=b"))
        .await
        .unwrap();
    hand_over(&mail, "a", Some(&state)).await.unwrap();
    assert!(there().await);
}

#[tokio::test]
async fn a_fault_is_not_no_state() {
    let mail = TestMailbox::new();
    mail.inject(Fault::StaysGone);
    let _ = mail.set_account_metadata("x", None).await;
    let mut new = position(3, &[], &[1]);
    assert!(inherit(&mail, &["a".to_owned()], &mut new).await.is_err());
    assert_eq!(new, position(3, &[], &[1]));
    let malicious = "a) NIL\r\nx".to_owned();
    assert!(delete(&mail, &malicious).await.is_err());
}
