//! JMAP gegen einen echten Server — Stalwart im Container.
//!
//! GreenMail spricht kein JMAP; dieselbe Testpost lässt sich dort also nicht
//! verwenden. Stalwart bringt beides mit und ist damit der Gegenprobe-Server
//! für die zweite Erfüllung desselben Vertrags.
//!
//! ```sh
//! docker run -d --name rustymail-stalwart -p 18080:8080 \
//!   -v rustymail-stalwart-daten:/opt/stalwart stalwartlabs/stalwart:latest
//! # Das Startkennwort steht EINMALIG im Protokoll:
//! docker logs rustymail-stalwart | grep -A3 password
//! RUSTYMAIL_STALWART_PASSWORT=… cargo test -p mail-proto --test jmap_gegen_stalwart -- --ignored
//! ```

use mail_proto::jmap::JmapBackend;
use mail_proto::{AccountBackend, Flag};

fn backend() -> JmapBackend {
    // Das Kennwort steht nicht im Quelltext: Es wird beim ersten Start des
    // Containers erzeugt und ist bei jedem neuen Container ein anderes.
    let password = std::env::var("RUSTYMAIL_STALWART_PASSWORT")
        .expect("RUSTYMAIL_STALWART_PASSWORT setzen — siehe Kopf dieser Datei");
    JmapBackend::new(
        "http://localhost:18080".to_owned(),
        "admin".to_owned(),
        password,
    )
}

#[tokio::test]
#[ignore = "braucht den Stalwart-Container"]
async fn the_session_finds_account_and_folders() {
    let backend = backend();
    let folders = backend.folders().await.expect("Ordnerliste");

    assert!(!folders.is_empty(), "keine Ordner");

    // Die Kennung ist die Mailbox-Id, NICHT der Name: Sie bleibt gleich,
    // wenn jemand den Ordner umbenennt.
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("kein Eingang mit Rolle `inbox`");
    assert!(!inbox.path.is_empty());
    assert_ne!(
        inbox.path, inbox.name,
        "Kennung und Name sind dasselbe — dann ist die Id nicht durchgereicht"
    );

    // Die Rollen heissen wie bei IMAP — darauf baut der Kern auf.
    let roles: Vec<&str> = folders.iter().filter_map(|o| o.role.as_deref()).collect();
    for expected in ["inbox", "sent", "trash"] {
        assert!(
            roles.contains(&expected),
            "Rolle {expected} fehlt: {roles:?}"
        );
    }
}

#[tokio::test]
#[ignore = "braucht den Stalwart-Container"]
async fn headers_arrive_with_id_date_and_references() {
    let backend = backend();
    let folders = backend.folders().await.expect("Ordnerliste");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("Eingang");

    let page = backend
        .headers(&inbox.path, None, 50)
        .await
        .expect("Kopfzeilen");

    assert!(!page.headers.is_empty(), "keine Nachricht im Eingang");
    let first_entry = &page.headers[0];

    // Eine JMAP-Kennung ist KEINE Zahl. Genau dafür wurde der Vertrag auf
    // Zeichenketten umgestellt.
    assert!(!first_entry.id.is_empty());
    assert!(
        first_entry.id.parse::<u32>().is_err(),
        "die Kennung sieht aus wie eine UID — dann stimmt der Vertrag nicht: {}",
        first_entry.id
    );

    // Der Betreff muss dekodiert sein — er kam als =?utf-8?q?…?= an.
    assert!(
        first_entry.subject.contains("Grünflächenpflege"),
        "Betreff nicht dekodiert: {:?}",
        first_entry.subject
    );
    assert!(!first_entry.from.is_empty(), "kein Absender");
    assert!(
        first_entry.sent_at > 0,
        "kein Zeitpunkt — RFC-3339 nicht gelesen"
    );
    assert!(first_entry.size > 0, "keine Grösse");
}

#[tokio::test]
#[ignore = "braucht den Stalwart-Container"]
async fn the_raw_message_comes_via_the_blob() {
    let backend = backend();
    let folders = backend.folders().await.expect("Ordnerliste");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("Eingang");
    let page = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("Kopfzeilen");

    let raw_data = backend
        .raw_message(&inbox.path, &page.headers[0].id)
        .await
        .expect("Rohfassung");

    let text = String::from_utf8_lossy(&raw_data);
    assert!(
        text.contains("Message-ID"),
        "keine Kopfzeilen: {}",
        &text[..text.len().min(120)]
    );
    assert!(text.contains("Angebot anpassen"), "kein Inhalt");
}

#[tokio::test]
#[ignore = "braucht den Stalwart-Container"]
async fn set_and_remove_flags() {
    let backend = backend();
    let folders = backend.folders().await.expect("Ordnerliste");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("Eingang");
    let page = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("Kopfzeilen");
    let id = page.headers[0].id.clone();

    // Ausgangszustand selbst herstellen, nicht voraussetzen.
    backend
        .set_flags(&inbox.path, &id, &[], &[Flag::Flagged])
        .await
        .expect("zurücksetzen");

    backend
        .set_flags(&inbox.path, &id, &[Flag::Flagged], &[])
        .await
        .expect("setzen");

    let flagged = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("Kopfzeilen");
    assert!(
        flagged.headers[0].flags.contains(&Flag::Flagged),
        "Schlüsselwort kam nicht an: {:?}",
        flagged.headers[0].flags
    );

    backend
        .set_flags(&inbox.path, &id, &[], &[Flag::Flagged])
        .await
        .expect("wegnehmen");

    let clean = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("Kopfzeilen");
    assert!(
        !clean.headers[0].flags.contains(&Flag::Flagged),
        "Schlüsselwort blieb stehen"
    );
}
