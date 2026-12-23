//! IMAP IDLE gegen GreenMail: Die Klingel läutet, wenn ein anderes Gerät
//! etwas in den Eingang legt, und meldet eine tote Verbindung als Fehler
//! statt still weiterzuwarten.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test klingel_gegen_greenmail -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Notice, Notifier, ProtocolError, ServerAccess, TlsMode};

/// Benutzer `abgleich` — wie der Abgleich- und der Sitzungstest.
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
        "From: absender@beispiel.de\r\nTo: abgleich@localhost\r\nSubject: {subject}\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nKlingeltest.\r\n"
    )
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn idle_rings_on_new_mail() {
    let backend = connect_backend();
    let mut notifier = backend
        .notifier("INBOX")
        .await
        .expect("Klingel")
        .expect("GreenMail kann IDLE");

    // Ohne neue Post: still, und die Verbindung steht danach noch.
    let notice = notifier
        .wait(Duration::from_millis(500))
        .await
        .expect("warten");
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
        .expect("einliefern");
    let (notice, rang, mut notifier) = wait.await.expect("Aufgabe");
    assert_eq!(notice.expect("warten"), Notice::Changed);
    let duration = rang.saturating_duration_since(delivered);
    println!(
        "IDLE: geläutet {} ms nach dem Einliefern",
        duration.as_millis()
    );
    assert!(duration < Duration::from_secs(5), "{duration:?}");

    // Nach dem Läuten wartet sie weiter — dieselbe Verbindung.
    let notice = notifier
        .wait(Duration::from_millis(300))
        .await
        .expect("weiter warten");
    assert_eq!(notice, Notice::Quiet);
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_dead_connection_is_an_error_not_silence() {
    let backend = connect_backend();
    let mut notifier = backend
        .imap_notifier("INBOX")
        .await
        .expect("Klingel")
        .expect("GreenMail kann IDLE");
    notifier.drop_connection();
    let start = Instant::now();
    let error = notifier
        .wait(Duration::from_secs(30))
        .await
        .expect_err("gekappte Verbindung");
    assert!(matches!(error, ProtocolError::Unreachable(_)), "{error:?}");
    // Nicht erst nach Ablauf der Wartezeit.
    assert!(start.elapsed() < Duration::from_secs(5));

    // Und danach ist sie verbraucht, statt so zu tun, als warte sie.
    assert!(notifier.wait(Duration::from_millis(100)).await.is_err());
}
