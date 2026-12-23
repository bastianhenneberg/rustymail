//! Die Büroklammer in der Liste (#11665), gegen einen echten IMAP-Server.
//! Benutzer `anhang` (Passwort `geheim`); jeder Test legt sich einen eigenen
//! Ordner an. Der Port steht in `RUSTYMAIL_GREENMAIL_PORT`, sonst 3993.
//!
//! ```sh
//! cargo test -p mail-core --test attachment_check_against_greenmail -- --ignored --nocapture
//! ```

mod support;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ConnectionSettings, Core, CoreConfig, ListFilter, MailProtocol, NewAccount, TlsMode,
};
use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Flag};
use support::{PocketKeyring, Recorder, counting_stream, measure};

const USERNAME: &str = "anhang";

fn port() -> u16 {
    std::env::var("RUSTYMAIL_GREENMAIL_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3993)
}

fn device() -> ImapBackend {
    ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".into(),
        port: port(),
        username: USERNAME.into(),
        secret: "geheim".into(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

struct Setup {
    core: Arc<Core>,
    folder: String,
    dir: tempfile::TempDir,
}

impl Setup {
    async fn new(path: &str) -> Self {
        Self::via(port(), path).await
    }

    async fn via(port: u16, path: &str) -> Self {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            Arc::new(Recorder::default()),
        )
        .expect("Kern");
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Anhang".into(),
                address: format!("{USERNAME}@localhost"),
                protocol: MailProtocol::Imap,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port,
                    username: USERNAME.into(),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: None,
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: "geheim".into(),
            })
            .await
            .expect("anlegen");
        Self {
            core,
            folder: format!("{account}/{path}"),
            dir,
        }
    }

    async fn sync(&self) {
        let done = self.core.sync(self.folder.clone()).await;
        done.expect("Abgleich");
    }

    /// Betreff und Büroklammer, neueste zuerst.
    async fn list(&self, filter: ListFilter) -> Vec<(String, bool)> {
        let mut rows = Vec::new();
        let mut marker = None;
        loop {
            let page = self
                .core
                .thread_list(self.folder.clone(), filter, marker, 3, None)
                .await
                .expect("Liste");
            rows.extend(
                page.rows
                    .into_iter()
                    .map(|row| (row.subject, row.has_attachment)),
            );
            marker = page.next_cursor;
            if marker.is_none() {
                return rows;
            }
        }
    }

    fn sql(&self, command: &str) -> usize {
        mail_store::Store::open(&self.dir.path().join("postfach.sqlite3"))
            .expect("Datenbank")
            .connection()
            .execute(command, [])
            .expect(command)
    }
}

const TEXT: &str = "Content-Type: text/plain; charset=utf-8\r\n\r\nHallo\r\n";
const HTML: &str =
    "Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <img src=\"cid:logo@x\"></p>\r\n";
const LOGO: &str = "Content-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo@x>\r\n\
     Content-Disposition: inline; filename=\"logo.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\n\
     iVBORw0K\r\n";

fn multipart(kind: &str, parts: &[&str]) -> String {
    let parts: String = parts
        .iter()
        .map(|part| format!("--{kind}\r\n{part}\r\n"))
        .collect();
    format!("Content-Type: multipart/{kind}; boundary=\"{kind}\"\r\n\r\n{parts}--{kind}--\r\n")
}

fn file(main_type: &str, name: &str, extra: &str) -> String {
    format!(
        "Content-Type: {main_type}; name=\"{name}\"\r\n{extra}Content-Disposition: attachment; \
         filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\nVGVzdA==\r\n"
    )
}

/// Name, Inhalt, und ob er eine Büroklammer trägt.
fn cases() -> Vec<(&'static str, String, bool)> {
    let pdf = file("application/pdf", "Rechnung.pdf", "");
    let gmail = file("application/pdf", "Gmail.pdf", "Content-ID: <f_m1x>\r\n");
    let p7s = file("application/pkcs7-signature", "smime.p7s", "");
    let with_logo = multipart("related", &[&multipart("alternative", &[TEXT, HTML]), LOGO]);
    let inner = format!(
        "Content-Type: message/rfc822\r\n\r\nSubject: innen\r\nMIME-Version: 1.0\r\n{with_logo}"
    );
    vec![
        ("nur Text", TEXT.to_owned(), false),
        ("PDF", multipart("mixed", &[TEXT, &pdf]), true),
        ("Logo", with_logo.clone(), false),
        (
            "Logo und PDF",
            multipart("mixed", &[&with_logo, &pdf]),
            true,
        ),
        ("Weiterleitung", multipart("mixed", &[TEXT, &inner]), true),
        ("SMIME", multipart("signed", &[TEXT, &p7s]), false),
        ("Gmail", multipart("mixed", &[TEXT, &gmail]), true),
    ]
}

async fn folder_with(purpose: &str, mails: &[(String, String)]) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let path = format!("{purpose}{}", now.as_nanos());
    let device = device();
    device.create_folder(&path).await.expect("Ordner");
    for (n, (subject, content)) in mails.iter().enumerate() {
        let at = 1_700_000_000 + n as i64 * 3_600;
        let raw = format!(
            "From: Eva <eva@beispiel.de>\r\nTo: {USERNAME}@localhost\r\nSubject: {subject}\r\n\
             Message-ID: <{path}-{n}@beispiel.de>\r\nDate: {}\r\nMIME-Version: 1.0\r\n{content}",
            mail_parser::DateTime::from_timestamp(at).to_rfc822()
        );
        device
            .append(&path, raw.as_bytes(), at * 1_000, &[Flag::Seen])
            .await
            .expect("einlegen");
    }
    path
}

async fn with_cases(purpose: &str) -> (Setup, Vec<(String, bool)>) {
    let mails: Vec<_> = cases()
        .into_iter()
        .map(|(name, content, _)| (name.to_owned(), content))
        .collect();
    let setup = Setup::new(&folder_with(purpose, &mails).await).await;
    let expected = cases()
        .into_iter()
        .rev()
        .map(|(name, _, has_attachment)| (name.to_owned(), has_attachment))
        .collect();
    (setup, expected)
}

/// Gleich nach dem Abgleich, ohne eine Mail zu öffnen — und nach dem Laden
/// aller Körper unverändert: Server und Mail sagen dasselbe.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn the_paperclip_shows_after_sync_and_stays_on_open() {
    let (setup, expected) = with_cases("Faelle").await;
    setup.sync().await;
    assert_eq!(setup.list(ListFilter::All).await, expected);
    let with_attachment: Vec<_> = expected.iter().filter(|(_, has)| *has).cloned().collect();
    assert_eq!(
        setup.list(ListFilter::WithAttachment).await,
        with_attachment
    );

    let loaded = setup.core.preload(setup.folder.clone(), 50).await;
    assert_eq!(loaded.expect("Körper"), expected.len() as u32);
    assert_eq!(setup.list(ListFilter::All).await, expected);
}

/// Was der Server über den Aufbau sagt, gilt nur, bis die Mail selbst da ist.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn the_loaded_body_corrects_both_ways() {
    let (setup, expected) = with_cases("Beide").await;
    setup.sync().await;
    setup.sql("UPDATE nachrichten SET hat_anhang = 1 - hat_anhang");
    let reversed: Vec<_> = expected
        .iter()
        .map(|(name, has)| (name.clone(), !has))
        .collect();
    // Ein weiterer Abgleich fragt nicht noch einmal.
    setup.sync().await;
    assert_eq!(setup.list(ListFilter::All).await, reversed);
    setup
        .core
        .preload(setup.folder.clone(), 50)
        .await
        .expect("Körper");
    assert_eq!(setup.list(ListFilter::All).await, expected);
}

/// 450 Mails, jede dritte mit PDF: Das Gerät kennt 400 davon aus der Zeit vor
/// dieser Fassung. Ein Abgleich trägt alle nach, auch die nachgeholten.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn existing_mail_is_filled_in_once() {
    let pdf = multipart("mixed", &[TEXT, &file("application/pdf", "a.pdf", "")]);
    let mails: Vec<_> = (0..450)
        .map(|n| {
            let content = if n % 3 == 0 {
                pdf.clone()
            } else {
                TEXT.to_owned()
            };
            (format!("Mail {n}"), content)
        })
        .collect();
    let setup = Setup::new(&folder_with("Bestand", &mails).await).await;
    setup.sync().await;
    let backfill = || async {
        let batch = setup.core.backfill_older(setup.folder.clone()).await;
        batch.expect("Nachholen").new_ones
    };
    assert_eq!(backfill().await, 200);
    let expected = |since: usize| -> Vec<(String, bool)> {
        (since..450)
            .rev()
            .filter(|n| n % 3 == 0)
            .map(|n| (format!("Mail {n}"), true))
            .collect()
    };
    assert_eq!(setup.list(ListFilter::WithAttachment).await, expected(50));

    // So sieht es auf einem Gerät nach der Wanderung aus.
    setup.sql("UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0");
    assert!(setup.list(ListFilter::WithAttachment).await.is_empty());
    setup.sync().await;
    assert_eq!(setup.list(ListFilter::WithAttachment).await, expected(50));

    assert_eq!(backfill().await, 50);
    assert_eq!(setup.list(ListFilter::WithAttachment).await, expected(0));
    assert_eq!(
        setup.sql("UPDATE nachrichten SET anhang_bekannt = 1 WHERE anhang_bekannt = 0"),
        0
    );
}

/// Was es kostet, den Bestand eines Ordners nachzutragen. Der Ordner steht in
/// `RUSTYMAIL_MESSORDNER` und ist vorher zu füllen.
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn measure_fill_in() {
    let Ok(path) = std::env::var("RUSTYMAIL_MESSORDNER") else {
        println!("RUSTYMAIL_MESSORDNER fehlt");
        return;
    };
    let (stream, bytes) = counting_stream(port()).await;
    let setup = Setup::via(stream, &path).await;
    setup.sync().await;
    while setup
        .core
        .backfill_older(setup.folder.clone())
        .await
        .expect("Nachholen")
        .more_at_server
    {}
    for _ in 0..5 {
        measure("ruhiger Abgleich", &bytes, setup.sync()).await;
        let pending = setup.sql("UPDATE nachrichten SET hat_anhang = 0, anhang_bekannt = 0");
        measure(&format!("{pending} nachtragen"), &bytes, setup.sync()).await;
    }
    println!(
        "{} mit Anhang",
        setup.list(ListFilter::WithAttachment).await.len()
    );
}
