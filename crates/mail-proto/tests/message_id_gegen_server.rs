//! `nach_message_id` gegen einen echten IMAP-Server im eigenen Container:
//! Stalwart, GreenMail, Dovecot.
//!
//! Ein Treffer muss genau die gesuchte Nachricht sein: `HEADER` sucht
//! einen Teil, also träfe sonst auch eine, deren Kennung die gesuchte nur
//! enthält. Dann löschte das Aufräumen eines Entwurfs eine fremde Nachricht.
//!
//! Stalwart durchsucht die Kopfzeile Message-ID nicht (#1964): `UID SEARCH
//! HEADER Message-ID …` ist dort immer leer, in jeder Schreibweise und auch
//! Minuten nach dem Ablegen. Ohne eigenen Vergleich ist dieser Test gegen
//! Stalwart rot, gegen GreenMail und Dovecot grün.
//!
//! Er legt Nachrichten im Eingang ab und löscht sie danach wieder. Also nur
//! gegen ein Postfach, das niemand sonst benutzt.
//!
//! ```sh
//! # Stalwart: Einrichtung wie in nanohive-mail/scripts/against-stalwart.sh
//! RUSTYMAIL_SUCHE_HOST=127.0.0.1 RUSTYMAIL_SUCHE_PORT=<993 des Containers> \
//! RUSTYMAIL_SUCHE_BENUTZER=probe RUSTYMAIL_SUCHE_GEHEIMNIS=… \
//!   cargo test -p mail-proto --features test-support --test message_id_gegen_server \
//!   -- --ignored --nocapture
//! ```
#![cfg(feature = "test-support")]

use mail_proto::imap::ImapBackend;
use mail_proto::{Anmeldeart, Fundlage, Kontobackend, Verschluesselung, Zugang};

fn umgebung(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} setzen — siehe Kopf dieser Datei"))
}

fn backend() -> ImapBackend {
    // Ungeprüftes Zertifikat: Jeder Container stellt sich sein eigenes aus.
    ImapBackend::neu_ungeprueft(Zugang {
        host: umgebung("RUSTYMAIL_SUCHE_HOST"),
        port: umgebung("RUSTYMAIL_SUCHE_PORT").parse().expect("Port"),
        benutzer: umgebung("RUSTYMAIL_SUCHE_BENUTZER"),
        geheimnis: umgebung("RUSTYMAIL_SUCHE_GEHEIMNIS"),
        verschluesselung: Verschluesselung::Tls,
        anmeldeart: Anmeldeart::Passwort,
        senden: None,
    })
}

fn nachricht(message_id: &str, betreff: &str) -> Vec<u8> {
    format!(
        "From: probe@example.org\r\n\
         To: probe@example.org\r\n\
         Subject: {betreff}\r\n\
         Message-ID: <{message_id}>\r\n\
         Date: Mon, 21 Dec 2026 22:00:00 +0000\r\n\
         \r\n\
         Wiederfinden.\r\n"
    )
    .into_bytes()
}

#[tokio::test]
#[ignore = "braucht einen IMAP-Server im eigenen Container"]
async fn eine_eben_abgelegte_nachricht_findet_sich_ueber_ihre_message_id() {
    let backend = backend();
    let einmalig = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    let gesucht = format!("nanohive-suche-{einmalig}@rustymail");
    // Eine Nachbarin, deren Kennung die gesuchte enthält. `HEADER` sucht
    // einen Teil und findet beide; ein Treffer ist trotzdem nur die eine.
    let nachbarin = format!("x{gesucht}");
    for (message_id, betreff) in [(&gesucht, "Gesucht"), (&nachbarin, "Nachbarin")] {
        backend
            .anhaengen(
                "INBOX",
                &nachricht(message_id, betreff),
                1_797_890_400_000,
                &[],
            )
            .await
            .expect("ablegen");
    }

    let funde = backend
        .nach_message_id("INBOX", &gesucht)
        .await
        .expect("suchen")
        .fundorte();
    let nie_da = backend
        .nach_message_id("INBOX", &format!("nie-abgelegt-{einmalig}@rustymail"))
        .await
        .expect("suchen");
    let nachbarin_funde = backend
        .nach_message_id("INBOX", &nachbarin)
        .await
        .expect("suchen")
        .fundorte();

    // Erst aufräumen, dann urteilen: Ein roter Lauf soll nichts liegen lassen.
    for fundort in funde.iter().chain(&nachbarin_funde) {
        backend
            .endgueltig_loeschen("INBOX", fundort)
            .await
            .expect("aufräumen");
    }

    println!("gesucht: {funde:?}, Nachbarin: {nachbarin_funde:?}, nie da: {nie_da:?}");
    assert_eq!(funde.len(), 1, "die eben abgelegte Nachricht: {funde:?}");
    assert_eq!(
        nachbarin_funde.len(),
        1,
        "die Nachbarin: {nachbarin_funde:?}"
    );
    assert_ne!(funde[0].kennung, nachbarin_funde[0].kennung);
    // Ein kleiner Ordner ist ganz durchgesehen: Das Nein ist sicher.
    assert_eq!(nie_da, Fundlage::NichtDa);
}

/// Was die eigene Durchsicht kostet. Auf Stalwart trifft jeder neue Entwurf
/// diesen Weg. Die Ordner in `RUSTYMAIL_SUCHE_ORDNER` (durch Komma getrennt)
/// müssen schon gefüllt sein, je Nachricht mit
/// `Message-ID: <fuellung-{ordner}-{nummer}@rustymail>`, Nummern ab 0.
#[tokio::test]
#[ignore = "braucht einen gefüllten IMAP-Server im eigenen Container"]
async fn durchsicht_messen() {
    let backend = backend();
    // Die Anmeldung soll nicht mitgemessen werden.
    backend.ordner().await.expect("anmelden");
    for ordner in umgebung("RUSTYMAIL_SUCHE_ORDNER").split(',') {
        let anzahl = backend
            .kopfzeilen(ordner, None, 1)
            .await
            .expect("Ordner")
            .kopfzeilen
            .len();
        assert_eq!(anzahl, 1, "{ordner} ist leer");
        for (was, message_id) in [
            ("fehlt", "gibt-es-nicht@rustymail".to_owned()),
            ("neueste", neueste(&backend, ordner).await),
        ] {
            let mut zeiten = Vec::new();
            let mut lage = None;
            for _ in 0..3 {
                let anfang = std::time::Instant::now();
                lage = Some(
                    backend
                        .nach_message_id(ordner, &message_id)
                        .await
                        .expect("suchen"),
                );
                zeiten.push(anfang.elapsed().as_millis());
            }
            println!("{ordner}, {was}: {zeiten:?} ms, {lage:?}");
        }
    }
}

async fn neueste(backend: &ImapBackend, ordner: &str) -> String {
    backend
        .kopfzeilen(ordner, None, 1)
        .await
        .expect("Ordner")
        .kopfzeilen
        .into_iter()
        .next()
        .and_then(|kopf| kopf.message_id)
        .expect("Message-ID der neuesten")
}
