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
use mail_proto::{AccountBackend, AuthMethod, Lookup, ServerAccess, TlsMode};

fn env_var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} setzen — siehe Kopf dieser Datei"))
}

fn backend() -> ImapBackend {
    // Ungeprüftes Zertifikat: Jeder Container stellt sich sein eigenes aus.
    ImapBackend::new_unverified(ServerAccess {
        host: env_var("RUSTYMAIL_SUCHE_HOST"),
        port: env_var("RUSTYMAIL_SUCHE_PORT").parse().expect("Port"),
        username: env_var("RUSTYMAIL_SUCHE_BENUTZER"),
        secret: env_var("RUSTYMAIL_SUCHE_GEHEIMNIS"),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

fn message(message_id: &str, subject: &str) -> Vec<u8> {
    format!(
        "From: probe@example.org\r\n\
         To: probe@example.org\r\n\
         Subject: {subject}\r\n\
         Message-ID: <{message_id}>\r\n\
         Date: Mon, 21 Dec 2026 22:00:00 +0000\r\n\
         \r\n\
         Wiederfinden.\r\n"
    )
    .into_bytes()
}

#[tokio::test]
#[ignore = "braucht einen IMAP-Server im eigenen Container"]
async fn a_just_appended_message_is_found_by_its_message_id() {
    let backend = backend();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    let wanted = format!("nanohive-suche-{unique}@rustymail");
    // Eine Nachbarin, deren Kennung die gesuchte enthält. `HEADER` sucht
    // einen Teil und findet beide; ein Treffer ist trotzdem nur die eine.
    let neighbour = format!("x{wanted}");
    for (message_id, subject) in [(&wanted, "Gesucht"), (&neighbour, "Nachbarin")] {
        backend
            .append(
                "INBOX",
                &message(message_id, subject),
                1_797_890_400_000,
                &[],
            )
            .await
            .expect("ablegen");
    }

    let hits = backend
        .find_by_message_id("INBOX", &wanted)
        .await
        .expect("suchen")
        .locations();
    let never_there = backend
        .find_by_message_id("INBOX", &format!("nie-abgelegt-{unique}@rustymail"))
        .await
        .expect("suchen");
    let neighbour_hits = backend
        .find_by_message_id("INBOX", &neighbour)
        .await
        .expect("suchen")
        .locations();

    // Erst aufräumen, dann urteilen: Ein roter Lauf soll nichts liegen lassen.
    for location in hits.iter().chain(&neighbour_hits) {
        backend
            .delete_permanently("INBOX", location)
            .await
            .expect("aufräumen");
    }

    println!("gesucht: {hits:?}, Nachbarin: {neighbour_hits:?}, nie da: {never_there:?}");
    assert_eq!(hits.len(), 1, "die eben abgelegte Nachricht: {hits:?}");
    assert_eq!(neighbour_hits.len(), 1, "die Nachbarin: {neighbour_hits:?}");
    assert_ne!(hits[0].id, neighbour_hits[0].id);
    // Ein kleiner Ordner ist ganz durchgesehen: Das Nein ist sicher.
    assert_eq!(never_there, Lookup::Absent);
}

/// Was die eigene Durchsicht kostet. Auf Stalwart trifft jeder neue Entwurf
/// diesen Weg. Die Ordner in `RUSTYMAIL_SUCHE_ORDNER` (durch Komma getrennt)
/// müssen schon gefüllt sein, je Nachricht mit
/// `Message-ID: <fuellung-{ordner}-{nummer}@rustymail>`, Nummern ab 0.
#[tokio::test]
#[ignore = "braucht einen gefüllten IMAP-Server im eigenen Container"]
async fn measure_scan() {
    let backend = backend();
    // Die Anmeldung soll nicht mitgemessen werden.
    backend.folders().await.expect("anmelden");
    for folders in env_var("RUSTYMAIL_SUCHE_ORDNER").split(',') {
        let count = backend
            .headers(folders, None, 1)
            .await
            .expect("Ordner")
            .headers
            .len();
        assert_eq!(count, 1, "{folders} ist leer");
        for (what, message_id) in [
            ("fehlt", "gibt-es-nicht@rustymail".to_owned()),
            ("neueste", newest(&backend, folders).await),
        ] {
            let mut times = Vec::new();
            let mut lookup = None;
            for _ in 0..3 {
                let start = std::time::Instant::now();
                lookup = Some(
                    backend
                        .find_by_message_id(folders, &message_id)
                        .await
                        .expect("suchen"),
                );
                times.push(start.elapsed().as_millis());
            }
            println!("{folders}, {what}: {times:?} ms, {lookup:?}");
        }
    }
}

async fn newest(backend: &ImapBackend, folders: &str) -> String {
    backend
        .headers(folders, None, 1)
        .await
        .expect("Ordner")
        .headers
        .into_iter()
        .next()
        .and_then(|header| header.message_id)
        .expect("Message-ID der neuesten")
}
