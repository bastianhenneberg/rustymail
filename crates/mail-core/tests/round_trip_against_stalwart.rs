//! The complete round trip against a real mail server.
//!
//! Create account → file message → sync → open thread →
//! reply → the reply arrives and the copy is in "Gesendet".
//!
//! The same runs against GreenMail in `account_against_greenmail.rs`. This test
//! checks what a test server cannot show: a real certificate against
//! the system's trust store, real SPECIAL-USE attributes (that is where
//! the role detection fell over on 2026-11-12), and an
//! SMTP submission over 465 that really delivers.
//!
//! It needs a **mailbox of its own** — never one in use: it
//! sends, moves and sets flags.
//!
//! ```sh
//! RUSTYMAIL_TEST_HOST=mail.example.com \
//! RUSTYMAIL_TEST_USER=rustymail-test@example.com \
//! RUSTYMAIL_TEST_PASS=… \
//!   cargo test -p mail-core --test round_trip_against_stalwart -- --ignored --nocapture
//! ```
//!
//! With `RUSTYMAIL_TEST_PROTOKOLL=jmap` the same way runs over JMAP —
//! reading, sending (`EmailSubmission/set`) and the copy (`Email/import`).
//! The initial message is filed via IMAP in both cases.
//!
//! Finally a draft: save, to the server, the second version replaces
//! the first, send, afterwards "Entwürfe" is empty of it.
//!
//! Separate test, same environment: `server_search_finds_what_was_never_here`
//! — a message that was never synced is found only by the search at the
//! server (IMAP `UID SEARCH` or JMAP `Email/query`, depending on
//! `RUSTYMAIL_TEST_PROTOKOLL`). Afterwards it is deleted again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol,
    NewAccount, Result, TlsMode,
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

fn env() -> (String, String, String) {
    let host = std::env::var("RUSTYMAIL_TEST_HOST").expect("set RUSTYMAIL_TEST_HOST");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&host);
    (
        host,
        std::env::var("RUSTYMAIL_TEST_USER").expect("set RUSTYMAIL_TEST_USER"),
        std::env::var("RUSTYMAIL_TEST_PASS").expect("set RUSTYMAIL_TEST_PASS"),
    )
}

/// JMAP is HTTPS. With the IMAP port the test would speak HTTP on 993 and
/// fail already at "Verbindung prüfen".
fn protocol_and_port() -> (MailProtocol, u16) {
    if std::env::var("RUSTYMAIL_TEST_PROTOKOLL").as_deref() == Ok("jmap") {
        (MailProtocol::Jmap, 443)
    } else {
        (MailProtocol::Imap, 993)
    }
}

/// Files a message in the inbox via IMAP APPEND.
///
/// The test supplies itself. A test that assumes existing mail
/// is red on the second run — or worse: it uses it up.
async fn store_message(tag: &str) -> String {
    use mail_proto::AccountBackend;

    let (_, username, _) = env();
    let backend = imap_access();

    let subject = format!("Rundlauf {tag}");
    // The sender is the test mailbox ITSELF. Otherwise the reply goes out to a
    // foreign address — the first run did exactly that, and a
    // test message that leaves the server is no longer a test message.
    let raw_data = format!(
        "From: {username}\r\n\
         To: {username}\r\n\
         Subject: {subject}\r\n\
         Message-ID: <rundlauf-{tag}@beispiel.example>\r\n\
         Date: Thu, 13 Nov 2026 09:00:00 +0000\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         Guten Tag,\r\n\
         \r\n\
         können Sie das bitte prüfen?\r\n\
         \r\n\
         Viele Grüße\r\n"
    );

    backend
        .append("INBOX", raw_data.as_bytes(), 1_763_020_800_000, &[])
        .await
        .expect("APPEND against the real server");

    subject
}

/// IMAP access to the test mailbox, bypassing the core: for filing and cleaning up.
fn imap_access() -> mail_proto::imap::ImapBackend {
    let (host, username, secret) = env();
    mail_proto::imap::ImapBackend::new(mail_proto::ServerAccess {
        host,
        port: 993,
        username,
        secret,
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

/// A core with a fresh data directory and the test account in it.
/// The directory must live as long as the core.
async fn core_with_account() -> (tempfile::TempDir, Arc<Core>, String) {
    let (host, username, secret) = env();
    let dir = tempfile::tempdir().expect("directory");

    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("core");

    let (protocol, port) = protocol_and_port();
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Rundlauf".into(),
            address: username.clone(),
            protocol,
            connection: ConnectionSettings {
                host: host.clone(),
                port,
                username: username.clone(),
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: None,
                // Submission over 465 with direct TLS. 587 does not listen on
                // this machine, and 25 offers no AUTH.
                smtp_host: Some(host),
                smtp_port: Some(465),
            },
            secret,
        })
        .await
        .expect("create account");

    (dir, core, account)
}

#[tokio::test]
#[ignore = "braucht ein eigenes Postfach auf einem echten Server"]
async fn the_whole_way_from_the_message_to_the_reply() {
    let (_, username, _) = env();
    let (_dir, core, account) = core_with_account().await;

    // 0. The check logs in without changing anything.
    let health = core.check_connection(account.clone()).await.expect("check");
    assert_eq!(health, mail_core::Health::Good, "check connection");

    // 1. The folders come WITH roles — GreenMail cannot show that.
    let folder = core.folders(account.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.role == mail_core::FolderRole::Inbox)
        .expect("inbox");
    let sent = folder
        .iter()
        .find(|o| o.role == mail_core::FolderRole::Sent)
        .expect("Sent — the role comes from the server, not from the name");
    println!(
        "Ordner: {} · Gesendet heisst „{}\"",
        folder.len(),
        sent.label
    );

    core.sync(sent.id.clone()).await.expect("sync Sent");
    let copies_before: u32 = core
        .threads(sent.id.clone(), None, 200)
        .await
        .expect("list")
        .rows
        .iter()
        .map(|row| row.count)
        .sum();

    // 2. File our own message and fetch it.
    //
    // The id is different for each run. With a fixed one the
    // message of the previous run would stay, and the second time there would
    // be two identical Message-Ids in the same thread — the test would be red
    // without anything being wrong with the code.
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_secs()
        .to_string();
    let subject = store_message(&tag).await;
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("list");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .unwrap_or_else(|| panic!("\"{subject}\" not in the inbox"));

    // 3. Open — the body must keep its paragraphs.
    let messages = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("thread");
    assert_eq!(messages.len(), 1);
    let text = messages[0].body_text();
    assert!(
        text.contains("können Sie das bitte prüfen"),
        "text missing: {text:?}"
    );
    assert!(text.contains('\n'), "the paragraphs are lost: {text:?}");

    // 4. Reply — real SMTP submission that really delivers.
    core.reply(
        inbox.id.clone(),
        listed_thread.thread_id.clone(),
        "Ist geprüft, danke.".to_owned(),
    )
    .await
    .expect("reply");

    // 5. The reply comes back — to the same address — and joins the
    //    thread. That proves In-Reply-To and References.
    let mut arrived = false;
    for _ in 0..10 {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        core.sync(inbox.id.clone()).await.expect("sync");
        let after = core
            .threads(inbox.id.clone(), None, 100)
            .await
            .expect("list");
        if after
            .rows
            .iter()
            .any(|row| row.thread_id == listed_thread.thread_id && row.count >= 2)
        {
            arrived = true;
            break;
        }
    }
    assert!(arrived, "the reply did not arrive in the thread");

    // 6. And the copy is in "Gesendet" — found through the role.
    core.sync(sent.id.clone()).await.expect("sync Sent");
    let copies_after: u32 = core
        .threads(sent.id.clone(), None, 200)
        .await
        .expect("list")
        .rows
        .iter()
        .map(|row| row.count)
        .sum();
    assert_eq!(
        copies_after,
        copies_before + 1,
        "the copy is missing in Sent"
    );

    // 7. A draft: filed, replaced instead of doubled, gone after sending.
    draft_round_trip(&core, &account, &username, &tag, &inbox.id).await;

    println!(
        "Rundlauf vollständig: ablegen, lesen, antworten, zurückbekommen, Kopie abgelegt, \
         Entwurf ersetzt und gesendet."
    );
}

/// How often the subject is in this folder at the server — from the
/// sync, not from the draft list, which also shows local ones.
async fn at_server(core: &Core, folder_id: &str, subject: &str) -> Vec<String> {
    core.sync(folder_id.to_owned()).await.expect("sync");
    core.threads(folder_id.to_owned(), None, 200)
        .await
        .expect("list")
        .rows
        .into_iter()
        .filter(|row| row.subject == subject)
        .map(|row| row.thread_id)
        .collect()
}

async fn draft_round_trip(core: &Core, account: &str, username: &str, tag: &str, inbox: &str) {
    let subject = format!("Entwurf {tag}");
    let content = |text: &str| mail_core::DraftContent {
        account_id: account.to_owned(),
        kind: mail_core::ComposeKind::New,
        reference_local_id: None,
        to: username.to_owned(),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.clone(),
        text: text.to_owned(),
        with_signature: false,
        document: None,
    };
    let id = format!("rundlauf-{tag}");

    core.save_draft(id.clone(), 1, content("Fassung 1"))
        .await
        .expect("save");
    core.sync_drafts(account.to_owned())
        .await
        .expect("version 1 to the server");
    // Only now: if the server had no drafts folder, it exists now.
    let drafts = core
        .folders(account.to_owned())
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role == mail_core::FolderRole::Drafts)
        .expect("Drafts — reported by the server or just created")
        .id;
    println!("Entwürfe: {drafts}");
    assert_eq!(
        at_server(core, &drafts, &subject).await.len(),
        1,
        "version 1"
    );

    core.save_draft(id.clone(), 2, content("Fassung 2"))
        .await
        .expect("save");
    core.sync_drafts(account.to_owned())
        .await
        .expect("version 2 to the server");
    let present = at_server(core, &drafts, &subject).await;
    assert_eq!(
        present.len(),
        1,
        "version 2 replaces version 1 instead of being added"
    );
    let revision = core
        .thread(drafts.clone(), present[0].clone())
        .await
        .expect("draft at the server");
    assert_eq!(revision.len(), 1, "exactly one version");
    assert!(
        revision[0].body_text().contains("Fassung 2"),
        "the old version is at the server"
    );

    // Deleted from the list and undone (#2003).
    let key = core
        .drafts(drafts.clone())
        .await
        .expect("list")
        .into_iter()
        .find(|row| row.subject == subject)
        .expect("in the list")
        .thread_id;
    let deleted = core.discard_drafts(drafts.clone(), vec![key]).await;
    assert_eq!(*deleted[0].as_ref().expect("deleted"), id);
    assert!(
        at_server(core, &drafts, &subject).await.is_empty(),
        "deleted from the list, but still at the server"
    );
    core.restore_drafts(drafts.clone(), vec![id.clone()])
        .await
        .expect("undo");
    assert_eq!(
        at_server(core, &drafts, &subject).await.len(),
        1,
        "undone, it is at the server again"
    );

    core.send_draft(id).await.expect("send");
    core.sync_drafts(account.to_owned())
        .await
        .expect("clean up");
    assert!(
        at_server(core, &drafts, &subject).await.is_empty(),
        "after sending the draft is still in Drafts"
    );

    let mut arrived = false;
    for _ in 0..10 {
        if !at_server(core, inbox, &subject).await.is_empty() {
            arrived = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    assert!(arrived, "the sent draft did not arrive");
}

/// A message this core never synced is found only by the search
/// at the server — afterwards by the local one too. Over IMAP or JMAP, depending on
/// `RUSTYMAIL_TEST_PROTOKOLL`; filing and cleanup are via IMAP.
#[tokio::test]
#[ignore = "braucht ein eigenes Postfach auf einem echten Server"]
async fn server_search_finds_what_was_never_here() {
    use mail_proto::AccountBackend;

    let (_, username, _) = env();
    let (_dir, core, account) = core_with_account().await;

    // A word of letters only, a different one per run: some full-text indexes
    // split digits in a word, and a fixed word would find the leftovers
    // of an aborted run.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let word: String =
        std::iter::once("Kellerfund".to_owned())
            .chain(nanos.to_string().chars().map(|digit| {
                char::from(b'a' + digit.to_digit(10).expect("digit") as u8).to_string()
            }))
            .collect();
    let message_id = format!("serversuche-{nanos}@beispiel.example");

    let imap = imap_access();
    let raw_data = format!(
        "From: {username}\r\n\
         To: {username}\r\n\
         Subject: Alte Unterlagen\r\n\
         Message-ID: <{message_id}>\r\n\
         Date: Mon, 04 Mar 2019 09:00:00 +0000\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         \r\n\
         Im Keller lag noch etwas: {word}.\r\n"
    );
    imap.append("INBOX", raw_data.as_bytes(), 1_551_690_000_000, &[])
        .await
        .expect("APPEND against the real server");

    // Counter-check: nothing is synced, so the local search finds nothing.
    let local = core
        .search(account.clone(), word.clone(), 20)
        .await
        .expect("local search");
    assert!(local.hits.is_empty(), "it must not be here locally yet");
    assert!(local.local_only);

    // The server's full-text index can lag behind the filing.
    let mut at_server = None;
    for _ in 0..10 {
        let result = core
            .search_on_server(account.clone(), word.clone(), 20)
            .await
            .expect("search at the server");
        if !result.hits.is_empty() {
            at_server = Some(result);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }

    // Clean up first, then judge: a red run should leave nothing behind.
    let locations = imap
        .find_by_message_id("INBOX", &message_id)
        .await
        .expect("find again")
        .locations();
    for location in &locations {
        imap.delete_permanently("INBOX", location)
            .await
            .expect("clean up");
    }

    let at_server = at_server.expect("the search at the server did not find the message");
    assert!(!at_server.local_only);
    assert!(
        at_server
            .hits
            .iter()
            .any(|hits| hits.row.subject == "Alte Unterlagen"),
        "hits without the expected subject: {:?}",
        at_server
            .hits
            .iter()
            .map(|t| &t.row.subject)
            .collect::<Vec<_>>()
    );
    let after = core
        .search(account.clone(), word.clone(), 20)
        .await
        .expect("local search afterwards");
    assert!(!after.hits.is_empty(), "afterwards it is here locally too");
    println!(
        "Serversuche: {} Treffer, nicht durchsucht: {:?}, {} Fassung(en) aufgeräumt.",
        at_server.hits.len(),
        at_server.not_searched_folders,
        locations.len()
    );
}
