//! IMAP gegen einen echten Server — GreenMail im Container.
//!
//! Warum nicht gegen eines der 16 Produktiv-Postfächer: Dort liegt Kundenpost.
//! Ein Test, der verschiebt und Flaggen setzt, hat darin nichts zu suchen, und
//! ein Test, der nur liest, prüft die halbe Schnittstelle.
//!
//! Alle Tests hier sind `#[ignore]`: Sie brauchen den Container. Ein Test, der
//! ohne ihn rot ist, wird irgendwann abgeschaltet statt gelesen.
//!
//! ```sh
//! docker run -d --name rustymail-greenmail -p 3025:3025 -p 3143:3143 -p 3993:3993 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.users=test:geheim@localhost -Dgreenmail.hostname=0.0.0.0' \
//!   greenmail/standalone:latest
//! cargo test -p mail-proto --features test-support --test imap_gegen_greenmail -- --ignored --nocapture
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Flag, ServerAccess, TlsMode};

fn access() -> ServerAccess {
    ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        // GreenMail legt den Nutzer als test@localhost an, der LOGIN-Name ist
        // aber „test“ — mit der Adresse als Namen lehnt es ab.
        username: "test".to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: Some(mail_proto::OutgoingServer {
            host: "localhost".to_owned(),
            port: 3465,
            tls_mode: TlsMode::Tls,
        }),
    }
}

fn backend() -> ImapBackend {
    // Ungeprüftes Zertifikat: GreenMail stellt sich sein eigenes aus. Diese
    // Tür existiert nur mit `--features test-support`.
    ImapBackend::new_unverified(access())
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn folders_arrive() {
    let backend = backend();
    let folders = backend.folders().await.expect("Ordnerliste");

    assert!(!folders.is_empty(), "kein einziger Ordner");
    assert!(
        folders.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")),
        "INBOX fehlt: {:?}",
        folders.iter().map(|o| &o.path).collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn headers_arrive_decoded() {
    let backend = backend();
    let page = backend
        .headers("INBOX", None, 50)
        .await
        .expect("Kopfzeilen");

    assert!(
        page.headers.len() >= 3,
        "zu wenige Nachrichten: {}",
        page.headers.len()
    );

    // Neueste zuerst — darauf verlässt sich die Oberfläche.
    let uids: Vec<u32> = page
        .headers
        .iter()
        .filter_map(|k| k.id.parse().ok())
        .collect();
    let mut descending = uids.clone();
    descending.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(uids, descending, "Reihenfolge ist nicht absteigend");

    // Der eigentliche Prüfpunkt: Der Betreff kam als `=?utf-8?q?…?=` über die
    // Leitung. Steht hier noch ein `=?`, ist die Kopfzeile nicht dekodiert —
    // und genau das sieht man in der Oberfläche als Kauderwelsch.
    let subjects: Vec<&str> = page.headers.iter().map(|k| k.subject.as_str()).collect();
    assert!(
        subjects.iter().any(|b| b.contains("Grünflächenpflege")),
        "Umlaut-Betreff nicht dekodiert: {subjects:?}"
    );
    assert!(
        !subjects.iter().any(|b| b.contains("=?")),
        "Kopfzeile ist roh durchgereicht: {subjects:?}"
    );

    // Absender, Datum und Grösse müssen gefüllt sein, sonst sortiert die
    // Liste nach 1970.
    for line in &page.headers {
        assert!(!line.from.is_empty(), "Absender fehlt bei UID {}", line.id);
        assert!(line.sent_at > 0, "Datum fehlt bei UID {}", line.id);
        assert!(line.size > 0, "Grösse fehlt bei UID {}", line.id);
    }

    // Die Antwort trägt References — daran hängt später die Gesprächsbildung.
    // Gezielt DIESE Antwort, nicht „die erste mit Re:". Im Postfach liegen
    // inzwischen mehrere Antworten (andere Tests senden welche), und ein
    // Test, der sich die erstbeste greift, prüft je nach Reihenfolge etwas
    // anderes — und schlägt irgendwann ohne erkennbaren Grund fehl.
    let response = page
        .headers
        .iter()
        .find(|k| k.subject.starts_with("Re: ") && k.subject.contains("Grünflächenpflege"))
        .expect("die Antwort auf das Angebot fehlt");
    assert_eq!(response.in_reply_to.as_deref(), Some("erste@beispiel.de"));
    assert!(
        response
            .references
            .iter()
            .any(|r| r.contains("erste@beispiel.de")),
        "References leer: {:?}",
        response.references
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn paging_does_not_overlap() {
    let backend = backend();

    let first_entry = backend
        .headers("INBOX", None, 2)
        .await
        .expect("erste Seite");
    assert_eq!(first_entry.headers.len(), 2);
    let cursor = first_entry
        .next_cursor
        .clone()
        .expect("es muss weitergehen");

    let second_page = backend
        .headers("INBOX", Some(&cursor), 2)
        .await
        .expect("zweite Seite");

    let first_ids: Vec<&str> = first_entry.headers.iter().map(|k| k.id.as_str()).collect();
    for line in &second_page.headers {
        assert!(
            !first_ids.contains(&line.id.as_str()),
            "Kennung {} steht auf beiden Seiten",
            line.id
        );
    }
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn the_raw_message_is_a_whole_message() {
    let backend = backend();
    let page = backend
        .headers("INBOX", None, 50)
        .await
        .expect("Kopfzeilen");
    let has_attachments = page
        .headers
        .iter()
        .find(|k| k.subject.contains("Rechnung"))
        .expect("Rechnung nicht gefunden");

    let raw_data = backend
        .raw_message("INBOX", &has_attachments.id)
        .await
        .expect("Rohfassung");

    let text = String::from_utf8_lossy(&raw_data);
    assert!(
        text.contains("Message-ID"),
        "keine Kopfzeilen in der Rohfassung"
    );
    assert!(text.contains("zahlen.csv"), "der Anhang fehlt");
    assert!(
        raw_data.len() as u32 >= has_attachments.size / 2,
        "Rohfassung ist verdächtig kurz: {} statt ~{}",
        raw_data.len(),
        has_attachments.size
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn reading_does_not_set_seen() {
    let backend = backend();

    // Zweimal dieselbe Nachricht holen. Wer mit SELECT und BODY[] statt
    // EXAMINE und BODY.PEEK[] arbeitet, dreht beim ersten Mal ungelesen auf
    // gelesen — und bemerkt es nie, weil die Liste danach stimmt.
    let before = backend.headers("INBOX", None, 1).await.expect("Kopfzeilen");
    let uid = before.headers[0].id.clone();

    // Den Ausgangszustand SELBST herstellen, statt ihn vorauszusetzen.
    // Andere Tests und die Anwendung setzen in diesem Postfach Flaggen; ein
    // Test, der „ist bestimmt noch ungelesen" annimmt, ist irgendwann rot
    // und sagt dann nichts über den Code.
    backend
        .set_flags("INBOX", &uid, &[], &[Flag::Seen])
        .await
        .expect("Ausgangszustand herstellen");

    backend
        .raw_message("INBOX", &uid)
        .await
        .expect("Rohfassung");

    let after = backend.headers("INBOX", None, 1).await.expect("Kopfzeilen");
    assert!(
        !after.headers[0].flags.contains(&Flag::Seen),
        "Das Öffnen hat \\Seen gesetzt"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn set_and_remove_flags() {
    let backend = backend();
    let page = backend.headers("INBOX", None, 1).await.expect("Kopfzeilen");
    let uid = page.headers[0].id.clone();

    backend
        .set_flags("INBOX", &uid, &[Flag::Flagged], &[])
        .await
        .expect("setzen");

    let flagged = backend.headers("INBOX", None, 1).await.expect("Kopfzeilen");
    assert!(
        flagged.headers[0].flags.contains(&Flag::Flagged),
        "Flagge kam nicht an: {:?}",
        flagged.headers[0].flags
    );

    backend
        .set_flags("INBOX", &uid, &[], &[Flag::Flagged])
        .await
        .expect("wegnehmen");

    let clean = backend.headers("INBOX", None, 1).await.expect("Kopfzeilen");
    assert!(
        !clean.headers[0].flags.contains(&Flag::Flagged),
        "Flagge blieb stehen"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn append_keeps_the_given_date() {
    let backend = backend();

    // Bewusst OHNE Date-Kopfzeile: Dann ist das Datum, das die Liste zeigt,
    // allein das internaldate des Servers — und genau das soll APPEND
    // setzen. Mit Date-Kopfzeile würde der Test an ihr vorbeiprüfen.
    let raw_data = b"From: alt@beispiel.de\r\n\
To: test@localhost\r\n\
Subject: Aus dem Archiv\r\n\
Message-ID: <archiv-pruefung@beispiel.de>\r\n\
\r\n\
Eine alte Nachricht.\r\n";

    // 1. Juli 2021, 12:00:00 UTC.
    let past: i64 = 1_625_140_800_000;

    backend
        .append("Gesendet", raw_data, past, &[Flag::Seen])
        .await
        .expect("APPEND");

    let page = backend
        .headers("Gesendet", None, 50)
        .await
        .expect("Kopfzeilen");

    let appended = page
        .headers
        .iter()
        .find(|line| line.subject == "Aus dem Archiv")
        .expect("die eingelegte Nachricht fehlt");

    // Der eigentliche Prüfpunkt. Ohne internaldate stünde hier der Zeitpunkt
    // des Einlegens — also heute — und die Nachricht rutschte in einer nach
    // Datum sortierten Liste nach oben, als wäre sie neu.
    let deviation = (appended.sent_at - past).abs();
    assert!(
        deviation < 1000,
        "Datum nicht übernommen: erwartet {past}, bekommen {} (Abweichung {deviation} ms)",
        appended.sent_at
    );

    assert!(
        appended.flags.contains(&Flag::Seen),
        "die Flagge kam nicht mit: {:?}",
        appended.flags
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn each_uid_carries_its_own_headers() {
    // Der Prüfpunkt, der bisher gefehlt hat: Die bisherigen Tests prüften,
    // DASS Felder gefüllt sind — nicht, dass sie zur richtigen Nachricht
    // gehören. Eine Verschiebung um eine Stelle fällt dabei nicht auf.
    let backend = backend();
    let page = backend
        .headers("INBOX", None, 100)
        .await
        .expect("Kopfzeilen");

    let mut seen: Vec<(u32, String, Option<String>)> = page
        .headers
        .iter()
        .filter_map(|line| {
            Some((
                line.id.parse().ok()?,
                line.subject.clone(),
                line.message_id.clone(),
            ))
        })
        .collect();
    seen.sort_by_key(|(uid, _, _)| *uid);

    for (uid, subject, message_id) in &seen {
        println!("uid={uid} betreff={subject:?} id={message_id:?}");
    }

    // Keine Kennung darf doppelt vorkommen — zwei UIDs mit derselben
    // Message-Id heisst, dass eine Antwort die Kopfzeilen ihrer Nachbarin
    // bekommen hat.
    let mut ids: Vec<&String> = seen.iter().filter_map(|(_, _, id)| id.as_ref()).collect();
    let before = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(
        ids.len(),
        before,
        "zwei UIDs tragen dieselbe Message-Id: {seen:?}"
    );

    // Und die Testpost muss vollständig sein.
    let subjects: Vec<&str> = seen.iter().map(|(_, b, _)| b.as_str()).collect();
    for expected in ["Notiz an mich", "Rechnung 2026-1147"] {
        assert!(
            subjects.iter().any(|b| b.contains(expected)),
            "{expected:?} fehlt: {subjects:?}"
        );
    }
}

// XOAUTH2 lässt sich hier NICHT prüfen: GreenMail verlangt die Anmeldedaten
// in derselben Zeile (SASL-IR), `async-imap` schickt sie erst nach der
// Aufforderung des Servers. Beide Formen sind zulässig, Gmail und Outlook
// können beide — GreenMail nur die eine.
//
// Ein Test dagegen wäre zudem aus dem falschen Grund grün gewesen: GreenMails
// Ablehnung „Missing argument" kommt als `AnmeldungAbgelehnt` an, genau wie
// ein abgelaufenes Token. Er hätte bestanden, ohne irgendetwas zu zeigen.
//
// Geprüft wird XOAUTH2 deshalb in `xoauth2_gegen_stub.rs` gegen einen
// eigenen Server, der mitschreibt, was wirklich über die Leitung geht.
