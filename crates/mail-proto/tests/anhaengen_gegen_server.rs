//! Eine Mail ablegen (IMAP APPEND) auf einer gehaltenen Verbindung, gegen
//! GreenMail, Dovecot und Stalwart (Bug #1963).
//!
//! async-imap 0.12 liest nach `APPEND` genau eine Antwort und erwartet das
//! `+`. Steht vorher etwas anderes an, scheitert es mit „could not append mail
//! to mailbox“. Gemessen am 21.12.2026:
//!
//! - Neue Post von außen im gewählten Ordner: Keiner der drei Server schickt das
//!   `* n EXISTS` vor dem `+`. Es kommt erst danach, vor dem getaggten OK, und
//!   dort liest async-imap es richtig. Der Test hält das fest.
//! - Ein abgebrochener Befehl auf derselben Verbindung (fallen gelassener
//!   Future, Zeitüberschreitung beim Aufrufer): Der Rest seiner Antwort blieb
//!   im Puffer, und das nächste APPEND las ihn als erste Antwort. Auf allen drei
//!   Servern rot, die Mail fehlte. Seitdem nimmt `mit_sitzung!` die Sitzung für
//!   die Dauer des Befehls aus dem Speicher.
//!
//! Die Server startet ein Skript, jeweils einen eigenen Container:
//!
//! ```sh
//! crates/mail-proto/scripts/anhaengen-gegen-server.sh
//! ```
//!
//! Von Hand: `RUSTYMAIL_IMAPS=<port> RUSTYMAIL_BENUTZER=<name>
//! RUSTYMAIL_GEHEIMNIS=<password> cargo test -p mail-proto --features
//! test-support --test anhaengen_gegen_server -- --ignored --test-threads=1`

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, ServerAccess, TlsMode};

fn env_var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} setzen, siehe Kopf dieser Datei"))
}

/// Jeder Aufruf ist eine eigene Verbindung, wie ein zweites Gerät.
fn backend() -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port: env_var("RUSTYMAIL_IMAPS").parse().expect("Port"),
        username: env_var("RUSTYMAIL_BENUTZER"),
        secret: env_var("RUSTYMAIL_GEHEIMNIS"),
        tls_mode: TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

fn unique_tag() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos()
}

/// Eine Mail mit `zeilen` Zeilen Text zu je 75 Bytes.
fn mail(message_id: &str, lines: usize) -> Vec<u8> {
    let mut raw = format!(
        "From: a@beispiel.de\r\nTo: b@beispiel.de\r\nSubject: {message_id}\r\n\
         Message-ID: <{message_id}>\r\nDate: Mon, 21 Dec 2026 10:00:00 +0000\r\n\r\nHallo\r\n"
    )
    .into_bytes();
    for _ in 0..lines {
        raw.extend_from_slice(
            b"Eine Zeile, damit die Antwort auf das Holen mehr als ein Paket braucht.\r\n",
        );
    }
    raw
}

async fn drafts(backend: &ImapBackend) -> String {
    let folders = backend.folders().await.expect("Ordnerliste");
    match folders.iter().find(|o| o.role.as_deref() == Some("drafts")) {
        Some(folders) => folders.path.clone(),
        None => backend
            .create_drafts_folder()
            .await
            .expect("Entwürfe anlegen"),
    }
}

/// Gezählt über die UIDs, nicht über die Suche nach der Message-ID: Stalwart
/// findet `HEADER Message-ID` nicht (gemessen am 21.12.2026).
async fn count(backend: &ImapBackend, path: &str) -> usize {
    backend.ids(path).await.expect("Kennungen").ids.len()
}

#[tokio::test]
#[ignore = "braucht einen Server, siehe scripts/anhaengen-gegen-server.sh"]
async fn new_mail_in_the_selected_folder_does_not_disturb_the_append() {
    let device = backend();
    let other_device = backend();
    let target = drafts(&device).await;
    let ch = unique_tag();

    for (number, path) in ["INBOX", target.as_str()].into_iter().enumerate() {
        // INBOX bleibt auf der Verbindung gewählt.
        device
            .headers("INBOX", None, 5)
            .await
            .expect("INBOX öffnen");
        other_device
            .append(
                "INBOX",
                &mail(&format!("aussen-{ch}-{number}@beispiel.de"), 0),
                0,
                &[],
            )
            .await
            .expect("Post von außen");
        // Zeit für den Server, die neue Post der ersten Verbindung anzukündigen.
        tokio::time::sleep(Duration::from_secs(1)).await;

        let before = count(&other_device, path).await;
        let own = mail(&format!("eigen-{ch}-{number}@beispiel.de"), 0);
        device
            .append(path, &own, 0, &[])
            .await
            .unwrap_or_else(|error| panic!("Ablegen in {path} nach neuer Post: {error}"));
        assert_eq!(
            count(&other_device, path).await,
            before + 1,
            "{path}: genau eine Mail mehr"
        );
    }
}

#[tokio::test]
#[ignore = "braucht einen Server, siehe scripts/anhaengen-gegen-server.sh"]
async fn an_aborted_command_does_not_spoil_the_next_append() {
    let device = backend();
    let other_device = backend();
    let target = drafts(&device).await;
    let ch = unique_tag();

    // Rund 4 MB: Das Holen dauert auch auf dem eigenen Rechner einige
    // Millisekunden, und ein Abbruch trifft mitten in die Antwort.
    other_device
        .append(
            "INBOX",
            &mail(&format!("gross-{ch}@beispiel.de"), 55_000),
            0,
            &[],
        )
        .await
        .expect("große Mail");
    let upper = other_device
        .ids("INBOX")
        .await
        .expect("Kennungen")
        .ids
        .last()
        .cloned()
        .expect("die große Mail");

    let mut aborted = 0;
    for timeout in [1, 2, 4, 8, 16, 32, 64] {
        // Eine stehende Sitzung, damit der Abbruch im Befehl trifft und nicht
        // in der Anmeldung.
        device.folders().await.expect("Ordnerliste");
        let fetch = device.raw_message("INBOX", &upper);
        if tokio::time::timeout(Duration::from_millis(timeout), fetch)
            .await
            .is_ok()
        {
            continue;
        }
        aborted += 1;

        let before = count(&other_device, &target).await;
        let own = mail(&format!("nach-abbruch-{ch}-{timeout}@beispiel.de"), 0);
        let result = device.append(&target, &own, 0, &[]).await;
        let after = count(&other_device, &target).await;
        assert!(
            result.is_ok(),
            "Abbruch nach {timeout} ms, danach Ablegen: {result:?}"
        );
        assert_eq!(
            after,
            before + 1,
            "Abbruch nach {timeout} ms: genau eine Mail mehr"
        );
    }
    assert!(
        aborted >= 2,
        "nur {aborted} Abbrüche, der Test prüft nichts"
    );
}
