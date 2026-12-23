//! Der Abgleich gegen einen echten IMAP-Server — Benutzer `abgleich` im
//! GreenMail-Container, damit kein anderer Test dieselbe Post verbraucht.
//!
//! ```sh
//! cargo test -p mail-core --test sync_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `--test-threads=1`, weil beide Tests denselben Eingang benutzen: Die
//! Messung zählt mit, was der andere Test gerade einliefert.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol, NewAccount,
    Result, TlsMode,
};
use mail_proto::AccountBackend;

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

/// Merkt sich, wie viele Kopfzeilen der letzte Abgleich geholt hat.
#[derive(Default)]
struct Counter {
    newest_last: Mutex<Option<u32>>,
}

impl EventListener for Counter {
    fn on_event(&self, event: Event) {
        if let Event::SyncFinished { new_ones, .. } = event {
            *self.newest_last.lock().unwrap() = Some(new_ones);
        }
    }
}

const USERNAME: &str = "abgleich";

fn build_core(dir: &tempfile::TempDir, counter: Arc<Counter>) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        counter,
    )
    .expect("Kern")
}

fn draft() -> NewAccount {
    NewAccount {
        sender_name: None,
        label: "Abgleich".into(),
        address: format!("{USERNAME}@localhost"),
        protocol: MailProtocol::Imap,
        connection: ConnectionSettings {
            host: "localhost".into(),
            port: 3993,
            username: USERNAME.into(),
            tls_mode: TlsMode::Tls,
            auth_method: mail_core::AuthMethod::Password,
            provider: None,
            jmap_session: None,
            smtp_host: None,
            smtp_port: None,
        },
        secret: "geheim".into(),
    }
}

/// Eine eigene Verbindung neben dem Kern — sie spielt „das Telefon", das
/// auf dem Server etwas ändert, während der Rechner nichts davon weiss.
fn other_device() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: USERNAME.to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

fn raw_mail(tag: &str, subject: &str) -> String {
    format!(
        "From: absender@beispiel.de\r\n\
         To: {USERNAME}@localhost\r\n\
         Subject: {subject}\r\n\
         Message-ID: <{tag}@beispiel.de>\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\
         \r\n\
         Diese Nachricht gehört dem Abgleich-Test.\r\n"
    )
}

/// Füllt den Eingang auf mindestens `mindestens` Nachrichten. Läuft der Test
/// ein zweites Mal, ist nichts mehr zu tun.
async fn fill_inbox(at_least: usize) {
    let device = other_device();
    let existing = device
        .headers("INBOX", None, u32::MAX)
        .await
        .expect("Bestand lesen")
        .headers
        .len();
    for number in existing..at_least {
        let raw = raw_mail(
            &format!("fuellung-{number}"),
            &format!("Füllpost Nummer {number}"),
        );
        device
            .append("INBOX", raw.as_bytes(), 1_765_706_400_000, &[])
            .await
            .expect("einliefern");
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values[values.len() / 2]
}

/// Was ein Abgleich kostet, bei dem sich nichts geändert hat.
///
/// Gemessen wird der fünfte bis vierzehnte Abgleich: Der erste liest den
/// Ordner überhaupt erst ein, und die gemerkte Verbindung soll stehen —
/// sonst misst man die TLS-Anmeldung und nicht den Abgleich.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn measure_sync_without_change() {
    fill_inbox(500).await;

    let dir = tempfile::tempdir().expect("Verzeichnis");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("anlegen");
    let folder = core.folders(id).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");

    let start = Instant::now();
    core.sync(inbox.id.clone()).await.expect("erster Abgleich");
    let first_ms = start.elapsed().as_secs_f64() * 1000.0;
    let first_headers = counter.newest_last.lock().unwrap().unwrap_or(0);

    for _ in 0..3 {
        core.sync(inbox.id.clone()).await.expect("Vorlauf");
    }

    let mut durations = Vec::new();
    let mut headers = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        core.sync(inbox.id.clone()).await.expect("Abgleich");
        durations.push(start.elapsed().as_secs_f64() * 1000.0);
        headers.push(counter.newest_last.lock().unwrap().unwrap_or(0));
    }

    println!(
        "MESSUNG erster Abgleich: {first_ms:.1} ms, {first_headers} Kopfzeilen; \
         ohne Änderung (10 Läufe): Median {:.1} ms, min {:.1}, max {:.1}; Kopfzeilen je Lauf {:?}",
        median(durations.clone()),
        durations.iter().cloned().fold(f64::MAX, f64::min),
        durations.iter().cloned().fold(0.0, f64::max),
        headers
    );
}

/// Was die Datenbank über eine Nachricht weiss: (gelesen, markiert), oder
/// `None`, wenn sie dort nicht steht. Direkt aus der Datei gelesen — die
/// Gesprächsliste fasst zusammen und könnte einen Fehler verdecken.
fn in_the_database(
    dir: &tempfile::TempDir,
    folder_id: &str,
    id: &str,
) -> (Option<(bool, bool)>, usize) {
    let store = mail_store::Store::open(&dir.path().join("postfach.sqlite3")).expect("Datenbank");
    let row = store
        .connection()
        .query_row(
            "SELECT gelesen, markiert FROM nachrichten
             WHERE ordner_id = ?1 AND server_kennung = ?2",
            [folder_id, id],
            |z| Ok((z.get::<_, bool>(0)?, z.get::<_, bool>(1)?)),
        )
        .ok();
    let count = store.server_ids(folder_id).expect("Kennungen").len();
    (row, count)
}

/// Neu, Flagge, gelöscht — jedes Mal auf einem „anderen Gerät" ausgelöst,
/// jedes Mal danach ein Abgleich, jedes Mal die Datenbank geprüft. Und
/// jedes Mal gezählt, wie viele Kopfzeilen über die Leitung gingen: Der
/// Test soll rot werden, wenn der Abgleich still wieder alles holt.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn new_flag_deleted_arrive() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("anlegen");
    let folder = core.folders(id).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    let device = other_device();

    // Den Eingang nicht leer lassen: Ohne bekannte Nachrichten nimmt der
    // Abgleich zu Recht den vollen Weg, und der Test prüfte nichts.
    fill_inbox(3).await;
    core.sync(inbox.id.clone()).await.expect("erster Abgleich");
    let new_ones = || counter.newest_last.lock().unwrap().unwrap_or(u32::MAX);

    // Ruhe: nichts geändert, keine Kopfzeile.
    core.sync(inbox.id.clone()).await.expect("ruhiger Abgleich");
    assert_eq!(new_ones(), 0, "ohne Änderung wurden Kopfzeilen geholt");

    // 1. Neu.
    let tag = format!(
        "probe-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let subject = format!("Abgleich-Probe {tag}");
    device
        .append(
            "INBOX",
            raw_mail(&tag, &subject).as_bytes(),
            1_765_710_000_000,
            &[],
        )
        .await
        .expect("einliefern");
    let newest = device
        .headers("INBOX", None, 1)
        .await
        .expect("Kopfzeilen")
        .headers
        .remove(0);
    assert_eq!(newest.subject, subject, "die Probe ist nicht die neueste");
    let uid = newest.id;

    let (_, count_before) = in_the_database(&dir, &inbox.id, &uid);
    core.sync(inbox.id.clone())
        .await
        .expect("Abgleich nach neu");
    assert_eq!(new_ones(), 1, "für eine neue Mail genau eine Kopfzeile");
    let (row, count) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(
        row,
        Some((false, false)),
        "die neue Mail fehlt oder ist schon gelesen"
    );
    assert_eq!(count, count_before + 1);

    // 2. Flagge — gelesen und markiert, auf dem anderen Gerät.
    device
        .set_flags(
            "INBOX",
            &uid,
            &[mail_proto::Flag::Seen, mail_proto::Flag::Flagged],
            &[],
        )
        .await
        .expect("Flaggen setzen");
    core.sync(inbox.id.clone())
        .await
        .expect("Abgleich nach Flagge");
    assert_eq!(new_ones(), 0, "eine Flagge darf keine Kopfzeilen kosten");
    let (row, count_after_flag) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(row, Some((true, true)), "die Flaggen sind nicht angekommen");
    assert_eq!(count_after_flag, count);

    // Und die Oberfläche sieht es auch.
    let list = core
        .threads(inbox.id.clone(), None, 1000)
        .await
        .expect("Liste");
    let listed_thread = list
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .expect("die Probe fehlt in der Liste");
    assert!(
        !listed_thread.unread && listed_thread.flagged,
        "Liste: {listed_thread:?}"
    );

    // Flagge wieder weg.
    device
        .set_flags("INBOX", &uid, &[], &[mail_proto::Flag::Flagged])
        .await
        .expect("Flagge löschen");
    core.sync(inbox.id.clone())
        .await
        .expect("Abgleich nach Entmarkieren");
    let (row, _) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(
        row,
        Some((true, false)),
        "das Entmarkieren ist nicht angekommen"
    );

    // 3. Gelöscht (EXPUNGE auf dem anderen Gerät).
    device
        .set_flags("INBOX", &uid, &[mail_proto::Flag::Deleted], &[])
        .await
        .expect("als gelöscht markieren");
    device.sweep("INBOX").await.expect("EXPUNGE");
    core.sync(inbox.id.clone())
        .await
        .expect("Abgleich nach Löschen");
    assert_eq!(new_ones(), 0, "ein Löschen darf keine Kopfzeilen kosten");
    let (row, count_after) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(row, None, "die gelöschte Mail steht noch in der Datenbank");
    assert_eq!(count_after, count - 1);
}

/// Auf einem anderen Gerät verschoben: Im Quellordner ist die Mail danach
/// weg, im Zielordner da — beides über den kurzen Weg, ohne die alten
/// Kopfzeilen neu zu holen.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn moved_on_the_server_arrives() {
    let device = other_device();
    device
        .create_folder("Ablage")
        .await
        .expect("Ablage anlegen");
    fill_inbox(3).await;

    let dir = tempfile::tempdir().expect("Verzeichnis");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("anlegen");
    let folder = core.folders(id).await.expect("Ordner");
    let find = |path: &str| {
        folder
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case(path))
            .unwrap_or_else(|| panic!("{path} fehlt"))
            .id
            .clone()
    };
    let (inbox, sent_copy) = (find("INBOX"), find("Ablage"));
    core.sync(inbox.clone()).await.expect("Eingang");
    core.sync(sent_copy.clone()).await.expect("Ablage");
    let new_ones = || counter.newest_last.lock().unwrap().unwrap_or(u32::MAX);

    let tag = format!(
        "umzug-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let subject = format!("Umzugs-Probe {tag}");
    device
        .append(
            "INBOX",
            raw_mail(&tag, &subject).as_bytes(),
            1_765_710_000_000,
            &[],
        )
        .await
        .expect("einliefern");
    let uid = device
        .headers("INBOX", None, 1)
        .await
        .expect("Kopfzeilen")
        .headers
        .remove(0)
        .id;
    core.sync(inbox.clone()).await.expect("Eingang nach neu");
    assert_eq!(in_the_database(&dir, &inbox, &uid).0, Some((false, false)));

    device
        .move_message("INBOX", &uid, "Ablage")
        .await
        .expect("verschieben");

    core.sync(inbox.clone()).await.expect("Eingang nach Umzug");
    assert_eq!(
        new_ones(),
        0,
        "ein Umzug darf im Quellordner keine Kopfzeilen kosten"
    );
    assert_eq!(
        in_the_database(&dir, &inbox, &uid).0,
        None,
        "die verschobene Mail steht noch im Eingang"
    );

    core.sync(sent_copy.clone())
        .await
        .expect("Ablage nach Umzug");
    assert_eq!(new_ones(), 1, "im Zielordner genau eine neue Kopfzeile");
    let list = core
        .threads(sent_copy.clone(), None, 1000)
        .await
        .expect("Liste");
    assert!(
        list.rows.iter().any(|row| row.subject == subject),
        "die verschobene Mail fehlt in der Ablage"
    );
}

/// Ein Gespräch mit zwei ungelesenen Nachrichten, von denen eine aufgeklappt
/// wird: Nur sie ist danach gelesen — hier UND auf dem Server, sonst stünde
/// sie auf dem Telefon weiter als ungelesen da. Die andere bleibt es.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_read_message_reaches_the_server_on_its_own() {
    fill_inbox(3).await;
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = build_core(&dir, Arc::new(Counter::default()));
    let id = core.create_account(draft()).await.expect("anlegen");
    let inbox = core
        .folders(id.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id;
    let device = other_device();

    let tag = format!(
        "einzeln-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let subject = format!("Einzel-Probe {tag}");
    let first = raw_mail(&tag, &subject);
    let second = raw_mail(&format!("{tag}-b"), &format!("Re: {subject}")).replacen(
        "Date: Mon, 14 Dec 2026 10:00:00",
        &format!("In-Reply-To: <{tag}@beispiel.de>\r\nDate: Mon, 14 Dec 2026 10:05:00"),
        1,
    );
    for raw in [&first, &second] {
        device
            .append("INBOX", raw.as_bytes(), 1_765_710_000_000, &[])
            .await
            .expect("einliefern");
    }

    core.sync(inbox.clone()).await.expect("Abgleich");
    let listed_thread = core
        .threads(inbox.clone(), None, 1000)
        .await
        .expect("Liste")
        .rows
        .into_iter()
        .find(|row| row.subject.contains(&subject))
        .expect("die Probe fehlt in der Liste")
        .thread_id;
    let thread = core
        .thread(inbox.clone(), listed_thread.clone())
        .await
        .expect("Gespräch");
    assert_eq!(thread.len(), 2);
    assert!(
        thread.iter().all(|message| message.unread),
        "das Holen der Texte hat etwas als gelesen gesetzt"
    );

    core.set_messages_seen(
        inbox.clone(),
        listed_thread.clone(),
        vec![thread[1].id.clone()],
        true,
    )
    .await
    .expect("gelesen setzen");
    assert_eq!(core.pending_jobs(id).await.expect("offen"), 0);

    let seen_on_the_server = || async {
        let mut page = device
            .headers("INBOX", None, 2)
            .await
            .expect("Kopfzeilen")
            .headers;
        page.sort_by_key(|header| header.subject.starts_with("Re:"));
        assert!(page.iter().all(|header| header.subject.contains(&subject)));
        page.iter()
            .map(|header| header.flags.contains(&mail_proto::Flag::Seen))
            .collect::<Vec<_>>()
    };
    assert_eq!(seen_on_the_server().await, [false, true]);

    // Und nach dem nächsten Abgleich steht es hier noch genauso.
    core.sync(inbox.clone()).await.expect("Abgleich");
    let after: Vec<bool> = core
        .thread(inbox, listed_thread)
        .await
        .expect("Gespräch")
        .iter()
        .map(|message| message.unread)
        .collect();
    assert_eq!(after, [true, false]);

    // Aufräumen, damit der nächste Lauf nicht mehr Post vorfindet.
    for header in device
        .headers("INBOX", None, 2)
        .await
        .expect("Kopfzeilen")
        .headers
    {
        device
            .set_flags("INBOX", &header.id, &[mail_proto::Flag::Deleted], &[])
            .await
            .expect("als gelöscht markieren");
    }
    device.sweep("INBOX").await.expect("EXPUNGE");
}
