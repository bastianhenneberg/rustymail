//! Drag and snooze against a real IMAP server — user `test`
//! in the GreenMail container. Do not run at the same time as
//! `account_against_greenmail` (same user).
//!
//! ```sh
//! cargo test -p mail-core --test drag_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, FolderRole, Keyring, MailProtocol,
    NewAccount, Result, ThreadSummary, TlsMode,
};
use mail_proto::{AccountBackend, Flag};

const USERNAME: &str = "test";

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

/// One device: its own core, its own database, the same mailbox.
struct Device {
    core: Arc<Core>,
    account_id: String,
    inbox: String,
    _dir: tempfile::TempDir,
}

async fn device() -> Device {
    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("core");
    let account_id = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Ziehen".into(),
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
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            secret: "geheim".into(),
        })
        .await
        .expect("create");
    let inbox = folder_with(&core, &account_id, FolderRole::Inbox).await;
    Device {
        core,
        account_id,
        inbox,
        _dir: dir,
    }
}

async fn folder_with(core: &Core, account_id: &str, role: FolderRole) -> String {
    core.folders(account_id.to_owned())
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role == role)
        .unwrap_or_else(|| panic!("no folder with role {role:?}"))
        .id
}

fn server() -> mail_proto::imap::ImapBackend {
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn raw_mail(message_id: &str, subject: &str) -> String {
    format!(
        "From: Absender <absender@localhost>\r\n\
         To: {USERNAME}@localhost\r\n\
         Subject: {subject}\r\n\
         Date: Mon, 1 Dec 2025 10:00:00 +0100\r\n\
         Message-ID: {message_id}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         Probe für Ziehen und Schlummern.\r\n"
    )
}

/// How often the message is in this folder at the server, with flags.
async fn at_server(path: &str, message_id: &str) -> Vec<Vec<Flag>> {
    let server = server();
    let mut found = Vec::new();
    for location in server
        .find_by_message_id(path, message_id)
        .await
        .expect("search")
        .locations()
    {
        let page = server.headers(path, None, 200).await.expect("headers");
        if let Some(header) = page
            .headers
            .into_iter()
            .find(|header| header.id == location.id)
        {
            found.push(header.flags);
        }
    }
    found
}

async fn rows(core: &Core, folder_id: &str) -> Vec<ThreadSummary> {
    core.sync(folder_id.to_owned()).await.expect("sync");
    core.threads(folder_id.to_owned(), None, 100_000)
        .await
        .expect("list")
        .rows
}

fn find<'a>(rows: &'a [ThreadSummary], subject: &str) -> Option<&'a ThreadSummary> {
    rows.iter().find(|row| row.subject == subject)
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn drag_into_a_folder_and_undo() {
    let a = device().await;
    let tag = now_ms();
    let one = (
        format!("<ziehen-eins-{tag}@rustymail>"),
        format!("Ziehen eins {tag}"),
    );
    let two = (
        format!("<ziehen-zwei-{tag}@rustymail>"),
        format!("Ziehen zwei {tag}"),
    );
    for (message_id, subject) in [&one, &two] {
        server()
            .append(
                "INBOX",
                raw_mail(message_id, subject).as_bytes(),
                1_764_579_600_000,
                &[],
            )
            .await
            .expect("deliver");
    }

    // The new path creates the target — and creating it a second time is no error.
    let path = AccountBackend::ensure_folder(&server(), "Ziehziel")
        .await
        .expect("create");
    assert_eq!(
        AccountBackend::ensure_folder(&server(), "Ziehziel")
            .await
            .expect("again"),
        path
    );
    let target = format!("{}/{path}", a.account_id);

    let before = rows(&a.core, &a.inbox).await;
    let t1 = find(&before, &one.1)
        .expect("one in the list")
        .thread_id
        .clone();
    let t2 = find(&before, &two.1)
        .expect("two in the list")
        .thread_id
        .clone();

    let start = std::time::Instant::now();
    let receipt = a
        .core
        .move_threads(a.inbox.clone(), vec![t1, t2], target.clone())
        .await
        .expect("move");
    println!("verschoben in {:?}: {receipt:?}", start.elapsed());
    assert_eq!(receipt.threads, 2);
    assert_eq!(receipt.message_ids.len(), 2);
    assert_eq!(receipt.without_id, 0);

    let after_move = a
        .core
        .threads(a.inbox.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    assert!(
        find(&after_move, &one.1).is_none(),
        "still in the inbox locally"
    );
    for (message_id, _) in [&one, &two] {
        assert_eq!(
            at_server("INBOX", message_id).await.len(),
            0,
            "still in the inbox at the server"
        );
        assert_eq!(
            at_server(&path, message_id).await.len(),
            1,
            "not in the target"
        );
    }
    let in_target = rows(&a.core, &target).await;
    assert!(find(&in_target, &one.1).is_some() && find(&in_target, &two.1).is_some());

    // Back.
    let start = std::time::Instant::now();
    a.core.undo_move(receipt).await.expect("undo");
    println!("zurückgenommen in {:?}", start.elapsed());
    for (message_id, _) in [&one, &two] {
        assert_eq!(
            at_server("INBOX", message_id).await.len(),
            1,
            "not back in the inbox"
        );
        assert_eq!(
            at_server(&path, message_id).await.len(),
            0,
            "still in the target"
        );
    }
    let back = a
        .core
        .threads(a.inbox.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    assert!(find(&back, &one.1).is_some(), "not back locally");
    assert!(find(&back, &two.1).is_some(), "not back locally");
    let in_target = a
        .core
        .threads(target.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    assert!(
        find(&in_target, &one.1).is_none(),
        "still in the target locally"
    );

    // A second undo finds nothing more and does no harm.
    assert_eq!(a.core.pending_jobs(a.account_id.clone()).await.unwrap(), 0);
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn snooze_wake_and_a_second_device() {
    let a = device().await;
    // What an aborted earlier run left in "Schlummern" and is long
    // due, this call wakes — then afterwards only this run's own
    // counts.
    a.core
        .wake_snoozed(a.account_id.clone())
        .await
        .expect("leftovers");
    let tag = now_ms();
    let message_id = format!("<schlummer-{tag}@rustymail>");
    let subject = format!("Schlummer-Probe {tag}");
    // Delivered as seen: after waking it must be unread again.
    server()
        .append(
            "INBOX",
            raw_mail(&message_id, &subject).as_bytes(),
            1_764_579_600_000,
            &[Flag::Seen],
        )
        .await
        .expect("deliver");
    let before = rows(&a.core, &a.inbox).await;
    let thread = find(&before, &subject)
        .expect("in the list")
        .thread_id
        .clone();
    assert!(!find(&before, &subject).unwrap().unread);

    let until = now_ms() + 4_000;
    let receipt = a
        .core
        .snooze(a.inbox.clone(), vec![thread], until)
        .await
        .expect("snooze");
    let snooze_folder = receipt.to_folder_id.clone();
    let snooze_path = snooze_folder.split_once('/').unwrap().1.to_owned();
    let word = receipt.keyword.clone().expect("keyword");
    println!("geschlummert bis {until} nach {snooze_folder}: {word}");

    // At the server: out of the inbox, in "Schlummern", with the time as a keyword.
    assert_eq!(at_server("INBOX", &message_id).await.len(), 0);
    let there = at_server(&snooze_path, &message_id).await;
    assert_eq!(there.len(), 1, "not in Schlummern");
    assert!(
        there[0]
            .iter()
            .any(|f| matches!(f, Flag::Keyword(w) if w.eq_ignore_ascii_case(&word))),
        "keyword missing at the server: {:?}",
        there[0]
    );
    // In the sidebar as its own folder, in the list with a time.
    let folder = a.core.folders(a.account_id.clone()).await.unwrap();
    assert_eq!(
        folder
            .iter()
            .find(|o| o.id == snooze_folder)
            .map(|o| o.role.clone()),
        Some(FolderRole::Snoozed)
    );
    let list = a
        .core
        .threads(snooze_folder.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    let row = find(&list, &subject).expect("in the list of Schlummern");
    assert_eq!(row.snoozed_until, Some(until / 1000 * 1000));
    assert!(
        find(
            &a.core
                .threads(a.inbox.clone(), None, 100_000)
                .await
                .unwrap()
                .rows,
            &subject
        )
        .is_none()
    );

    // A second device learns the time from the server.
    let b = device().await;
    assert_eq!(
        b.core
            .wake_snoozed(b.account_id.clone())
            .await
            .expect("B early"),
        0
    );
    assert_eq!(
        b.core.next_wake_at(b.account_id.clone()).await.unwrap(),
        Some(until / 1000 * 1000),
        "B does not know the wake time"
    );

    // Not due yet.
    assert_eq!(a.core.wake_snoozed(a.account_id.clone()).await.unwrap(), 0);

    tokio::time::sleep(Duration::from_millis(
        (until - now_ms()).max(0) as u64 + 1_200,
    ))
    .await;
    let start = std::time::Instant::now();
    assert_eq!(
        a.core
            .wake_snoozed(a.account_id.clone())
            .await
            .expect("wake"),
        1
    );
    println!("geweckt in {:?}", start.elapsed());

    let back = at_server("INBOX", &message_id).await;
    assert_eq!(back.len(), 1, "not back in the inbox");
    assert!(!back[0].contains(&Flag::Seen), "not unread again");
    assert!(
        !back[0]
            .iter()
            .any(|f| matches!(f, Flag::Keyword(w) if w.starts_with("$schlummer"))),
        "keyword still there: {:?}",
        back[0]
    );
    assert_eq!(at_server(&snooze_path, &message_id).await.len(), 0);

    let inbox = a
        .core
        .threads(a.inbox.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    let upper = inbox.first().expect("inbox empty");
    assert_eq!(upper.subject, subject, "woken, but not at the top");
    assert!(upper.unread);
    assert!(upper.last_message_at >= until);

    // B comes later and finds nothing more — no copy is made.
    b.core
        .wake_snoozed(b.account_id.clone())
        .await
        .expect("B late");
    assert_eq!(
        at_server("INBOX", &message_id).await.len(),
        1,
        "twice in the inbox"
    );
    assert_eq!(b.core.pending_jobs(b.account_id.clone()).await.unwrap(), 0);
}

#[tokio::test]
#[ignore = "braucht GreenMail auf localhost:3993"]
async fn undo_snooze() {
    let a = device().await;
    let tag = now_ms();
    let message_id = format!("<schlummer-zurueck-{tag}@rustymail>");
    let subject = format!("Schlummer zurueck {tag}");
    server()
        .append(
            "INBOX",
            raw_mail(&message_id, &subject).as_bytes(),
            1_764_579_600_000,
            &[],
        )
        .await
        .expect("deliver");
    let before = rows(&a.core, &a.inbox).await;
    let thread = find(&before, &subject)
        .expect("in the list")
        .thread_id
        .clone();

    let receipt = a
        .core
        .snooze(a.inbox.clone(), vec![thread], now_ms() + 3_600_000)
        .await
        .expect("snooze");
    a.core.undo_move(receipt).await.expect("undo");

    let back = at_server("INBOX", &message_id).await;
    assert_eq!(back.len(), 1);
    assert!(
        !back[0]
            .iter()
            .any(|f| matches!(f, Flag::Keyword(w) if w.starts_with("$schlummer")))
    );
    assert_eq!(
        a.core.next_wake_at(a.account_id.clone()).await.unwrap(),
        None
    );
    let list = a
        .core
        .threads(a.inbox.clone(), None, 100_000)
        .await
        .unwrap()
        .rows;
    assert!(find(&list, &subject).is_some());
}
