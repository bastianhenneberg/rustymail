//! JMAP against a real server — Stalwart in a container.
//!
//! GreenMail does not speak JMAP, so the same test mail cannot be used there.
//! Stalwart brings both and is therefore the cross-check server for the
//! second implementation of the same contract.
//!
//! ```sh
//! docker run -d --name rustymail-stalwart -p 18080:8080 \
//!   -v rustymail-stalwart-daten:/opt/stalwart stalwartlabs/stalwart:latest
//! # The initial password appears ONCE in the log:
//! docker logs rustymail-stalwart | grep -A3 password
//! RUSTYMAIL_STALWART_PASSWORT=… cargo test -p mail-proto --test jmap_against_stalwart -- --ignored
//! ```

use mail_proto::jmap::JmapBackend;
use mail_proto::{AccountBackend, Flag};

fn backend() -> JmapBackend {
    // The password is not in the source: it is generated on the container's
    // first start and differs for every new container.
    let password = std::env::var("RUSTYMAIL_STALWART_PASSWORT")
        .expect("set RUSTYMAIL_STALWART_PASSWORT — see the header of this file");
    JmapBackend::new(
        "http://localhost:18080".to_owned(),
        "admin".to_owned(),
        password,
    )
}

#[tokio::test]
#[ignore = "needs the Stalwart container"]
async fn the_session_finds_account_and_folders() {
    let backend = backend();
    let folders = backend.folders().await.expect("folder list");

    assert!(!folders.is_empty(), "no folders");

    // The id is the Mailbox id, NOT the name: it stays the same when someone
    // renames the folder.
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("no inbox with role `inbox`");
    assert!(!inbox.path.is_empty());
    assert_ne!(
        inbox.path, inbox.name,
        "id and name are the same — then the id is not passed through"
    );

    // The roles are named as in IMAP — the core builds on that.
    let roles: Vec<&str> = folders.iter().filter_map(|o| o.role.as_deref()).collect();
    for expected in ["inbox", "sent", "trash"] {
        assert!(
            roles.contains(&expected),
            "role {expected} missing: {roles:?}"
        );
    }
}

#[tokio::test]
#[ignore = "needs the Stalwart container"]
async fn headers_arrive_with_id_date_and_references() {
    let backend = backend();
    let folders = backend.folders().await.expect("folder list");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("inbox");

    let page = backend
        .headers(&inbox.path, None, 50)
        .await
        .expect("headers");

    assert!(!page.headers.is_empty(), "no message in the inbox");
    let first_entry = &page.headers[0];

    // A JMAP id is NOT a number. That is exactly why the contract was switched
    // to strings.
    assert!(!first_entry.id.is_empty());
    assert!(
        first_entry.id.parse::<u32>().is_err(),
        "the id looks like a UID — then the contract is wrong: {}",
        first_entry.id
    );

    // The subject must be decoded — it arrived as =?utf-8?q?…?=.
    assert!(
        first_entry.subject.contains("Grünflächenpflege"),
        "subject not decoded: {:?}",
        first_entry.subject
    );
    assert!(!first_entry.from.is_empty(), "no sender");
    assert!(
        first_entry.sent_at > 0,
        "no timestamp — RFC 3339 not parsed"
    );
    assert!(first_entry.size > 0, "no size");
}

#[tokio::test]
#[ignore = "needs the Stalwart container"]
async fn the_raw_message_comes_via_the_blob() {
    let backend = backend();
    let folders = backend.folders().await.expect("folder list");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("inbox");
    let page = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("headers");

    let raw_data = backend
        .raw_message(&inbox.path, &page.headers[0].id)
        .await
        .expect("raw message");

    let text = String::from_utf8_lossy(&raw_data);
    assert!(
        text.contains("Message-ID"),
        "no headers: {}",
        &text[..text.len().min(120)]
    );
    assert!(text.contains("Angebot anpassen"), "no content");
}

#[tokio::test]
#[ignore = "needs the Stalwart container"]
async fn set_and_remove_flags() {
    let backend = backend();
    let folders = backend.folders().await.expect("folder list");
    let inbox = folders
        .iter()
        .find(|o| o.role.as_deref() == Some("inbox"))
        .expect("inbox");
    let page = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("headers");
    let id = page.headers[0].id.clone();

    // Establish the initial state ourselves, do not assume it.
    backend
        .set_flags(&inbox.path, &id, &[], &[Flag::Flagged])
        .await
        .expect("reset");

    backend
        .set_flags(&inbox.path, &id, &[Flag::Flagged], &[])
        .await
        .expect("set");

    let flagged = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("headers");
    assert!(
        flagged.headers[0].flags.contains(&Flag::Flagged),
        "keyword did not arrive: {:?}",
        flagged.headers[0].flags
    );

    backend
        .set_flags(&inbox.path, &id, &[], &[Flag::Flagged])
        .await
        .expect("remove");

    let clean = backend
        .headers(&inbox.path, None, 1)
        .await
        .expect("headers");
    assert!(
        !clean.headers[0].flags.contains(&Flag::Flagged),
        "keyword stayed set"
    );
}
