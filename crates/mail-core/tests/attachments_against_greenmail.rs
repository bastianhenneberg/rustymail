//! Eigene Dateien anhängen, gegen einen echten Server: senden → abgleichen
//! → der Anhang liegt byte-gleich im Eingang UND in „Gesendet".
//!
//! Gebraucht wird der GreenMail-Container mit dem Benutzer `anhaenge`
//! (Passwort `geheim`) und dessen Ordner „Gesendet". GreenMail legt nur
//! INBOX an; „Gesendet" einmal per IMAP-CREATE anlegen. Ein eigener
//! Benutzer, damit dieser Test nicht mit `account_against_greenmail` um
//! denselben Bestand konkurriert.
//!
//! ```sh
//! cargo test -p mail-core --test attachments_against_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    ComposeKind, ConnectionSettings, Core, CoreConfig, DraftFile, Event, EventListener, Keyring,
    MailProtocol, NewAccount, OutgoingMail, Result, TlsMode,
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

/// Merkt sich Störungen. Eine fehlgeschlagene Kopie in „Gesendet" meldet
/// der Kern nicht als Fehler von `senden` (die Mail ist ja unterwegs),
/// sondern als Störung — die soll der Test sehen.
#[derive(Default)]
struct Listener {
    failures: Mutex<Vec<String>>,
}

impl EventListener for Listener {
    fn on_event(&self, event: Event) {
        if let Event::Failure { text } = event {
            self.failures.lock().unwrap().push(text);
        }
    }
}

fn draft() -> NewAccount {
    NewAccount {
        sender_name: Some("Anhangtest".into()),
        label: "Anhänge".into(),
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

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn own_files_arrive_and_are_in_sent() {
    let dir = tempfile::tempdir().expect("Verzeichnis");
    let listener = Arc::new(Listener::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        listener.clone(),
    )
    .expect("Kern");
    let id = core.create_account(draft()).await.expect("anlegen");

    let folder = core.folders(id.clone()).await.expect("Ordner");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id
        .clone();
    let sent = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
        .expect("Ordner „Gesendet“ fehlt — einmal per IMAP-CREATE anlegen")
        .id
        .clone();

    // Ein eindeutiger Betreff je Lauf: Der Testserver sammelt an.
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    let subject = format!("Anhangtest {tag}");

    // Binär, mit jedem Bytewert und Zeilenenden, die eine falsche Kodierung
    // verbiegen würde; dazu eine Textdatei mit Umlauten im Namen.
    let binary: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let text = "Zeile 1\r\nZeile 2 mit ä\n.\nEnde".as_bytes().to_vec();
    core.send(OutgoingMail {
        account_id: id.clone(),
        kind: ComposeKind::New,
        reference_local_id: None,
        to: "anhaenge@localhost".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: subject.clone(),
        text: "Anbei zwei Dateien.".into(),
        files: vec![
            DraftFile {
                file_name: "messwerte.bin".into(),
                media_type: None,
                content: binary.clone(),
            },
            DraftFile {
                file_name: "Übersicht März.txt".into(),
                media_type: None,
                content: text.clone(),
            },
        ],
    })
    .await
    .expect("senden");

    let failures = listener.failures.lock().unwrap().clone();
    assert!(failures.is_empty(), "Störungen beim Senden: {failures:?}");

    for (folder_id, position) in [(&inbox, "Eingang"), (&sent, "Gesendet")] {
        // GreenMail stellt zu, sobald SMTP fertig ist — aber nicht
        // zwingend, bevor die Antwort beim Client ist. Ein paar Versuche.
        let mut found = None;
        for _ in 0..20 {
            core.sync(folder_id.clone()).await.expect("Abgleich");
            let page = core
                .threads(folder_id.clone(), None, 200)
                .await
                .expect("Liste");
            found = page.rows.into_iter().find(|z| z.subject == subject);
            if found.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let row = found.unwrap_or_else(|| panic!("Mail fehlt in {position}"));

        let messages = core
            .thread(folder_id.clone(), row.thread_id.clone())
            .await
            .expect("Gespräch");
        let attachments: Vec<_> = messages[0]
            .attachments
            .iter()
            .filter(|a| !a.inline)
            .collect();
        let names: Vec<&str> = attachments.iter().map(|a| a.file_name.as_str()).collect();
        assert_eq!(names, ["messwerte.bin", "Übersicht März.txt"], "{position}");

        let first = core
            .attachment(attachments[0].id.clone())
            .await
            .expect("Anhang 1");
        assert_eq!(first.media_type, "application/octet-stream", "{position}");
        assert!(
            first.content == binary,
            "{position}: Binärdatei nicht byte-gleich"
        );

        let second = core
            .attachment(attachments[1].id.clone())
            .await
            .expect("Anhang 2");
        assert!(
            second.media_type.starts_with("text/plain"),
            "{position}: {}",
            second.media_type
        );
        assert_eq!(
            second.content, text,
            "{position}: Textdatei nicht byte-gleich"
        );
        println!(
            "{position}: beide Anhänge byte-gleich ({} + {} Bytes)",
            first.content.len(),
            second.content.len()
        );
    }
}
