//! Syncing "Gesendet" in the background without it costing anything (#11547).
//!
//! Against GreenMail with its own user: GreenMail creates it itself on the
//! first SMTP delivery, the password is the address. That way the test
//! touches neither `test` nor `abgleich` and needs no change to the container.
//!
//! ```sh
//! cargo test -p mail-core --test sent_against_greenmail -- --ignored --nocapture --test-threads=1
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mail_core::{
    ConnectionSettings, Core, CoreConfig, Event, EventListener, Keyring, MailProtocol, NewAccount,
    Result, TlsMode,
};
use mail_proto::AccountBackend;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const ADDRESS: &str = "fadenprobe@localhost";
/// This many are in "Gesendet": more than the 200 a full sync fetches — so a
/// full run can be recognised by its 200 headers.
const SENT: usize = 300;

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

/// Records per folder how many headers the last sync fetched over the
/// network, and when which sync finished.
#[derive(Default)]
struct Transcript_ {
    new_ones: Mutex<HashMap<String, u32>>,
    done: Mutex<Vec<(String, Instant)>>,
}

impl EventListener for Transcript_ {
    fn on_event(&self, event: Event) {
        if let Event::SyncFinished {
            folder_id,
            new_ones,
            ..
        } = event
        {
            self.new_ones
                .lock()
                .unwrap()
                .insert(folder_id.clone(), new_ones);
            self.done.lock().unwrap().push((folder_id, Instant::now()));
        }
    }
}

fn other_device() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::new_unverified(mail_proto::ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        username: ADDRESS.to_owned(),
        secret: ADDRESS.to_owned(),
        tls_mode: mail_proto::TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: None,
    })
}

/// A mail via SMTP (3025, plain text). The first time, GreenMail creates the
/// user with it.
async fn submit(subject: &str) {
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", 3025))
        .await
        .expect("SMTP reachable");
    let (read, mut compose) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut row = String::new();
    async fn response(read: &mut BufReader<tokio::net::tcp::OwnedReadHalf>, row: &mut String) {
        loop {
            row.clear();
            read.read_line(row).await.expect("SMTP response");
            assert!(row.starts_with('2') || row.starts_with('3'), "SMTP: {row}");
            if row.as_bytes().get(3) != Some(&b'-') {
                return;
            }
        }
    }
    response(&mut read, &mut row).await;
    for command in [
        "HELO test\r\n".to_owned(),
        "MAIL FROM:<absender@beispiel.example>\r\n".to_owned(),
        format!("RCPT TO:<{ADDRESS}>\r\n"),
        "DATA\r\n".to_owned(),
        format!(
            "From: absender@beispiel.example\r\nTo: {ADDRESS}\r\nSubject: {subject}\r\n\
             Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n\r\nGehört dem Gesendet-Test.\r\n.\r\n"
        ),
        "QUIT\r\n".to_owned(),
    ] {
        compose.write_all(command.as_bytes()).await.expect("SMTP");
        response(&mut read, &mut row).await;
    }
}

fn sent_messages(number: usize) -> String {
    format!(
        "From: {ADDRESS}\r\nTo: kunde@beispiel.example\r\nSubject: Antwort {number}\r\n\
         Message-ID: <gesendet-{number}@fadenprobe>\r\n\
         Date: Tue, 15 Dec 2026 10:00:00 +0000\r\n\r\nEigene Antwort {number}.\r\n"
    )
}

/// Inbox with at least 50, "Gesendet" with exactly `SENT` messages — on the
/// second run there is nothing left to do.
async fn fill_mailbox() -> mail_proto::imap::ImapBackend {
    if other_device().folders().await.is_err() {
        submit("Benutzer anlegen").await;
    }
    let device = other_device();
    let in_inbox = device
        .headers("INBOX", None, u32::MAX)
        .await
        .expect("read inbox")
        .headers
        .len();
    for number in in_inbox..50 {
        submit(&format!("Eingang {number}")).await;
    }
    device.ensure_folder("Sent").await.expect("Sent");
    let in_sent = device
        .headers("Sent", None, u32::MAX)
        .await
        .expect("read Sent")
        .headers
        .len();
    for number in in_sent..SENT {
        device
            .append(
                "Sent",
                sent_messages(number).as_bytes(),
                1_765_792_800_000,
                &[mail_proto::Flag::Seen],
            )
            .await
            .expect("fill Sent");
    }
    device
}

struct Setup {
    core: Arc<Core>,
    protocol: Arc<Transcript_>,
    account: String,
    inbox: String,
    sent: String,
    _dir: tempfile::TempDir,
}

/// A fresh core with its own data directory: every sync in it is a first
/// one.
async fn set_up() -> Setup {
    set_up_via(3993).await
}

/// Like `set_up`, but the core talks via `port` — the listener.
async fn set_up_via(port: u16) -> Setup {
    let dir = tempfile::tempdir().expect("directory");
    let protocol = Arc::new(Transcript_::default());
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(PocketKeyring::default()),
        protocol.clone(),
    )
    .expect("core");
    let account = core
        .create_account(NewAccount {
            sender_name: None,
            label: "Fadenprobe".into(),
            address: ADDRESS.into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "localhost".into(),
                port,
                username: ADDRESS.into(),
                tls_mode: TlsMode::Tls,
                auth_method: mail_core::AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: None,
                smtp_port: None,
            },
            secret: ADDRESS.into(),
        })
        .await
        .expect("create");
    // Like the desktop: first the folder list. In doing so the core
    // remembers which folder is "Gesendet".
    let folder = core.folders(account.clone()).await.expect("folders");
    let id = |path: &str| {
        folder
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case(path))
            .unwrap_or_else(|| panic!("{path} missing"))
            .id
            .clone()
    };
    Setup {
        inbox: id("INBOX"),
        sent: id("Sent"),
        core,
        protocol,
        account,
        _dir: dir,
    }
}

fn new_ones(setup: &Setup, folder_id: &str) -> u32 {
    *setup
        .protocol
        .new_ones
        .lock()
        .unwrap()
        .get(folder_id)
        .expect("no SyncFinished")
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values[values.len() / 2]
}

/// Only the first sync fetches headers; after that, what goes over the
/// network is what is new — nothing, or the one new own reply.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn sent_fetches_only_changes_after_the_first_time() {
    let device = fill_mailbox().await;
    let setup = set_up().await;

    let start = Instant::now();
    assert!(
        setup
            .core
            .sync_sent(setup.account.clone())
            .await
            .expect("first sync"),
        "Sent not recognised"
    );
    let first_ms = start.elapsed().as_secs_f64() * 1000.0;
    let first = new_ones(&setup, &setup.sent);
    assert_eq!(first, 200, "the first sync is the full one");

    let mut durations = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        setup
            .core
            .sync_sent(setup.account.clone())
            .await
            .expect("sync");
        durations.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(
            new_ones(&setup, &setup.sent),
            0,
            "without a change no header goes over the network"
        );
    }

    // A new own reply, sent from another device.
    let number = SENT + random_number();
    device
        .append(
            "Sent",
            sent_messages(number).as_bytes(),
            1_765_792_800_000,
            &[mail_proto::Flag::Seen],
        )
        .await
        .expect("new reply");
    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("sync after new reply");
    assert_eq!(new_ones(&setup, &setup.sent), 1, "exactly the new one");
    // Clean up again so that the next run starts with `SENT`.
    let locations = device
        .find_by_message_id("Sent", &format!("gesendet-{number}@fadenprobe"))
        .await
        .expect("find")
        .locations();
    for location in locations {
        device
            .delete_permanently("Sent", &location)
            .await
            .expect("clean up");
    }

    println!(
        "MESSUNG Gesendet: erster Abgleich {first_ms:.0} ms, {first} Kopfzeilen; \
         ohne Änderung Median {:.1} ms, 0 Kopfzeilen; nach einer neuen Antwort 1 Kopfzeile",
        median(durations)
    );
}

/// Who got the mail is in the list after the sync — with names, and without
/// a single raw message being fetched (#11648).
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn sent_names_the_recipient_right_after_sync() {
    let device = fill_mailbox().await;
    let number = SENT + random_number();
    let subject = format!("Empfängerprobe {number}");
    let mail = format!(
        "From: {ADDRESS}\r\nTo: =?utf-8?q?=C3=96zlem_=C3=9Cnal?= <oezlem@beispiel.example>,\r\n \
         \"Muster, Max\" <max@beispiel.example>\r\nCc: kopie@beispiel.example\r\n\
         Subject: =?utf-8?q?Empf=C3=A4ngerprobe_{number}?=\r\n\
         Message-ID: <gesendet-{number}@fadenprobe>\r\n\
         Date: Wed, 16 Dec 2026 10:00:00 +0000\r\n\r\nText.\r\n"
    );
    device
        .append(
            "Sent",
            mail.as_bytes(),
            1_765_879_200_000,
            &[mail_proto::Flag::Seen],
        )
        .await
        .expect("save");
    let setup = set_up().await;
    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("sync");
    let rows = setup
        .core
        .threads(setup.sent.clone(), None, 200)
        .await
        .expect("list")
        .rows;
    // Clean up first, then judge: the next run starts with `SENT`.
    for location in device
        .find_by_message_id("Sent", &format!("gesendet-{number}@fadenprobe"))
        .await
        .expect("find")
        .locations()
    {
        device
            .delete_permanently("Sent", &location)
            .await
            .expect("clean up");
    }

    let probe = rows
        .iter()
        .find(|row| row.subject == subject)
        .expect("the probe is missing");
    assert_eq!(probe.participants, ["An: Özlem Ünal, Max M."]);
    assert_eq!(probe.sender_avatar.as_ref().expect("image").initials, "ÖÜ");
    for row in rows.iter().filter(|row| row.subject.starts_with("Antwort")) {
        assert_eq!(row.participants, ["An: kunde@beispiel.example"]);
    }
}

/// The inbox does not arrive later because "Gesendet" is synced too.
///
/// Both share one IMAP connection. Counter-check (order of the two `spawn`
/// swapped): if "Gesendet" goes first, the first inbox sync takes about
/// twice as long, and this test fails. That is why the desktop holds
/// "Gesendet" back until the inbox is done; here is the harder case: both
/// almost at once, the inbox first.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn the_inbox_does_not_wait_for_sent() {
    fill_mailbox().await;

    let mut alone = Vec::new();
    let mut with_sent = Vec::new();
    let mut inbox_first = 0;
    for _ in 0..5 {
        let setup = set_up().await;
        let start = Instant::now();
        setup.core.sync(setup.inbox.clone()).await.expect("inbox");
        alone.push(start.elapsed().as_secs_f64() * 1000.0);

        let setup = set_up().await;
        let start = Instant::now();
        let core = setup.core.clone();
        let inbox = setup.inbox.clone();
        let inbox_job = tokio::spawn(async move { core.sync(inbox).await });
        let core = setup.core.clone();
        let account = setup.account.clone();
        let sent_task = tokio::spawn(async move { core.sync_sent(account).await });
        inbox_job.await.expect("job").expect("inbox");
        with_sent.push(start.elapsed().as_secs_f64() * 1000.0);
        sent_task.await.expect("job").expect("Sent");

        let done = setup.protocol.done.lock().unwrap().clone();
        let position = |folder: &str| done.iter().position(|(id, _)| id == folder);
        if position(&setup.inbox) < position(&setup.sent) {
            inbox_first += 1;
        }
    }

    let alone_ms = median(alone.clone());
    let with_ms = median(with_sent.clone());
    println!(
        "MESSUNG erster Eingangs-Abgleich (5 Läufe, je frischer Kern): allein Median {alone_ms:.0} ms {alone:.0?}; \
         gleichzeitig mit Gesendet Median {with_ms:.0} ms {with_sent:.0?}; Eingang zuerst fertig: {inbox_first}/5"
    );
    assert_eq!(inbox_first, 5, "the inbox must be done before \"Gesendet\"");
    // Generous, because the machine is under load: a sync of "Gesendet"
    // BEFORE the inbox (200 headers) would cost it many times over, not a
    // few percent.
    assert!(
        with_ms <= alone_ms * 1.5 + 50.0,
        "inbox with Sent {with_ms:.0} ms against alone {alone_ms:.0} ms"
    );
}

/// A number that no other run is using right now.
fn random_number() -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.subsec_nanos() as usize % 100_000)
        .unwrap_or(0)
        + 1
}

// ---------------------------------------------------------------------
// Recording at protocol level
// ---------------------------------------------------------------------

/// What went over the wire since the last `clear`.
#[derive(Default, Clone)]
struct Count {
    /// The core's commands, login made unrecognisable.
    commands: Vec<String>,
    /// Bytes from the core to the server and back (plain text, without TLS
    /// framing).
    sent_bytes: usize,
    back: usize,
    /// Untagged `* n FETCH` responses: one message each whose data (headers
    /// or only flags) was transferred.
    fetch_responses: usize,
    /// Of those, the ones with headers (`BODY[HEADER…]`), i.e. expensive.
    with_headers: usize,
}

type Recording = Arc<Mutex<Count>>;

/// Sits between the core and GreenMail and sees the plain text: towards the
/// core TLS with the test certificate from mail-proto (with `test-support`
/// the core does not verify), towards GreenMail TLS without verification.
async fn listener(recording: Recording) -> u16 {
    use std::sync::Arc as A;
    mail_proto::tls::ensure_crypto_provider();
    let certificate = include_bytes!("../../mail-proto/tests/zertifikat/zertifikat.der").to_vec();
    let key = include_bytes!("../../mail-proto/tests/zertifikat/schluessel.der").to_vec();
    let server = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()),
        )
        .expect("test certificate");
    let accept = tokio_rustls::TlsAcceptor::from(A::new(server));
    let join = tokio_rustls::TlsConnector::from(
        mail_proto::tls::config(mail_proto::tls::Trust::Unverified).expect("TLS"),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((inner, _)) = listener.accept().await {
            let accept = accept.clone();
            let join = join.clone();
            let recording = recording.clone();
            tokio::spawn(async move {
                let Ok(inner) = accept.accept(inner).await else {
                    return;
                };
                let outer = tokio::net::TcpStream::connect(("127.0.0.1", 3993))
                    .await
                    .expect("GreenMail");
                let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
                let outer = join.connect(name, outer).await.expect("TLS to GreenMail");
                let (mut inner_read, mut inner_write) = tokio::io::split(inner);
                let (mut outer_read, mut outer_write) = tokio::io::split(outer);
                let sent_bytes = {
                    let recording = recording.clone();
                    async move {
                        let mut buffer = vec![0u8; 64 * 1024];
                        let mut rest = String::new();
                        while let Ok(n) = inner_read.read(&mut buffer).await {
                            if n == 0 {
                                break;
                            }
                            rest.push_str(&String::from_utf8_lossy(&buffer[..n]));
                            {
                                let mut count = recording.lock().unwrap();
                                count.sent_bytes += n;
                                while let Some(end) = rest.find("\r\n") {
                                    let row: String = rest.drain(..end + 2).collect();
                                    let row = row.trim_end().to_owned();
                                    let large = row.to_ascii_uppercase();
                                    count.commands.push(
                                        if large.contains(" LOGIN ")
                                            || large.contains("AUTHENTICATE")
                                        {
                                            "<Anmeldung>".to_owned()
                                        } else {
                                            row
                                        },
                                    );
                                }
                            }
                            if outer_write.write_all(&buffer[..n]).await.is_err() {
                                break;
                            }
                        }
                    }
                };
                let back = async move {
                    let mut buffer = vec![0u8; 64 * 1024];
                    let mut line_start = true;
                    let mut row = String::new();
                    while let Ok(n) = outer_read.read(&mut buffer).await {
                        if n == 0 {
                            break;
                        }
                        {
                            let mut count = recording.lock().unwrap();
                            count.back += n;
                            // Look only at line starts: literals (the
                            // headers themselves) contain "FETCH" too.
                            for &byte in &buffer[..n] {
                                if line_start {
                                    row.clear();
                                }
                                line_start = byte == b'\n';
                                if row.len() < 200 {
                                    row.push(byte as char);
                                }
                                if line_start && row.starts_with("* ") && row.contains(" FETCH (") {
                                    count.fetch_responses += 1;
                                    if row.to_ascii_uppercase().contains("BODY[HEADER") {
                                        count.with_headers += 1;
                                    }
                                }
                            }
                        }
                        if inner_write.write_all(&buffer[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::join!(sent_bytes, back);
            });
        }
    });
    port
}

fn clear(recording: &Recording) -> Count {
    std::mem::take(&mut *recording.lock().unwrap())
}

fn fetch_commands(count: &Count) -> Vec<&String> {
    count
        .commands
        .iter()
        .filter(|command| command.to_ascii_uppercase().contains("FETCH"))
        .collect()
}

/// (1) On the wire: what does a sync of "Gesendet" without new mail cost,
/// compared with the first — commands, FETCH responses, bytes.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn recording_sent_second_sync() {
    let device = fill_mailbox().await;
    let recording = Recording::default();
    let port = listener(recording.clone()).await;
    let setup = set_up_via(port).await;
    clear(&recording);

    let report = |name: &str, count: &Count| {
        println!(
            "MITSCHNITT {name}: {} Befehle, davon FETCH {:?}; {} FETCH-Antworten, davon {} mit Kopfzeilen; \
             {} Bytes hin, {} Bytes zurück",
            count.commands.len(),
            fetch_commands(count),
            count.fetch_responses,
            count.with_headers,
            count.sent_bytes,
            count.back
        );
        println!("MITSCHNITT {name} Befehle: {:?}", count.commands);
    };

    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("first");
    let first = clear(&recording);
    report("erster Abgleich", &first);

    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("second");
    let second = clear(&recording);
    report("zweiter Abgleich, keine neue Mail", &second);

    let number = SENT + random_number();
    device
        .append(
            "Sent",
            sent_messages(number).as_bytes(),
            1_765_792_800_000,
            &[mail_proto::Flag::Seen],
        )
        .await
        .expect("new reply");
    clear(&recording);
    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("third");
    let third = clear(&recording);
    report("dritter Abgleich, eine neue Mail", &third);
    for location in device
        .find_by_message_id("Sent", &format!("gesendet-{number}@fadenprobe"))
        .await
        .expect("find")
        .locations()
    {
        device
            .delete_permanently("Sent", &location)
            .await
            .expect("clean up");
    }

    assert_eq!(first.with_headers, 200, "the first fetches 200 headers");
    assert_eq!(second.with_headers, 0, "without new mail no header");
    assert_eq!(third.with_headers, 1, "with one new mail exactly one");
    assert!(
        second.back * 4 < first.back,
        "second {} bytes against first {}",
        second.back,
        first.back
    );
}

/// (2) In the watcher: who goes first in each tick? Measured by the finished
/// syncs and by the folders opened on the wire.
#[tokio::test]
#[ignore = "braucht den GreenMail-Container"]
async fn recording_watcher_inbox_first() {
    fill_mailbox().await;
    let recording = Recording::default();
    let port = listener(recording.clone()).await;
    let setup = set_up_via(port).await;
    // As in everyday use: inbox and "Gesendet" have been there before.
    setup.core.sync(setup.inbox.clone()).await.expect("inbox");
    setup
        .core
        .sync_sent(setup.account.clone())
        .await
        .expect("Sent");
    setup.protocol.done.lock().unwrap().clear();
    clear(&recording);

    let start = Instant::now();
    let interval = std::time::Duration::from_millis(400);
    let watch = setup
        .core
        .clone()
        .watch_with(setup.account.clone(), interval, false)
        .await
        .expect("watch");
    tokio::time::sleep(std::time::Duration::from_millis(4500)).await;
    drop(watch);

    let done = setup.protocol.done.lock().unwrap().clone();
    let name = |id: &str| {
        if id == setup.inbox {
            "Eingang"
        } else if id == setup.sent {
            "Gesendet"
        } else {
            "anderer"
        }
    };
    let order: Vec<String> = done
        .iter()
        .map(|(id, when_ms)| {
            format!(
                "{} +{} ms",
                name(id),
                when_ms.duration_since(start).as_millis()
            )
        })
        .collect();
    println!("BEOBACHTER fertig (Folge): {order:?}");
    let count = clear(&recording);
    let opened: Vec<&String> = count
        .commands
        .iter()
        .filter(|command| {
            let large = command.to_ascii_uppercase();
            large.contains(" EXAMINE ") || large.contains(" SELECT ")
        })
        .collect();
    println!("BEOBACHTER geöffnet (Folge): {opened:?}");
    println!(
        "BEOBACHTER gesamt: {} FETCH-Antworten, davon {} mit Kopfzeilen; {} Bytes zurück",
        count.fetch_responses, count.with_headers, count.back
    );

    // Every round with "Gesendet": before it, this round's inbox is done.
    let mut rounds_with_sent = 0;
    for (position, (id, _)) in done.iter().enumerate() {
        if *id == setup.sent {
            rounds_with_sent += 1;
            assert!(
                position > 0 && done[position - 1].0 == setup.inbox,
                "\"Gesendet\" without the inbox before it: {order:?}"
            );
        }
    }
    assert!(
        rounds_with_sent >= 1,
        "\"Gesendet\" never had its turn in the tick: {order:?}"
    );
    assert_eq!(count.with_headers, 0, "without new mail no header");
}
