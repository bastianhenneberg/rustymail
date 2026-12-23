//! IMAP IDLE against GreenMail: the notifier rings when another device puts
//! something into the inbox, and reports a dead connection as an error
//! instead of silently waiting on.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test notifier_against_greenmail -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Notice, Notifier, ProtocolError, ServerAccess, TlsMode};

/// User `abgleich` — like the sync and the session test.
fn connect_backend() -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: "abgleich".to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

fn raw_message_text(subject: &str) -> String {
    format!(
        "From: absender@beispiel.example\r\nTo: abgleich@localhost\r\nSubject: {subject}\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nKlingeltest.\r\n"
    )
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn idle_rings_on_new_mail() {
    let backend = connect_backend();
    let mut notifier = backend
        .notifier("INBOX")
        .await
        .expect("notifier")
        .expect("GreenMail supports IDLE");

    // Without new mail: quiet, and the connection is still up afterwards.
    let notice = notifier
        .wait(Duration::from_millis(500))
        .await
        .expect("wait");
    assert_eq!(notice, Notice::Quiet);

    let device = connect_backend();
    let wait = tokio::spawn(async move {
        let notice = notifier.wait(Duration::from_secs(30)).await;
        (notice, Instant::now(), notifier)
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let delivered = Instant::now();
    device
        .append(
            "INBOX",
            raw_message_text("Klingelt es?").as_bytes(),
            1_765_706_400_000,
            &[],
        )
        .await
        .expect("deliver");
    let (notice, rang, mut notifier) = wait.await.expect("task");
    assert_eq!(notice.expect("wait"), Notice::Changed);
    let duration = rang.saturating_duration_since(delivered);
    println!("IDLE: rang {} ms after delivery", duration.as_millis());
    assert!(duration < Duration::from_secs(5), "{duration:?}");

    // After ringing it keeps waiting — the same connection.
    let notice = notifier
        .wait(Duration::from_millis(300))
        .await
        .expect("keep waiting");
    assert_eq!(notice, Notice::Quiet);
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn a_dead_connection_is_an_error_not_silence() {
    let backend = connect_backend();
    let mut notifier = backend
        .imap_notifier("INBOX")
        .await
        .expect("notifier")
        .expect("GreenMail supports IDLE");
    notifier.drop_connection();
    let start = Instant::now();
    let error = notifier
        .wait(Duration::from_secs(30))
        .await
        .expect_err("cut connection");
    assert!(matches!(error, ProtocolError::Unreachable(_)), "{error:?}");
    // Not only after the wait time has run out.
    assert!(start.elapsed() < Duration::from_secs(5));

    // And afterwards it is used up instead of pretending to wait.
    assert!(notifier.wait(Duration::from_millis(100)).await.is_err());
}
