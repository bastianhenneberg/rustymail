use super::*;
use crate::test_mailbox::{Fault, TestMailbox};

fn new_claim(device: &str) -> Claim {
    Claim {
        id: format!("k-{device}"),
        device: device.into(),
        channel: "mail".into(),
        since: 1_797_000_000_000,
        predecessors: Vec::new(),
    }
}

#[tokio::test]
async fn switch_on_switch_off_and_not_on_again_by_itself() {
    let mail = TestMailbox::new();
    assert_eq!(state(&mail).await.unwrap(), ClaimState::Off);
    // Non-ASCII, quotes, `=` and `%` survive the stored value.
    let claim = new_claim("Büro \"1\" = 100%");
    let attempt = set(&mail, claim.clone(), false).await.unwrap();
    assert_eq!(attempt, ClaimAttempt::Claimed(claim.clone()));
    assert!(is_valid(&mail, Some(&claim.id)).await.unwrap());

    mail.set_account_metadata(KEY, None).await.unwrap();
    assert!(!is_valid(&mail, Some(&claim.id)).await.unwrap());
    assert_eq!(state(&mail).await.unwrap(), ClaimState::Off);
}

#[tokio::test]
async fn an_existing_claim_stops_it_and_take_over_replaces_it() {
    let mail = TestMailbox::new();
    set(&mail, new_claim("laptop"), false).await.unwrap();
    assert_eq!(
        set(&mail, new_claim("codingmachine"), false).await.unwrap(),
        ClaimAttempt::Taken(new_claim("laptop"))
    );
    assert!(
        is_valid(&mail, Some("k-laptop")).await.unwrap(),
        "untouched"
    );

    let attempt = set(&mail, new_claim("codingmachine"), true).await.unwrap();
    let successor = Claim {
        predecessors: vec!["k-laptop".into()],
        ..new_claim("codingmachine")
    };
    assert_eq!(attempt, ClaimAttempt::Claimed(successor));
    assert!(!is_valid(&mail, Some("k-laptop")).await.unwrap(), "stops");
}

/// Both saw "off", the other one wrote after this one, but before reading
/// back.
#[tokio::test]
async fn whoever_was_overwritten_steps_back() {
    let mail = TestMailbox::new();
    mail.note_after(to_value(&new_claim("laptop")));
    assert_eq!(
        set(&mail, new_claim("codingmachine"), false).await.unwrap(),
        ClaimAttempt::Taken(new_claim("laptop"))
    );
    assert_eq!(
        state(&mail).await.unwrap(),
        ClaimState::On(new_claim("laptop")),
        "the foreign one stays"
    );
}

#[tokio::test]
async fn without_metadata_there_is_no_claim_and_fetching_is_allowed() {
    let mut mail = TestMailbox::new();
    mail.supports_notes = false;
    assert_eq!(state(&mail).await.unwrap(), ClaimState::Unknown);
    assert_eq!(
        set(&mail, new_claim("laptop"), true).await.unwrap(),
        ClaimAttempt::Unsupported
    );
    assert!(is_valid(&mail, None).await.unwrap());
}

/// When switching on, the server could still do it. Since then another device
/// may have switched on, so nothing goes out.
#[tokio::test]
async fn if_the_server_suddenly_supports_no_claim_that_is_an_error() {
    let mut mail = TestMailbox::new();
    set(&mail, new_claim("laptop"), false).await.unwrap();
    mail.supports_notes = false;
    assert!(is_valid(&mail, Some("k-laptop")).await.is_err());
}

#[test]
fn an_old_claim_stays_readable_and_a_new_one_for_old_versions() {
    let old = "kennung=k-laptop geraet=laptop kanal=mail seit=1797000000000";
    assert_eq!(from_value(old), new_claim("laptop"));
    assert_eq!(
        to_value(&new_claim("laptop")),
        old,
        "same without predecessors"
    );
    let with = Claim {
        predecessors: vec!["a1".into(), "b2".into()],
        ..new_claim("laptop")
    };
    assert_eq!(to_value(&with), format!("{old} vorgaenger=a1,b2"));
    assert_eq!(from_value(&to_value(&with)), with);
}

/// The id becomes part of a command to the server.
#[tokio::test]
async fn only_few_and_only_usable_predecessors_remain() {
    let mail = TestMailbox::new();
    for device in ["a", "b\r\nc", "d", "e", "f", "g"] {
        set(&mail, new_claim(device), true).await.unwrap();
    }
    let ClaimState::On(claim) = state(&mail).await.unwrap() else {
        panic!("no claim");
    };
    assert_eq!(claim.predecessors, ["k-f", "k-e", "k-d", "k-a"]);
}

/// Whose mail has to be caught up on is only in the new claim.
#[tokio::test]
async fn a_break_off_while_taking_over_leaves_the_new_claim_standing() {
    let mail = TestMailbox::new();
    set(&mail, new_claim("laptop"), false).await.unwrap();
    mail.inject(Fault::BreaksAfter);
    assert!(set(&mail, new_claim("desktop"), true).await.is_err());
    let ClaimState::On(claim) = state(&mail).await.unwrap() else {
        panic!("no claim");
    };
    assert_eq!(claim.predecessors, ["k-laptop"]);
}

/// Unreachable is not "unsupported": otherwise every device would fetch on
/// every outage.
#[tokio::test]
async fn without_a_server_there_is_an_error() {
    let mail = TestMailbox::new();
    mail.inject(Fault::StaysGone);
    assert!(set(&mail, new_claim("laptop"), false).await.is_err());
    assert!(matches!(
        is_valid(&mail, None).await,
        Err(Error::Unreachable { .. })
    ));
}

#[tokio::test]
async fn a_break_off_while_writing_leaves_no_claim() {
    let mail = TestMailbox::new();
    mail.inject(Fault::BreaksAfter);
    assert!(set(&mail, new_claim("laptop"), false).await.is_err());
    assert_eq!(state(&mail).await.unwrap(), ClaimState::Off);
}

#[test]
fn an_unreadable_claim_is_one_all_the_same() {
    assert_eq!(from_value("v9 other").id, "");
    assert_eq!(decode("a%2"), "a%2");
    assert_eq!(decode("%zz%C3%BC"), "%zzü");
}

#[test]
fn names_without_line_break_and_not_too_long() {
    assert_eq!(validate_name("Gerät", " laptop ").unwrap(), "laptop");
    for bad in ["", "  ", "a\r\nb", &"x".repeat(65)] {
        assert!(validate_name("Gerät", bad).is_err(), "{bad:?}");
    }
}
