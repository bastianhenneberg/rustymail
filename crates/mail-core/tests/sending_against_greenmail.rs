//! Bug #1851: Stirbt die App mitten im Senden, darf ein zweiter Druck auf
//! „Senden" nie eine zweite Mail erzeugen. Gegen einen echten Server —
//! Benutzer `abgleich` im GreenMail-Container, der sich selbst schreibt.
//!
//! ```sh
//! cargo test -p mail-core --test sending_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Der Absturz wird an jeder Stelle des Sendewegs nachgestellt
//! (`absturz_vormerken`): Der Kern bricht dort ab, ohne aufzuräumen, und ein
//! neuer Kern startet auf derselben Datenbank — wie nach einem Neustart.

mod support;

use std::sync::Arc;
use std::time::Duration;

use mail_core::draft::SENDING_UNCLEAR;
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
    .expect("Kern")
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
    .expect("anlegen")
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

/// Wie viele Mails mit diesem Betreff im Eingang liegen. Wartet, bis
/// `mindestens` da sind (höchstens 5 s), und schaut danach noch einmal: Eine
/// zweite Mail soll nicht unterwegs sein, wenn gezählt wird.
async fn in_inbox(subject: &str, at_least: usize) -> usize {
    let count_rows = || async {
        server()
            .headers("INBOX", None, u32::MAX)
            .await
            .expect("Bestand")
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
        .expect("Uhr")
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

/// Was nach dem Neustart von dem Entwurf zu sehen ist: (in der Liste,
/// Vorschau, `versand_unklar_seit`).
async fn after_the_restart(
    core: &Core,
    account_id: &str,
    id: &str,
) -> Option<(String, Option<i64>)> {
    let folder = core.folders(account_id.to_owned()).await.expect("Ordner");
    let drafts = folder
        .iter()
        .find(|folder| folder.role == FolderRole::Drafts)
        .expect("Entwürfe")
        .id
        .clone();
    let row = core
        .drafts(drafts.clone())
        .await
        .expect("Liste")
        .into_iter()
        .find(|row| row.thread_id == format!("entwurf:{id}"))?;
    let pending = core
        .open_draft(drafts, row.thread_id)
        .await
        .expect("öffnen");
    Some((row.preview, pending.sending_unclear_since))
}

/// Ein Durchgang: Senden, Absturz an `stelle`, Neustart, Abgleich, und die
/// Person drückt noch einmal „Senden". Gibt zurück, was dieser zweite Druck
/// ergab, und den Zustand dazwischen.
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
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let keyring = Arc::new(PocketKeyring::default());
    let first = core(dir.path(), &keyring);
    let account_id = account(&first).await;
    let subject = subject(&format!("Versand {position:?}"));
    let id = format!("absturz-{position:?}");
    first
        .save_draft(id.clone(), 1, content(&account_id, &subject))
        .await
        .expect("speichern");
    first
        .sync_drafts(account_id.clone())
        .await
        .expect("ablegen");

    schedule_crash(&id, position);
    let crashed = first.send_draft(id.clone()).await;
    assert!(
        matches!(&crashed, Err(CoreError::Store { reason }) if reason.contains("Absturz")),
        "{position:?}: der Absturz kam nicht: {crashed:?}"
    );
    drop(first);

    // Neustart auf derselben Datenbank; der erste Abgleich läuft.
    let core = core(dir.path(), &keyring);
    core.sync_drafts(account_id.clone())
        .await
        .expect("Abgleich nach dem Neustart");
    let after_restart = after_the_restart(&core, &account_id, &id).await;

    // Die Person sieht den Entwurf (oder nicht) und drückt noch einmal.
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

/// Die Kopie des Entwurfs in „Drafts“ wegräumen — sonst sammeln sich dort
/// die Reste jedes Laufs.
async fn clean_up(d: &Pass) {
    d.core
        .sync_drafts(d.account_id.clone())
        .await
        .expect("räumen");
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn crash_before_submission_the_person_decides_and_one_arrives() {
    let d = pass(SendStage::Scheduled).await;
    let (preview, since) = d.after_restart.clone().expect("der Entwurf steht noch");
    assert_eq!(preview, SENDING_UNCLEAR);
    assert!(since.is_some());
    assert!(
        matches!(d.second_press, Err(CoreError::SendingUnclear { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 0).await, 0, "nichts still gesendet");

    // „Nicht angekommen" — dann sendet sie ausdrücklich.
    d.core
        .resolve_draft_submission(d.id.clone(), false)
        .await
        .expect("klären");
    d.core.send_draft(d.id.clone()).await.expect("senden");
    assert_eq!(in_inbox(&d.subject, 1).await, 1);
    clean_up(&d).await;
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn crash_after_submission_never_sends_twice() {
    let d = pass(SendStage::Submitted).await;
    let (preview, since) = d.after_restart.clone().expect("der Entwurf steht noch");
    assert_eq!(preview, SENDING_UNCLEAR);
    assert!(since.is_some());
    assert!(
        matches!(d.second_press, Err(CoreError::SendingUnclear { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 1).await, 1, "genau eine");

    // „Ist angekommen" — der Entwurf geht.
    d.core
        .resolve_draft_submission(d.id.clone(), true)
        .await
        .expect("klären");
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
    assert_eq!(
        d.after_restart, None,
        "in „Gesendet“ gefunden, also beendet"
    );
    assert!(
        matches!(d.second_press, Err(CoreError::NotFound { .. })),
        "{:?}",
        d.second_press
    );
    assert_eq!(in_inbox(&d.subject, 1).await, 1, "genau eine");
    clean_up(&d).await;
}

/// Ohne Absturz bleibt alles wie vorher: eine Mail, kein Entwurf, und die
/// Kopie in „Gesendet" trägt die Message-Id des Versuchs.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn without_a_crash_one_mail_and_its_copy_in_sent() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let keyring = Arc::new(PocketKeyring::default());
    let core = core(dir.path(), &keyring);
    let account_id = account(&core).await;
    let subject = subject("Versand glatt");
    core.save_draft("glatt".into(), 1, content(&account_id, &subject))
        .await
        .expect("speichern");
    core.send_draft("glatt".into()).await.expect("senden");
    assert_eq!(in_inbox(&subject, 1).await, 1);
    assert!(
        after_the_restart(&core, &account_id, "glatt")
            .await
            .is_none()
    );

    let folder = server().folders().await.expect("Ordner");
    let sent = folder
        .iter()
        // GreenMail kennt kein SPECIAL-USE; der Kern legt „Sent" an.
        .find(|folder| folder.role.as_deref() == Some("sent") || folder.path == "Sent")
        .expect("Gesendet")
        .path
        .clone();
    let header = server()
        .headers(&sent, None, u32::MAX)
        .await
        .expect("Bestand")
        .headers
        .into_iter()
        .find(|header| header.subject == subject)
        .expect("Kopie in Gesendet");
    let raw = server()
        .raw_message(&sent, &header.id)
        .await
        .expect("Rohfassung");
    assert!(
        String::from_utf8_lossy(&raw).contains("Message-ID: <versand.glatt."),
        "die Kopie trägt die Kennung des Versuchs"
    );
}
