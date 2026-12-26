//! A server that accepts, answers for a while and then says nothing more
//! (#12011). The connection stands, no error ever comes: only the limit on
//! silence ends the wait. Nobody calls `restart_connecting` here.
#![cfg(feature = "test-support")]

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{
    AccountBackend, AuthMethod, Notice, OutgoingServer, ProtocolError, ServerAccess, TlsMode,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

const SILENCE: Duration = Duration::from_millis(400);
/// Without a limit a test must end too.
const NEVER: Duration = Duration::from_secs(15);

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

/// What the server was asked, over all connections.
type Asked = Arc<Mutex<Vec<String>>>;

fn count(asked: &Asked, start: &str) -> usize {
    let asked = asked.lock().expect("lock");
    asked.iter().filter(|line| line.starts_with(start)).count()
}

/// Serves every connection with `serve(connection, number, asked)`.
async fn server<F>(serve: impl Fn(TcpStream, u32, Asked) -> F + Send + 'static) -> (u16, Asked)
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    let asked = Asked::default();
    let shared = asked.clone();
    let connections = AtomicU32::new(0);
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let number = connections.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(serve(tcp, number, shared.clone()));
        }
    });
    (port, asked)
}

async fn silent_for_good() {
    std::future::pending::<()>().await;
}

/// The first connection falls silent at the command `mute_at`.
async fn imap(tcp: TcpStream, number: u32, asked: Asked, mute_at: &'static str) {
    let Ok(stream) = tls().accept(tcp).await else {
        return;
    };
    let mut stream = BufReader::new(stream);
    let _ = stream.write_all(b"* OK ready\r\n").await;
    let mut idle_tag = String::new();
    let mut line = String::new();
    while stream.read_line(&mut line).await.unwrap_or(0) > 0 {
        let text = line.trim_end().to_owned();
        line.clear();
        let (tag, command) = text.split_once(' ').unwrap_or((&text, &text));
        asked.lock().expect("lock").push(command.to_owned());
        if number == 0 && command.starts_with(mute_at) {
            silent_for_good().await;
        }
        let answer = match command {
            "IDLE" => {
                idle_tag = tag.to_owned();
                "+ idling\r\n".to_owned()
            }
            "DONE" => format!("{idle_tag} OK done\r\n"),
            "CAPABILITY" => format!("* CAPABILITY IMAP4rev1 IDLE\r\n{tag} OK done\r\n"),
            _ if command.starts_with("LIST") => {
                format!("* LIST () \"/\" INBOX\r\n{tag} OK done\r\n")
            }
            _ if command.starts_with("EXAMINE") => {
                format!("* 0 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n{tag} OK done\r\n")
            }
            _ => format!("{tag} OK done\r\n"),
        };
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.flush().await;
    }
}

fn mail_server(port: u16, outgoing: u16) -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: "me".to_owned(),
        secret: "any".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: Some(OutgoingServer {
            host: "localhost".to_owned(),
            port: outgoing,
            tls_mode: TlsMode::Tls,
        }),
    })
    .with_silence(SILENCE)
}

async fn within<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(NEVER, work)
        .await
        .expect("waits without end")
}

fn is_unreachable<T>(result: &Result<T, ProtocolError>) -> bool {
    matches!(result, Err(ProtocolError::Unreachable(_)))
}

#[tokio::test]
async fn a_silent_imap_command_is_repeated_over_a_new_connection() {
    let (port, asked) = server(|tcp, number, asked| imap(tcp, number, asked, "LIST")).await;
    let folders = within(mail_server(port, 1).folders()).await;
    assert_eq!(folders.expect("folders").len(), 1);
    assert_eq!(count(&asked, "LIST"), 2);
}

/// Whether the server stored it before it fell silent, nobody knows.
#[tokio::test]
async fn a_silent_append_is_not_repeated() {
    let (port, asked) = server(|tcp, number, asked| imap(tcp, number, asked, "APPEND")).await;
    let stored = within(mail_server(port, 1).append("INBOX", b"Subject: x\r\n\r\n", 0, &[])).await;
    assert!(is_unreachable(&stored), "{stored:?}");
    assert_eq!(count(&asked, "APPEND"), 1);
}

#[tokio::test]
async fn the_imap_notifier_notices_a_dead_connection() {
    let (port, _) = server(|tcp, number, asked| imap(tcp, number, asked, "DONE")).await;
    let backend = mail_server(port, 1);
    let mut notifier = backend.notifier("INBOX").await.expect("up").expect("IDLE");
    let notice = within(notifier.wait(Duration::from_secs(25 * 60))).await;
    assert!(is_unreachable(&notice), "{notice:?}");
}

/// Nothing to report is not dead: the server answers DONE each time.
#[tokio::test]
async fn a_quiet_imap_notifier_stays_up() {
    let (port, asked) = server(|tcp, _, asked| imap(tcp, 1, asked, "")).await;
    let backend = mail_server(port, 1);
    let mut notifier = backend.notifier("INBOX").await.expect("up").expect("IDLE");
    let begun = Instant::now();
    let notice = within(notifier.wait(4 * SILENCE)).await.expect("alive");
    assert_eq!(notice, Notice::Quiet);
    assert!(begun.elapsed() >= 4 * SILENCE, "waits as long as asked to");
    assert!(count(&asked, "DONE") >= 4, "checked in between");
    assert_eq!(count(&asked, "LOGIN"), 1, "on the same connection");
}

/// Accepts mail; `mute_at` is never answered, the verdict on the mail comes
/// after `verdict`.
async fn smtp(tcp: TcpStream, mute_at: &'static str, verdict: Duration) {
    let Ok(stream) = tls().accept(tcp).await else {
        return;
    };
    let mut stream = BufReader::new(stream);
    let _ = stream.write_all(b"220 ready\r\n").await;
    let mut in_mail = false;
    let mut line = String::new();
    while stream.read_line(&mut line).await.unwrap_or(0) > 0 {
        let command = line.trim_end().to_owned();
        line.clear();
        if in_mail && command != "." {
            continue;
        }
        if command.starts_with(mute_at) {
            silent_for_good().await;
        }
        let answer = match command.as_str() {
            "." => {
                tokio::time::sleep(verdict).await;
                in_mail = false;
                "250 accepted\r\n"
            }
            "DATA" => {
                in_mail = true;
                "354 go on\r\n"
            }
            _ if command.starts_with("EHLO") => "250-localhost\r\n250 AUTH PLAIN\r\n",
            _ if command.starts_with("AUTH") => "235 welcome\r\n",
            _ => "250 ok\r\n",
        };
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.flush().await;
    }
}

async fn send_mail(mute_at: &'static str, verdict: Duration) -> Result<(), ProtocolError> {
    let (port, _) = server(move |tcp, _, _| smtp(tcp, mute_at, verdict)).await;
    let backend = mail_server(1, port);
    let to = ["b@example.org".to_owned()];
    within(backend.send(b"Subject: x\r\n\r\nHello\r\n", "a@example.org", &to)).await
}

#[tokio::test]
async fn sending_does_not_wait_without_end() {
    let sent = send_mail("RCPT", Duration::ZERO).await;
    assert!(is_unreachable(&sent), "{sent:?}");
}

/// Giving up here would send the mail a second time.
#[tokio::test]
async fn the_verdict_on_a_mail_may_take_longer() {
    send_mail("nothing", 3 * SILENCE).await.expect("sent");
}

/// How the first connection asked for `mute_at` behaves.
#[derive(Clone, Copy)]
enum Fault {
    /// Not a word.
    Silent,
    /// Headers and half of the body, then nothing.
    HalfABody,
    /// All of it, in ten pieces, together far longer than the limit.
    Slow,
}

/// One request per connection; the first one for `mute_at` has a fault.
async fn jmap(mut tcp: TcpStream, asked: Asked, mute_at: &'static str, fault: Fault) {
    let mut request = vec![0; 16 * 1024];
    let length = tcp.read(&mut request).await.unwrap_or(0);
    let request = String::from_utf8_lossy(&request[..length]).into_owned();
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    asked.lock().expect("lock").push(path.clone());
    let faulty = path.starts_with(mute_at) && count(&asked, mute_at) == 1;
    let body = match path.as_str() {
        "/.well-known/jmap" => {
            r#"{"primaryAccounts":{"urn:ietf:params:jmap:mail":"a"},"apiUrl":"/api","uploadUrl":"/upload","eventSourceUrl":"/push","capabilities":{}}"#
        }
        _ => r#"{"methodResponses":[["Mailbox/get",{"list":[]},"0"]]}"#,
    };
    if faulty && matches!(fault, Fault::Silent) {
        silent_for_good().await;
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = tcp.write_all(head.as_bytes()).await;
    if !faulty {
        let _ = tcp.write_all(body.as_bytes()).await;
        return;
    }
    let pieces = body.as_bytes().chunks(body.len().div_ceil(10));
    for (index, piece) in pieces.enumerate() {
        if index == 5 && matches!(fault, Fault::HalfABody) {
            silent_for_good().await;
        }
        let _ = tcp.write_all(piece).await;
        tokio::time::sleep(SILENCE / 2).await;
    }
}

async fn jmap_server(mute_at: &'static str, fault: Fault) -> (JmapBackend, Asked) {
    let (port, asked) = server(move |tcp, _, asked| jmap(tcp, asked, mute_at, fault)).await;
    let backend = JmapBackend::new(
        format!("http://127.0.0.1:{port}"),
        "me".to_owned(),
        "any".to_owned(),
    );
    (backend.with_silence(SILENCE), asked)
}

#[tokio::test]
async fn jmap_asks_again_when_no_answer_comes() {
    for mute_at in ["/.well-known/jmap", "/api"] {
        for fault in [Fault::Silent, Fault::HalfABody] {
            let (backend, asked) = jmap_server(mute_at, fault).await;
            within(backend.folders()).await.expect("folders");
            assert_eq!(count(&asked, mute_at), 2);
        }
    }
}

#[tokio::test]
async fn a_slow_jmap_answer_gets_through() {
    let (backend, asked) = jmap_server("/api", Fault::Slow).await;
    let begun = Instant::now();
    within(backend.folders()).await.expect("folders");
    assert!(begun.elapsed() > 3 * SILENCE);
    assert_eq!(count(&asked, "/api"), 1, "in one go");
}

/// The watcher connects anew after the error, with its own pauses.
#[tokio::test]
async fn the_jmap_notifier_does_not_connect_without_end() {
    let (backend, _) = jmap_server("/push", Fault::Silent).await;
    let notifier = within(backend.notifier("INBOX")).await;
    assert!(matches!(notifier, Err(ProtocolError::Unreachable(_))));
    let again = within(backend.notifier("INBOX")).await;
    assert!(again.expect("up").is_some());
}

#[tokio::test]
async fn a_silent_jmap_upload_is_not_repeated() {
    let (backend, asked) = jmap_server("/upload", Fault::Silent).await;
    let stored = within(backend.append("a", b"Subject: x\r\n\r\n", 0, &[])).await;
    assert!(is_unreachable(&stored), "{stored:?}");
    assert_eq!(count(&asked, "/upload"), 1);
}
