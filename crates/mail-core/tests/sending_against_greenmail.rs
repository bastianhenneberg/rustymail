//! Bug #1851: if the app dies in the middle of sending, a second press on
//! "Senden" must never produce a second mail. Against a real server —
//! user `abgleich` in the GreenMail container, who writes to themselves.
//!
//! ```sh
//! cargo test -p mail-core --test sending_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The crash is reproduced at every stage of the sending path
//! (`schedule_crash`): the core stops there without cleaning up, and a new
//! core starts on the same database — as after a restart.

mod support;

use std::sync::Arc;
use std::time::Duration;

use mail_core::draft::sending_unclear;
use mail_core::{
    ComposeKind, ConnectionSettings, Core, CoreConfig, CoreError, DraftContent, FolderRole,
    MailProtocol, NewAccount, SendStage, TlsMode, schedule_crash,
};
use mail_proto::AccountBackend;
use support::{PocketKeyring, Recorder};

const USERNAME: &str = "abgleich";

fn core(dir: &std::path::Path, keyring: &Arc<PocketKeyring>) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.to_string_lossy().into_owned(),
        },
        keyring.clone(),
        Arc::new(Recorder::default()),
    )
    .expect("core")
}

async fn account(core: &Core) -> String {
    core.create_account(NewAccount {
        sender_name: None,
        label: "Versand".into(),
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
    .expect("create")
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

/// How many mails with this subject are in the inbox. Waits until
/// `at_least` are there (at most 5 s), and then looks once more: a second
/// mail should not be on its way when counting.
async fn in_inbox(subject: &str, at_least: usize) -> usize {
    let count_rows = || async {
        server()
            .headers("INBOX", None, u32::MAX)
            .await
            .expect("contents")
            .headers
            .into_iter()
            .filter(|header| header.subject == subject)
            .count()
    };
    for _ in 0..20 {
        if count_rows().await >= at_least {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    tokio::time::sleep(Duration::from_millis(750)).await;
    count_rows().await
}

fn subject(what: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    format!("{what} {now}")
}

fn content(account_id: &str, subject: &str) -> DraftContent {
    DraftContent {
        account_id: account_id.into(),
        kind: ComposeKind::New,
        reference_local_id: None,
        to: format!("{USERNAME}@localhost"),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.into(),
        text: "Nur einmal, bitte.".into(),
        with_signature: false,
        document: None,
    }
}

/// What can be seen of the draft after the restart: (in the list,
/// preview, `sending_unclear_since`).
async fn after_the_restart(
    core: &Core,
    account_id: &str,
    id: &str,
) -> Option<(String, Option<i64>)> {
    let folder = core.folders(account_id.to_owned()).await.expect("folders");
    let drafts = folder
        .iter()
        .find(|folder| folder.role == FolderRole::Drafts)
        .expect("drafts")
        .id
        .clone();
    let row = core
        .drafts(drafts.clone())
        .await
        .expect("list")
        .into_iter()
        .find(|row| row.thread_id == format!("entwurf:{id}"))?;
    let pending = core.open_draft(drafts, row.thread_id).await.expect("open");
    Some((row.preview, pending.sending_unclear_since))
}

/// One pass: send, crash at `position`, restart, sync, and the person
/// presses "Senden" once more. Returns what this second press produced,
/// and the state in between.
struct Pass {
    core: Arc<Core>,
    account_id: String,
    id: String,
    subject: String,
    after_restart: Option<(String, Option<i64>)>,
    second_press: Result<(), CoreError>,
    _dir: tempfile::TempDir,
}

async fn pass(position: SendStage) -> Pass {
    let dir = tempfile::tempdir().expect("directory");
    let keyring = Arc::new(PocketKeyring::default());
    let first = core(dir.path(), &keyring);
    let account_id = account(&first).await;
    let subject = subject(&format!("Versand {position:?}"));
    let id = format!("absturz-{position:?}");
    first
        .save_draft(id.clone(), 1, content(&account_id, &subject))
        .await
        .expect("save");
    first.sync_drafts(account_id.clone()).await.expect("file");

    schedule_crash(&id, position);
    let crashed = first.send_draft(id.clone()).await;
    assert!(
        matches!(&crashed, Err(CoreError::Store { reason }) if reason.contains("Absturz")),
        "{position:?}: the crash did not come: {crashed:?}"
    );
    drop(first);

    // Restart on the same database; the first sync runs.
    let core = core(dir.path(), &keyring);
    core.sync_drafts(account_id.clone())
        .await
        .expect("sync after the restart");
    let after_restart = after_the_restart(&core, &account_id, &id).await;

    // The person sees the draft (or not) and presses once more.
    let second_press = core.send_draft(id.clone()).await;
    Pass {
        core,
        account_id,
        id,
        subject,
        after_restart,
        second_press,
        _dir: dir,
    }
}

/// Clear away the draft's copy in "Drafts" — otherwise the leftovers of
/// every run pile up there.
async fn clean_up(d: &Pass) {
    d.core
        .sync_drafts(d.account_id.clone())
        .await
        .expect("clean up");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn crash_before_submission_the_person_decides_and_one_arrives() {
    let d = pass(SendStage::Scheduled).await;
    let (preview, since) = d.after_restart.clone().expect("the draft is still there");
    assert_eq!(preview, sending_unclear());
    assert!(since.is_some());
    assert!(
        matches!(d.second_press, Err(CoreError::SendingUnclear { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 0).await, 0, "nothing sent silently");

    // "Nicht angekommen" — then they send explicitly.
    d.core
        .resolve_draft_submission(d.id.clone(), false)
        .await
        .expect("resolve");
    d.core.send_draft(d.id.clone()).await.expect("send");
    assert_eq!(in_inbox(&d.subject, 1).await, 1);
    clean_up(&d).await;
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn crash_after_submission_never_sends_twice() {
    let d = pass(SendStage::Submitted).await;
    let (preview, since) = d.after_restart.clone().expect("the draft is still there");
    assert_eq!(preview, sending_unclear());
    assert!(since.is_some());
    assert!(
        matches!(d.second_press, Err(CoreError::SendingUnclear { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 1).await, 1, "exactly one");

    // "Ist angekommen" — the draft goes away.
    d.core
        .resolve_draft_submission(d.id.clone(), true)
        .await
        .expect("resolve");
    assert!(
        after_the_restart(&d.core, &d.account_id, &d.id)
            .await
            .is_none()
    );
    assert_eq!(in_inbox(&d.subject, 1).await, 1);
    clean_up(&d).await;
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn crash_after_filing_closes_the_draft_by_itself() {
    let d = pass(SendStage::Filed).await;
    assert_eq!(d.after_restart, None, "found in \"Gesendet\", so finished");
    assert!(
        matches!(d.second_press, Err(CoreError::NotFound { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 1).await, 1, "exactly one");
    clean_up(&d).await;
}

/// Without a crash everything stays as before: one mail, no draft, and the
/// copy in "Gesendet" carries the Message-Id of the attempt.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn without_a_crash_one_mail_and_its_copy_in_sent() {
    let dir = tempfile::tempdir().expect("directory");
    let keyring = Arc::new(PocketKeyring::default());
    let core = core(dir.path(), &keyring);
    let account_id = account(&core).await;
    let subject = subject("Versand glatt");
    core.save_draft("glatt".into(), 1, content(&account_id, &subject))
        .await
        .expect("save");
    core.send_draft("glatt".into()).await.expect("send");
    assert_eq!(in_inbox(&subject, 1).await, 1);
    assert!(
        after_the_restart(&core, &account_id, "glatt")
            .await
            .is_none()
    );

    let folder = server().folders().await.expect("folders");
    let sent = folder
        .iter()
        // GreenMail knows no SPECIAL-USE; the core creates "Sent".
        .find(|folder| folder.role.as_deref() == Some("sent") || folder.path == "Sent")
        .expect("sent")
        .path
        .clone();
    let header = server()
        .headers(&sent, None, u32::MAX)
        .await
        .expect("contents")
        .headers
        .into_iter()
        .find(|header| header.subject == subject)
        .expect("copy in sent");
    let raw = server()
        .raw_message(&sent, &header.id)
        .await
        .expect("raw message");
    assert!(
        String::from_utf8_lossy(&raw).contains("Message-ID: <versand.glatt."),
        "the copy carries the id of the attempt"
    );
}
