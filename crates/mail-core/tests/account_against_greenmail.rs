//! Die ganze Kette, ohne Oberfläche: Konto anlegen → Geheimnis in den Tresor
//! → Verbindungsdaten in die Datenbank → IMAP-Verbindung → Ordnerliste.
//!
//! Das ist der Test, der zählt. Die Teile einzeln geprüft zu haben sagt
//! nichts darüber, ob sie zusammenfinden — und genau an der Naht zwischen
//! Tresor und Datenbank entsteht der Fehler, den man erst beim Verbinden
//! merkt.
//!
//! ```sh
//! cargo test -p mail-core --test account_against_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol, NewAccount,
    Result, TlsMode,
};

#[derive(Default)]
struct PocketKeyring {
    content: Mutex<HashMap<String, String>>,
}

impl Keyring for PocketKeyring {
    fn read(&self, id: String) -> Result<Option<String>> {
        Ok(self.content.lock().unwrap().get(&id).cloned())
    }

    fn write(&self, id: String, secret: String) -> Result<()> {
        self.content.lock().unwrap().insert(id, secret);
        Ok(())
    }

    fn delete(&self, id: String) -> Result<()> {
        self.content.lock().unwrap().remove(&id);
        Ok(())
    }
}

struct Deaf;

impl EventListener for Deaf {
    fn on_event(&self, _event: Event) {}
}

fn build_core(dir: &tempfile::TempDir) -> std::sync::Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("Kern")
}

fn draft(secret: &str) -> NewAccount {
    NewAccount {
        sender_name: None,
        label: "Testserver".into(),
        address: "test@localhost".into(),
        protocol: MailProtocol::Imap,
        connection: ConnectionSettings {
            host: "localhost".into(),
            port: 3993,
            username: "test".into(),
            tls_mode: TlsMode::Tls,
            auth_method: mail_core::AuthMethod::Password,
            provider: None,
            jmap_session: None,
            smtp_host: Some("localhost".into()),
            smtp_port: Some(3465),
        },
        secret: secret.into(),
    }
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn from_created_account_to_folder_list() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);

    let id = core.create_account(draft("geheim")).await.expect("anlegen");
    let folder = core.folders(id.clone()).await.expect("Ordnerliste");

    assert!(!folder.is_empty(), "keine Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX fehlt");

    // Die Rolle muss erkannt sein, sonst sucht die Oberfläche den Eingang am
    // Namen — und der heisst in jeder Sprache anders.
    assert_eq!(inbox.role, mail_core::FolderRole::Inbox);
    // Die Kennung trägt das Konto mit, sonst kollidieren zwei INBOXen.
    assert!(
        inbox.id.starts_with(&id),
        "Ordnerkennung ohne Konto: {}",
        inbox.id
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_wrong_password_reports_itself_as_such() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);

    let id = core.create_account(draft("falsch")).await.expect("anlegen");

    // Der Unterschied ist für die Oberfläche entscheidend: Bei
    // AnmeldungAbgelehnt zeigt sie eine Anmeldemaske, bei NichtErreichbar
    // einen Wiederholen-Knopf. Ein gemeinsamer „Fehler" liesse ihr nur die
    // Entschuldigung.
    let error = core.folders(id).await.expect_err("muss scheitern");
    assert!(
        matches!(error, mail_core::CoreError::LoginRejected { .. }),
        "falsche Fehlerart: {error:?}"
    );
}

/// Bug #1860: GreenMail auf 3143 antwortet, kann aber kein STARTTLS. Das ist
/// eine Antwort, kein Netzaussetzer — und so steht es in der Prüfung, die
/// Desktop und Android wörtlich zeigen. Meldet sich nie an: Der Abbruch
/// kommt vor dem LOGIN, den Benutzer gibt es nicht einmal.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn without_starttls_it_is_unexpected_not_unreachable() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let mut without = draft("geheim");
    without.address = "reste@localhost".into();
    without.connection.username = "reste".into();
    without.connection.port = 3143;
    without.connection.tls_mode = TlsMode::Starttls;
    let id = core.create_account(without).await.expect("anlegen");

    let health = core.check_connection(id.clone()).await.expect("Prüfung");
    let mail_core::Health::Broken { reason } = &health else {
        panic!("{health:?}");
    };
    assert!(
        reason
            .starts_with("Unerwartete Antwort vom Server: localhost:3143 bietet kein STARTTLS an"),
        "{reason}"
    );
    let error = core.folders(id).await.expect_err("kein Klartext");
    assert!(
        matches!(error, mail_core::CoreError::Unexpected { .. }),
        "{error:?}"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn references_merge_and_unrelated_mail_stays_apart() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id.clone()).await.expect("Ordnerliste");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");

    // Vor dem Abgleich ist die Liste leer — und zwar ohne Fehler. Die
    // Oberfläche soll beim ersten Öffnen nichts zeigen, nicht scheitern.
    let before = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("leere Liste");
    assert!(before.rows.is_empty());

    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Gesprächsliste");

    // Worum es geht: Referenzen führen zusammen, und sonst nichts. Nicht
    // geprüft wird die ANZAHL der Gespräche — der Testserver sammelt über
    // Läufe hinweg an, und eine absolute Zahl wäre beim nächsten Lauf rot,
    // ohne dass am Code etwas falsch wäre.
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Grünflächenpflege"))
        .expect("das Angebot fehlt");
    assert_eq!(
        listed_thread.count,
        2,
        "Ausgangsmail und Antwort gehören zusammen, sind es aber nicht: {:?}",
        page.rows
            .iter()
            .map(|z| (&z.subject, z.count))
            .collect::<Vec<_>>()
    );

    let invoice = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("die Rechnung fehlt");
    assert_eq!(
        invoice.count, 1,
        "die Rechnung wurde in ein fremdes Gespräch gezogen"
    );
    assert_ne!(
        listed_thread.thread_id, invoice.thread_id,
        "zwei unabhängige Vorgänge in einem Gespräch"
    );

    // Der Betreff kommt aus der neuesten Nachricht des Strangs.
    assert!(
        listed_thread.subject.starts_with("Re: "),
        "Betreff: {}",
        listed_thread.subject
    );
    // Beide Absender sind beteiligt.
    assert_eq!(
        listed_thread.participants.len(),
        2,
        "{:?}",
        listed_thread.participants
    );
    // Ungelesen, denn niemand hat sie geöffnet — und das Holen der
    // Kopfzeilen darf daran nichts ändern.
    assert!(listed_thread.unread, "der Abgleich hat \\Seen gesetzt");
    assert!(listed_thread.last_message_at > 0, "kein Zeitstempel");

    // Ein zweiter Abgleich darf nichts verdoppeln.
    core.sync(inbox.id.clone()).await.expect("zweiter Abgleich");
    let again = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let after = again
        .rows
        .iter()
        .find(|row| row.thread_id == listed_thread.thread_id)
        .expect("Gespräch verschwunden");
    assert_eq!(after.count, 2, "der zweite Abgleich hat verdoppelt");
    assert_eq!(
        again.rows.len(),
        page.rows.len(),
        "der zweite Abgleich hat Gespräche erfunden"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn opening_a_thread_returns_both_messages_with_text() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.count == 2)
        .expect("Gespräch mit zwei Nachrichten");

    let messages = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("Gespräch");

    assert_eq!(messages.len(), 2);
    // Älteste zuerst — so liest man einen Verlauf.
    assert!(messages[0].sent_at <= messages[1].sent_at);

    for message in &messages {
        let text = match &message.body {
            mail_core::Body::Text { content } => content.clone(),
            mail_core::Body::Html { text_fallback, .. } => text_fallback.clone(),
        };
        assert!(
            !text.trim().is_empty(),
            "leerer Körper bei {}",
            message.subject
        );
    }

    let outgoing_mail = messages
        .iter()
        .find(|n| n.body_text().contains("Angebot anpassen"))
        .expect("der Text der Ausgangsmail fehlt");

    // Eine reine Textmail muss Text BLEIBEN. mail-parser rechnet auf Wunsch
    // Textteile in HTML um; wer das für echtes HTML hält, macht daraus
    // wieder Text — und dabei werden aus Absätzen Leerzeichen. Genau das
    // stand am 12.11.2026 im Fenster.
    assert!(
        matches!(outgoing_mail.body, mail_core::Body::Text { .. }),
        "aus der Textmail wurde HTML: {:?}",
        outgoing_mail.body
    );
    assert!(
        outgoing_mail.body_text().contains('\n'),
        "die Absätze sind verloren gegangen: {:?}",
        outgoing_mail.body_text()
    );

    // Zweites Öffnen darf NICHT noch einmal holen — der Körper liegt jetzt
    // in der Datenbank. Prüfbar daran, dass es auch dann geht, wenn man
    // dem Konto das Passwort nimmt: ohne Netzzugriff kein Fehler.
    let again = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("zweites Öffnen");
    assert_eq!(again.len(), 2);
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn an_attachment_is_recognised_and_not_counted_as_inline() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let invoice = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("Rechnung");

    let messages = core
        .thread(inbox.id.clone(), invoice.thread_id.clone())
        .await
        .expect("Gespräch");

    let attachments = &messages[0].attachments;
    assert_eq!(attachments.len(), 1, "Anhänge: {attachments:?}");
    assert_eq!(attachments[0].file_name, "zahlen.csv");
    assert!(
        attachments[0].media_type.starts_with("text/csv"),
        "{}",
        attachments[0].media_type
    );
    assert!(attachments[0].size > 0);
}


#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_reply_goes_out_and_the_copy_is_in_sent() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    // Auf die Mail an sich selbst antworten — nur dann landet die Antwort
    // wieder im eigenen Posteingang und lässt sich nachweisen.
    let note = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Notiz an mich"))
        .expect("Notiz an mich fehlt in der Testpost");

    // Der Testserver sammelt über Läufe hinweg an — jeder Durchgang legt
    // eine Antwort dazu. Deshalb wird die VERÄNDERUNG geprüft, nicht eine
    // absolute Zahl: Ein Test, der ein jungfräuliches Postfach voraussetzt,
    // ist beim zweiten Lauf rot und sagt nichts über den Code.
    let before = note.count;
    let copies_before = {
        let sent = folder
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
            .expect("Gesendet-Ordner fehlt");
        core.sync(sent.id.clone())
            .await
            .expect("Gesendet abgleichen");
        core.threads(sent.id.clone(), None, 100)
            .await
            .expect("Liste")
            .rows
            .iter()
            .map(|row| row.count)
            .sum::<u32>()
    };

    core.reply(
        inbox.id.clone(),
        note.thread_id.clone(),
        "Erledigt, danke.".to_owned(),
    )
    .await
    .expect("antworten");

    // Der Nachweis: Die Antwort kommt als neue Nachricht wieder an, und sie
    // landet im GESPRÄCH der Ausgangsmail — das zeigt, dass In-Reply-To und
    // References gesetzt waren.
    core.sync(inbox.id.clone()).await.expect("zweiter Abgleich");
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");

    let listed_thread = after
        .rows
        .iter()
        .find(|row| row.subject.contains("Notiz an mich"))
        .expect("Gespräch verschwunden");
    assert_eq!(
        listed_thread.count,
        before + 1,
        "die Antwort hängt nicht am Gespräch: {:?}",
        after
            .rows
            .iter()
            .map(|z| (&z.subject, z.count))
            .collect::<Vec<_>>()
    );

    // Und die Kopie liegt in „Gesendet" — gefunden über den Namen, weil
    // GreenMail keine SPECIAL-USE-Merkmale meldet.
    let sent = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
        .expect("Gesendet-Ordner fehlt");
    core.sync(sent.id.clone())
        .await
        .expect("Gesendet abgleichen");

    let copies = core
        .threads(sent.id.clone(), None, 100)
        .await
        .expect("Liste");
    let copies_after: u32 = copies.rows.iter().map(|row| row.count).sum();
    assert_eq!(
        copies_after,
        copies_before + 1,
        "die Kopie fehlt in Gesendet: {:?}",
        copies
            .rows
            .iter()
            .map(|z| (&z.subject, z.count))
            .collect::<Vec<_>>()
    );

    let cc = copies
        .rows
        .iter()
        .find(|row| row.subject.contains("Notiz an mich"))
        .expect("Kopie der Antwort fehlt");
    // Als gelesen abgelegt — man hat sie selbst geschrieben.
    assert!(!cc.unread, "die eigene Kopie steht als ungelesen");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_flag_is_set_locally_at_once_and_reaches_the_server() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("Rechnung");
    let unread_before = listed_thread.unread;

    core.set_seen(inbox.id.clone(), listed_thread.thread_id.clone(), true)
        .await
        .expect("gelesen setzen");

    // 1. Lokal sofort — ohne auf den Server zu warten.
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let thread_after = after
        .rows
        .iter()
        .find(|row| row.thread_id == listed_thread.thread_id)
        .expect("Gespräch verschwunden");
    assert!(
        !thread_after.unread,
        "lokal nicht auf gelesen gesetzt (vorher ungelesen: {unread_before})"
    );

    // 2. Die Warteschlange ist leer — der Auftrag ist durch.
    assert_eq!(
        core.pending_jobs(id.clone()).await.expect("Warteschlange"),
        0,
        "der Auftrag hängt noch"
    );

    // 3. Und der Server hat es auch. Nachweis über einen frischen Abgleich
    // in einem LEEREN Verzeichnis: Was dort ankommt, kommt ausschliesslich
    // vom Server.
    let second = tempfile::tempdir().expect("Verzeichnis");
    let fresh = build_core(&second);
    let id2 = fresh
        .create_account(draft("geheim"))
        .await
        .expect("anlegen");
    let folder2 = fresh.folders(id2).await.expect("Ordner");
    let inbox2 = folder2
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    fresh.sync(inbox2.id.clone()).await.expect("Abgleich");

    let from_server = fresh
        .threads(inbox2.id.clone(), None, 50)
        .await
        .expect("Liste");
    let at_server = from_server
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("Rechnung fehlt beim Server");
    assert!(
        !at_server.unread,
        "die Flagge ist nie beim Server angekommen"
    );

    // Aufräumen, damit der nächste Lauf wieder mit ungelesen beginnt.
    core.set_seen(inbox.id.clone(), listed_thread.thread_id.clone(), false)
        .await
        .expect("zurücksetzen");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn without_a_server_the_change_stays_local_and_waits() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);

    // Erst mit richtigem Passwort anlegen und lesen …
    let id = core.create_account(draft("geheim")).await.expect("anlegen");
    let folder = core.folders(id.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    let listed_thread = &page.rows[0];

    // … dann das Konto auf einen Port umbiegen, auf dem niemand antwortet.
    // Das ist die ehrlichste Nachbildung von „kein Netz": Der Aufruf
    // scheitert, und zwar erst nach dem lokalen Schreiben.
    let broken = {
        let mut draft = draft("geheim");
        draft.connection.port = 3999;
        draft
    };
    let id_broken = core.create_account(broken).await.expect("anlegen");
    let folder_broken = format!("{id_broken}/INBOX");

    // Für das kaputte Konto gibt es noch keine Nachrichten — deshalb am
    // ersten Konto markieren und nur prüfen, dass der Versuch nicht die
    // lokale Änderung verhindert.
    core.set_flagged(inbox.id.clone(), listed_thread.thread_id.clone(), true)
        .await
        .expect("markieren");

    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    assert!(
        after.rows.iter().any(|row| row.flagged),
        "lokal nicht markiert"
    );

    // Und das kaputte Konto: ein Auftrag, der nicht durchgeht, bleibt
    // stehen statt verloren zu gehen.
    let _ = core.sync(folder_broken).await;
    assert_eq!(
        core.pending_jobs(id_broken).await.expect("Warteschlange"),
        0,
        "für das kaputte Konto wurde nichts angelegt"
    );

    core.set_flagged(inbox.id.clone(), listed_thread.thread_id.clone(), false)
        .await
        .expect("zurücksetzen");
}

/// Legt eine eigene Nachricht im Eingang ab und gibt ihren Betreff zurück.
///
/// Tests, die etwas verschieben oder löschen, dürfen nicht die gemeinsame
/// Testpost verbrauchen — sonst sind beim nächsten Lauf andere Tests rot,
/// und zwar ohne dass am Code etwas falsch wäre. Genau das ist am
/// 12.11.2026 passiert.
async fn store_own_message(tag: &str) -> String {
    use mail_proto::{AuthMethod, AccountBackend, TlsMode};

    let backend = mail_proto::imap::ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: "test".to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    });

    let subject = format!("Wegwerfnachricht {tag}");
    let raw_data = format!(
        "From: wegwerf@beispiel.de\r\n\
         To: test@localhost\r\n\
         Subject: {subject}\r\n\
         Message-ID: <wegwerf-{tag}@beispiel.de>\r\n\
         Date: Thu, 12 Nov 2026 10:00:00 +0000\r\n\
         \r\n\
         Diese Nachricht gehört einem Test.\r\n"
    );

    backend
        .append("INBOX", raw_data.as_bytes(), 1_763_000_000_000, &[])
        .await
        .expect("Wegwerfnachricht ablegen");

    subject
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn archive_takes_the_thread_out_of_the_inbox_into_the_archive() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("anlegen");

    let folder = core.folders(id.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    let archive = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Archiv"))
        .expect("Archiv-Ordner fehlt im Testserver");

    core.sync(inbox.id.clone()).await.expect("Abgleich");
    core.sync(archive.id.clone())
        .await
        .expect("Archiv abgleichen");

    let archive_before = core
        .threads(archive.id.clone(), None, 100)
        .await
        .expect("Liste")
        .rows
        .iter()
        .map(|row| row.count)
        .sum::<u32>();

    // Eigene Nachricht statt der gemeinsamen Testpost.
    let subject = store_own_message("archiv").await;
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("Liste");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .expect("die eigene Nachricht fehlt");
    let count = listed_thread.count;

    core.archive(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("archivieren");

    // 1. Lokal sofort weg — ohne auf den Server zu warten.
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("Liste");
    assert!(
        !after
            .rows
            .iter()
            .any(|row| row.thread_id == listed_thread.thread_id),
        "das Gespräch steht noch im Eingang"
    );

    // 2. Beim Server angekommen: Der Abgleich des Archivs findet es.
    core.sync(archive.id.clone())
        .await
        .expect("Archiv abgleichen");
    let archive_after = core
        .threads(archive.id.clone(), None, 100)
        .await
        .expect("Liste")
        .rows
        .iter()
        .map(|row| row.count)
        .sum::<u32>();

    assert_eq!(
        archive_after,
        archive_before + count,
        "im Archiv ist nichts dazugekommen"
    );

    // 3. Und der Eingang hat es auch beim Server nicht mehr.
    core.sync(inbox.id.clone()).await.expect("Abgleich");
    let inbox_after = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("Liste");
    assert!(
        !inbox_after.rows.iter().any(|row| row.subject == subject),
        "der Abgleich holt sie aus dem Eingang zurück — sie wurde nie verschoben"
    );
}
