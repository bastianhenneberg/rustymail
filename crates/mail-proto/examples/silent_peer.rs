//! How long each way to the server takes to notice a peer that accepts and
//! then says nothing (#12011).
//!
//! A relay on this machine stands between the backend and a test server. At
//! the moment under test it goes mute: what is open stays open and carries
//! nothing more in either direction, no FIN, no RST. New connections work, so
//! whoever connects anew recovers. Nobody calls `restart_connecting`.
//!
//! Only against test servers of your own (the net guard refuses others):
//!
//! ```sh
//! SILENT_IMAP=localhost:47993 SILENT_IMAP_USER=me SILENT_IMAP_PASS=… \
//! SILENT_JMAP=127.0.0.1:48080 SILENT_JMAP_PUBLIC=https://mx.example.org \
//! SILENT_SMTP=localhost:48465 SILENT_USER=me@example.org SILENT_PASS=… \
//!   cargo run -p mail-proto --features test-support --example silent_peer -- 400
//! ```
//!
//! The number is the longest a case may take, in seconds.
//! `SILENT_JMAP_PUBLIC` is the origin the server names in its session
//! document; it has to be as long as `http://127.0.0.1:NNNNN`, the relay
//! replaces it byte for byte. With `SILENT_JMAP_TLS=1` the relay carries TLS
//! and replaces nothing: `SILENT_JMAP` is then a proxy with a self-signed
//! certificate that speaks HTTP/2 and names the origin it was asked for.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{AccountBackend, AuthMethod, Notice, OutgoingServer, ServerAccess, TlsMode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// As large as an attachment people do send.
const LARGE: usize = 20 * 1024 * 1024;

#[derive(Default)]
struct Switch {
    /// Connections accepted so far; those below `mute_below` are mute.
    accepted: AtomicU32,
    mute_below: AtomicU32,
    /// Goes mute by itself once this many bytes went up or down (0: never).
    mute_after_up: AtomicU64,
    mute_after_down: AtomicU64,
    up: AtomicU64,
    down: AtomicU64,
    /// Bytes per second in each direction, 0: unlimited.
    rate: AtomicU64,
    tripped: AtomicBool,
}

impl Switch {
    /// Everything that is open now carries nothing more.
    fn mute_open(&self) {
        self.mute_below
            .store(self.accepted.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    /// The next connection is accepted and never answered.
    fn mute_next(&self) {
        self.mute_below
            .store(self.accepted.load(Ordering::SeqCst) + 1, Ordering::SeqCst);
    }

    fn arm(&self, limit: &AtomicU64, counter: &AtomicU64, bytes: u64) {
        self.tripped.store(false, Ordering::SeqCst);
        limit.store(counter.load(Ordering::SeqCst) + bytes, Ordering::SeqCst);
    }

    fn mute_after_up(&self, bytes: u64) {
        self.arm(&self.mute_after_up, &self.up, bytes);
    }

    fn mute_after_down(&self, bytes: u64) {
        self.arm(&self.mute_after_down, &self.down, bytes);
    }

    fn count(&self, counter: &AtomicU64, limit: &AtomicU64, bytes: usize) {
        let now = counter.fetch_add(bytes as u64, Ordering::SeqCst) + bytes as u64;
        let limit = limit.load(Ordering::SeqCst);
        if limit != 0 && now > limit && !self.tripped.swap(true, Ordering::SeqCst) {
            self.mute_open();
        }
    }
}

fn replace(chunk: &mut [u8], from: &[u8], to: &[u8]) {
    let mut at = 0;
    while at + from.len() <= chunk.len() {
        if &chunk[at..at + from.len()] == from {
            chunk[at..at + from.len()].copy_from_slice(to);
            at += from.len();
        } else {
            at += 1;
        }
    }
}

async fn relay(upstream: String, public: Option<String>) -> (u16, Arc<Switch>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    let own = format!("http://127.0.0.1:{port}");
    let public = public.map(|public| {
        assert_eq!(public.len(), own.len(), "SILENT_JMAP_PUBLIC: other length");
        (public.into_bytes(), own.into_bytes())
    });
    let switch = Arc::new(Switch::default());
    let shared = switch.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let number = shared.accepted.fetch_add(1, Ordering::SeqCst);
            let server = TcpStream::connect(&upstream).await.expect("test server");
            let (client_read, client_write) = client.into_split();
            let (server_read, server_write) = server.into_split();
            let is_up = [true, false];
            let pairs = [(client_read, server_write), (server_read, client_write)];
            for (is_up, (mut from, mut to)) in is_up.into_iter().zip(pairs) {
                let switch = shared.clone();
                let public = public.clone();
                tokio::spawn(async move {
                    let mut chunk = vec![0; 64 * 1024];
                    loop {
                        let length = from.read(&mut chunk).await.unwrap_or(0);
                        if number < switch.mute_below.load(Ordering::SeqCst) {
                            // Open, and silent for good. Not even reading
                            // goes on: the client's window fills up.
                            std::future::pending::<()>().await;
                        }
                        if length == 0 {
                            let _ = to.shutdown().await;
                            return;
                        }
                        if let (false, Some((public, own))) = (is_up, &public) {
                            replace(&mut chunk[..length], public, own);
                        }
                        if to.write_all(&chunk[..length]).await.is_err() {
                            return;
                        }
                        match is_up {
                            true => switch.count(&switch.up, &switch.mute_after_up, length),
                            false => switch.count(&switch.down, &switch.mute_after_down, length),
                        }
                        let rate = switch.rate.load(Ordering::SeqCst);
                        if rate != 0 {
                            tokio::time::sleep(Duration::from_secs_f64(
                                length as f64 / rate as f64,
                            ))
                            .await;
                        }
                    }
                });
            }
        }
    });
    (port, switch)
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn mail(id: &str, size: usize) -> Vec<u8> {
    let mut raw = format!(
        "From: a@example.org\r\nTo: a@example.org\r\nSubject: {id}\r\n\
         Message-ID: <{id}@example.org>\r\nDate: Sat, 26 Dec 2026 10:00:00 +0000\r\n\r\n"
    )
    .into_bytes();
    while raw.len() < size {
        raw.extend_from_slice(
            b"0123456789012345678901234567890123456789012345678901234567890123456789\r\n",
        );
    }
    raw
}

type Backend = Box<dyn AccountBackend>;

async fn imap() -> Option<(Backend, Arc<Switch>)> {
    let (port, switch) = relay(env("SILENT_IMAP")?, None).await;
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: env("SILENT_IMAP_USER")?,
        secret: env("SILENT_IMAP_PASS")?,
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    });
    Some((Box::new(backend), switch))
}

async fn smtp() -> Option<(Backend, Arc<Switch>)> {
    let (port, switch) = relay(env("SILENT_SMTP")?, None).await;
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port: 1,
        username: env("SILENT_USER")?,
        secret: env("SILENT_PASS")?,
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: Some(OutgoingServer {
            host: "localhost".to_owned(),
            port,
            tls_mode: TlsMode::Tls,
        }),
    });
    Some((Box::new(backend), switch))
}

async fn jmap() -> Option<(Backend, Arc<Switch>)> {
    let (port, switch) = relay(env("SILENT_JMAP")?, env("SILENT_JMAP_PUBLIC")).await;
    let (user, secret) = (env("SILENT_USER")?, env("SILENT_PASS")?);
    let backend = match env("SILENT_JMAP_TLS") {
        Some(_) => JmapBackend::new(format!("https://localhost:{port}"), user, secret)
            .trusting_any_certificate(),
        None => JmapBackend::new(format!("http://127.0.0.1:{port}"), user, secret),
    };
    Some((Box::new(backend), switch))
}

/// The id of a folder's newest mail of at least `size` bytes.
async fn large_mail(backend: &dyn AccountBackend, path: &str, size: usize) -> String {
    let page = backend.headers(path, None, 50).await.expect("headers");
    page.headers
        .iter()
        .find(|line| line.size as usize >= size)
        .expect("a large mail")
        .id
        .clone()
}

async fn inbox(backend: &dyn AccountBackend) -> String {
    let folders = backend.folders().await.expect("folders");
    folders
        .iter()
        .find(|folder| folder.role.as_deref() == Some("inbox") || folder.path == "INBOX")
        .expect("inbox")
        .path
        .clone()
}

fn told<T>(result: mail_proto::Result<T>, good: impl Fn(T) -> String) -> String {
    match result {
        Ok(value) => good(value),
        Err(error) => format!("error: {error:?}"),
    }
}

/// Runs what is under test, with a limit, and says when it was over.
async fn timed(name: &str, limit: Duration, work: impl Future<Output = String>) {
    let begun = Instant::now();
    let answer = tokio::time::timeout(limit, work).await;
    let took = begun.elapsed().as_secs_f64();
    match answer {
        Ok(answer) => println!("{name:<34} {took:7.1} s  {answer}"),
        Err(_) => println!(
            "{name:<34}       —    NOT back within {} s",
            limit.as_secs()
        ),
    }
}

type Case = Pin<Box<dyn Future<Output = ()>>>;

/// What IMAP and JMAP have in common.
fn both_ways(way: &'static str, limit: Duration) -> Vec<Case> {
    async fn open(way: &str) -> Option<(Backend, Arc<Switch>)> {
        match way {
            "IMAP" => imap().await,
            _ => jmap().await,
        }
    }
    vec![
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            switch.mute_next();
            timed(&format!("{way} first connection"), limit, async {
                told(backend.folders().await, |all| {
                    format!("{} folders", all.len())
                })
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            backend.folders().await.expect("folders");
            switch.mute_open();
            timed(&format!("{way} command, warm connection"), limit, async {
                told(backend.folders().await, |all| {
                    format!("{} folders", all.len())
                })
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            switch.mute_open();
            switch.mute_next();
            timed(&format!("{way} notifier, connecting"), limit, async {
                told(backend.notifier(&path).await, |_| "up".to_owned())
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            let mut notifier = backend.notifier(&path).await.expect("up").expect("push");
            // The first ring may stem from the mails just put there.
            while let Ok(Notice::Changed) = notifier.wait(Duration::from_secs(3)).await {}
            // In the middle of it, not between two IDLEs.
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                switch.mute_open();
            });
            timed(
                &format!("{way} notifier, waiting (mute at 5 s)"),
                limit,
                async {
                    told(
                        notifier.wait(Duration::from_secs(25 * 60)).await,
                        |notice| format!("{notice:?}"),
                    )
                },
            )
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            let id = large_mail(&*backend, &path, LARGE).await;
            switch.mute_after_down(1024 * 1024);
            timed(&format!("{way} download, mute after 1 MB"), limit, async {
                told(backend.raw_message(&path, &id).await, |raw| {
                    format!("{} bytes", raw.len())
                })
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            switch.mute_after_up(1024 * 1024);
            let raw = mail("silent-upload", LARGE);
            timed(&format!("{way} upload, mute after 1 MB"), limit, async {
                told(
                    backend.append(&path, &raw, 1_798_000_000_000, &[]).await,
                    |()| "stored".to_owned(),
                )
            })
            .await;
        }),
        // Not mute, only slow: this has to get through.
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            let id = large_mail(&*backend, &path, LARGE).await;
            switch.rate.store(LARGE as u64 / 150, Ordering::SeqCst);
            timed(
                &format!("{way} 20 MB download, slow line"),
                Duration::from_secs(900),
                async {
                    told(backend.raw_message(&path, &id).await, |raw| {
                        format!("{} bytes", raw.len())
                    })
                },
            )
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = open(way).await else {
                return;
            };
            let path = inbox(&*backend).await;
            switch.rate.store(LARGE as u64 / 150, Ordering::SeqCst);
            let raw = mail("slow-upload", LARGE);
            timed(
                &format!("{way} 20 MB upload, slow line"),
                Duration::from_secs(900),
                async {
                    told(
                        backend.append(&path, &raw, 1_798_000_000_000, &[]).await,
                        |()| "stored".to_owned(),
                    )
                },
            )
            .await;
        }),
    ]
}

fn smtp_ways(limit: Duration) -> Vec<Case> {
    let me = || vec![env("SILENT_USER").expect("user")];
    vec![
        Box::pin(async move {
            let Some((backend, switch)) = smtp().await else {
                return;
            };
            switch.mute_next();
            timed("SMTP connecting", limit, async {
                told(
                    backend.send(&mail("smtp-a", 100), &me()[0], &me()).await,
                    |()| "sent".into(),
                )
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = smtp().await else {
                return;
            };
            switch.mute_after_up(1024 * 1024);
            timed("SMTP send, mute after 1 MB", limit, async {
                told(
                    backend.send(&mail("smtp-b", LARGE), &me()[0], &me()).await,
                    |()| "sent".into(),
                )
            })
            .await;
        }),
        Box::pin(async move {
            let Some((backend, switch)) = smtp().await else {
                return;
            };
            switch.rate.store(LARGE as u64 / 150, Ordering::SeqCst);
            timed(
                "SMTP 20 MB send, slow line",
                Duration::from_secs(900),
                async {
                    told(
                        backend.send(&mail("smtp-c", LARGE), &me()[0], &me()).await,
                        |()| "sent".into(),
                    )
                },
            )
            .await;
        }),
    ]
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let limit = std::env::args().nth(1).and_then(|text| text.parse().ok());
    let limit = Duration::from_secs(limit.unwrap_or(400));
    // The large mail the downloads need.
    for prepared in [imap().await, jmap().await].into_iter().flatten() {
        let backend = prepared.0;
        let path = inbox(&*backend).await;
        backend
            .append(&path, &mail("large", LARGE + 1024), 1_798_000_000_000, &[])
            .await
            .expect("large mail stored");
    }
    let mut cases = both_ways("IMAP", limit);
    cases.extend(both_ways("JMAP", limit));
    cases.extend(smtp_ways(limit));
    // One after the other onto the server: Stalwart allows a user four
    // requests at a time, and eight cases setting up together are more.
    let staggered = cases
        .into_iter()
        .enumerate()
        .map(|(index, case)| async move {
            tokio::time::sleep(Duration::from_secs(2 * index as u64)).await;
            case.await;
        });
    futures::future::join_all(staggered).await;
}
