//! Search at the server, against a real one: a mail in a folder that was never
//! synced is not found by the local search — "Auch auf dem Server
//! suchen" finds it, files it and shows it through the local search.
//!
//! Needs the GreenMail container with the user `anhaenge`
//! (password `geheim`). The test creates its folder itself and puts a mail
//! with unique words into it; the test server accumulates, so the search is
//! only for the words of this run.
//!
//! ```sh
//! cargo test -p mail-core --test search_against_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol, NewAccount,
    Result, TlsMode,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess};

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

fn draft() -> NewAccount {
    NewAccount {
        sender_name: Some("Suchtest".into()),
        label: "Suche".into(),
        address: "anhaenge@localhost".into(),
        protocol: MailProtocol::Imap,
        connection: ConnectionSettings {
            host: "localhost".into(),
            port: 3993,
            username: "anhaenge".into(),
            tls_mode: TlsMode::Tls,
            auth_method: mail_core::AuthMethod::Password,
            provider: None,
            jmap_session: None,
            smtp_host: Some("localhost".into()),
            smtp_port: Some(3465),
        },
        secret: "geheim".into(),
    }
}

fn mailbox() -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port: 3993,
        username: "anhaenge".into(),
        secret: "geheim".into(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn a_never_synced_mail_is_found_only_by_server_search() {
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    // Only in the body, not in the subject — and one with an umlaut, which goes
    // out as a literal with CHARSET UTF-8.
    let word = format!("Kellerfund{tag}");
    let umlaut_word = format!("Größenänderung{tag}");
    let folder = "Serversuche";

    // File an old mail directly at the server, bypassing the app: like
    // mail from 2019 that the sync never fetches.
    let server = mailbox();
    server.create_folder(folder).await.expect("create folder");
    let raw = format!(
        "From: Archiv <archiv@localhost>\r\n\
         To: anhaenge@localhost\r\n\
         Subject: Alte Unterlagen\r\n\
         Date: Mon, 4 Mar 2019 09:00:00 +0100\r\n\
         Message-ID: <suche.{tag}@localhost>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: 8bit\r\n\
         \r\n\
         Im Keller lag noch etwas: {word}.\r\n\
         Dazu die {umlaut_word} vom Frühjahr.\r\n"
    );
    server
        .append(folder, raw.as_bytes(), 1_551_686_400_000, &[])
        .await
        .expect("append");

    let dir = tempfile::tempdir().expect("directory");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("core");
    let account = core.create_account(draft()).await.expect("create");

    // Counter-check: none of it is here locally.
    let local = core
        .search(account.clone(), word.clone(), 50)
        .await
        .expect("search locally");
    assert!(local.local_only);
    assert_eq!(local.hits.len(), 0, "it must not be here locally");

    // At the server: found, in the right folder, with a snippet.
    let at_server = core
        .search_on_server(account.clone(), word.clone(), 50)
        .await
        .expect("search at the server");
    assert!(!at_server.local_only);
    assert_eq!(at_server.query, word);
    println!(
        "Serversuche: {} Treffer, nicht durchsucht: {:?}",
        at_server.hits.len(),
        at_server.not_searched_folders
    );
    assert_eq!(at_server.hits.len(), 1);
    let hits = &at_server.hits[0];
    assert_eq!(hits.folder_id, format!("{account}/{folder}"));
    assert_eq!(hits.row.subject, "Alte Unterlagen");
    assert!(
        hits.snippet
            .iter()
            .any(|piece| piece.highlighted
                && piece.text.to_lowercase().contains(&word.to_lowercase())),
        "body fetched, word highlighted: {:?}",
        hits.snippet
    );
    assert!(at_server.not_searched_folders.is_empty());

    // After that it is here: the local search finds it without network.
    let after = core
        .search(account.clone(), word.clone(), 50)
        .await
        .expect("local again");
    assert_eq!(after.hits.len(), 1);

    // With an umlaut, as typed.
    let umlaut = core
        .search_on_server(account.clone(), umlaut_word.clone(), 50)
        .await
        .expect("umlaut at the server");
    assert_eq!(umlaut.hits.len(), 1, "{umlaut_word} at the server");
    assert_eq!(umlaut.hits[0].folder_id, format!("{account}/{folder}"));

    // Searching twice creates nothing twice.
    let once_more = core
        .search_on_server(account.clone(), word.clone(), 50)
        .await
        .expect("once more");
    assert_eq!(once_more.hits.len(), 1);
    assert_eq!(once_more.hits[0].row.count, 1);
}
