//! The sync against a real IMAP server — user `abgleich` in the GreenMail
//! container, so that no other test uses up the same mail.
//!
//! ```sh
//! cargo test -p mail-core --test sync_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `--test-threads=1`, because both tests use the same inbox: the
//! measurement would count what the other test is delivering right now.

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

/// Remembers how many headers the last sync fetched.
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
    .expect("core")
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

/// A connection of its own beside the core — it plays "the phone" that
/// changes something on the server while the computer knows nothing of it.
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
        "From: absender@beispiel.example\r\n\
         To: {USERNAME}@localhost\r\n\
         Subject: {subject}\r\n\
         Message-ID: <{tag}@beispiel.example>\r\n\
         Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\
         \r\n\
         Diese Nachricht gehört dem Abgleich-Test.\r\n"
    )
}

/// Fills the inbox up to at least `at_least` messages. If the test runs a
/// second time, there is nothing left to do.
async fn fill_inbox(at_least: usize) {
    let device = other_device();
    let existing = device
        .headers("INBOX", None, u32::MAX)
        .await
        .expect("read contents")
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
            .expect("deliver");
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values[values.len() / 2]
}

/// What a sync costs in which nothing has changed.
///
/// The fifth to fourteenth syncs are measured: the first one reads the
/// folder in for the first time, and the remembered connection should be
/// up — otherwise one measures the TLS login and not the sync.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn measure_sync_without_change() {
    fill_inbox(500).await;

    let dir = tempfile::tempdir().expect("directory");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("create");
    let folder = core.folders(id).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");

    let start = Instant::now();
    core.sync(inbox.id.clone()).await.expect("first sync");
    let first_ms = start.elapsed().as_secs_f64() * 1000.0;
    let first_headers = counter.newest_last.lock().unwrap().unwrap_or(0);

    for _ in 0..3 {
        core.sync(inbox.id.clone()).await.expect("warm-up");
    }

    let mut durations = Vec::new();
    let mut headers = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        core.sync(inbox.id.clone()).await.expect("sync");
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

/// What the database knows about a message: (seen, flagged), or `None` if
/// it is not there. Read directly from the file — the thread list
/// aggregates and could hide an error.
fn in_the_database(
    dir: &tempfile::TempDir,
    folder_id: &str,
    id: &str,
) -> (Option<(bool, bool)>, usize) {
    let store = mail_store::Store::open(&dir.path().join("postfach.sqlite3")).expect("database");
    let row = store
        .connection()
        .query_row(
            "SELECT seen, flagged FROM messages
             WHERE folder_id = ?1 AND server_id = ?2",
            [folder_id, id],
            |z| Ok((z.get::<_, bool>(0)?, z.get::<_, bool>(1)?)),
        )
        .ok();
    let count = store.server_ids(folder_id).expect("ids").len();
    (row, count)
}

/// New, flag, deleted — each time triggered on an "other device", each
/// time followed by a sync, each time the database checked. And each time
/// counted how many headers went over the wire: the test should turn red
/// if the sync silently fetches everything again.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn new_flag_deleted_arrive() {
    let dir = tempfile::tempdir().expect("directory");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("create");
    let folder = core.folders(id).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    let device = other_device();

    // Do not leave the inbox empty: without known messages the sync rightly
    // takes the full path, and the test would check nothing.
    fill_inbox(3).await;
    core.sync(inbox.id.clone()).await.expect("first sync");
    let new_ones = || counter.newest_last.lock().unwrap().unwrap_or(u32::MAX);

    // Quiet: nothing changed, no header.
    core.sync(inbox.id.clone()).await.expect("quiet sync");
    assert_eq!(new_ones(), 0, "headers were fetched without a change");

    // 1. New.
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
        .expect("deliver");
    let newest = device
        .headers("INBOX", None, 1)
        .await
        .expect("headers")
        .headers
        .remove(0);
    assert_eq!(newest.subject, subject, "the probe is not the newest");
    let uid = newest.id;

    let (_, count_before) = in_the_database(&dir, &inbox.id, &uid);
    core.sync(inbox.id.clone()).await.expect("sync after new");
    assert_eq!(new_ones(), 1, "exactly one header for one new mail");
    let (row, count) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(
        row,
        Some((false, false)),
        "the new mail is missing or already seen"
    );
    assert_eq!(count, count_before + 1);

    // 2. Flag — seen and flagged, on the other device.
    device
        .set_flags(
            "INBOX",
            &uid,
            &[mail_proto::Flag::Seen, mail_proto::Flag::Flagged],
            &[],
        )
        .await
        .expect("set flags");
    core.sync(inbox.id.clone()).await.expect("sync after flag");
    assert_eq!(new_ones(), 0, "a flag must not cost any headers");
    let (row, count_after_flag) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(row, Some((true, true)), "the flags have not arrived");
    assert_eq!(count_after_flag, count);

    // And the UI sees it too.
    let list = core
        .threads(inbox.id.clone(), None, 1000)
        .await
        .expect("list");
    let listed_thread = list
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .expect("the probe is missing from the list");
    assert!(
        !listed_thread.unread && listed_thread.flagged,
        "list: {listed_thread:?}"
    );

    // Flag gone again.
    device
        .set_flags("INBOX", &uid, &[], &[mail_proto::Flag::Flagged])
        .await
        .expect("delete flag");
    core.sync(inbox.id.clone())
        .await
        .expect("sync after unflagging");
    let (row, _) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(row, Some((true, false)), "the unflagging has not arrived");

    // 3. Deleted (EXPUNGE on the other device).
    device
        .set_flags("INBOX", &uid, &[mail_proto::Flag::Deleted], &[])
        .await
        .expect("mark as deleted");
    device.sweep("INBOX").await.expect("EXPUNGE");
    core.sync(inbox.id.clone())
        .await
        .expect("sync after deleting");
    assert_eq!(new_ones(), 0, "a deletion must not cost any headers");
    let (row, count_after) = in_the_database(&dir, &inbox.id, &uid);
    assert_eq!(row, None, "the deleted mail is still in the database");
    assert_eq!(count_after, count - 1);
}

/// Moved on another device: afterwards the mail is gone from the source
/// folder and there in the target folder — both via the short path,
/// without fetching the old headers again.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn moved_on_the_server_arrives() {
    let device = other_device();
    device.create_folder("Ablage").await.expect("create Ablage");
    fill_inbox(3).await;

    let dir = tempfile::tempdir().expect("directory");
    let counter = Arc::new(Counter::default());
    let core = build_core(&dir, counter.clone());
    let id = core.create_account(draft()).await.expect("create");
    let folder = core.folders(id).await.expect("folders");
    let find = |path: &str| {
        folder
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case(path))
            .unwrap_or_else(|| panic!("{path} missing"))
            .id
            .clone()
    };
    let (inbox, sent_copy) = (find("INBOX"), find("Ablage"));
    core.sync(inbox.clone()).await.expect("inbox");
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
        .expect("deliver");
    let uid = device
        .headers("INBOX", None, 1)
        .await
        .expect("headers")
        .headers
        .remove(0)
        .id;
    core.sync(inbox.clone()).await.expect("inbox after new");
    assert_eq!(in_the_database(&dir, &inbox, &uid).0, Some((false, false)));

    device
        .move_message("INBOX", &uid, "Ablage")
        .await
        .expect("move");

    core.sync(inbox.clone()).await.expect("inbox after move");
    assert_eq!(
        new_ones(),
        0,
        "a move must not cost any headers in the source folder"
    );
    assert_eq!(
        in_the_database(&dir, &inbox, &uid).0,
        None,
        "the moved mail is still in the inbox"
    );

    core.sync(sent_copy.clone())
        .await
        .expect("Ablage after move");
    assert_eq!(new_ones(), 1, "exactly one new header in the target folder");
    let list = core
        .threads(sent_copy.clone(), None, 1000)
        .await
        .expect("list");
    assert!(
        list.rows.iter().any(|row| row.subject == subject),
        "the moved mail is missing from Ablage"
    );
}

/// A thread with two unread messages, one of which is expanded: only that
/// one is seen afterwards — here AND on the server, otherwise it would
/// still show as unread on the phone. The other one stays unread.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_read_message_reaches_the_server_on_its_own() {
    fill_inbox(3).await;
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir, Arc::new(Counter::default()));
    let id = core.create_account(draft()).await.expect("create");
    let inbox = core
        .folders(id.clone())
        .await
        .expect("folders")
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
        &format!("In-Reply-To: <{tag}@beispiel.example>\r\nDate: Mon, 14 Dec 2026 10:05:00"),
        1,
    );
    for raw in [&first, &second] {
        device
            .append("INBOX", raw.as_bytes(), 1_765_710_000_000, &[])
            .await
            .expect("deliver");
    }

    core.sync(inbox.clone()).await.expect("sync");
    let listed_thread = core
        .threads(inbox.clone(), None, 1000)
        .await
        .expect("list")
        .rows
        .into_iter()
        .find(|row| row.subject.contains(&subject))
        .expect("the probe is missing from the list")
        .thread_id;
    let thread = core
        .thread(inbox.clone(), listed_thread.clone())
        .await
        .expect("thread");
    assert_eq!(thread.len(), 2);
    assert!(
        thread.iter().all(|message| message.unread),
        "fetching the texts set something as seen"
    );

    core.set_messages_seen(
        inbox.clone(),
        listed_thread.clone(),
        vec![thread[1].id.clone()],
        true,
    )
    .await
    .expect("set seen");
    assert_eq!(core.pending_jobs(id).await.expect("pending"), 0);

    let seen_on_the_server = || async {
        let mut page = device
            .headers("INBOX", None, 2)
            .await
            .expect("headers")
            .headers;
        page.sort_by_key(|header| header.subject.starts_with("Re:"));
        assert!(page.iter().all(|header| header.subject.contains(&subject)));
        page.iter()
            .map(|header| header.flags.contains(&mail_proto::Flag::Seen))
            .collect::<Vec<_>>()
    };
    assert_eq!(seen_on_the_server().await, [false, true]);

    // And after the next sync it is still exactly the same here.
    core.sync(inbox.clone()).await.expect("sync");
    let after: Vec<bool> = core
        .thread(inbox, listed_thread)
        .await
        .expect("thread")
        .iter()
        .map(|message| message.unread)
        .collect();
    assert_eq!(after, [true, false]);

    // Clean up, so that the next run does not find more mail.
    for header in device
        .headers("INBOX", None, 2)
        .await
        .expect("headers")
        .headers
    {
        device
            .set_flags("INBOX", &header.id, &[mail_proto::Flag::Deleted], &[])
            .await
            .expect("mark as deleted");
    }
    device.sweep("INBOX").await.expect("EXPUNGE");
}
