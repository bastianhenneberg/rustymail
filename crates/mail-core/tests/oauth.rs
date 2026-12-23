//! The browser login in the core, against a fake login service —
//! without network and without registration. There is no mailbox here: the
//! ports are closed, and "not reachable" is the expected health.

mod support;

use mail_core::{CoreError, Event, Health, Provider};
use serde_json::json;
use support::{LoginService, Setup, exchange, setup};

const ADDRESS: &str = "ich@gmail.example";

async fn logged_in(valid_for: u64) -> (Setup, String) {
    let service = LoginService::new(move |_| exchange(ADDRESS, "z1", "r1", valid_for)).await;
    // Port 1 is closed: the connection attempt fails at once.
    let setup = setup(service, None, 1, 1).await;
    let done = setup.log_in(None).await.expect("logged in");
    assert!(done.new);
    (setup, done.account_id)
}

#[tokio::test]
async fn without_registration_the_core_explains_instead_of_breaking() {
    let service = LoginService::new(|_| (500, json!({}))).await;
    let setup = setup(service, None, 1, 1).await;
    setup
        .core
        .replace_provider(Provider::Microsoft, |profile| profile.oauth.id.clear())
        .expect("replacement");

    let error = setup
        .core
        .begin_login(Provider::Microsoft, "http://localhost:1".into(), None)
        .await
        .expect_err("it does not work without a client id");

    assert!(matches!(&error, CoreError::InvalidInput { reason } if reason.contains("Microsoft")));
}

#[tokio::test]
async fn the_exchange_carries_verifier_and_redirect_and_the_account_is_created() {
    let (setup, account_id) = logged_in(3600).await;

    {
        let requests = setup.service.requests.lock().expect("requests");
        let exchange = &requests[0];
        assert_eq!(exchange["grant_type"], "authorization_code");
        assert_eq!(exchange["code"], "4/code");
        assert_eq!(exchange["redirect_uri"], "http://127.0.0.1:4711");
        assert_eq!(exchange["client_id"], "test-kennung");
        assert_eq!(exchange["client_secret"], "test-geheimnis");
        assert_eq!(exchange["code_verifier"].len(), 43);
    }

    let account = setup
        .core
        .account_settings(account_id)
        .await
        .expect("account");
    assert_eq!(account.address, ADDRESS);
    assert_eq!(account.connection.username, ADDRESS);
    assert_eq!(account.connection.provider, Some(Provider::Google));
    // In the keyring the refresh token and only that.
    assert_eq!(setup.keyring.content(), ["r1"]);
}

#[tokio::test]
async fn no_token_is_in_the_files_of_the_core() {
    let service = LoginService::new(|_| {
        exchange(
            ADDRESS,
            "ZUGRIFF-UNVERKENNBAR",
            "REFRESH-UNVERKENNBAR",
            3600,
        )
    })
    .await;
    let setup = setup(service, None, 1, 1).await;
    setup.log_in(None).await.expect("logged in");

    let mut read = 0;
    for file in std::fs::read_dir(setup.dir.path()).expect("directory") {
        let bytes = std::fs::read(file.expect("file").path()).expect("readable");
        read += bytes.len();
        let search = b"UNVERKENNBAR";
        assert!(!bytes.windows(search.len()).any(|piece| piece == search));
    }
    assert!(read > 0, "nothing checked");
}

#[tokio::test]
async fn a_callback_with_wrong_state_is_rejected() {
    let service = LoginService::new(|_| exchange(ADDRESS, "z", "r", 3600)).await;
    let setup = setup(service, None, 1, 1).await;
    let start = setup
        .core
        .begin_login(Provider::Google, "http://127.0.0.1:1".into(), None)
        .await
        .expect("begin");
    let finish = |state: &str| {
        setup
            .core
            .finish_login(format!("http://127.0.0.1:1/?code=c&state={state}"))
    };

    let error = finish("falsch").await.expect_err("foreign");
    assert!(matches!(error, CoreError::LoginRejected { .. }));
    assert_eq!(setup.service.count("authorization_code"), 0);

    // The real one still works afterwards, but only once.
    finish(&start.id).await.expect("the real one");
    finish(&start.id).await.expect_err("used up");
    assert_eq!(setup.service.count("authorization_code"), 1);
}

#[tokio::test]
async fn without_the_mail_checkbox_no_account_is_created() {
    let service = LoginService::new(|_| {
        let (status, mut json) = exchange(ADDRESS, "z", "r", 3600);
        json["scope"] = json!("openid");
        (status, json)
    })
    .await;
    let setup = setup(service, None, 1, 1).await;

    let error = setup.log_in(None).await.expect_err("useless token");

    assert!(error.to_string().contains("Haken"), "{error}");
    assert!(setup.core.accounts().await.expect("accounts").is_empty());
    assert!(setup.keyring.content().is_empty());
}

#[tokio::test]
async fn an_expiring_token_is_refreshed_silently_and_the_new_refresh_token_stored() {
    // Valid for only one more second, so shorter than the lead time.
    let (setup, account_id) = logged_in(1).await;
    // The check after logging in has already refreshed once.
    let before = setup.service.count("refresh_token");
    assert_eq!(before, 1);
    setup.service.change(|form| {
        assert_eq!(form["refresh_token"], "r1");
        (
            200,
            json!({"access_token": "z2", "refresh_token": "r2", "expires_in": 3600}),
        )
    });

    for _ in 0..3 {
        let health = setup
            .core
            .check_connection(account_id.clone())
            .await
            .expect("check");
        assert!(matches!(health, Health::Broken { .. }), "port 1 is closed");
    }

    // Three checks, one refresh: the new token is valid for an hour.
    assert_eq!(setup.service.count("refresh_token"), before + 1);
    assert_eq!(setup.keyring.content(), ["r2"]);
}

#[tokio::test]
async fn concurrent_requests_refresh_only_once() {
    let (setup, account_id) = logged_in(1).await;
    let before = setup.service.count("refresh_token");
    setup
        .service
        .change(|_| (200, json!({"access_token": "z2", "expires_in": 3600})));

    let validate = || setup.core.check_connection(account_id.clone());
    let _ = tokio::join!(validate(), validate(), validate(), validate());

    assert_eq!(setup.service.count("refresh_token"), before + 1);
    // No new refresh token in the response: the old one stays.
    assert_eq!(setup.keyring.content(), ["r1"]);
}

#[tokio::test]
async fn a_revocation_reports_login_required_and_stops_asking() {
    let (setup, account_id) = logged_in(1).await;
    setup.service.change(|_| {
        (
            400,
            json!({"error": "invalid_grant", "error_description": "Token has been revoked."}),
        )
    });
    let before = setup.service.count("refresh_token");

    for _ in 0..3 {
        let health = setup
            .core
            .check_connection(account_id.clone())
            .await
            .expect("check");
        assert!(matches!(health, Health::LoginRequired { .. }), "{health:?}");
    }

    assert_eq!(setup.service.count("refresh_token"), before + 1);
    let accounts = setup.core.accounts().await.expect("accounts");
    assert!(matches!(accounts[0].health, Health::LoginRequired { .. }));
    let reported = setup
        .recorder
        .0
        .lock()
        .expect("recorder")
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::AccountHealth {
                    health: Health::LoginRequired { .. },
                    ..
                }
            )
        })
        .count();
    assert_eq!(reported, 1);

    // Logging in again heals the same account instead of creating a second one.
    setup
        .service
        .change(|_| exchange(ADDRESS, "z3", "r3", 3600));
    let done = setup
        .log_in(Some(account_id.clone()))
        .await
        .expect("logged in again");
    assert_eq!(done.account_id, account_id);
    assert!(!done.new);
    assert!(!matches!(done.health, Health::LoginRequired { .. }));
    assert_eq!(setup.keyring.content(), ["r3"]);
}

#[tokio::test]
async fn a_provider_hiccup_is_no_revocation() {
    let (setup, account_id) = logged_in(1).await;
    setup.service.change(|_| (503, json!({})));

    let health = setup
        .core
        .check_connection(account_id)
        .await
        .expect("check");

    assert!(matches!(health, Health::Broken { .. }), "{health:?}");
}

#[tokio::test]
async fn logging_in_again_with_another_account_is_refused() {
    let (setup, account_id) = logged_in(3600).await;
    setup
        .service
        .change(|_| exchange("andere@gmail.example", "z", "fremd", 3600));

    let error = setup
        .log_in(Some(account_id))
        .await
        .expect_err("foreign account");

    assert!(matches!(error, CoreError::InvalidInput { .. }), "{error:?}");
    assert_eq!(setup.keyring.content(), ["r1"]);
}

#[tokio::test]
async fn adding_the_same_account_twice_gives_no_second_one() {
    let (setup, account_id) = logged_in(3600).await;
    let done = setup.log_in(None).await.expect("once more");
    assert_eq!(done.account_id, account_id);
    assert!(!done.new);
    assert_eq!(setup.core.accounts().await.expect("accounts").len(), 1);
}

#[tokio::test]
async fn edit_keeps_login_and_server() {
    let (setup, account_id) = logged_in(3600).await;
    let before = setup
        .core
        .account_settings(account_id.clone())
        .await
        .expect("account");
    let mut connection = before.connection.clone();
    connection.host = "anderswo.example".into();
    connection.provider = None;

    setup
        .core
        .edit_account(
            account_id.clone(),
            mail_core::AccountChange {
                label: "Privat".into(),
                address: before.address,
                sender_name: Some("Ich".into()),
                protocol: before.protocol,
                connection,
                secret: Some("getippt".into()),
            },
        )
        .await
        .expect("edited");

    let after = setup
        .core
        .account_settings(account_id)
        .await
        .expect("account");
    assert_eq!(after.label, "Privat");
    assert_eq!(after.connection, before.connection);
    assert_eq!(setup.keyring.content(), ["r1"]);
}

#[tokio::test]
async fn removing_clears_the_keyring() {
    let (setup, account_id) = logged_in(3600).await;
    setup
        .core
        .remove_account(account_id)
        .await
        .expect("removed");
    assert!(setup.keyring.content().is_empty());
}
