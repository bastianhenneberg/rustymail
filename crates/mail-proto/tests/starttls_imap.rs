//! STARTTLS when reading (IMAP, port 143).
//!
//! Against a fake server: the upgrade succeeds, and the login only goes over
//! the wire afterwards. If the server does not offer the upgrade, rejects it
//! or appends plaintext after its `OK`, it ends in an error — and username
//! and password stay on the device.
//!
//! Against GreenMail (`#[ignore]`, needs the container): its port 3143 does
//! not offer STARTTLS (measured on 15.12.2026: CAPABILITY without STARTTLS,
//! the command itself → `BAD`). That is exactly how the test checks the
//! rejection path against a third-party server, with an eavesdropper in
//! between.
//!
//! ```sh
//! cargo test -p mail-proto --features test-support --test starttls_imap -- --include-ignored
//! ```
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ProtocolError, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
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

/// How the fake server behaves during the upgrade.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// As it should be.
    Correct,
    /// CAPABILITY without STARTTLS.
    WithoutStarttls,
    /// Lists STARTTLS but answers it with `NO`.
    Rejecting,
    /// Appends plaintext after the `OK` — what an attacker on the wire
    /// would do, so that it counts as a server response after the upgrade.
    Injecting,
}

/// Plaintext until STARTTLS, TLS afterwards; it accepts LOGIN only encrypted.
/// In the log, `--TLS--` marks the upgrade.
async fn server(kind: Kind, seen: CommandLog) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut plain = BufReader::new(tcp);
                send_line(&mut plain, "* OK [CAPABILITY IMAP4rev1] bereit\r\n").await;
                loop {
                    let command = line(&mut plain, &seen).await;
                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    match rest {
                        "CAPABILITY" => {
                            let list = if kind == Kind::WithoutStarttls {
                                "IMAP4rev1 IDLE"
                            } else {
                                "IMAP4rev1 STARTTLS LOGINDISABLED"
                            };
                            send_line(
                                &mut plain,
                                &format!("* CAPABILITY {list}\r\n{cursor} OK fertig\r\n"),
                            )
                            .await;
                        }
                        "STARTTLS" if kind == Kind::Rejecting => {
                            send_line(&mut plain, &format!("{cursor} NO heute nicht\r\n")).await;
                        }
                        "STARTTLS" => {
                            let mut response = format!("{cursor} OK los\r\n");
                            if kind == Kind::Injecting {
                                // With the tag async-imap gives the LOGIN: if it were
                                // read after the upgrade, it would count as success.
                                response.push_str("A0001 OK LOGIN angeblich gelungen\r\n");
                            }
                            send_line(&mut plain, &response).await;
                            break;
                        }
                        _ => {
                            send_line(&mut plain, &format!("{cursor} BAD erst STARTTLS\r\n")).await
                        }
                    }
                }

                let Ok(stream) = tls().accept(plain.into_inner()).await else {
                    seen.lock().expect("log").push("--TLS gescheitert--".into());
                    return;
                };
                seen.lock().expect("log").push("--TLS--".into());
                // No second greeting: it already came in plaintext.
                let mut stream = BufReader::new(stream);
                loop {
                    let command = line(&mut stream, &seen).await;
                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    if rest.starts_with("LOGIN") {
                        send_line(&mut stream, &format!("{cursor} OK angemeldet\r\n")).await;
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

fn backend(port: u16) -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port,
        username: "ich@example.com".into(),
        secret: "geheim".into(),
        tls_mode: TlsMode::Starttls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

/// Whether any login went over the wire before the upgrade.
fn login_in_plaintext(seen: &[String]) -> bool {
    seen.iter()
        .take_while(|line| line.as_str() != "--TLS--")
        .any(|line| line.contains("LOGIN") || line.contains("AUTHENTICATE"))
}

#[tokio::test]
async fn upgrades_and_logs_in_only_when_encrypted() {
    let seen = CommandLog::default();
    let backend = backend(server(Kind::Correct, seen.clone()).await);

    let folders = backend.folders().await.expect("logged in over STARTTLS");

    assert_eq!(folders.len(), 1);
    let seen = seen.lock().expect("log");
    assert!(seen.iter().any(|line| line == "--TLS--"), "{seen:?}");
    assert!(!login_in_plaintext(&seen), "{seen:?}");
    assert!(seen.iter().any(|line| line.contains("LOGIN")), "{seen:?}");
}

#[tokio::test]
async fn without_starttls_no_fallback_and_no_password() {
    let seen = CommandLog::default();
    let backend = backend(server(Kind::WithoutStarttls, seen.clone()).await);

    let error = backend
        .folders()
        .await
        .expect_err("no fallback to plaintext");

    assert!(
        matches!(&error, ProtocolError::Unexpected(reason) if reason.contains("kein STARTTLS")),
        "{error:?}"
    );
    let seen = seen.lock().expect("log");
    assert!(!login_in_plaintext(&seen), "{seen:?}");
    assert!(!seen.iter().any(|line| line.contains("geheim")));
}

#[tokio::test]
async fn rejected_starttls_is_an_error() {
    let seen = CommandLog::default();
    let backend = backend(server(Kind::Rejecting, seen.clone()).await);

    let error = backend.folders().await.expect_err("rejected");

    assert!(
        matches!(&error, ProtocolError::Unexpected(reason) if reason.contains("lehnt STARTTLS ab")),
        "{error:?}"
    );
    assert!(!login_in_plaintext(&seen.lock().expect("log")));
}

#[tokio::test]
async fn injected_plaintext_does_not_count_as_a_response() {
    let seen = CommandLog::default();
    let backend = backend(server(Kind::Injecting, seen.clone()).await);

    // The injected line sits unencrypted on the wire where TLS expects its
    // handshake: the upgrade has to fail on it instead of reading the line
    // as a response.
    backend.folders().await.expect_err("injected");

    let seen = seen.lock().expect("log");
    assert!(!seen.iter().any(|line| line == "--TLS--"), "{seen:?}");
    assert!(!login_in_plaintext(&seen), "{seen:?}");
}

/// An eavesdropper between us and GreenMail: passes everything through and
/// records what comes from us.
async fn eavesdropper(target: u16, sink: Arc<Mutex<Vec<u8>>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let sink = sink.clone();
            tokio::spawn(async move {
                let server = TcpStream::connect(("127.0.0.1", target))
                    .await
                    .expect("GreenMail");
                let (mut client_read, mut client_write) = client.into_split();
                let (mut server_read, mut server_write) = server.into_split();
                let forward = async {
                    let mut buffer = [0u8; 4096];
                    while let Ok(n) = client_read.read(&mut buffer).await {
                        if n == 0 {
                            break;
                        }
                        sink.lock()
                            .expect("transcript")
                            .extend_from_slice(&buffer[..n]);
                        if server_write.write_all(&buffer[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                let backward = tokio::io::copy(&mut server_read, &mut client_write);
                let _ = tokio::join!(forward, backward);
            });
        }
    });
    port
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn greenmail_without_starttls_gets_no_password() {
    let transcript = Arc::new(Mutex::new(Vec::new()));
    let port = eavesdropper(3143, transcript.clone()).await;
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port,
        username: "feinschliff@localhost".into(),
        secret: "geheim".into(),
        tls_mode: TlsMode::Starttls,
        auth_method: AuthMethod::Password,
        send: None,
    });

    let error = backend
        .folders()
        .await
        .expect_err("GreenMail cannot do STARTTLS");

    assert!(
        matches!(&error, ProtocolError::Unexpected(reason) if reason.contains("kein STARTTLS")),
        "{error:?}"
    );
    let sent = String::from_utf8_lossy(&transcript.lock().expect("transcript")).into_owned();
    assert_eq!(sent, "s0 CAPABILITY\r\n", "nothing more went over the wire");
}
