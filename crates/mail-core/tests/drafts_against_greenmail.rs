//! Drafts against a real IMAP server — user `abgleich` in the GreenMail
//! container.
//!
//! ```sh
//! cargo test -p mail-core --test drafts_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    ComposeKind, ConnectionSettings, Core, CoreConfig, DraftContent, DraftFile, Event,
    EventListener, FolderRole, Keyring, MailProtocol, NewAccount, Result, TlsMode,
};
use mail_proto::{AccountBackend, Flag, Location};

const USERNAME: &str = "abgleich";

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
    drafts: String,
    inbox: String,
    dir: tempfile::TempDir,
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
            label: "Entwürfe".into(),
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
    // The first draft creates the folder if the server has none.
    core.save_draft("vorlauf".into(), 1, content(&account_id, "Vorlauf", "x"))
        .await
        .expect("warm-up");
    core.sync_drafts(account_id.clone())
        .await
        .expect("store warm-up");
    core.discard_draft("vorlauf".into())
        .await
        .expect("warm-up gone");
    core.sync_drafts(account_id.clone())
        .await
        .expect("clean up warm-up");
    let folder = core.folders(account_id.clone()).await.expect("folders");
    let with_role = |role: FolderRole| {
        folder
            .iter()
            .find(|folder| folder.role == role)
            .unwrap_or_else(|| panic!("no folder with role {role:?}"))
            .id
            .clone()
    };
    Device {
        drafts: with_role(FolderRole::Drafts),
        inbox: with_role(FolderRole::Inbox),
        core,
        account_id,
        dir,
    }
}

fn content(account_id: &str, subject: &str, text: &str) -> DraftContent {
    DraftContent {
        account_id: account_id.into(),
        kind: ComposeKind::New,
        reference_local_id: None,
        to: format!("{USERNAME}@localhost"),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.into(),
        text: text.into(),
        with_signature: false,
        document: None,
    }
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

/// What really sits on the server: (UID, flags, raw message), only with this
/// subject.
async fn at_server(path: &str, subject: &str) -> Vec<(String, Vec<Flag>, String)> {
    let server = server();
    let page = server
        .headers(path, None, u32::MAX)
        .await
        .expect("contents");
    let mut found = Vec::new();
    for header in page.headers {
        if header.subject == subject {
            let raw = server
                .raw_message(path, &header.id)
                .await
                .expect("raw message");
            found.push((
                header.id,
                header.flags,
                String::from_utf8_lossy(&raw).into_owned(),
            ));
        }
    }
    found
}

fn path(folder_id: &str) -> &str {
    folder_id.split_once('/').expect("account/path").1
}

fn subject(what: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    format!("{what} {now}")
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn a_draft_is_saved_replaced_and_disappears_on_send() {
    let g = device().await;
    let subject = subject("Entwurf");
    let folder = path(&g.drafts);

    g.core
        .save_draft(
            "e".into(),
            1,
            content(&g.account_id, &subject, "erste Fassung"),
        )
        .await
        .expect("save");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("store");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1);
    assert!(
        present[0].1.contains(&Flag::Draft),
        "without \\Draft: {:?}",
        present[0].1
    );
    assert!(present[0].2.contains("erste Fassung"));

    g.core
        .save_draft(
            "e".into(),
            2,
            content(&g.account_id, &subject, "zweite Fassung"),
        )
        .await
        .expect("save");
    g.core
        .attach_to_draft(
            "e".into(),
            vec![DraftFile {
                file_name: "plan.txt".into(),
                media_type: None,
                content: b"Der Plan".to_vec(),
            }],
        )
        .await
        .expect("attach");
    // Every sync takes it along, even that of another folder.
    g.core.sync(g.inbox.clone()).await.expect("sync");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1, "replaced, not doubled");
    assert!(present[0].2.contains("zweite Fassung"));
    assert!(present[0].2.contains("plan.txt"));

    // Exactly once in the list too, after the folder is synced.
    g.core.sync(g.drafts.clone()).await.expect("sync");
    let rows = g.core.drafts(g.drafts.clone()).await.expect("list");
    assert_eq!(rows.iter().filter(|z| z.subject == subject).count(), 1);

    g.core.send_draft("e".into()).await.expect("send");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("clean up");
    assert!(at_server(folder, &subject).await.is_empty());
    let mut arrived = Vec::new();
    for _ in 0..20 {
        arrived = at_server("INBOX", &subject).await;
        if !arrived.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(arrived.len(), 1);
    assert!(arrived[0].2.contains("zweite Fassung"));
    assert!(arrived[0].2.contains("plan.txt"));
    assert!(!arrived[0].2.contains("Message-ID: <entwurf."));
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn two_devices_write_the_same_draft() {
    let computer = device().await;
    let phone = device().await;
    let subject = subject("Zwei Geräte");
    let folder = path(&computer.drafts);

    computer
        .core
        .save_draft(
            "r".into(),
            1,
            content(&computer.account_id, &subject, "am Rechner"),
        )
        .await
        .expect("save");
    computer
        .core
        .sync(computer.drafts.clone())
        .await
        .expect("store and see");

    let find = |rows: Vec<mail_core::ThreadSummary>| {
        rows.into_iter()
            .filter(|row| row.subject == subject)
            .collect::<Vec<_>>()
    };
    phone.core.sync(phone.drafts.clone()).await.expect("sync");
    let rows = find(phone.core.drafts(phone.drafts.clone()).await.expect("list"));
    assert_eq!(rows.len(), 1);
    let pending = phone
        .core
        .open_draft(phone.drafts.clone(), rows[0].thread_id.clone())
        .await
        .expect("open");
    assert_eq!(pending.content.text.trim_end(), "am Rechner");
    let mut next = pending.content.clone();
    next.text = "am Telefon weiter".into();
    phone
        .core
        .save_draft(pending.id.clone(), pending.state + 1, next)
        .await
        .expect("save");
    phone
        .core
        .sync_drafts(phone.account_id.clone())
        .await
        .expect("replace");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1, "the foreign one was replaced");
    assert!(present[0].2.contains("am Telefon weiter"));

    // The computer shows the new version, and no longer its old one.
    computer
        .core
        .sync(computer.drafts.clone())
        .await
        .expect("sync");
    let rows = find(
        computer
            .core
            .drafts(computer.drafts.clone())
            .await
            .expect("list"),
    );
    assert_eq!(rows.len(), 1);
    let pending = computer
        .core
        .open_draft(computer.drafts.clone(), rows[0].thread_id.clone())
        .await
        .expect("open");
    assert_eq!(pending.content.text.trim_end(), "am Telefon weiter");

    computer
        .core
        .discard_draft(pending.id)
        .await
        .expect("discard");
    computer
        .core
        .sync_drafts(computer.account_id.clone())
        .await
        .expect("clean up");
    assert!(at_server(folder, &subject).await.is_empty());
}

/// #2003: deleted from the list, own ones and one from another program, they
/// are gone at the server; undone, each is there again exactly once.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn drafts_deleted_from_the_list_are_gone_at_the_server_and_come_back() {
    let g = device().await;
    let subject = subject("Listenentwurf");
    let folder = path(&g.drafts);
    for id in ["eins", "zwei"] {
        g.core
            .save_draft(id.into(), 1, content(&g.account_id, &subject, id))
            .await
            .expect("save");
    }
    server()
        .append(
            folder,
            format!(
                "From: {USERNAME}@localhost\r\nTo: {USERNAME}@localhost\r\nSubject: {subject}\r\n\
                 Message-ID: <{}@woanders.example>\r\n\r\nvom anderen Programm\r\n",
                subject.replace(' ', ".")
            )
            .as_bytes(),
            1_797_000_000_000,
            &[Flag::Draft],
        )
        .await
        .expect("append");
    g.core.sync(g.drafts.clone()).await.expect("sync");
    assert_eq!(at_server(folder, &subject).await.len(), 3);
    let rows = async || -> Vec<String> {
        g.core
            .drafts(g.drafts.clone())
            .await
            .expect("list")
            .into_iter()
            .filter(|row| row.subject == subject)
            .map(|row| row.thread_id)
            .collect()
    };
    let keys = rows().await;
    assert_eq!(keys.len(), 3);

    let ids: Vec<String> = g
        .core
        .discard_drafts(g.drafts.clone(), keys)
        .await
        .into_iter()
        .map(|result| result.expect("deleted"))
        .collect();
    assert!(at_server(folder, &subject).await.is_empty());
    g.core.sync(g.drafts.clone()).await.expect("sync");
    assert!(rows().await.is_empty(), "a sync brings none of them back");

    g.core
        .restore_drafts(g.drafts.clone(), ids.clone())
        .await
        .expect("undo");
    g.core.sync(g.drafts.clone()).await.expect("sync");
    let mut texts: Vec<&str> = Vec::new();
    let present = at_server(folder, &subject).await;
    for text in ["eins", "vom anderen Programm", "zwei"] {
        if present.iter().any(|(_, _, raw)| raw.contains(text)) {
            texts.push(text);
        }
    }
    assert_eq!(present.len(), 3);
    assert_eq!(texts, ["eins", "vom anderen Programm", "zwei"]);
    assert_eq!(rows().await.len(), 3);

    // Clean up.
    for id in ids {
        g.core.discard_draft(id).await.expect("gone");
    }
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("clean up");
    assert!(at_server(folder, &subject).await.is_empty());
}

/// The app dies after the server has accepted the message and before it
/// knows that.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn an_abort_while_saving_leaves_no_duplicates() {
    let g = device().await;
    let subject = subject("Abbruch");
    let folder = path(&g.drafts);
    g.core
        .save_draft("e".into(), 1, content(&g.account_id, &subject, "Text"))
        .await
        .expect("save");
    let message_id = "entwurf.e.abbruch@rustymail";
    mail_store::Store::open(&g.dir.path().join("postfach.sqlite3"))
        .expect("database")
        .schedule_draft_copy("e", &g.drafts, message_id)
        .expect("schedule");
    server()
        .append(
            folder,
            format!(
                "From: {USERNAME}@localhost\r\nSubject: {subject}\r\n\
                 Message-ID: <{message_id}>\r\n\r\nText\r\n"
            )
            .as_bytes(),
            1_797_000_000_000,
            &[Flag::Draft],
        )
        .await
        .expect("append");

    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("catch up");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1);
    assert!(
        !present[0].2.contains(message_id),
        "the aborted one is gone"
    );
    g.core.discard_draft("e".into()).await.expect("gone");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("clean up");
}

/// After the folder has moved, the same UID points to a foreign mail.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn nothing_is_deleted_on_another_uidvalidity() {
    let g = device().await;
    let subject = subject("Fremd");
    let folder = path(&g.drafts);
    let server = server();
    let message_id = format!("fremd.{}@beispiel.example", subject.replace(' ', "."));
    let location = server
        .append_and_locate(
            folder,
            format!("Subject: {subject}\r\nMessage-ID: <{message_id}>\r\n\r\nText\r\n").as_bytes(),
            1_797_000_000_000,
            &[],
            &message_id,
        )
        .await
        .expect("append")
        .expect("GreenMail finds by the Message-Id");
    let reversed = Location {
        uidvalidity: location.uidvalidity.map(|value| value + 1),
        ..location.clone()
    };
    assert!(
        !server
            .delete_permanently(folder, &reversed)
            .await
            .expect("refuse")
    );
    assert_eq!(at_server(folder, &subject).await.len(), 1);
    assert!(
        server
            .delete_permanently(folder, &location)
            .await
            .expect("delete")
    );
    assert!(at_server(folder, &subject).await.is_empty());
}
