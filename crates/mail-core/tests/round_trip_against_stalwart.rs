//! Der vollständige Rundlauf gegen einen echten Mailserver.
//!
//! Konto anlegen → Nachricht ablegen → abgleichen → Gespräch öffnen →
//! antworten → die Antwort kommt an und die Kopie liegt in „Gesendet".
//!
//! Gegen GreenMail läuft dasselbe in `account_against_greenmail.rs`. Dieser Test
//! prüft, was ein Testserver nicht zeigen kann: ein echtes Zertifikat gegen
//! den Vertrauensspeicher des Systems, echte SPECIAL-USE-Merkmale (daran ist
//! die Rollenerkennung am 12.11.2026 aufgefallen), und eine
//! SMTP-Einlieferung über 465, die wirklich zustellt.
//!
//! Er braucht ein **eigenes Postfach** — niemals ein benutztes: Er
//! verschickt, verschiebt und setzt Flaggen.
//!
//! ```sh
//! RUSTYMAIL_TEST_HOST=mail.example.de \
//! RUSTYMAIL_TEST_USER=rustymail-test@example.de \
//! RUSTYMAIL_TEST_PASS=… \
//!   cargo test -p mail-core --test round_trip_against_stalwart -- --ignored --nocapture
//! ```
//!
//! Mit `RUSTYMAIL_TEST_PROTOKOLL=jmap` läuft derselbe Weg über JMAP —
//! Lesen, Senden (`EmailSubmission/set`) und die Kopie (`Email/import`).
//! Abgelegt wird die Ausgangsnachricht in beiden Fällen per IMAP.
//!
//! Zum Schluss ein Entwurf: speichern, zum Server, zweite Fassung ersetzt
//! die erste, senden, danach ist „Entwürfe" davon leer.
//!
//! Eigener Test, gleiche Umgebung: `die_serversuche_findet_was_hier_nie_lag`
//! — eine Nachricht, die nie abgeglichen wurde, findet nur die Suche auf dem
//! Server (IMAP `UID SEARCH` bzw. JMAP `Email/query`, je nach
//! `RUSTYMAIL_TEST_PROTOKOLL`). Danach ist sie wieder gelöscht.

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
    (
        std::env::var("RUSTYMAIL_TEST_HOST").expect("RUSTYMAIL_TEST_HOST setzen"),
        std::env::var("RUSTYMAIL_TEST_USER").expect("RUSTYMAIL_TEST_USER setzen"),
        std::env::var("RUSTYMAIL_TEST_PASS").expect("RUSTYMAIL_TEST_PASS setzen"),
    )
}

/// JMAP ist HTTPS. Mit dem IMAP-Port spräche der Test HTTP auf 993 und
/// scheiterte schon bei „Verbindung prüfen".
fn protocol_and_port() -> (MailProtocol, u16) {
    if std::env::var("RUSTYMAIL_TEST_PROTOKOLL").as_deref() == Ok("jmap") {
        (MailProtocol::Jmap, 443)
    } else {
        (MailProtocol::Imap, 993)
    }
}

/// Legt eine Nachricht per IMAP APPEND im Eingang ab.
///
/// Der Test versorgt sich selbst. Ein Test, der vorhandene Post voraussetzt,
/// ist beim zweiten Lauf rot — oder schlimmer: Er verbraucht sie.
async fn store_message(tag: &str) -> String {
    use mail_proto::AccountBackend;

    let (_, username, _) = env();
    let backend = imap_access();

    let subject = format!("Rundlauf {tag}");
    // Absender ist das Testpostfach SELBST. Sonst geht die Antwort an eine
    // fremde Adresse hinaus — der erste Lauf hat genau das getan, und eine
    // Testnachricht, die den Server verlässt, ist keine Testnachricht mehr.
    let raw_data = format!(
        "From: {username}\r\n\
         To: {username}\r\n\
         Subject: {subject}\r\n\
         Message-ID: <rundlauf-{tag}@beispiel.de>\r\n\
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
        .expect("APPEND gegen den echten Server");

    subject
}

/// IMAP-Zugang zum Testpostfach, am Kern vorbei: zum Ablegen und Aufräumen.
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

/// Ein Kern mit frischem Datenverzeichnis und dem Testkonto darin.
/// Das Verzeichnis muss so lange leben wie der Kern.
async fn core_with_account() -> (tempfile::TempDir, Arc<Core>, String) {
    let (host, username, secret) = env();
    let dir = tempfile::tempdir().expect("Verzeichnis");

    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        Arc::new(Deaf),
    )
    .expect("Kern");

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
                // Einlieferung über 465 mit direktem TLS. 587 lauscht auf
                // dieser Maschine nicht, und 25 bietet kein AUTH.
                smtp_host: Some(host),
                smtp_port: Some(465),
            },
            secret,
        })
        .await
        .expect("Konto anlegen");

    (dir, core, account)
}

#[tokio::test]
#[ignore = "braucht ein eigenes Postfach auf einem echten Server"]
async fn the_whole_way_from_the_message_to_the_reply() {
    let (_, username, _) = env();
    let (_dir, core, account) = core_with_account().await;

    // 0. Die Prüfung meldet sich an, ohne etwas zu verändern.
    let health = core
        .check_connection(account.clone())
        .await
        .expect("prüfen");
    assert_eq!(health, mail_core::Health::Good, "Verbindung prüfen");

    // 1. Die Ordner kommen MIT Rollen — das kann GreenMail nicht zeigen.
    let folder = core.folders(account.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.role == mail_core::FolderRole::Inbox)
        .expect("Eingang");
    let sent = folder
        .iter()
        .find(|o| o.role == mail_core::FolderRole::Sent)
        .expect("Gesendet — die Rolle kommt vom Server, nicht aus dem Namen");
    println!(
        "Ordner: {} · Gesendet heisst „{}\"",
        folder.len(),
        sent.label
    );

    core.sync(sent.id.clone())
        .await
        .expect("Gesendet abgleichen");
    let copies_before: u32 = core
        .threads(sent.id.clone(), None, 200)
        .await
        .expect("Liste")
        .rows
        .iter()
        .map(|row| row.count)
        .sum();

    // 2. Eigene Nachricht ablegen und holen.
    //
    // Die Kennung ist je Lauf eine andere. Mit einer festen bliebe die
    // Nachricht des vorigen Laufs liegen, und beim zweiten Mal stünden zwei
    // gleiche Message-Ids im selben Gespräch — der Test wäre rot, ohne dass
    // am Code etwas falsch wäre.
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Zeit")
        .as_secs()
        .to_string();
    let subject = store_message(&tag).await;
    core.sync(inbox.id.clone()).await.expect("Abgleich");

    let page = core
        .threads(inbox.id.clone(), None, 100)
        .await
        .expect("Liste");
    let listed_thread = page
        .rows
        .iter()
        .find(|row| row.subject == subject)
        .unwrap_or_else(|| panic!("„{subject}\" nicht im Eingang"));

    // 3. Öffnen — der Textkörper muss seine Absätze behalten.
    let messages = core
        .thread(inbox.id.clone(), listed_thread.thread_id.clone())
        .await
        .expect("Gespräch");
    assert_eq!(messages.len(), 1);
    let text = messages[0].body_text();
    assert!(text.contains("können Sie das bitte prüfen"), "Text fehlt: {text:?}");
    assert!(text.contains('\n'), "die Absätze sind verloren: {text:?}");

    // 4. Antworten — echte SMTP-Einlieferung, die wirklich zustellt.
    core.reply(
        inbox.id.clone(),
        listed_thread.thread_id.clone(),
        "Ist geprüft, danke.".to_owned(),
    )
    .await
    .expect("antworten");

    // 5. Die Antwort kommt zurück — an dieselbe Adresse — und hängt am
    //    Gespräch. Das beweist In-Reply-To und References.
    let mut arrived = false;
    for _ in 0..10 {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        core.sync(inbox.id.clone()).await.expect("Abgleich");
        let after = core
            .threads(inbox.id.clone(), None, 100)
            .await
            .expect("Liste");
        if after
            .rows
            .iter()
            .any(|row| row.thread_id == listed_thread.thread_id && row.count >= 2)
        {
            arrived = true;
            break;
        }
    }
    assert!(arrived, "die Antwort kam nicht am Gespräch an");

    // 6. Und die Kopie liegt in „Gesendet" — gefunden über die Rolle.
    core.sync(sent.id.clone())
        .await
        .expect("Gesendet abgleichen");
    let copies_after: u32 = core
        .threads(sent.id.clone(), None, 200)
        .await
        .expect("Liste")
        .rows
        .iter()
        .map(|row| row.count)
        .sum();
    assert_eq!(
        copies_after,
        copies_before + 1,
        "die Kopie fehlt in Gesendet"
    );

    // 7. Ein Entwurf: abgelegt, ersetzt statt verdoppelt, nach dem Senden weg.
    draft_round_trip(&core, &account, &username, &tag, &inbox.id).await;

    println!(
        "Rundlauf vollständig: ablegen, lesen, antworten, zurückbekommen, Kopie abgelegt, \
         Entwurf ersetzt und gesendet."
    );
}

/// Wie oft der Betreff beim Server in diesem Ordner liegt — aus dem
/// Abgleich, nicht aus der Entwurfsliste, die auch Lokales zeigt.
async fn at_server(core: &Core, folder_id: &str, subject: &str) -> Vec<String> {
    core.sync(folder_id.to_owned()).await.expect("Abgleich");
    core.threads(folder_id.to_owned(), None, 200)
        .await
        .expect("Liste")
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
        .expect("speichern");
    core.sync_drafts(account.to_owned())
        .await
        .expect("Fassung 1 zum Server");
    // Erst jetzt: Hatte der Server keinen Entwürfe-Ordner, gibt es ihn nun.
    let drafts = core
        .folders(account.to_owned())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|folder| folder.role == mail_core::FolderRole::Drafts)
        .expect("Entwürfe — vom Server gemeldet oder eben angelegt")
        .id;
    println!("Entwürfe: {drafts}");
    assert_eq!(
        at_server(core, &drafts, &subject).await.len(),
        1,
        "Fassung 1"
    );

    core.save_draft(id.clone(), 2, content("Fassung 2"))
        .await
        .expect("speichern");
    core.sync_drafts(account.to_owned())
        .await
        .expect("Fassung 2 zum Server");
    let present = at_server(core, &drafts, &subject).await;
    assert_eq!(
        present.len(),
        1,
        "Fassung 2 ersetzt Fassung 1, statt dazuzukommen"
    );
    let revision = core
        .thread(drafts.clone(), present[0].clone())
        .await
        .expect("Entwurf beim Server");
    assert_eq!(revision.len(), 1, "genau eine Fassung");
    assert!(
        revision[0].body_text().contains("Fassung 2"),
        "beim Server liegt die alte Fassung"
    );

    core.send_draft(id).await.expect("senden");
    core.sync_drafts(account.to_owned())
        .await
        .expect("aufräumen");
    assert!(
        at_server(core, &drafts, &subject).await.is_empty(),
        "nach dem Senden liegt der Entwurf noch in Entwürfe"
    );

    let mut arrived = false;
    for _ in 0..10 {
        if !at_server(core, inbox, &subject).await.is_empty() {
            arrived = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    assert!(arrived, "der gesendete Entwurf kam nicht an");
}

/// Eine Nachricht, die dieser Kern nie abgeglichen hat, findet nur die Suche
/// auf dem Server — danach auch die lokale. Über IMAP oder JMAP, je nach
/// `RUSTYMAIL_TEST_PROTOKOLL`; abgelegt und aufgeräumt wird per IMAP.
#[tokio::test]
#[ignore = "braucht ein eigenes Postfach auf einem echten Server"]
async fn server_search_finds_what_was_never_here() {
    use mail_proto::AccountBackend;

    let (_, username, _) = env();
    let (_dir, core, account) = core_with_account().await;

    // Ein Wort nur aus Buchstaben, je Lauf ein anderes: Ziffern im Wort
    // zerlegt mancher Volltextindex, und ein festes Wort fände den Rest
    // eines abgebrochenen Laufs.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Zeit")
        .as_nanos();
    let word: String =
        std::iter::once("Kellerfund".to_owned())
            .chain(nanos.to_string().chars().map(|digit| {
                char::from(b'a' + digit.to_digit(10).expect("Ziffer") as u8).to_string()
            }))
            .collect();
    let message_id = format!("serversuche-{nanos}@beispiel.de");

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
        .expect("APPEND gegen den echten Server");

    // Gegenprobe: Abgeglichen ist nichts, also findet die lokale Suche nichts.
    let local = core
        .search(account.clone(), word.clone(), 20)
        .await
        .expect("lokale Suche");
    assert!(local.hits.is_empty(), "lokal darf sie noch nicht liegen");
    assert!(local.local_only);

    // Der Volltextindex des Servers kann der Ablage hinterherlaufen.
    let mut at_server = None;
    for _ in 0..10 {
        let result = core
            .search_on_server(account.clone(), word.clone(), 20)
            .await
            .expect("Suche auf dem Server");
        if !result.hits.is_empty() {
            at_server = Some(result);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }

    // Erst aufräumen, dann urteilen: Ein roter Lauf soll nichts liegen lassen.
    let locations = imap
        .find_by_message_id("INBOX", &message_id)
        .await
        .expect("wiederfinden")
        .locations();
    for location in &locations {
        imap.delete_permanently("INBOX", location)
            .await
            .expect("aufräumen");
    }

    let at_server = at_server.expect("die Suche auf dem Server fand die Nachricht nicht");
    assert!(!at_server.local_only);
    assert!(
        at_server
            .hits
            .iter()
            .any(|hits| hits.row.subject == "Alte Unterlagen"),
        "Treffer ohne den erwarteten Betreff: {:?}",
        at_server
            .hits
            .iter()
            .map(|t| &t.row.subject)
            .collect::<Vec<_>>()
    );
    let after = core
        .search(account.clone(), word.clone(), 20)
        .await
        .expect("lokale Suche danach");
    assert!(!after.hits.is_empty(), "danach liegt sie auch lokal");
    println!(
        "Serversuche: {} Treffer, nicht durchsucht: {:?}, {} Fassung(en) aufgeräumt.",
        at_server.hits.len(),
        at_server.not_searched_folders,
        locations.len()
    );
}
