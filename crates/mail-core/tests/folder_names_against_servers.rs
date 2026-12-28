//! Folders with umlauts, "&" and an emoji in the name (bug #2021), against a
//! real server: shown readable, moved into, a year folder created below, found
//! again after a restart.
//!
//! The folders are created, and the mails looked for, over IMAP and past the
//! core, under the names the server uses. Needs a mailbox of its own whose
//! server names no archive.
//!
//! ```sh
//! # For JMAP additionally RUSTYMAIL_NAMES_JMAP: the session URL.
//! RUSTYMAIL_NAMES_IMAPS=18701 RUSTYMAIL_NAMES_USER=names RUSTYMAIL_NAMES_SECRET=geheim \
//!   cargo test -p mail-core --test folder_names_against_servers -- \
//!   --ignored --nocapture --test-threads=1
//! ```

mod support;

use std::sync::Arc;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, FolderInfo, FolderRole, MailProtocol,
    NewAccount, TlsMode,
};
use mail_proto::AccountBackend;
use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use support::{PocketKeyring, Recorder};

/// Below "Kunden": what a person reads, and what IMAP calls it.
const NAMES: [(&str, &str); 3] = [
    ("Müller", "M&APw-ller"),
    ("Ärger & Co", "&AMQ-rger &- Co"),
    ("🚀 Reisen", "&2D3egA- Reisen"),
];

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn access() -> mail_proto::ServerAccess {
    mail_proto::ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_NAMES_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_NAMES_USER"),
        secret: setting("RUSTYMAIL_NAMES_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    }
}

fn jmap() -> Option<String> {
    let session = std::env::var("RUSTYMAIL_NAMES_JMAP").ok()?;
    mail_proto::test_net::allow_host(&session);
    Some(session)
}

fn open_core(dir: &tempfile::TempDir, keyring: &Arc<PocketKeyring>) -> Arc<Core> {
    Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        keyring.clone(),
        Arc::new(Recorder::default()),
    )
    .expect("core")
}

fn named<'a>(folders: &'a [FolderInfo], label: &str, parent: &str) -> &'a FolderInfo {
    folders
        .iter()
        .find(|folder| {
            folder.label == label
                && folders.iter().any(|other| {
                    Some(&other.id) == folder.parent_id.as_ref() && other.label == parent
                })
        })
        .unwrap_or_else(|| {
            let labels: Vec<_> = folders.iter().map(|folder| &folder.label).collect();
            panic!("no {label:?} below {parent:?} in {labels:?}")
        })
}

/// Tells the mails and folders of this run from those of earlier ones.
fn tag() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos()
}

async fn count(server: &ImapBackend, path: &str, message_id: &str) -> usize {
    let found = server.find_by_message_id(path, message_id).await;
    found.expect("search").locations().len()
}

#[tokio::test]
#[ignore = "needs a mail server"]
async fn folders_with_umlauts_are_shown_filled_and_found_again() {
    let server = ImapBackend::new_unverified(access());
    let delimiter = server.folders().await.expect("folders")[0].delimiter;
    let below = |parent: &str, name: &str| format!("{parent}{delimiter}{name}");
    server.create_folder("Kunden").await.expect("create");
    for (_, wire) in NAMES {
        let path = below("Kunden", wire);
        server.create_folder(&path).await.expect("create");
    }
    // The archive itself has a plain name, what it sits in does not.
    server.create_folder("B&APw-ro").await.expect("create");
    let archive_path = below("B&APw-ro", "Archiv");
    server.create_folder(&archive_path).await.expect("create");

    let tag = tag();
    let message_id = |number: usize| format!("<{number}-{tag}@beispiel.example>");
    let subject = |number: usize| format!("Mail {number}-{tag}");
    // One for every name, one more for the archive.
    for number in 0..=NAMES.len() {
        let raw = format!(
            "From: Eva <eva@beispiel.example>\r\nTo: namen@beispiel.example\r\n\
             Subject: {}\r\nDate: 15 Jun 2024 10:00:00 +0200\r\nMessage-ID: {}\r\n\r\n\
             Erfunden.\r\n",
            subject(number),
            message_id(number)
        );
        server
            .append("INBOX", raw.as_bytes(), 1_764_579_600_000, &[])
            .await
            .expect("append");
    }

    let dir = tempfile::tempdir().expect("directory");
    let keyring = Arc::new(PocketKeyring::default());
    let core = open_core(&dir, &keyring);
    let session = jmap();
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Namen".into(),
            address: "namen@beispiel.example".into(),
            protocol: match session {
                Some(_) => MailProtocol::Jmap,
                None => MailProtocol::Imap,
            },
            connection: ConnectionSettings {
                host: "localhost".into(),
                port: access().port,
                username: access().username,
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: session,
                smtp_host: None,
                smtp_port: None,
            },
            secret: access().secret,
        })
        .await
        .expect("account");
    let folders = core.folders(account.clone()).await.expect("folders");
    let inbox = folders
        .iter()
        .find(|folder| folder.role == FolderRole::Inbox)
        .expect("inbox")
        .id
        .clone();
    core.sync(inbox.clone()).await.expect("sync");
    let thread = async |core: &Core, folder: &str, number: usize| {
        let page = core.threads(folder.to_owned(), None, 1000).await;
        let rows = page.expect("list").rows.into_iter();
        rows.into_iter()
            .find(|row| row.subject == subject(number))
            .map(|row| row.thread_id)
    };

    let mut filled = Vec::new();
    for (number, (name, wire)) in NAMES.into_iter().enumerate() {
        let target = named(&folders, name, "Kunden").id.clone();
        let moved = thread(&core, &inbox, number).await.expect("in the inbox");
        core.move_threads(inbox.clone(), vec![moved], target.clone())
            .await
            .expect("move");
        let path = below("Kunden", wire);
        assert_eq!(
            count(&server, &path, &message_id(number)).await,
            1,
            "{name}"
        );
        assert_eq!(count(&server, "INBOX", &message_id(number)).await, 0);
        core.sync(target.clone()).await.expect("sync");
        println!("{name}: moved, at the server in {path}");
        filled.push((name, target));
    }

    // Archived: the year folder is created below a parent with an umlaut.
    let last = NAMES.len();
    let moved = thread(&core, &inbox, last).await.expect("in the inbox");
    core.put_threads_away(inbox.clone(), vec![moved], FolderRole::Archive)
        .await
        .expect("archive");
    let year_path = below(&archive_path, "2024");
    assert_eq!(count(&server, &year_path, &message_id(last)).await, 1);
    let folders = core.folders(account.clone()).await.expect("folders");
    named(&folders, "2024", "Archiv");
    named(&folders, "Archiv", "Büro");
    println!("archived into {year_path}");

    // A restart: the same folders under the same ids, with their mails.
    drop(core);
    let core = open_core(&dir, &keyring);
    let folders = core.folders(account).await.expect("folders");
    for (number, (name, id)) in filled.into_iter().enumerate() {
        assert_eq!(named(&folders, name, "Kunden").id, id);
        let found = thread(&core, &id, number).await;
        assert!(found.is_some(), "{name} after a restart");
    }
}

/// Every name is created readable and comes back the same, over each protocol
/// and for IMAP under the server's own spelling. The last one only looks
/// encoded: decoded once too often it would turn into "Müller".
#[tokio::test]
#[ignore = "needs a mail server"]
async fn a_created_folder_keeps_its_name() {
    let backend: Box<dyn AccountBackend> = match jmap() {
        Some(session) => Box::new(JmapBackend::new(
            session,
            access().username,
            access().secret,
        )),
        None => Box::new(ImapBackend::new_unverified(access())),
    };
    let server = ImapBackend::new_unverified(access());
    // New for every run: a folder left over from the last one would hide that
    // nothing was created.
    let parent_name = format!("Neu-{}", tag());
    server.create_folder(&parent_name).await.expect("create");
    let folders = backend.folders().await.expect("folders");
    let parent = folders
        .iter()
        .find(|folder| folder.name == parent_name)
        .expect("parent");
    let looks_encoded = ("M&APw-ller", "M&-APw-ller");
    for (name, wire) in NAMES.into_iter().chain([looks_encoded]) {
        backend
            .create_folder_below(parent, name)
            .await
            .expect("create below");
        let folders = backend.folders().await.expect("folders");
        assert!(
            folders
                .iter()
                .any(|folder| folder.name == name && folder.parent.as_ref() == Some(&parent.path)),
            "{name}"
        );
        let folders = server.folders().await.expect("folders");
        let path = format!("{parent_name}{}{wire}", folders[0].delimiter);
        let paths: Vec<_> = folders.iter().map(|folder| &folder.path).collect();
        assert!(paths.contains(&&path), "{path} in {paths:?}");
        println!("{name}: at the server {path}");
    }
}
