//! XOAUTH2 with a token source, against fake servers — without network.
//!
//! The successful login is checked by `oauth_gegen_greenmail` in mail-core
//! against a third-party server. This is about what GreenMail does not show:
//! the rejection in Gmail's form (first a JSON block as a challenge, then an
//! empty response, then NO), the single refresh after it, and STARTTLS on
//! the sending path as with Microsoft.
//!
//! The certificate under `zertifikat/` is self-signed, valid for `localhost`
//! and protects nothing; the key may lie in the open.
#![cfg(feature = "test-support")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use mail_proto::imap::ImapBackend;
use mail_proto::{
    AccountBackend, AuthMethod, OutgoingServer, ProtocolError, Result, ServerAccess, TlsMode,
    TokenSource,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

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

fn encoded(token: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!(
        "user=ich@example.com\x01auth=Bearer {token}\x01\x01"
    ))
}

type CommandLog = Arc<Mutex<Vec<String>>>;

async fn line<S: AsyncRead + Unpin>(stream: &mut BufReader<S>, seen: &CommandLog) -> String {
    let mut line = String::new();
    let _ = stream.read_line(&mut line).await;
    let line = line.trim_end().to_owned();
    seen.lock().expect("log").push(line.clone());
    line
}

async fn send_line<S: AsyncWrite + Unpin>(stream: &mut S, text: &str) {
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.flush().await;
}

/// An IMAP server that accepts only the token "gut" and rejects like Gmail.
async fn imap(seen: CommandLog) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let seen = seen.clone();
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                send_line(&mut stream, "* OK bereit\r\n").await;
                loop {
                    let command = line(&mut stream, &seen).await;
                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    if rest == format!("AUTHENTICATE XOAUTH2 {}", encoded("gut")) {
                        send_line(&mut stream, &format!("{cursor} OK angemeldet\r\n")).await;
                    } else if rest.starts_with("AUTHENTICATE") {
                        let reason = base64::engine::general_purpose::STANDARD
                            .encode(r#"{"status":"400","schemes":"Bearer"}"#);
                        send_line(&mut stream, &format!("+ {reason}\r\n")).await;
                        let response = line(&mut stream, &seen).await;
                        assert_eq!(
                            response, "",
                            "the rejection must be followed by an empty response"
                        );
                        send_line(&mut stream, &format!("{cursor} NO Invalid credentials\r\n"))
                            .await;
                    } else if rest.starts_with("LIST") {
                        send_line(
                            &mut stream,
                            &format!(
                                "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n{cursor} OK fertig\r\n"
                            ),
                        )
                        .await;
                    } else {
                        send_line(&mut stream, &format!("{cursor} OK\r\n")).await;
                    }
                }
            });
        }
    });
    port
}

/// An outgoing server like Microsoft's: plaintext only until STARTTLS, AUTH
/// only afterwards. With `starttls: false` it does not offer the upgrade.
async fn smtp(seen: CommandLog, starttls: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut plain = BufReader::new(tcp);
                send_line(&mut plain, "220 bereit\r\n").await;
                loop {
                    let command = line(&mut plain, &seen).await;
                    if command.starts_with("EHLO") && starttls {
                        send_line(&mut plain, "250-localhost\r\n250 STARTTLS\r\n").await;
                    } else if command.starts_with("EHLO") {
                        send_line(&mut plain, "250-localhost\r\n250 AUTH XOAUTH2\r\n").await;
                    } else if command == "STARTTLS" {
                        send_line(&mut plain, "220 los\r\n").await;
                        break;
                    } else {
                        return;
                    }
                }
                seen.lock().expect("log").push("--TLS--".into());
                let Ok(stream) = tls().accept(plain.into_inner()).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                loop {
                    let command = line(&mut stream, &seen).await;
                    let response = if command.starts_with("EHLO") {
                        "250-localhost\r\n250 AUTH LOGIN XOAUTH2\r\n"
                    } else if command == format!("AUTH XOAUTH2 {}", encoded("gut")) {
                        "235 2.7.0 angemeldet\r\n"
                    } else if command.starts_with("AUTH") {
                        "535 5.7.3 Authentication unsuccessful\r\n"
                    } else if command.starts_with("QUIT") {
                        "221 bis dann\r\n"
                    } else {
                        return;
                    };
                    send_line(&mut stream, response).await;
                }
            });
        }
    });
    port
}

/// Returns `first_secret`, and after a rejection `second_secret`.
struct FakeTokenSource {
    first_secret: &'static str,
    second_secret: Option<&'static str>,
    rejections: AtomicUsize,
}

impl FakeTokenSource {
    fn new(first_secret: &'static str, second_secret: Option<&'static str>) -> Arc<Self> {
        Arc::new(Self {
            first_secret,
            second_secret,
            rejections: AtomicUsize::new(0),
        })
    }
}

#[async_trait::async_trait]
impl TokenSource for FakeTokenSource {
    async fn token(&self) -> Result<String> {
        Ok(self.first_secret.to_owned())
    }

    async fn after_rejection(&self, rejected: &str) -> Result<Option<String>> {
        assert_eq!(rejected, self.first_secret);
        self.rejections.fetch_add(1, Ordering::SeqCst);
        Ok(self.second_secret.map(str::to_owned))
    }
}

fn backend(imap: u16, smtp: u16, token_source: Arc<FakeTokenSource>) -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port: imap,
        username: "ich@example.com".into(),
        secret: String::new(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::XOauth2,
        send: Some(OutgoingServer {
            host: "localhost".into(),
            port: smtp,
            tls_mode: TlsMode::Starttls,
        }),
    })
    .with_token_source(token_source)
}

#[tokio::test]
async fn a_rejected_token_is_refreshed_once() {
    let seen = CommandLog::default();
    let token_source = FakeTokenSource::new("alt", Some("gut"));
    let backend = backend(imap(seen.clone()).await, 1, token_source.clone());

    let folders = backend
        .folders()
        .await
        .expect("logged in after the refresh");

    assert_eq!(folders.len(), 1);
    assert_eq!(token_source.rejections.load(Ordering::SeqCst), 1);
    let logins = seen
        .lock()
        .expect("log")
        .iter()
        .filter(|line| line.contains("AUTHENTICATE"))
        .count();
    assert_eq!(logins, 2);
}

#[tokio::test]
async fn if_the_rejection_stays_it_ends_after_the_second_attempt() {
    let seen = CommandLog::default();
    let token_source = FakeTokenSource::new("alt", Some("auch-schlecht"));
    let backend = backend(imap(seen.clone()).await, 1, token_source.clone());

    let error = backend.folders().await.expect_err("rejected");

    assert!(
        matches!(error, ProtocolError::LoginRejected(_)),
        "{error:?}"
    );
    assert_eq!(token_source.rejections.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn send_upgrades_to_tls_and_only_then_logs_in() {
    let seen = CommandLog::default();
    let token_source = FakeTokenSource::new("alt", Some("gut"));
    let backend = backend(
        imap(CommandLog::default()).await,
        smtp(seen.clone(), true).await,
        token_source.clone(),
    );

    backend.check_connection().await.expect("both directions");

    // Once for IMAP, once for SMTP: both rejected "alt".
    assert_eq!(token_source.rejections.load(Ordering::SeqCst), 2);
    let seen = seen.lock().expect("log");
    let mut encrypted = false;
    for line in seen.iter() {
        match line.as_str() {
            "--TLS--" => encrypted = true,
            // Every new connection starts in plaintext.
            "STARTTLS" => encrypted = false,
            line if line.starts_with("AUTH") => {
                assert!(encrypted, "token in plaintext: {seen:?}");
            }
            _ => {}
        }
    }
    assert!(seen.iter().any(|line| line.starts_with("AUTH")));
}

#[tokio::test]
async fn without_starttls_no_token_goes_over_the_wire() {
    let seen = CommandLog::default();
    let backend = backend(
        imap(CommandLog::default()).await,
        smtp(seen.clone(), false).await,
        FakeTokenSource::new("gut", None),
    );

    backend
        .check_connection()
        .await
        .expect_err("no fallback to plaintext");

    let seen = seen.lock().expect("log");
    assert!(
        !seen.iter().any(|line| line.starts_with("AUTH")),
        "{seen:?}"
    );
}
