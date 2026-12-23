//! No password and no token in the log — at any level.
//!
//! `async-imap` records every line it sends at `trace`, the login included.
//! Whoever passes on a log for debugging would pass on their password with
//! it. This test listens at the finest level to everything any crate
//! reports, goes through every login path once and looks for the secret.
//!
//! A file of its own with ONE test: the subscriber applies to the whole
//! process, and a second test would write in between.
#![cfg(feature = "test-support")]

use std::io::Write;
use std::sync::{Arc, Mutex};

use base64::Engine;
use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{AccountBackend, AuthMethod, OutgoingServer, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const USERNAME: &str = "ich@example.com";
const SECRET: &str = "Streng-geheim-4711";

type Transcript = Arc<Mutex<Vec<u8>>>;

#[derive(Clone, Default)]
struct Log(Transcript);

/// A notice as it reached the subscriber: by which route, from whom, with
/// which content (all fields).
#[derive(Clone, Debug)]
struct Notice {
    /// `log` for notices of the `log` crate (redirected via tracing-log),
    /// otherwise `tracing`. The `max_level_debug` feature only affects `log`.
    origin: &'static str,
    target: String,
    level: tracing::Level,
    content: String,
}

#[derive(Clone, Default)]
struct OriginLayer(Arc<Mutex<Vec<Notice>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for OriginLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        struct Fields(String, Option<String>);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                let value = format!("{value:?}");
                if field.name() == "log.target" {
                    self.1 = Some(value.trim_matches('"').to_owned());
                }
                self.0.push_str(&format!("{}={value} ", field.name()));
            }
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                if field.name() == "log.target" {
                    self.1 = Some(value.to_owned());
                }
                self.0.push_str(&format!("{}={value} ", field.name()));
            }
        }
        let mut fields = Fields(String::new(), None);
        event.record(&mut fields);
        let metadata = event.metadata();
        self.0.lock().expect("origin").push(Notice {
            origin: if fields.1.is_some() { "log" } else { "tracing" },
            target: fields.1.unwrap_or_else(|| metadata.target().to_owned()),
            level: *metadata.level(),
            content: fields.0,
        });
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("Log").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn tls() -> TlsAcceptor {
    mail_proto::tls::ensure_crypto_provider();
    let certificate = include_bytes!("zertifikat/zertifikat.der").to_vec();
    let key = include_bytes!("zertifikat/schluessel.der").to_vec();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()),
        )
        .expect("test certificate");
    TlsAcceptor::from(Arc::new(config))
}

#[derive(Clone, Copy)]
enum Kind {
    Imap,
    Smtp,
    Http,
}

fn response(kind: Kind, line: &str) -> Option<String> {
    match kind {
        Kind::Imap => {
            let (cursor, rest) = line.split_once(' ')?;
            let list = if rest.starts_with("LIST") {
                "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n"
            } else {
                ""
            };
            Some(format!("{list}{cursor} OK\r\n"))
        }
        Kind::Smtp if line.starts_with("EHLO") => {
            Some("250-localhost\r\n250 AUTH PLAIN XOAUTH2\r\n".into())
        }
        Kind::Smtp if line.starts_with("AUTH") => Some("235 angemeldet\r\n".into()),
        Kind::Smtp => Some("221 bis dann\r\n".into()),
        // Only answer at the end of the headers.
        Kind::Http if line.is_empty() => {
            Some("HTTP/1.1 401 x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into())
        }
        Kind::Http => Some(String::new()),
    }
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(stream: S, kind: Kind, seen: Transcript) {
    let mut stream = BufReader::new(stream);
    let banner = match kind {
        Kind::Imap => "* OK bereit\r\n",
        Kind::Smtp => "220 bereit\r\n",
        Kind::Http => "",
    };
    let _ = stream.write_all(banner.as_bytes()).await;
    let _ = stream.flush().await;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        seen.lock()
            .expect("transcript")
            .extend_from_slice(line.as_bytes());
        let Some(text) = response(kind, line.trim_end()) else {
            return;
        };
        let _ = stream.write_all(text.as_bytes()).await;
        let _ = stream.flush().await;
    }
}

/// A fake server that accepts every login and records it.
async fn server(kind: Kind, seen: Transcript) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                if matches!(kind, Kind::Http) {
                    serve(tcp, kind, seen).await;
                } else if let Ok(stream) = tls().accept(tcp).await {
                    serve(stream, kind, seen).await;
                }
            });
        }
    });
    port
}

/// Every form in which the secret goes over the wire.
fn encodings() -> Vec<(&'static str, String)> {
    let encoded = |text: String| base64::engine::general_purpose::STANDARD.encode(text);
    let byte_list = format!("{:?}", SECRET.as_bytes());
    vec![
        ("plain text", SECRET.to_owned()),
        ("base64", encoded(SECRET.to_owned())),
        ("SASL PLAIN", encoded(format!("\0{USERNAME}\0{SECRET}"))),
        (
            "XOAUTH2",
            encoded(format!("user={USERNAME}\x01auth=Bearer {SECRET}\x01\x01")),
        ),
        ("HTTP Basic", encoded(format!("{USERNAME}:{SECRET}"))),
        // `{:?}` on a byte array: 83, 116, 114, …
        ("Bytes", byte_list.trim_matches(['[', ']']).to_owned()),
    ]
}

#[tokio::test]
async fn no_level_writes_a_secret_to_the_log() {
    use tracing_subscriber::prelude::*;
    // Unfiltered, at TRACE: the test should hear what a logger without the
    // fixed filter (`log_allowed`) would get to see.
    let log = Log::default();
    let writer_handle = log.clone();
    let origin = OriginLayer::default();
    tracing_subscriber::registry()
        .with(tracing_subscriber::filter::LevelFilter::TRACE)
        .with(origin.clone())
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(move || writer_handle.clone()),
        )
        .init();

    let seen = Transcript::default();
    let imap = server(Kind::Imap, seen.clone()).await;
    let smtp = server(Kind::Smtp, seen.clone()).await;
    let http = server(Kind::Http, seen.clone()).await;

    for auth_method in [AuthMethod::Password, AuthMethod::XOauth2] {
        ImapBackend::new_unverified(ServerAccess {
            host: "localhost".into(),
            port: imap,
            username: USERNAME.into(),
            secret: SECRET.into(),
            tls_mode: TlsMode::Tls,
            auth_method,
            send: Some(OutgoingServer {
                host: "localhost".into(),
                port: smtp,
                tls_mode: TlsMode::Tls,
            }),
        })
        .check_connection()
        .await
        .expect("both directions logged in");
    }
    JmapBackend::new(
        format!("http://127.0.0.1:{http}"),
        USERNAME.into(),
        SECRET.into(),
    )
    .check_connection()
    .await
    .expect_err("the fake server refuses");

    // Counter-check: the secret really went out on every route …
    let seen = String::from_utf8_lossy(&seen.lock().expect("transcript")).into_owned();
    for (name, encoding) in encodings() {
        if matches!(name, "plain text" | "SASL PLAIN" | "XOAUTH2" | "HTTP Basic") {
            assert!(seen.contains(&encoding), "{name} never sent: {seen}");
        }
    }
    // … and the subscriber hears both routes: `log` and `tracing`.
    log::debug!("listening probe via log");
    tracing::trace!("listening probe via tracing");
    let log = String::from_utf8_lossy(&log.0.lock().expect("Log")).into_owned();
    assert!(log.contains("listening probe via log"), "{log}");
    assert!(log.contains("listening probe via tracing"), "{log}");

    // The subscriber tells the routes apart — otherwise "nothing found" would
    // say nothing about which route is protected.
    let notices = origin.0.lock().expect("origin").clone();
    let probe = |text: &str| {
        notices
            .iter()
            .find(|notice| notice.content.contains(text))
            .map(|notice| notice.origin)
    };
    assert_eq!(probe("listening probe via log"), Some("log"));
    assert_eq!(probe("listening probe via tracing"), Some("tracing"));
    let describe =
        |notice: &Notice| format!("{} via {} ({})", notice.target, notice.origin, notice.level);
    let mut routes: Vec<String> = notices
        .iter()
        .filter(|notice| !notice.target.starts_with("no_secret_in_log"))
        .map(describe)
        .collect();
    routes.sort();
    routes.dedup();
    println!("Heard, without the test itself:\n{}", routes.join("\n"));

    for (name, encoding) in encodings() {
        let lines: Vec<&str> = log
            .lines()
            .filter(|line| line.contains(&encoding))
            .collect();
        let routes: Vec<String> = notices
            .iter()
            .filter(|notice| notice.content.contains(&encoding))
            .map(describe)
            .collect();
        assert!(
            lines.is_empty() && routes.is_empty(),
            "{name} is in the log, {routes:?}:\n{}",
            lines.join("\n")
        );
    }

    // What comes via `tracing` is not covered by the `log` feature. None of it
    // from the chatty crates may be at `trace` — then the shells' fixed
    // filter (`log_allowed`) keeps it out, not luck.
    for notice in notices.iter().filter(|notice| notice.origin == "tracing") {
        assert!(
            mail_proto::logging::log_allowed(&notice.target, notice.level)
                || !notice.content.contains(SECRET),
            "{notice:?}"
        );
    }
}
