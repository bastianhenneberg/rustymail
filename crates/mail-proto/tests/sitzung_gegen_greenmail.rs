//! Eine gemerkte IMAP-Sitzung, die der Server still geschlossen hat.
//!
//! GreenMail legt eine wiederverwendete Sitzung nach ein, zwei Minuten
//! Leerlauf auf. async-imap merkt das nicht: Der Strom endet ohne getaggte
//! Antwort, und LIST liefert eine leere Liste statt eines Fehlers. Danach
//! scheiterte jeder Befehl an der toten Sitzung, bis die App neu startete
//! (gefunden am 14.12.2026).
//!
//! Statt zwei Minuten zu warten, kappt `sitzung_kappen` die Sitzung genauso
//! still: Lesen liefert das Ende, Schreiben verschwindet.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test sitzung_gegen_greenmail -- --ignored
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, ProtocolError, ServerAccess, TlsMode};

/// Benutzer `abgleich`: gehört diesem Test und dem Abgleich-Test in
/// mail-core, nicht der gemeinsamen Testpost.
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
#[ignore = "braucht den GreenMail-Container"]
async fn a_silently_closed_session_is_replaced_instead_of_answering_empty() {
    let backend = backend();
    let before = backend.folders().await.expect("Ordnerliste");
    assert!(before.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")));

    // LIST: früher still leer („Gesendet-Ordner nicht gefunden").
    backend.drop_session().await;
    let folders = backend
        .folders()
        .await
        .expect("Ordnerliste nach dem Kappen");
    assert_eq!(
        folders.len(),
        before.len(),
        "die tote Sitzung hat eine Ordnerliste erfunden: {:?}",
        folders.iter().map(|o| &o.path).collect::<Vec<_>>()
    );

    // EXAMINE + FETCH: früher ein Ordner ohne UIDVALIDITY und ohne Post —
    // für den Abgleich „alles gelöscht".
    let page = backend.headers("INBOX", None, 5).await.expect("Kopfzeilen");
    backend.drop_session().await;
    let again = backend
        .headers("INBOX", None, 5)
        .await
        .expect("Kopfzeilen nach dem Kappen");
    assert!(again.uidvalidity.is_some(), "EXAMINE auf der toten Sitzung");
    assert_eq!(again.headers.len(), page.headers.len());

    // Der Änderungsweg: Ein stilles Ende darf nicht „alles entfernt" heissen.
    let sync_state = again.sync_state.clone().expect("Stand der ersten Seite");
    let known: Vec<String> = again.headers.iter().map(|k| k.id.clone()).collect();
    backend.drop_session().await;
    let changes = backend
        .changes("INBOX", &sync_state, &known)
        .await
        .expect("Änderungen nach dem Kappen")
        .expect("Änderungsweg");
    assert!(
        changes.removed.is_empty(),
        "die tote Sitzung hat {} Mails für gelöscht erklärt",
        changes.removed.len()
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn append_is_not_retried_but_the_next_request_works() {
    let backend = backend();
    backend.folders().await.expect("Ordnerliste");

    // APPEND ist nicht wiederholbar: Ob der Server es vor dem Abbruch
    // ausgeführt hat, weiss niemand. Also ein Fehler — und kein zweiter
    // Versuch, der die Mail doppelt ablegen könnte.
    backend.drop_session().await;
    let raw = b"From: a@beispiel.de\r\nSubject: nie abgelegt\r\n\r\nText\r\n";
    let error = backend
        .append("INBOX", raw, 1_765_706_400_000, &[])
        .await
        .expect_err("auf der toten Sitzung kann nichts abgelegt werden");
    assert!(
        matches!(error, ProtocolError::Unreachable(_)),
        "falsche Fehlerart: {error:?}"
    );

    // Die tote Sitzung ist verworfen: Der nächste Befehl meldet neu an.
    let folders = backend.folders().await.expect("Ordnerliste danach");
    assert!(
        folders.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")),
        "die tote Sitzung ist geblieben"
    );
}
