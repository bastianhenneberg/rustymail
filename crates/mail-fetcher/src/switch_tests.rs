use std::sync::Arc;

use super::*;
use crate::mailbox::InboxLocation;
use crate::test_mailbox::TestMailbox;

fn connection(mailbox: TestMailbox) -> Connection {
    Connection {
        backend: Arc::new(mailbox),
        inbox: InboxLocation::Inbox,
    }
}

fn request(device: &str) -> SwitchOnRequest<'_> {
    SwitchOnRequest {
        device,
        channel: "mail",
        own_claim: None,
        take_over: false,
        without_claim: false,
        include_existing: false,
    }
}

async fn on(
    connection: &Connection,
    request: SwitchOnRequest<'_>,
) -> std::result::Result<SwitchedOn, SwitchOnError> {
    switch_on(connection, request, |_| Ok::<_, String>(())).await
}

async fn claim_id(connection: &Connection) -> Option<String> {
    match claim::state(&*connection.backend).await.unwrap() {
        ClaimState::On(claim) => Some(claim.id),
        _ => None,
    }
}

#[tokio::test]
async fn taking_over_names_the_previous_device_and_waits() {
    let account = connection(TestMailbox::new());
    let laptop = on(&account, request("laptop")).await.unwrap();
    assert!(laptop.claim.is_some() && laptop.takeover.is_none());

    assert!(matches!(
        on(&account, request("desktop")).await,
        Err(SwitchOnError::Taken(foreign)) if foreign.device == "laptop"
    ));
    assert_eq!(claim_id(&account).await, laptop.claim, "nothing changed");

    let before = now_ms();
    let desktop = SwitchOnRequest {
        take_over: true,
        ..request("desktop")
    };
    let desktop = on(&account, desktop).await.unwrap();
    let takeover = desktop.takeover.unwrap();
    assert_eq!(takeover.device, "laptop");
    assert_eq!(takeover.inherits, Some(vec![laptop.claim.unwrap()]));
    assert!(takeover.not_before >= before + TAKEOVER_WAIT.as_millis() as i64);
    assert_eq!(claim_id(&account).await, desktop.claim);
}

#[tokio::test]
async fn without_a_claim_only_if_a_person_confirms_it() {
    let mut mailbox = TestMailbox::new();
    mailbox.supports_notes = false;
    let account = connection(mailbox);
    assert_eq!(
        on(&account, request("laptop")).await,
        Err(SwitchOnError::NoClaim)
    );
    let confirmed = SwitchOnRequest {
        without_claim: true,
        ..request("laptop")
    };
    assert_eq!(on(&account, confirmed).await.unwrap().claim, None);
}

#[tokio::test]
async fn if_storing_fails_only_a_fresh_claim_goes_away_again() {
    let full = |_: &SwitchedOn| Err("disk full");
    let account = connection(TestMailbox::new());
    assert_eq!(
        switch_on(&account, request("laptop"), full).await,
        Err(SwitchOnError::RolledBack {
            reason: "disk full".into(),
            cleanup_error: None
        })
    );
    assert_eq!(claim_id(&account).await, None);

    let laptop = on(&account, request("laptop")).await.unwrap().claim;
    let take_over = SwitchOnRequest {
        take_over: true,
        ..request("desktop")
    };
    assert!(matches!(
        switch_on(&account, take_over, full).await,
        Err(SwitchOnError::Incomplete { .. })
    ));
    let now = claim_id(&account).await;
    assert!(now.is_some() && now != laptop, "it names the predecessor");
}

#[tokio::test]
async fn switching_off_only_removes_the_own_claim() {
    let account = connection(TestMailbox::new());
    let claim = on(&account, request("laptop"))
        .await
        .unwrap()
        .claim
        .unwrap();
    switch_off(&*account.backend, "foreign").await.unwrap();
    assert_eq!(claim_id(&account).await.as_ref(), Some(&claim));
    switch_off(&*account.backend, &claim).await.unwrap();
    assert_eq!(claim_id(&account).await, None);
}
