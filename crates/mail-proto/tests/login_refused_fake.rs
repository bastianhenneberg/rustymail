//! A refused password, as a person reads it (#11978) — over IMAP, SMTP and
//! JMAP, against fake servers that repeat the password in their answer.
#![cfg(feature = "test-support")]

use std::sync::Arc;

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{
    AccountBackend, AuthMethod, OutgoingServer, ProtocolError, ServerAccess, TlsMode,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const SECRET: &str = "geheim-7311";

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

/// What the IMAP server does with a LOGIN; `None`: it hangs up.
type Login = Option<&'static str>;

#[derive(Clone, Copy)]
enum Kind {
    Imap(Login),
    Smtp,
    Http,
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(stream: S, kind: Kind) {
    let mut stream = BufReader::new(stream);
    let banner = match kind {
        Kind::Imap(_) => "* OK ready\r\n",
        Kind::Smtp => "220 ready\r\n",
        Kind::Http => "",
    };
    let _ = stream.write_all(banner.as_bytes()).await;
    let _ = stream.flush().await;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let line = line.trim_end();
        let answer = match kind {
            Kind::Imap(login) => {
                let (tag, command) = line.split_once(' ').unwrap_or((line, ""));
                if command.starts_with("LOGIN") {
                    let Some(answer) = login else { return };
                    format!("{tag} {answer}\r\n")
                } else if command.starts_with("LIST") {
                    format!("* LIST () \"/\" \"INBOX\"\r\n{tag} OK\r\n")
                } else {
                    format!("{tag} OK\r\n")
                }
            }
            Kind::Smtp if line.starts_with("EHLO") => "250-localhost\r\n250 AUTH PLAIN\r\n".into(),
            Kind::Smtp if line.starts_with("AUTH") => {
                format!("535 5.7.8 {SECRET} is wrong\r\n")
            }
            Kind::Smtp => "221 bye\r\n".into(),
            Kind::Http if line.is_empty() => {
                "HTTP/1.1 401 x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
            }
            Kind::Http => continue,
        };
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.flush().await;
    }
}

async fn server(kind: Kind) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                if matches!(kind, Kind::Http) {
                    serve(tcp, kind).await;
                } else if let Ok(stream) = tls().accept(tcp).await {
                    serve(stream, kind).await;
                }
            });
        }
    });
    port
}

async fn error_after(login: Login) -> ProtocolError {
    let server_of = |port| OutgoingServer {
        host: "localhost".into(),
        port,
        tls_mode: TlsMode::Tls,
    };
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port: server(Kind::Imap(login)).await,
        username: "eva".into(),
        secret: SECRET.into(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: Some(server_of(server(Kind::Smtp).await)),
    })
    .check_connection()
    .await
    .expect_err("refused")
}

fn refused_with(error: ProtocolError, text: &str) {
    match error {
        ProtocolError::LoginRejected(told) => assert_eq!(told, text),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_refused_password_is_told_in_a_sentence() {
    refused_with(
        error_after(Some("NO [AUTHENTICATIONFAILED] geheim-7311 is wrong")).await,
        &mail_texts::proto_credentials_refused_answer("… is wrong"),
    );
    // IMAP lets them in, the outgoing server does not.
    refused_with(
        error_after(Some("OK")).await,
        &mail_texts::proto_credentials_refused_answer("… is wrong"),
    );
    let port = server(Kind::Http).await;
    let jmap = JmapBackend::new(
        format!("http://127.0.0.1:{port}/"),
        "eva".into(),
        SECRET.into(),
    );
    refused_with(
        jmap.folders().await.expect_err("refused"),
        mail_texts::proto_credentials_refused(),
    );
}

/// Otherwise a network dropout would mean "check your password".
#[tokio::test]
async fn a_line_that_breaks_and_a_busy_server_are_no_refusal() {
    for login in [None, Some("NO [UNAVAILABLE] try again later")] {
        let error = error_after(login).await;
        assert!(matches!(error, ProtocolError::Unreachable(_)), "{error:?}");
    }
}
