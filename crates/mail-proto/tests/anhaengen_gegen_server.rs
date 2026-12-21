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
//! RUSTYMAIL_GEHEIMNIS=<passwort> cargo test -p mail-proto --features
//! test-support --test anhaengen_gegen_server -- --ignored --test-threads=1`

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_proto::imap::ImapBackend;
use mail_proto::{Kontobackend, Verschluesselung, Zugang};

fn umgebung(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} setzen, siehe Kopf dieser Datei"))
}

/// Jeder Aufruf ist eine eigene Verbindung, wie ein zweites Gerät.
fn backend() -> ImapBackend {
    ImapBackend::neu_ungeprueft(Zugang {
        host: "localhost".to_owned(),
        port: umgebung("RUSTYMAIL_IMAPS").parse().expect("Port"),
        benutzer: umgebung("RUSTYMAIL_BENUTZER"),
        geheimnis: umgebung("RUSTYMAIL_GEHEIMNIS"),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

fn kennzeichen() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos()
}

/// Eine Mail mit `zeilen` Zeilen Text zu je 75 Bytes.
fn mail(message_id: &str, zeilen: usize) -> Vec<u8> {
    let mut roh = format!(
        "From: a@beispiel.de\r\nTo: b@beispiel.de\r\nSubject: {message_id}\r\n\
         Message-ID: <{message_id}>\r\nDate: Mon, 21 Dec 2026 10:00:00 +0000\r\n\r\nHallo\r\n"
    )
    .into_bytes();
    for _ in 0..zeilen {
        roh.extend_from_slice(
            b"Eine Zeile, damit die Antwort auf das Holen mehr als ein Paket braucht.\r\n",
        );
    }
    roh
}

async fn entwuerfe(backend: &ImapBackend) -> String {
    let ordner = backend.ordner().await.expect("Ordnerliste");
    match ordner.iter().find(|o| o.rolle.as_deref() == Some("drafts")) {
        Some(ordner) => ordner.pfad.clone(),
        None => backend
            .entwuerfe_ordner_anlegen()
            .await
            .expect("Entwürfe anlegen"),
    }
}

/// Gezählt über die UIDs, nicht über die Suche nach der Message-ID: Stalwart
/// findet `HEADER Message-ID` nicht (gemessen am 21.12.2026).
async fn anzahl(backend: &ImapBackend, pfad: &str) -> usize {
    backend
        .kennungen(pfad)
        .await
        .expect("Kennungen")
        .kennungen
        .len()
}

#[tokio::test]
#[ignore = "braucht einen Server, siehe scripts/anhaengen-gegen-server.sh"]
async fn neue_post_im_gewaehlten_ordner_stoert_das_ablegen_nicht() {
    let geraet = backend();
    let anderes = backend();
    let ziel = entwuerfe(&geraet).await;
    let zeichen = kennzeichen();

    for (nummer, pfad) in ["INBOX", ziel.as_str()].into_iter().enumerate() {
        // INBOX bleibt auf der Verbindung gewählt.
        geraet
            .kopfzeilen("INBOX", None, 5)
            .await
            .expect("INBOX öffnen");
        anderes
            .anhaengen(
                "INBOX",
                &mail(&format!("aussen-{zeichen}-{nummer}@beispiel.de"), 0),
                0,
                &[],
            )
            .await
            .expect("Post von außen");
        // Zeit für den Server, die neue Post der ersten Verbindung anzukündigen.
        tokio::time::sleep(Duration::from_secs(1)).await;

        let vorher = anzahl(&anderes, pfad).await;
        let eigene = mail(&format!("eigen-{zeichen}-{nummer}@beispiel.de"), 0);
        geraet
            .anhaengen(pfad, &eigene, 0, &[])
            .await
            .unwrap_or_else(|fehler| panic!("Ablegen in {pfad} nach neuer Post: {fehler}"));
        assert_eq!(
            anzahl(&anderes, pfad).await,
            vorher + 1,
            "{pfad}: genau eine Mail mehr"
        );
    }
}

#[tokio::test]
#[ignore = "braucht einen Server, siehe scripts/anhaengen-gegen-server.sh"]
async fn ein_abgebrochener_befehl_verdirbt_das_naechste_ablegen_nicht() {
    let geraet = backend();
    let anderes = backend();
    let ziel = entwuerfe(&geraet).await;
    let zeichen = kennzeichen();

    // Rund 4 MB: Das Holen dauert auch auf dem eigenen Rechner einige
    // Millisekunden, und ein Abbruch trifft mitten in die Antwort.
    anderes
        .anhaengen(
            "INBOX",
            &mail(&format!("gross-{zeichen}@beispiel.de"), 55_000),
            0,
            &[],
        )
        .await
        .expect("große Mail");
    let gross = anderes
        .kennungen("INBOX")
        .await
        .expect("Kennungen")
        .kennungen
        .last()
        .cloned()
        .expect("die große Mail");

    let mut abgebrochen = 0;
    for frist in [1, 2, 4, 8, 16, 32, 64] {
        // Eine stehende Sitzung, damit der Abbruch im Befehl trifft und nicht
        // in der Anmeldung.
        geraet.ordner().await.expect("Ordnerliste");
        let holen = geraet.rohfassung("INBOX", &gross);
        if tokio::time::timeout(Duration::from_millis(frist), holen)
            .await
            .is_ok()
        {
            continue;
        }
        abgebrochen += 1;

        let vorher = anzahl(&anderes, &ziel).await;
        let eigene = mail(&format!("nach-abbruch-{zeichen}-{frist}@beispiel.de"), 0);
        let ergebnis = geraet.anhaengen(&ziel, &eigene, 0, &[]).await;
        let nachher = anzahl(&anderes, &ziel).await;
        assert!(
            ergebnis.is_ok(),
            "Abbruch nach {frist} ms, danach Ablegen: {ergebnis:?}"
        );
        assert_eq!(
            nachher,
            vorher + 1,
            "Abbruch nach {frist} ms: genau eine Mail mehr"
        );
    }
    assert!(
        abgebrochen >= 2,
        "nur {abgebrochen} Abbrüche, der Test prüft nichts"
    );
}
