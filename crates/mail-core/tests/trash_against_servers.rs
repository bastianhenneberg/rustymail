//! Emptying the trash (#12027) against a real server. It deletes for good:
//! only ever against a container of your own.
//!
//! The mails are put into the trash over IMAP, past the core.
//!
//! ```sh
//! # RUSTYMAIL_TRASH_IMAPS: the IMAPS port on this machine. With
//! # RUSTYMAIL_TRASH_JMAP (http://127.0.0.1:<port>) the core speaks JMAP.
//! RUSTYMAIL_TRASH_IMAPS=3994 RUSTYMAIL_TRASH_USER=trash RUSTYMAIL_TRASH_SECRET=geheim \
//!   cargo test -p mail-core --test trash_against_servers -- \
//!   --ignored --nocapture --test-threads=1
//! ```

mod support;

use std::sync::Arc;

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, Event, FolderRole, MailProtocol, NewAccount,
    TlsMode, folder_for_role,
};
use mail_proto::AccountBackend;
use mail_proto::imap::ImapBackend;
use support::{PocketKeyring, Recorder};

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

/// The mailbox past the core.
fn server() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_TRASH_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_TRASH_USER"),
        secret: setting("RUSTYMAIL_TRASH_SECRET"),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

async fn put(path: &str, names: impl IntoIterator<Item = String>) {
    let server = server();
    for (number, name) in names.into_iter().enumerate() {
        let raw = format!(
            "From: Eva <eva@example.org>\r\nTo: trash@example.org\r\nSubject: {name}\r\n\
             Date: Mon, 1 Dec 2025 10:00:00 +0100\r\n\
             Message-ID: <{name}-{}@example.org>\r\n\r\nInvented.\r\n",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        );
        server
            .append(
                path,
                raw.as_bytes(),
                1_764_579_600_000 + number as i64 * 60_000,
                &[],
            )
            .await
            .expect("append");
    }
}

async fn at_server(path: &str) -> Vec<String> {
    let page = server().headers(path, None, 1000).await.expect("headers");
    let mut subjects: Vec<String> = page.headers.into_iter().map(|mail| mail.subject).collect();
    subjects.sort();
    subjects
}

struct Phone {
    core: Arc<Core>,
    recorder: Arc<Recorder>,
    trash: String,
    trash_path: String,
    _dir: tempfile::TempDir,
}

const PROJECT: &str = "Projekt";

/// A phone whose trash holds exactly these mails, and a folder "Projekt" with
/// one mail that must survive everything.
async fn phone(names: impl IntoIterator<Item = String>) -> Phone {
    let server = server();
    server.create_folder("Trash").await.expect("create");
    server.create_folder(PROJECT).await.expect("create");
    let folders = server.folders().await.expect("folders");
    let trash_path = mail_proto::role::folder_with_role(&folders, "trash").expect("trash");
    for path in [trash_path.as_str(), PROJECT] {
        let left = server.ids(path).await.expect("ids");
        server
            .delete_from_trash(path, left.uidvalidity, &left.ids)
            .await
            .expect("sweep");
    }
    put(PROJECT, ["keep".to_owned()]).await;
    put(&trash_path, names).await;

    let session = std::env::var("RUSTYMAIL_TRASH_JMAP").ok();
    if let Some(session) = &session {
        mail_proto::test_net::allow_host(session);
    }
    let dir = tempfile::tempdir().expect("directory");
    let recorder = Arc::new(Recorder::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        recorder.clone(),
    )
    .expect("core");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Trash".into(),
            address: "trash@example.org".into(),
            protocol: match session {
                Some(_) => MailProtocol::Jmap,
                None => MailProtocol::Imap,
            },
            connection: ConnectionSettings {
                host: "localhost".into(),
                port: setting("RUSTYMAIL_TRASH_IMAPS").parse().expect("port"),
                username: setting("RUSTYMAIL_TRASH_USER"),
                tls_mode: TlsMode::Tls,
                auth_method: AuthMethod::Password,
                provider: None,
                jmap_session: session,
                smtp_host: None,
                smtp_port: None,
            },
            secret: setting("RUSTYMAIL_TRASH_SECRET"),
        })
        .await
        .expect("create");
    let folders = core.folders(account).await.expect("folders");
    let trash = folder_for_role(folders, FolderRole::Trash)
        .expect("trash")
        .id;
    core.sync(trash.clone()).await.expect("sync");
    Phone {
        core,
        recorder,
        trash,
        trash_path,
        _dir: dir,
    }
}

impl Phone {
    async fn shown(&self) -> Vec<String> {
        let page = self
            .core
            .threads(self.trash.clone(), None, 1000)
            .await
            .expect("list");
        page.rows.into_iter().map(|row| row.subject).collect()
    }
}

#[tokio::test]
#[ignore = "needs a mail server of its own"]
async fn emptied_at_the_server_and_here_and_nothing_else() {
    let phone = phone(["a", "b", "c"].map(str::to_owned)).await;
    assert_eq!(phone.shown().await.len(), 3);

    let contents = phone
        .core
        .trash_contents(phone.trash.clone())
        .await
        .expect("ask");
    assert_eq!(contents.count, 3);
    // Falls into the trash while the person reads the question.
    put(&phone.trash_path, ["late".to_owned()]).await;

    let result = phone.core.empty_trash(contents).await.expect("empty");
    assert_eq!((result.total, result.left, result.reason), (3, 0, None));
    assert_eq!(at_server(&phone.trash_path).await, ["late"]);
    assert_eq!(phone.shown().await, ["late"]);
    assert_eq!(at_server(PROJECT).await, ["keep"]);

    let contents = phone
        .core
        .trash_contents(phone.trash.clone())
        .await
        .expect("ask");
    phone.core.empty_trash(contents).await.expect("empty");
    assert!(at_server(&phone.trash_path).await.is_empty());
    assert!(phone.shown().await.is_empty());
    let contents = phone
        .core
        .trash_contents(phone.trash.clone())
        .await
        .expect("ask");
    assert_eq!(contents.count, 0);
}

/// More than the first sync fetches, so some were never here.
#[tokio::test]
#[ignore = "needs a mail server of its own"]
async fn a_big_trash_goes_in_batches() {
    let phone = phone((0..450).map(|number| format!("mail{number:03}"))).await;
    println!("here: {}", phone.shown().await.len());
    let contents = phone
        .core
        .trash_contents(phone.trash.clone())
        .await
        .expect("ask");
    assert_eq!(contents.count, 450);
    let start = std::time::Instant::now();
    let result = phone.core.empty_trash(contents).await.expect("empty");
    println!("emptied 450 in {:?}", start.elapsed());
    assert_eq!((result.left, result.reason), (0, None));
    assert!(at_server(&phone.trash_path).await.is_empty());
    assert!(phone.shown().await.is_empty());
    let steps: Vec<u32> = phone
        .recorder
        .0
        .lock()
        .expect("events")
        .iter()
        .filter_map(|event| match event {
            Event::TrashProgress { done, .. } => Some(*done),
            _ => None,
        })
        .collect();
    assert_eq!(steps, [200, 400, 450]);
}
