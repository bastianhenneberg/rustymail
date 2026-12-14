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
use mail_proto::{Kontobackend, Protokollfehler, Verschluesselung, Zugang};

/// Benutzer `abgleich`: gehört diesem Test und dem Abgleich-Test in
/// mail-core, nicht der gemeinsamen Testpost.
fn backend() -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".to_owned(),
        port: 3993,
        benutzer: "abgleich".to_owned(),
        geheimnis: "geheim".to_owned(),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn eine_still_geschlossene_sitzung_wird_ersetzt_statt_leer_zu_antworten() {
    let backend = backend();
    let vorher = backend.ordner().await.expect("Ordnerliste");
    assert!(vorher.iter().any(|o| o.pfad.eq_ignore_ascii_case("INBOX")));

    // LIST: früher still leer („Gesendet-Ordner nicht gefunden").
    backend.sitzung_kappen().await;
    let ordner = backend.ordner().await.expect("Ordnerliste nach dem Kappen");
    assert_eq!(
        ordner.len(),
        vorher.len(),
        "die tote Sitzung hat eine Ordnerliste erfunden: {:?}",
        ordner.iter().map(|o| &o.pfad).collect::<Vec<_>>()
    );

    // EXAMINE + FETCH: früher ein Ordner ohne UIDVALIDITY und ohne Post —
    // für den Abgleich „alles gelöscht".
    let seite = backend
        .kopfzeilen("INBOX", None, 5)
        .await
        .expect("Kopfzeilen");
    backend.sitzung_kappen().await;
    let erneut = backend
        .kopfzeilen("INBOX", None, 5)
        .await
        .expect("Kopfzeilen nach dem Kappen");
    assert!(
        erneut.uidvalidity.is_some(),
        "EXAMINE auf der toten Sitzung"
    );
    assert_eq!(erneut.kopfzeilen.len(), seite.kopfzeilen.len());

    // Der Änderungsweg: Ein stilles Ende darf nicht „alles entfernt" heissen.
    let stand = erneut.stand.clone().expect("Stand der ersten Seite");
    let bekannte: Vec<String> = erneut
        .kopfzeilen
        .iter()
        .map(|k| k.kennung.clone())
        .collect();
    backend.sitzung_kappen().await;
    let aenderungen = backend
        .aenderungen("INBOX", &stand, &bekannte)
        .await
        .expect("Änderungen nach dem Kappen")
        .expect("Änderungsweg");
    assert!(
        aenderungen.entfernt.is_empty(),
        "die tote Sitzung hat {} Mails für gelöscht erklärt",
        aenderungen.entfernt.len()
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn einlegen_wird_nicht_wiederholt_aber_die_naechste_anfrage_geht() {
    let backend = backend();
    backend.ordner().await.expect("Ordnerliste");

    // APPEND ist nicht wiederholbar: Ob der Server es vor dem Abbruch
    // ausgeführt hat, weiss niemand. Also ein Fehler — und kein zweiter
    // Versuch, der die Mail doppelt ablegen könnte.
    backend.sitzung_kappen().await;
    let roh = b"From: a@beispiel.de\r\nSubject: nie abgelegt\r\n\r\nText\r\n";
    let fehler = backend
        .anhaengen("INBOX", roh, 1_765_706_400_000, &[])
        .await
        .expect_err("auf der toten Sitzung kann nichts abgelegt werden");
    assert!(
        matches!(fehler, Protokollfehler::NichtErreichbar(_)),
        "falsche Fehlerart: {fehler:?}"
    );

    // Die tote Sitzung ist verworfen: Der nächste Befehl meldet neu an.
    let ordner = backend.ordner().await.expect("Ordnerliste danach");
    assert!(
        ordner.iter().any(|o| o.pfad.eq_ignore_ascii_case("INBOX")),
        "die tote Sitzung ist geblieben"
    );
}
