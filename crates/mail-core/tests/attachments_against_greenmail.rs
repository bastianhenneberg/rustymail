//! Attaching own files, against a real server: send → sync → the
//! attachment is byte-identical in the inbox AND in "Gesendet".
//!
//! Needs the GreenMail container with the user `anhaenge` (password
//! `geheim`) and its folder "Gesendet". GreenMail only creates INBOX;
//! create "Gesendet" once via IMAP CREATE. A user of its own, so that this
//! test does not compete with `account_against_greenmail` for the same
//! contents.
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

/// Records failures. A failed copy to "Gesendet" is not reported by the
/// core as an error of `send` (the mail is on its way, after all), but as
/// a failure — and the test should see it.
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
    let dir = tempfile::tempdir().expect("directory");
    let listener = Arc::new(Listener::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        listener.clone(),
    )
    .expect("core");
    let id = core.create_account(draft()).await.expect("create");

    let folder = core.folders(id.clone()).await.expect("folders");
    let inbox = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
        .expect("INBOX")
        .id
        .clone();
    let sent = folder
        .iter()
        .find(|o| o.path.eq_ignore_ascii_case("Gesendet"))
        .expect("folder \"Gesendet\" is missing — create it once via IMAP CREATE")
        .id
        .clone();

    // A unique subject per run: the test server accumulates.
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let subject = format!("Anhangtest {tag}");

    // Binary, with every byte value and line endings that a wrong encoding
    // would bend; plus a text file with umlauts in its name.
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
    .expect("send");

    let failures = listener.failures.lock().unwrap().clone();
    assert!(failures.is_empty(), "failures while sending: {failures:?}");

    for (folder_id, position) in [(&inbox, "Eingang"), (&sent, "Gesendet")] {
        // GreenMail delivers as soon as SMTP is done — but not necessarily
        // before the response has reached the client. A few attempts.
        let mut found = None;
        for _ in 0..20 {
            core.sync(folder_id.clone()).await.expect("sync");
            let page = core
                .threads(folder_id.clone(), None, 200)
                .await
                .expect("list");
            found = page.rows.into_iter().find(|z| z.subject == subject);
            if found.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let row = found.unwrap_or_else(|| panic!("mail missing in {position}"));

        let messages = core
            .thread(folder_id.clone(), row.thread_id.clone())
            .await
            .expect("thread");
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
            .expect("attachment 1");
        assert_eq!(first.media_type, "application/octet-stream", "{position}");
        assert!(
            first.content == binary,
            "{position}: binary file not byte-identical"
        );

        let second = core
            .attachment(attachments[1].id.clone())
            .await
            .expect("attachment 2");
        assert!(
            second.media_type.starts_with("text/plain"),
            "{position}: {}",
            second.media_type
        );
        assert_eq!(
            second.content, text,
            "{position}: text file not byte-identical"
        );
        println!(
            "{position}: beide Anhänge byte-gleich ({} + {} Bytes)",
            first.content.len(),
            second.content.len()
        );
    }
}
