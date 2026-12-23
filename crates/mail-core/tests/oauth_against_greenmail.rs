//! Ein im Browser angemeldetes Konto gegen GreenMail: lesen, senden, die
//! Klingel — mit XOAUTH2 in beide Richtungen.
//!
//! GreenMail nimmt als Token das Passwort des Nutzers. Der nachgeahmte
//! Anmeldedienst gibt also „geheim" als Zugriffstoken aus, und ein Token, das
//! anders heisst, ist für GreenMail so falsch wie ein abgelaufenes für Gmail.
//!
//! ```sh
//! cargo test -p mail-core --test oauth_against_greenmail -- --ignored --test-threads=1
//! ```

mod support;

use std::time::Duration;

use mail_core::{ComposeKind, Event, Health, OutgoingMail};
use serde_json::json;
use support::{LoginService, Setup, exchange, setup};

const USERNAME: &str = "abgleich";
const ADDRESS: &str = "abgleich@localhost";

async fn greenmail(first_token: &'static str) -> Setup {
    let service = LoginService::new(move |form| {
        if form["grant_type"] == "refresh_token" {
            (200, json!({"access_token": "geheim", "expires_in": 3600}))
        } else {
            exchange(ADDRESS, first_token, "r1", 3600)
        }
    })
    .await;
    setup(service, Some(USERNAME), 3993, 3465).await
}

async fn inbox(setup: &Setup, account_id: &str) -> String {
    setup
        .core
        .folders(account_id.to_owned())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|folder| folder.path.eq_ignore_ascii_case("INBOX"))
        .expect("Eingang")
        .id
}

async fn send(setup: &Setup, account_id: &str, subject: &str) {
    setup
        .core
        .send(OutgoingMail {
            account_id: account_id.to_owned(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: ADDRESS.into(),
            cc: String::new(),
            bcc: String::new(),
            subject: subject.into(),
            text: "über XOAUTH2".into(),
            files: Vec::new(),
        })
        .await
        .expect("gesendet");
}

async fn has(setup: &Setup, folder: &str, subject: &str) -> bool {
    setup
        .core
        .threads(folder.to_owned(), None, 50)
        .await
        .expect("Liste")
        .rows
        .iter()
        .any(|row| row.subject == subject)
}

fn subject(kind: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr");
    format!("OAuth {kind} {}", now.as_nanos())
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn log_in_send_sync() {
    let setup = greenmail("geheim").await;
    let done = setup.log_in(None).await.expect("angemeldet");
    // `Gut` heisst: IMAP und SMTP haben das Token genommen.
    assert_eq!(done.health, Health::Good);

    let subject = subject("senden");
    send(&setup, &done.account_id, &subject).await;
    let inbox = inbox(&setup, &done.account_id).await;
    let mut present = false;
    for _ in 0..20 {
        setup.core.sync(inbox.clone()).await.expect("Abgleich");
        present = has(&setup, &inbox, &subject).await;
        if present {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(present, "die eigene Mail kam nicht an");
    assert_eq!(setup.service.count("refresh_token"), 0);
    // Die Kopie legt der Anbieter ab, nicht die App — also auch keine
    // Störung über einen fehlenden Ordner „Gesendet".
    assert!(
        !setup
            .recorder
            .0
            .lock()
            .expect("Merker")
            .iter()
            .any(|event| matches!(event, Event::Failure { .. }))
    );
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn a_prematurely_invalid_token_is_replaced_on_login() {
    let setup = greenmail("vorzeitig-ungueltig").await;
    let done = setup.log_in(None).await.expect("angemeldet");
    assert_eq!(done.health, Health::Good);
    assert_eq!(setup.service.count("refresh_token"), 1);
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn if_the_server_refuses_the_token_it_is_not_refreshed_forever() {
    let setup = greenmail("falsch").await;
    setup.service.change(|form| {
        if form["grant_type"] == "refresh_token" {
            (
                200,
                json!({"access_token": "auch-falsch", "expires_in": 3600}),
            )
        } else {
            exchange(ADDRESS, "falsch", "r1", 3600)
        }
    });
    let done = setup.log_in(None).await.expect("angemeldet");
    for _ in 0..3 {
        let health = setup
            .core
            .check_connection(done.account_id.clone())
            .await
            .expect("Prüfung");
        // Kein „neu anmelden": Der Anbieter hat ja eben ein Token gegeben.
        assert!(matches!(health, Health::Broken { .. }), "{health:?}");
    }
    assert_eq!(setup.service.count("refresh_token"), 1);
}

#[tokio::test]
#[ignore = "braucht GreenMail"]
async fn new_mail_comes_through_the_notifier() {
    let setup = greenmail("geheim").await;
    let done = setup.log_in(None).await.expect("angemeldet");
    let inbox = inbox(&setup, &done.account_id).await;
    // Takt von zehn Minuten: Was vorher ankommt, kam über IDLE.
    let watch = setup
        .core
        .clone()
        .watch_with(done.account_id.clone(), Duration::from_secs(600), true)
        .await
        .expect("Beobachter");
    tokio::time::sleep(Duration::from_secs(3)).await;

    let subject = subject("klingel");
    send(&setup, &done.account_id, &subject).await;
    let mut present = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        present = has(&setup, &inbox, &subject).await;
        if present {
            break;
        }
    }
    watch.stop();
    assert!(present, "die Klingel hat nicht geläutet");
}
