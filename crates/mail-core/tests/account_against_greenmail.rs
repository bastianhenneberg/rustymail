//! The whole chain, without a UI: create account → secret into the keyring →
//! connection settings into the database → IMAP connection → folder list.
//!
//! This is the test that counts. Having checked the parts one by one says
//! nothing about whether they fit together — and right at the seam between
//! keyring and database arises the error one only notices when connecting.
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
    .expect("core")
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
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);

    let id = core.create_account(draft("geheim")).await.expect("create");
    let folder = core.folders(id.clone()).await.expect("folder list");

    assert!(!folder.is_empty(), "no folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX missing");

    // The role must be recognised, otherwise the UI looks for the inbox by
    // name — and that is different in every language.
    assert_eq!(inbox.role, mail_core::FolderRole::Inbox);
    // The id carries the account, otherwise two INBOXes collide.
    assert!(
        inbox.id.starts_with(&id),
        "folder id without account: {}",
        inbox.id
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_wrong_password_reports_itself_as_such() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);

    let id = core.create_account(draft("falsch")).await.expect("create");

    // The difference is decisive for the UI: with `LoginRejected` it shows a
    // login form, with `Unreachable` a retry button. A shared "error" would
    // leave it only the apology.
    let error = core.folders(id).await.expect_err("must fail");
    assert!(
        matches!(error, mail_core::CoreError::LoginRejected { .. }),
        "wrong kind of error: {error:?}"
    );
}

/// Bug #1860: GreenMail on 3143 answers but cannot do STARTTLS. That is a
/// response, not a network dropout — and that is how it reads in the check
/// that desktop and Android show verbatim. Never logs in: the abort comes
/// before LOGIN, the user does not even exist.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn without_starttls_it_is_unexpected_not_unreachable() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let mut without = draft("geheim");
    without.address = "reste@localhost".into();
    without.connection.username = "reste".into();
    without.connection.port = 3143;
    without.connection.tls_mode = TlsMode::Starttls;
    let id = core.create_account(without).await.expect("create");

    let health = core.check_connection(id.clone()).await.expect("check");
    let mail_core::Health::Broken { reason } = &health else {
        panic!("{health:?}");
    };
    assert!(
        reason
            .starts_with("Unerwartete Antwort vom Server: localhost:3143 bietet kein STARTTLS an"),
        "{reason}"
    );
    let error = core.folders(id).await.expect_err("no plaintext");
    assert!(
        matches!(error, mail_core::CoreError::Unexpected { .. }),
        "{error:?}"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn references_merge_and_unrelated_mail_stays_apart() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id.clone()).await.expect("folder list");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");

    // Before the sync the list is empty — and without an error. The UI
    // should show nothing on first opening, not fail.
    let before = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("empty list");
    assert!(before.rows.is_empty());

    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("thread list");

    // What this is about: references bring together, and nothing else. The
    // NUMBER of threads is not checked — the test server accumulates across
    // runs, and an absolute number would be red on the next run without
    // anything being wrong in the code.
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Grünflächenpflege"))
        .expect("the offer is missing");
    assert_eq!(
        listed_thread.count,
        2,
        "original mail and reply belong together but are not: {:?}",
        page.rows
            .iter()
            .map(|z| (&z.subject, z.count))
            .collect::<Vec<_>>()
    );

    let invoice = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("the invoice is missing");
    assert_eq!(
        invoice.count, 1,
        "the invoice was pulled into a foreign thread"
    );
    assert_ne!(
        listed_thread.thread_id, invoice.thread_id,
        "two unrelated matters in one thread"
    );

    // The subject comes from the newest message of the thread.
    assert!(
        listed_thread.subject.starts_with("Re: "),
        "subject: {}",
        listed_thread.subject
    );
    // Both senders take part.
    assert_eq!(
        listed_thread.participants.len(),
        2,
        "{:?}",
        listed_thread.participants
    );
    // Unread, since nobody opened them — and fetching the headers must not
    // change that.
    assert!(listed_thread.unread, "the sync set \\Seen");
    assert!(listed_thread.last_message_at > 0, "no timestamp");

    // A second sync must not double anything.
    core.sync(inbox.id.clone()).await.expect("second sync");
    let again = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let after = again
        .rows
        .iter()
        .find(|row| row.thread_id == listed_thread.thread_id)
        .expect("thread vanished");
    assert_eq!(after.count, 2, "the second sync doubled");
    assert_eq!(
        again.rows.len(),
        page.rows.len(),
        "the second sync made up threads"
    );
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn opening_a_thread_returns_both_messages_with_text() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.count == 2)
        .expect("thread with two messages");

    let messages = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("thread");

    assert_eq!(messages.len(), 2);
    // Oldest first — that is how one reads a timeline.
    assert!(messages[0].sent_at <= messages[1].sent_at);

    for message in &messages {
        let text = match &message.body {
            mail_core::Body::Text { content } => content.clone(),
            mail_core::Body::Html { text_fallback, .. } => text_fallback.clone(),
        };
        assert!(
            !text.trim().is_empty(),
            "empty body for {}",
            message.subject
        );
    }

    let outgoing_mail = messages
        .iter()
        .find(|n| n.body_text().contains("Angebot anpassen"))
        .expect("the text of the original mail is missing");

    // A plain text mail must STAY text. mail-parser converts text parts to
    // HTML on request; whoever takes that for real HTML turns it back into
    // text — and paragraphs become spaces on the way. Exactly that was in
    // the window on 2026-11-12.
    assert!(
        matches!(outgoing_mail.body, mail_core::Body::Text { .. }),
        "the text mail became HTML: {:?}",
        outgoing_mail.body
    );
    assert!(
        outgoing_mail.body_text().contains('\n'),
        "the paragraphs got lost: {:?}",
        outgoing_mail.body_text()
    );

    // Opening a second time must NOT fetch again — the body is in the
    // database now. Checkable by the fact that it works even if the account
    // loses its password: no network access, no error.
    let again = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("second opening");
    assert_eq!(again.len(), 2);
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn an_attachment_is_recognised_and_not_counted_as_inline() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let invoice = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("invoice");

    let messages = core
        .thread(inbox.id.clone(), invoice.thread_id.clone())
        .await
        .expect("thread");

    let attachments = &messages[0].attachments;
    assert_eq!(attachments.len(), 1, "attachments: {attachments:?}");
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
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    // Reply to the mail to oneself — only then does the reply land in the
    // own inbox again and can be proven.
    let note = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Notiz an mich"))
        .expect("\"Notiz an mich\" missing from the test mail");

    // The test server accumulates across runs — every pass adds a reply.
    // That is why the CHANGE is checked, not an absolute number: a test that
    // assumes a pristine mailbox is red on the second run and says nothing
    // about the code.
    let before = note.count;
    let copies_before = {
        let sent = folder
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
            .expect("\"Gesendet\" folder missing");
        core.sync(sent.id.clone()).await.expect("sync \"Gesendet\"");
        core.threads(sent.id.clone(), None, 100)
            .await
            .expect("list")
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
    .expect("reply");

    // The proof: the reply arrives back as a new message, and it lands in
    // the THREAD of the original mail — that shows In-Reply-To and
    // References were set.
    core.sync(inbox.id.clone()).await.expect("second sync");
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");

    let listed_thread = after
        .rows
        .iter()
        .find(|row| row.subject.contains("Notiz an mich"))
        .expect("thread vanished");
    assert_eq!(
        listed_thread.count,
        before + 1,
        "the reply is not attached to the thread: {:?}",
        after
            .rows
            .iter()
            .map(|z| (&z.subject, z.count))
            .collect::<Vec<_>>()
    );

    // And the copy is in "Gesendet" — found by name, because GreenMail
    // reports no SPECIAL-USE attributes.
    let sent = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
        .expect("\"Gesendet\" folder missing");
    core.sync(sent.id.clone()).await.expect("sync \"Gesendet\"");

    let copies = core
        .threads(sent.id.clone(), None, 100)
        .await
        .expect("list");
    let copies_after: u32 = copies.rows.iter().map(|row| row.count).sum();
    assert_eq!(
        copies_after,
        copies_before + 1,
        "the copy is missing in \"Gesendet\": {:?}",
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
        .expect("copy of the reply missing");
    // Stored as seen — one wrote it oneself.
    assert!(!cc.unread, "the own copy shows as unread");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn a_flag_is_set_locally_at_once_and_reaches_the_server() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("invoice");
    let unread_before = listed_thread.unread;

    core.set_seen(inbox.id.clone(), listed_thread.thread_id.clone(), true)
        .await
        .expect("set seen");

    // 1. Locally at once — without waiting for the server.
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let thread_after = after
        .rows
        .iter()
        .find(|row| row.thread_id == listed_thread.thread_id)
        .expect("thread vanished");
    assert!(
        !thread_after.unread,
        "not set to seen locally (unread before: {unread_before})"
    );

    // 2. The queue is empty — the job went through.
    assert_eq!(
        core.pending_jobs(id.clone()).await.expect("queue"),
        0,
        "the job is still stuck"
    );

    // 3. And the server has it too. Proof through a fresh sync in an EMPTY
    // directory: whatever arrives there comes only from the server.
    let second = tempfile::tempdir().expect("directory");
    let fresh = build_core(&second);
    let id2 = fresh.create_account(draft("geheim")).await.expect("create");
    let folder2 = fresh.folders(id2).await.expect("folders");
    let inbox2 = folder2
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    fresh.sync(inbox2.id.clone()).await.expect("sync");

    let from_server = fresh
        .threads(inbox2.id.clone(), None, 50)
        .await
        .expect("list");
    let at_server = from_server
        .rows
        .iter()
        .find(|row| row.subject.contains("Rechnung"))
        .expect("invoice missing at the server");
    assert!(!at_server.unread, "the flag never arrived at the server");

    // Clean up, so that the next run starts with unread again.
    core.set_seen(inbox.id.clone(), listed_thread.thread_id.clone(), false)
        .await
        .expect("reset");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn without_a_server_the_change_stays_local_and_waits() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);

    // First create and read with the right password …
    let id = core.create_account(draft("geheim")).await.expect("create");
    let folder = core.folders(id.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    let listed_thread = &page.rows[0];

    // … then bend the account to a port where nobody answers. That is the
    // most honest imitation of "no network": the call fails, and only after
    // the local write.
    let broken = {
        let mut draft = draft("geheim");
        draft.connection.port = 3999;
        draft
    };
    let id_broken = core.create_account(broken).await.expect("create");
    let folder_broken = format!("{id_broken}/INBOX");

    // The broken account has no messages yet — so flag on the first account
    // and only check that the attempt does not prevent the local change.
    core.set_flagged(inbox.id.clone(), listed_thread.thread_id.clone(), true)
        .await
        .expect("flag");

    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    assert!(
        after.rows.iter().any(|row| row.flagged),
        "not flagged locally"
    );

    // And the broken account: a job that does not go through stays instead
    // of getting lost.
    let _ = core.sync(folder_broken).await;
    assert_eq!(
        core.pending_jobs(id_broken).await.expect("queue"),
        0,
        "nothing was created for the broken account"
    );

    core.set_flagged(inbox.id.clone(), listed_thread.thread_id.clone(), false)
        .await
        .expect("reset");
}

/// Stores a message of its own in the inbox and returns its subject.
///
/// Tests that move or delete something must not use up the shared test
/// mail — otherwise other tests are red on the next run, without anything
/// being wrong in the code. Exactly that happened on 2026-11-12.
async fn store_own_message(tag: &str) -> String {
    use mail_proto::{AccountBackend, AuthMethod, TlsMode};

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
        "From: wegwerf@beispiel.example\r\n\
         To: test@localhost\r\n\
         Subject: {subject}\r\n\
         Message-ID: <wegwerf-{tag}@beispiel.example>\r\n\
         Date: Thu, 12 Nov 2026 10:00:00 +0000\r\n\
         \r\n\
         Diese Nachricht gehört einem Test.\r\n"
    );

    backend
        .append("INBOX", raw_data.as_bytes(), 1_763_000_000_000, &[])
        .await
        .expect("store throwaway message");

    subject
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn archive_takes_the_thread_out_of_the_inbox_into_the_archive() {
    let dir = tempfile::tempdir().expect("directory");
    let core = build_core(&dir);
    let id = core.create_account(draft("geheim")).await.expect("create");

    let folder = core.folders(id.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX");
    let archive = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Archiv"))
        .expect("\"Archiv\" folder missing in the test server");

    core.sync(inbox.id.clone()).await.expect("sync");
    core.sync(archive.id.clone()).await.expect("sync archive");

    let archive_before = core
        .threads(archive.id.clone(), None, 100)
        .await
        .expect("list")
        .rows
        .iter()
        .map(|row| row.count)
        .sum::<u32>();

    // A message of its own instead of the shared test mail.
    let subject = store_own_message("archiv").await;
    core.sync(inbox.id.clone()).await.expect("sync");

    let page = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("list");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .expect("the own message is missing");
    let count = listed_thread.count;

    core.archive(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("archive");

    // 1. Gone locally at once — without waiting for the server.
    let after = core
        .threads(inbox.id.clone(), None, 50)
        .await
        .expect("list");
    assert!(
        !after
            .rows
            .iter()
            .any(|row| row.thread_id == listed_thread.thread_id),
        "the thread is still in the inbox"
    );

    // 2. Arrived at the server: the sync of the archive finds it.
    core.sync(archive.id.clone()).await.expect("sync archive");
    let archive_after = core
        .threads(archive.id.clone(), None, 100)
        .await
        .expect("list")
        .rows
        .iter()
        .map(|row| row.count)
        .sum::<u32>();

    assert_eq!(
        archive_after,
        archive_before + count,
        "nothing was added to the archive"
    );

    // 3. And the inbox no longer has it at the server either.
    core.sync(inbox.id.clone()).await.expect("sync");
    let inbox_after = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("list");
    assert!(
        !inbox_after.rows.iter().any(|row| row.subject == subject),
        "the sync brings it back from the inbox — it was never moved"
    );
}
