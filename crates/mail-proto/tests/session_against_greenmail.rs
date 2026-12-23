//! A cached IMAP session that the server closed silently.
//!
//! GreenMail drops a reused session after a minute or two of idling.
//! async-imap does not notice: the stream ends without a tagged response,
//! and LIST returns an empty list instead of an error. After that every
//! command failed on the dead session until the app was restarted
//! (found on 14.12.2026).
//!
//! Instead of waiting two minutes, `drop_session` cuts the session just as
//! silently: reading returns end of stream, writing disappears.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test session_against_greenmail -- --ignored
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, ProtocolError, ServerAccess, TlsMode};

/// User `abgleich`: belongs to this test and the sync test in mail-core,
/// not to the shared test mailbox.
fn backend() -> ImapBackend {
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

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn a_silently_closed_session_is_replaced_instead_of_answering_empty() {
    let backend = backend();
    let before = backend.folders().await.expect("folder list");
    assert!(before.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")));

    // LIST: used to be silently empty ("Sent folder not found").
    backend.drop_session().await;
    let folders = backend
        .folders()
        .await
        .expect("folder list after dropping the session");
    assert_eq!(
        folders.len(),
        before.len(),
        "the dead session made up a folder list: {:?}",
        folders.iter().map(|o| &o.path).collect::<Vec<_>>()
    );

    // EXAMINE + FETCH: used to be a folder without UIDVALIDITY and without
    // mail, which to the sync meant "everything deleted".
    let page = backend.headers("INBOX", None, 5).await.expect("headers");
    backend.drop_session().await;
    let again = backend
        .headers("INBOX", None, 5)
        .await
        .expect("headers after dropping the session");
    assert!(again.uidvalidity.is_some(), "EXAMINE on the dead session");
    assert_eq!(again.headers.len(), page.headers.len());

    // The changes path: a silent end must not mean "everything removed".
    let sync_state = again.sync_state.clone().expect("state of the first page");
    let known: Vec<String> = again.headers.iter().map(|k| k.id.clone()).collect();
    backend.drop_session().await;
    let changes = backend
        .changes("INBOX", &sync_state, &known)
        .await
        .expect("changes after dropping the session")
        .expect("changes path");
    assert!(
        changes.removed.is_empty(),
        "the dead session declared {} mails deleted",
        changes.removed.len()
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn append_is_not_retried_but_the_next_request_works() {
    let backend = backend();
    backend.folders().await.expect("folder list");

    // APPEND cannot be repeated: nobody knows whether the server executed it
    // before the connection broke. So: an error, and no second attempt that
    // could store the mail twice.
    backend.drop_session().await;
    let raw = b"From: a@beispiel.example\r\nSubject: nie abgelegt\r\n\r\nText\r\n";
    let error = backend
        .append("INBOX", raw, 1_765_706_400_000, &[])
        .await
        .expect_err("nothing can be stored on the dead session");
    assert!(
        matches!(error, ProtocolError::Unreachable(_)),
        "wrong kind of error: {error:?}"
    );

    // The dead session is discarded: the next command logs in again.
    let folders = backend.folders().await.expect("folder list afterwards");
    assert!(
        folders.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")),
        "the dead session stayed"
    );
}
