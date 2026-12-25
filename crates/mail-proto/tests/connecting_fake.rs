//! A connection that hangs since the app was in the background (Bug #2020):
//! the fake server takes the first connection and never answers it, which is
//! what a lost SYN looks like from inside. Every later one is served.
#![cfg(feature = "test-support")]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{AccountBackend, AuthMethod, ProtocolError, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

/// Longer than an attempt has to be waiting before it begins anew.
const HANGING: Duration = Duration::from_millis(2300);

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

/// Port and number of connections so far; the first one is never answered.
async fn server<F>(serve: impl Fn(TcpStream) -> F + Send + 'static) -> (u16, Arc<AtomicU32>)
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    let count = Arc::new(AtomicU32::new(0));
    let counted = count.clone();
    tokio::spawn(async move {
        let mut hanging = Vec::new();
        while let Ok((tcp, _)) = listener.accept().await {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                hanging.push(tcp);
            } else {
                tokio::spawn(serve(tcp));
            }
        }
    });
    (port, count)
}

async fn imap(tcp: TcpStream) {
    let Ok(stream) = tls().accept(tcp).await else {
        return;
    };
    let mut stream = BufReader::new(stream);
    let _ = stream.write_all(b"* OK ready\r\n").await;
    let mut line = String::new();
    while stream.read_line(&mut line).await.unwrap_or(0) > 0 {
        let (tag, command) = line.trim_end().split_once(' ').expect("tag");
        let answer = match command {
            "CAPABILITY" => "* CAPABILITY IMAP4rev1 IDLE\r\n",
            _ if command.starts_with("LIST") => "* LIST () \"/\" INBOX\r\n",
            _ if command.starts_with("EXAMINE") => "* 0 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n",
            _ => "",
        };
        let answer = format!("{answer}{tag} OK done\r\n");
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.flush().await;
        line.clear();
    }
}

fn imap_backend(port: u16) -> ImapBackend {
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: "me".to_owned(),
        secret: "any".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

/// A JMAP server that knows its session document and one empty answer.
async fn jmap(mut tcp: TcpStream) {
    let mut request = vec![0; 16 * 1024];
    let length = tcp.read(&mut request).await.unwrap_or(0);
    let request = String::from_utf8_lossy(&request[..length]);
    let body = if request.starts_with("GET /.well-known/jmap") {
        r#"{"primaryAccounts":{"urn:ietf:params:jmap:mail":"a"},"apiUrl":"/jmap/","capabilities":{}}"#
    } else {
        r#"{"methodResponses":[["Mailbox/get",{"list":[]},"0"]]}"#
    };
    let answer = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tcp.write_all(answer.as_bytes()).await;
}

#[tokio::test]
async fn the_imap_notifier_connects_anew() {
    let (port, connections) = server(imap).await;
    let backend = imap_backend(port);
    let notifier = backend.notifier("INBOX");
    tokio::pin!(notifier);
    assert!(tokio::time::timeout(HANGING, &mut notifier).await.is_err());

    backend.restart_connecting();
    let notifier = tokio::time::timeout(Duration::from_secs(10), notifier)
        .await
        .expect("still hanging")
        .expect("connected");
    assert!(notifier.is_some());
    assert_eq!(connections.load(Ordering::SeqCst), 2);
}

/// The kept session is locked while it connects: everybody waits with it.
#[tokio::test]
async fn whoever_waits_for_the_session_gets_it() {
    let (port, _) = server(imap).await;
    let backend = imap_backend(port);
    let both = async { tokio::join!(backend.folders(), backend.folders()) };
    tokio::pin!(both);
    assert!(tokio::time::timeout(HANGING, &mut both).await.is_err());

    backend.restart_connecting();
    let (first, second) = tokio::time::timeout(Duration::from_secs(10), both)
        .await
        .expect("still hanging");
    first.expect("folders");
    second.expect("folders");
}

#[tokio::test]
async fn a_silent_imap_server_is_given_up() {
    let (port, _) = server(imap).await;
    let backend = imap_backend(port).with_connect_timeout(Duration::from_millis(200));
    let answer = tokio::time::timeout(Duration::from_secs(10), backend.folders())
        .await
        .expect("no deadline");
    assert!(matches!(answer, Err(ProtocolError::Unreachable(_))));
    // And the next one gets through.
    let backend = backend.with_connect_timeout(Duration::from_secs(10));
    backend.folders().await.expect("folders");
}

#[tokio::test]
async fn jmap_connects_anew() {
    let (port, connections) = server(jmap).await;
    let backend = JmapBackend::new(
        format!("http://127.0.0.1:{port}"),
        "me".to_owned(),
        "any".to_owned(),
    );
    let folders = backend.folders();
    tokio::pin!(folders);
    assert!(tokio::time::timeout(HANGING, &mut folders).await.is_err());

    backend.restart_connecting();
    tokio::time::timeout(Duration::from_secs(10), folders)
        .await
        .expect("still hanging")
        .expect("folders");
    assert_eq!(connections.load(Ordering::SeqCst), 3, "hung, session, call");
}
