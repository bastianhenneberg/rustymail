//! No way out of a test build leads to a foreign machine (#11844): every
//! protocol refuses the host before connecting, and the message names it.
//!
//! The hosts here are reserved names and addresses (RFC 2606, RFC 5737,
//! RFC 3849). They must never be reached; each call has to fail at once.

use std::time::Duration;

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::oauth::ProviderConfig;
use mail_proto::{
    AccountBackend, AuthMethod, OutgoingServer, ProtocolError, ServerAccess, TlsMode,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const FOREIGN: &str = "mail.example.org";

fn access(host: &str, send: Option<OutgoingServer>) -> ServerAccess {
    ServerAccess {
        host: host.into(),
        port: 993,
        username: "ich".into(),
        secret: "x".into(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send,
    }
}

/// Fails unless the call was refused by the guard, quickly, for `host`.
async fn refused<T>(host: &str, call: impl Future<Output = Result<T, ProtocolError>>) {
    let error = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("refused at once, not after a timeout")
        .err()
        .expect("a foreign host must be refused");
    let text = error.to_string();
    assert!(
        text.contains(&format!("refused to connect to {host};")),
        "the message must name {host}: {text}"
    );
}

#[tokio::test]
async fn imap_refuses_a_foreign_host() {
    let backend = ImapBackend::new(access(FOREIGN, None));
    refused(FOREIGN, backend.folders()).await;
}

#[tokio::test]
async fn smtp_refuses_a_foreign_host() {
    let send = OutgoingServer {
        host: FOREIGN.into(),
        port: 465,
        tls_mode: TlsMode::Tls,
    };
    // Reading would be allowed: only the outgoing server is foreign.
    let backend = ImapBackend::new(access("127.0.0.1", Some(send)));
    refused(
        FOREIGN,
        backend.send(b"x", "ich@example.org", &["du@example.org".into()]),
    )
    .await;
}

#[tokio::test]
async fn jmap_refuses_foreign_names_and_addresses() {
    for (url, host) in [
        ("https://mail.example.org", FOREIGN),
        ("http://192.0.2.1:8080", "192.0.2.1"),
        ("https://192.0.2.1", "192.0.2.1"),
        ("http://[2001:db8::1]", "2001:db8::1"),
    ] {
        let backend = JmapBackend::new(url.into(), "ich".into(), "x".into());
        refused(host, backend.folders()).await;
    }
}

#[tokio::test]
async fn images_refuse_a_foreign_host() {
    refused(
        FOREIGN,
        mail_proto::image::fetch("https://mail.example.org/logo.png"),
    )
    .await;
}

#[tokio::test]
async fn the_login_service_refuses_a_foreign_host() {
    let provider = ProviderConfig {
        id: "kennung".into(),
        secret: None,
        authorization_endpoint: "https://mail.example.org/anmelden".into(),
        token_endpoint: "https://mail.example.org/token".into(),
        scopes: String::new(),
        required_scope: None,
        extra_params: Vec::new(),
    };
    refused(FOREIGN, mail_proto::oauth::refresh(&provider, "r")).await;
}

/// The local server is allowed, the place it redirects to is not.
#[tokio::test]
async fn a_redirect_does_not_lead_out() {
    for (location, host) in [
        ("http://mail.example.org/logo.png", FOREIGN),
        ("http://192.0.2.1/logo.png", "192.0.2.1"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
        let port = listener.local_addr().expect("address").port();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("connection");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).await.expect("request");
            let answer = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n"
            );
            stream.write_all(answer.as_bytes()).await.expect("answer");
        });
        let address = format!("http://127.0.0.1:{port}/logo.png");
        refused(host, mail_proto::image::fetch(&address)).await;
        server.await.expect("the local server was reached");
    }
}
