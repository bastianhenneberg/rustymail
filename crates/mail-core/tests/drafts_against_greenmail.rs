//! Entwürfe gegen einen echten IMAP-Server — Benutzer `abgleich` im
//! GreenMail-Container.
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
use mail_proto::{Flag, Location, AccountBackend};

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

/// Ein Gerät: eigener Kern, eigene Datenbank, dasselbe Postfach.
struct Device {
    core: Arc<Core>,
    account_id: String,
    drafts: String,
    inbox: String,
    dir: tempfile::TempDir,
}

async fn device() -> Device {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("Kern");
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
        .expect("anlegen");
    // Der erste Entwurf legt den Ordner an, falls der Server keinen hat.
    core.save_draft("vorlauf".into(), 1, content(&account_id, "Vorlauf", "x"))
        .await
        .expect("Vorlauf");
    core.sync_drafts(account_id.clone())
        .await
        .expect("Vorlauf ablegen");
    core.discard_draft("vorlauf".into())
        .await
        .expect("Vorlauf weg");
    core.sync_drafts(account_id.clone())
        .await
        .expect("Vorlauf räumen");
    let folder = core.folders(account_id.clone()).await.expect("Ordner");
    let with_role = |role: FolderRole| {
        folder
            .iter()
            .find(|folder| folder.role == role)
            .unwrap_or_else(|| panic!("kein Ordner mit Rolle {role:?}"))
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

/// Was wirklich auf dem Server liegt: (UID, Flaggen, Rohfassung), nur mit
/// diesem Betreff.
async fn at_server(path: &str, subject: &str) -> Vec<(String, Vec<Flag>, String)> {
    let server = server();
    let page = server.headers(path, None, u32::MAX).await.expect("Bestand");
    let mut found = Vec::new();
    for header in page.headers {
        if header.subject == subject {
            let raw = server
                .raw_message(path, &header.id)
                .await
                .expect("Rohfassung");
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
    folder_id.split_once('/').expect("Konto/Pfad").1
}

fn subject(what: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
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
        .expect("speichern");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("ablegen");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1);
    assert!(
        present[0].1.contains(&Flag::Draft),
        "ohne \\Draft: {:?}",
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
        .expect("speichern");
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
        .expect("anhängen");
    // Jeder Abgleich nimmt es mit, auch der eines anderen Ordners.
    g.core.sync(g.inbox.clone()).await.expect("Abgleich");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1, "ersetzt, nicht verdoppelt");
    assert!(present[0].2.contains("zweite Fassung"));
    assert!(present[0].2.contains("plan.txt"));

    // Auch in der Liste genau einmal, nachdem der Ordner abgeglichen ist.
    g.core.sync(g.drafts.clone()).await.expect("Abgleich");
    let rows = g.core.drafts(g.drafts.clone()).await.expect("Liste");
    assert_eq!(rows.iter().filter(|z| z.subject == subject).count(), 1);

    g.core.send_draft("e".into()).await.expect("senden");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("räumen");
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
        .expect("speichern");
    computer
        .core
        .sync(computer.drafts.clone())
        .await
        .expect("ablegen und sehen");

    let find = |rows: Vec<mail_core::ThreadSummary>| {
        rows.into_iter()
            .filter(|row| row.subject == subject)
            .collect::<Vec<_>>()
    };
    phone
        .core
        .sync(phone.drafts.clone())
        .await
        .expect("Abgleich");
    let rows = find(
        phone
            .core
            .drafts(phone.drafts.clone())
            .await
            .expect("Liste"),
    );
    assert_eq!(rows.len(), 1);
    let pending = phone
        .core
        .open_draft(phone.drafts.clone(), rows[0].thread_id.clone())
        .await
        .expect("öffnen");
    assert_eq!(pending.content.text.trim_end(), "am Rechner");
    let mut next = pending.content.clone();
    next.text = "am Telefon weiter".into();
    phone
        .core
        .save_draft(pending.id.clone(), pending.state + 1, next)
        .await
        .expect("speichern");
    phone
        .core
        .sync_drafts(phone.account_id.clone())
        .await
        .expect("ersetzen");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1, "der fremde wurde ersetzt");
    assert!(present[0].2.contains("am Telefon weiter"));

    // Der Rechner zeigt die neue Fassung, und seine alte nicht mehr.
    computer
        .core
        .sync(computer.drafts.clone())
        .await
        .expect("Abgleich");
    let rows = find(
        computer
            .core
            .drafts(computer.drafts.clone())
            .await
            .expect("Liste"),
    );
    assert_eq!(rows.len(), 1);
    let pending = computer
        .core
        .open_draft(computer.drafts.clone(), rows[0].thread_id.clone())
        .await
        .expect("öffnen");
    assert_eq!(pending.content.text.trim_end(), "am Telefon weiter");

    computer
        .core
        .discard_draft(pending.id)
        .await
        .expect("verwerfen");
    computer
        .core
        .sync_drafts(computer.account_id.clone())
        .await
        .expect("räumen");
    assert!(at_server(folder, &subject).await.is_empty());
}

/// Die App stirbt, nachdem der Server die Nachricht angenommen hat und bevor
/// sie das weiss.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn an_abort_while_saving_leaves_no_duplicates() {
    let g = device().await;
    let subject = subject("Abbruch");
    let folder = path(&g.drafts);
    g.core
        .save_draft("e".into(), 1, content(&g.account_id, &subject, "Text"))
        .await
        .expect("speichern");
    let message_id = "entwurf.e.abbruch@rustymail";
    mail_store::Store::open(&g.dir.path().join("postfach.sqlite3"))
        .expect("Datenbank")
        .schedule_draft_copy("e", &g.drafts, message_id)
        .expect("vormerken");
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
        .expect("einlegen");

    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("nachholen");
    let present = at_server(folder, &subject).await;
    assert_eq!(present.len(), 1);
    assert!(
        !present[0].2.contains(message_id),
        "die abgebrochene ist weg"
    );
    g.core.discard_draft("e".into()).await.expect("weg");
    g.core
        .sync_drafts(g.account_id.clone())
        .await
        .expect("räumen");
}

/// Nach einem Umzug des Ordners zeigt dieselbe UID auf eine fremde Mail.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `abgleich`"]
async fn nothing_is_deleted_on_another_uidvalidity() {
    let g = device().await;
    let subject = subject("Fremd");
    let folder = path(&g.drafts);
    let server = server();
    let message_id = format!("fremd.{}@beispiel.de", subject.replace(' ', "."));
    let location = server
        .append_and_locate(
            folder,
            format!("Subject: {subject}\r\nMessage-ID: <{message_id}>\r\n\r\nText\r\n").as_bytes(),
            1_797_000_000_000,
            &[],
            &message_id,
        )
        .await
        .expect("einlegen")
        .expect("GreenMail findet über die Message-Id");
    let reversed = Location {
        uidvalidity: location.uidvalidity.map(|value| value + 1),
        ..location.clone()
    };
    assert!(
        !server
            .delete_permanently(folder, &reversed)
            .await
            .expect("ablehnen")
    );
    assert_eq!(at_server(folder, &subject).await.len(), 1);
    assert!(
        server
            .delete_permanently(folder, &location)
            .await
            .expect("löschen")
    );
    assert!(at_server(folder, &subject).await.is_empty());
}
