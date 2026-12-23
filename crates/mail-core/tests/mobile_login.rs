//! Der Weg der Handys durch die Browser-Anmeldung: Lauscher aus dem Kern
//! (`Rueckweg`), nachgeahmter Anbieter über `testanbieter.json` — so, wie der
//! Testbau der Android- und der iOS-App ihn benutzt. Ohne Netz und ohne
//! Postfach (Port 1 ist zu).

mod support;

use std::sync::Arc;

use mail_core::{Core, CoreConfig, LoopbackListener, Provider};
use support::{LoginService, PocketKeyring, Recorder, exchange};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const ADDRESS: &str = "ich@outlook.example";
const BACK: &str = "de.rustymail.app.testserver://anmeldung";

fn core(dir: &tempfile::TempDir) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Recorder::default()),
    )
    .expect("Kern")
}

/// Was der Browser tut: der Umleitung folgen, bis zum Lauscher.
async fn browser_returns(port: u16, query: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("Verbindung");
    stream
        .write_all(format!("GET /?{query} HTTP/1.1\r\nhost: localhost\r\n\r\n").as_bytes())
        .await
        .expect("Anfrage");
    let mut response = String::new();
    stream.read_to_string(&mut response).await.expect("Antwort");
    response
}

#[tokio::test]
async fn microsoft_on_the_phone_with_the_test_provider_from_the_file() {
    let service = LoginService::new(|_| exchange(ADDRESS, "z1", "r1", 3600)).await;
    let base = service.address.trim_end_matches("/token").to_owned();
    let dir = tempfile::tempdir().expect("Verzeichnis");
    std::fs::write(
        dir.path().join("testanbieter.json"),
        format!(
            r#"{{"dienst": "{base}", "imap": ["localhost", 1], "smtp": ["localhost", 1],
                "benutzer": "original"}}"#
        ),
    )
    .expect("Datei");
    let core = core(&dir);

    let loopback = LoopbackListener::open(Some(BACK.into())).expect("Rückweg");
    let port = loopback.port();
    let start = core
        .begin_login(
            Provider::Microsoft,
            loopback.redirect(Provider::Microsoft),
            None,
        )
        .await
        .expect("begonnen");
    assert!(
        start.address.starts_with(&format!("{base}/anmelden?")),
        "{}",
        start.address
    );
    assert!(
        start
            .address
            .contains(&format!("redirect_uri=http%3A%2F%2Flocalhost%3A{port}")),
        "{}",
        start.address
    );

    let wait = tokio::spawn({
        let (loopback, start) = (loopback.clone(), start.clone());
        async move { loopback.wait(start).await }
    });
    let response = browser_returns(port, &format!("code=4%2Fc&state={}", start.id)).await;
    assert!(
        response.contains(&format!("location: {BACK}\r\n")),
        "{response}"
    );
    let callback = wait.await.expect("Aufgabe").expect("Rückkehr");

    let done = core.finish_login(callback).await.expect("angemeldet");
    assert!(done.new);
    {
        let requests = service.requests.lock().expect("Anfragen");
        assert_eq!(
            requests[0]["redirect_uri"],
            format!("http://localhost:{port}")
        );
        assert_eq!(requests[0]["client_id"], "test-kennung");
    }
    let account = core.account_settings(done.account_id).await.expect("Konto");
    assert_eq!(account.address, ADDRESS);
    assert_eq!(account.connection.provider, Some(Provider::Microsoft));
    assert_eq!(account.connection.username, "original");
    assert_eq!(account.connection.host, "localhost");
}

#[tokio::test]
async fn without_a_file_the_real_provider_stays() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = core(&dir);
    let loopback = LoopbackListener::open(None).expect("Rückweg");
    let start = core
        .begin_login(
            Provider::Microsoft,
            loopback.redirect(Provider::Microsoft),
            None,
        )
        .await
        .expect("begonnen");
    assert!(
        start
            .address
            .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"),
        "{}",
        start.address
    );
}

/// Der iOS-Oberflächentest kommt nicht ins Datenverzeichnis der App; er gibt
/// die Angaben über `launchEnvironment` (`RUSTYMAIL_TESTANBIETER`) mit.
#[tokio::test]
async fn the_settings_may_also_come_from_the_environment() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = core(&dir);
    core.test_provider_from(
        dir.path(),
        Some(
            r#"{"dienst": "http://127.0.0.1:4790", "imap": ["127.0.0.1", 3993],
                "smtp": ["127.0.0.1", 3465], "benutzer": null}"#
                .into(),
        ),
    );
    let start = core
        .begin_login(Provider::Google, "http://127.0.0.1:1".into(), None)
        .await
        .expect("begonnen");
    assert!(
        start.address.starts_with("http://127.0.0.1:4790/anmelden?"),
        "{}",
        start.address
    );
}
