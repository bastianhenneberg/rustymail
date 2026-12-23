//! #11834: "answered" reaches every device — over IMAP and over JMAP.
//!
//! IMAP against the GreenMail container. Its users `beantwortet@localhost` and
//! `kunde@localhost` come into being with the first mail delivered to them
//! over SMTP (port 3025); the password is then the address.
//!
//! JMAP against a Stalwart of its own:
//!
//! ```sh
//! # Setup as in crates/mail-proto/scripts/append-against-server.sh, with the
//! # users `beantwortet` and `kunde` in the domain example.org, and with
//! # STALWART_PUBLIC_URL=http://127.0.0.1:18380: otherwise the session names
//! # an address that does not exist here.
//! RUSTYMAIL_ANSWERED_JMAP=http://127.0.0.1:18380 RUSTYMAIL_ANSWERED_SECRET=… \
//!   cargo test -p mail-core --test answered_against_servers -- --ignored --nocapture
//! ```
//!
//! Every test uses messages with a Message-Id of its own; they can run at the
//! same time. Two devices are two cores, each with its own database. Device B
//! never asks for the folder list, so it does not know "Gesendet": what it
//! shows can only come from the flag at the server.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mail_core::{
    AuthMethod, ComposeKind, ConnectionSettings, Core, CoreConfig, DraftContent, MailProtocol,
    NewAccount, TlsMode,
};
use mail_proto::{AccountBackend, Flag, imap::ImapBackend, jmap::JmapBackend};
use support::{PocketKeyring, Recorder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// One server, as the tests need it.
struct Server {
    protocol: MailProtocol,
    address: &'static str,
    customer: &'static str,
    secret: String,
    /// Another mail program: its own connection, past the core.
    other: Box<dyn AccountBackend>,
    inbox: String,
}

fn jmap_base() -> String {
    let base = std::env::var("RUSTYMAIL_ANSWERED_JMAP").expect("set RUSTYMAIL_ANSWERED_JMAP");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&base);
    base
}

async fn imap() -> Server {
    Server {
        protocol: MailProtocol::Imap,
        address: "beantwortet@localhost",
        customer: "kunde@localhost",
        secret: "beantwortet@localhost".into(),
        other: Box::new(ImapBackend::new_unverified(mail_proto::ServerAccess {
            host: "localhost".into(),
            port: 3993,
            username: "beantwortet@localhost".into(),
            secret: "beantwortet@localhost".into(),
            tls_mode: mail_proto::TlsMode::Tls,
            auth_method: mail_proto::AuthMethod::Password,
            send: None,
        })),
        inbox: "INBOX".into(),
    }
}

async fn jmap() -> Server {
    let secret = std::env::var("RUSTYMAIL_ANSWERED_SECRET").expect("set RUSTYMAIL_ANSWERED_SECRET");
    let other = JmapBackend::new(
        jmap_base(),
        "beantwortet@example.org".into(),
        secret.clone(),
    );
    let inbox = other
        .folders()
        .await
        .expect("folders")
        .into_iter()
        .find(|folder| folder.role.as_deref() == Some("inbox"))
        .expect("inbox")
        .path;
    Server {
        protocol: MailProtocol::Jmap,
        address: "beantwortet@example.org",
        customer: "kunde@example.org",
        secret,
        other: Box::new(other),
        inbox,
    }
}

impl Server {
    /// A mail from the customer. Returns its subject.
    async fn deliver(&self, what: &str) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock");
        let subject = format!("{what} {}", now.as_nanos());
        // An hour ago: a reply is never in the same second.
        let at = now.as_millis() as i64 - 3_600_000;
        let date = chrono_date(at);
        let raw = format!(
            "From: Kunde <{}>\r\nTo: {}\r\nSubject: {subject}\r\nDate: {date}\r\n\
             Message-ID: <{}@beispiel.example>\r\n\r\nWann kommen die Ziegel?\r\n",
            self.customer,
            self.address,
            now.as_nanos(),
        );
        self.other
            .append(&self.inbox, raw.as_bytes(), at, &[])
            .await
            .expect("deliver");
        subject
    }

    /// Id and flags of a message, asked past the core.
    async fn at_server(&self, subject: &str) -> (String, Vec<Flag>) {
        self.other
            .headers(&self.inbox, None, 200)
            .await
            .expect("headers")
            .headers
            .into_iter()
            .find(|header| header.subject == subject)
            .map(|header| (header.id, header.flags))
            .expect("the message")
    }

    async fn has(&self, subject: &str, flag: Flag) -> bool {
        self.at_server(subject).await.1.contains(&flag)
    }

    async fn device(&self) -> Device {
        self.device_at(None).await
    }

    /// `through`: a port on this machine in place of the server's.
    async fn device_at(&self, through: Option<Line>) -> Device {
        let dir = tempfile::tempdir().expect("directory");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            Arc::new(Recorder::default()),
        )
        .expect("core");
        let (port, smtp, session) = match (&self.protocol, &through) {
            (MailProtocol::Imap, None) => (3993, 3465, None),
            (MailProtocol::Imap, Some(line)) => (line.reading, line.sending, None),
            (MailProtocol::Jmap, None) => (443, 465, Some(jmap_base())),
            (MailProtocol::Jmap, Some(line)) => {
                let session = format!("http://127.0.0.1:{}", line.reading);
                (443, 465, Some(session))
            }
        };
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Beantwortet".into(),
                address: self.address.into(),
                protocol: self.protocol,
                connection: ConnectionSettings {
                    host: "localhost".into(),
                    port,
                    username: self.address.into(),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: session,
                    smtp_host: Some("localhost".into()),
                    smtp_port: Some(smtp),
                },
                secret: self.secret.clone(),
            })
            .await
            .expect("create");
        let inbox = format!("{account}/{}", self.inbox);
        Device {
            core,
            account,
            inbox,
            customer: self.customer,
            _dir: dir,
        }
    }
}

fn chrono_date(at: i64) -> String {
    mail_parser::DateTime::from_timestamp(at / 1000).to_rfc822()
}

struct Device {
    core: Arc<Core>,
    account: String,
    inbox: String,
    customer: &'static str,
    _dir: tempfile::TempDir,
}

impl Device {
    async fn sync(&self) {
        self.core.sync(self.inbox.clone()).await.expect("sync");
    }

    async fn row(&self, subject: &str) -> mail_core::ThreadSummary {
        self.core
            .threads(self.inbox.clone(), None, 200)
            .await
            .expect("list")
            .rows
            .into_iter()
            .find(|row| row.subject.contains(subject))
            .expect("row")
    }

    async fn answered(&self, subject: &str) -> bool {
        self.row(subject).await.answered
    }

    /// Writes a draft about this message, without sending it.
    async fn write(&self, id: &str, kind: ComposeKind, subject: &str) {
        let thread_id = self.row(subject).await.thread_id;
        let message = self
            .core
            .thread(self.inbox.clone(), thread_id)
            .await
            .expect("thread")
            .remove(0);
        let prefix = if kind == ComposeKind::Forward {
            "WG"
        } else {
            "Re"
        };
        self.core
            .save_draft(
                id.into(),
                1,
                DraftContent {
                    account_id: self.account.clone(),
                    kind,
                    reference_local_id: Some(message.id),
                    to: self.customer.into(),
                    cc: String::new(),
                    bcc: String::new(),
                    subject: format!("{prefix}: {subject}"),
                    text: "Am Montag.".into(),
                    with_signature: false,
                    document: None,
                },
            )
            .await
            .expect("save");
    }
}

async fn two_devices(server: Server) {
    let question = server.deliver("Frage").await;
    let passed_on = server.deliver("Weitergabe").await;
    let elsewhere = server.deliver("Fremdprogramm").await;
    let (a, b) = (server.device().await, server.device().await);
    a.sync().await;
    b.sync().await;
    for subject in [&question, &passed_on, &elsewhere] {
        assert!(!a.answered(subject).await && !b.answered(subject).await);
    }

    // Device A replies, device B sees it after its next sync.
    a.write("antwort", ComposeKind::Reply, &question).await;
    a.core
        .sync_drafts(a.account.clone())
        .await
        .expect("draft at the server");
    assert!(
        !server.has(&question, Flag::Answered).await,
        "written is not sent"
    );
    a.core.send_draft("antwort".into()).await.expect("send");
    assert!(a.answered(&question).await, "A at once");
    assert!(server.has(&question, Flag::Answered).await, "the server");
    assert!(!b.answered(&question).await, "B has not synced yet");
    b.sync().await;
    assert!(b.answered(&question).await, "B after its sync");

    // A forward is set for others and not shown.
    a.write("weiter", ComposeKind::Forward, &passed_on).await;
    a.core.send_draft("weiter".into()).await.expect("send");
    assert!(server.has(&passed_on, Flag::Forwarded).await);
    assert!(!server.has(&passed_on, Flag::Answered).await);
    b.sync().await;
    assert!(!a.answered(&passed_on).await && !b.answered(&passed_on).await);

    // The other way round: another program sets the flag.
    let (id, _) = server.at_server(&elsewhere).await;
    server
        .other
        .set_flags(&server.inbox, &id, &[Flag::Answered], &[])
        .await
        .expect("flag from outside");
    a.sync().await;
    b.sync().await;
    assert!(a.answered(&elsewhere).await && b.answered(&elsewhere).await);
}

/// The line to the server, which can be cut.
struct Line {
    reading: u16,
    sending: u16,
}

async fn line(to: u16, cut: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            let cut = cut.clone();
            tokio::spawn(async move {
                if cut.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(mut far) = TcpStream::connect(("127.0.0.1", to)).await else {
                    return;
                };
                let until_cut = async {
                    while !cut.load(Ordering::SeqCst) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                };
                let (mut near_in, mut near_out) = near.split();
                let (mut far_in, mut far_out) = far.split();
                // The JMAP session names the server's own address, and past
                // this line it could not be cut. Both ports have five digits,
                // so the length of the answer stays right.
                let (theirs, ours) = (format!("127.0.0.1:{to}"), format!("127.0.0.1:{port}"));
                let back = async {
                    let mut buffer = vec![0u8; 64 * 1024];
                    while let Ok(read @ 1..) = far_in.read(&mut buffer).await {
                        let piece = &mut buffer[..read];
                        let hits: Vec<usize> = piece
                            .windows(theirs.len())
                            .enumerate()
                            .filter(|(_, window)| *window == theirs.as_bytes())
                            .map(|(at, _)| at)
                            .collect();
                        if to >= 10_000 {
                            for at in hits {
                                piece[at..at + ours.len()].copy_from_slice(ours.as_bytes());
                            }
                        }
                        if near_out.write_all(piece).await.is_err() {
                            return;
                        }
                    }
                };
                tokio::select! {
                    _ = tokio::io::copy(&mut near_in, &mut far_out) => {}
                    () = back => {}
                    () = until_cut => {}
                }
            });
        }
    });
    port
}

async fn offline(server: Server, reading: u16, sending: u16) {
    let question = server.deliver("Offline").await;
    let cut = Arc::new(AtomicBool::new(false));
    let through = Line {
        reading: line(reading, cut.clone()).await,
        sending: line(sending, cut.clone()).await,
    };
    let device = server.device_at(Some(through)).await;
    device.sync().await;

    device.write("offline", ComposeKind::Reply, &question).await;
    cut.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(100)).await;
    device
        .core
        .send_draft("offline".into())
        .await
        .expect_err("there is no line");
    assert!(!device.answered(&question).await, "nothing went out");
    assert!(!server.has(&question, Flag::Answered).await);

    // Back again: a sync alone must not flag it either, only the sending.
    cut.store(false, Ordering::SeqCst);
    device.sync().await;
    assert!(!device.answered(&question).await);
    assert!(!server.has(&question, Flag::Answered).await);
    device
        .core
        .send_draft("offline".into())
        .await
        .expect("send");
    assert!(device.answered(&question).await);
    assert!(server.has(&question, Flag::Answered).await);
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn imap_a_reply_shows_on_every_device() {
    two_devices(imap().await).await;
}

#[tokio::test]
#[ignore = "needs a Stalwart container"]
async fn jmap_a_reply_shows_on_every_device() {
    two_devices(jmap().await).await;
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn imap_offline_nothing_is_flagged_before_sending() {
    offline(imap().await, 3993, 3465).await;
}

#[tokio::test]
#[ignore = "needs a Stalwart container"]
async fn jmap_offline_nothing_is_flagged_before_sending() {
    let port = jmap_base()
        .rsplit(':')
        .next()
        .and_then(|port| port.trim_end_matches('/').parse().ok())
        .expect("RUSTYMAIL_ANSWERED_JMAP with a port");
    offline(jmap().await, port, port).await;
}
