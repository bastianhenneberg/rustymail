//! Suche beim Server, gegen einen echten: Eine Mail in einem Ordner, der nie
//! abgeglichen wurde, findet die lokale Suche nicht — „Auch auf dem Server
//! suchen" findet sie, legt sie ab und zeigt sie über die lokale Suche.
//!
//! Gebraucht wird der GreenMail-Container mit dem Benutzer `anhaenge`
//! (Passwort `geheim`). Der Test legt seinen Ordner selbst an und eine Mail
//! mit eindeutigen Wörtern hinein; der Testserver sammelt an, gesucht wird
//! nur nach den Wörtern dieses Laufs.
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
use mail_proto::{AuthMethod, AccountBackend, ServerAccess};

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
        .expect("Uhr")
        .as_nanos();
    // Nur im Text, nicht im Betreff — und eines mit Umlaut, das als Literal
    // mit CHARSET UTF-8 hinausgeht.
    let word = format!("Kellerfund{tag}");
    let umlaut_word = format!("Größenänderung{tag}");
    let folder = "Serversuche";

    // Eine alte Mail direkt beim Server ablegen, an der App vorbei: wie
    // Post von 2019, die der Abgleich nie holt.
    let server = mailbox();
    server.create_folder(folder).await.expect("Ordner anlegen");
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
        .expect("einlegen");

    let dir = tempfile::tempdir().expect("Verzeichnis");
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("Kern");
    let account = core.create_account(draft()).await.expect("anlegen");

    // Gegenprobe: lokal liegt nichts davon.
    let local = core
        .search(account.clone(), word.clone(), 50)
        .await
        .expect("lokal suchen");
    assert!(local.local_only);
    assert_eq!(local.hits.len(), 0, "lokal darf sie nicht liegen");

    // Beim Server: gefunden, im richtigen Ordner, mit Ausschnitt.
    let at_server = core
        .search_on_server(account.clone(), word.clone(), 50)
        .await
        .expect("beim Server suchen");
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
        "Körper geholt, Wort hervorgehoben: {:?}",
        hits.snippet
    );
    assert!(at_server.not_searched_folders.is_empty());

    // Danach liegt sie hier: Die lokale Suche findet sie ohne Netz.
    let after = core
        .search(account.clone(), word.clone(), 50)
        .await
        .expect("wieder lokal");
    assert_eq!(after.hits.len(), 1);

    // Mit Umlaut, so wie getippt.
    let umlaut = core
        .search_on_server(account.clone(), umlaut_word.clone(), 50)
        .await
        .expect("Umlaut beim Server");
    assert_eq!(umlaut.hits.len(), 1, "{umlaut_word} beim Server");
    assert_eq!(umlaut.hits[0].folder_id, format!("{account}/{folder}"));

    // Zweimal gesucht legt nichts doppelt an.
    let once_more = core
        .search_on_server(account.clone(), word.clone(), 50)
        .await
        .expect("noch einmal");
    assert_eq!(once_more.hits.len(), 1);
    assert_eq!(once_more.hits[0].row.count, 1);
}
