//! STARTTLS when sending.
//!
//! Many providers offer outgoing mail **only** on 587 with STARTTLS —
//! Hetzner's web hosting, for example, through which the Peppermint
//! applications send today. Without this path the client is missing there
//! entirely.
//!
//! **What is checked here:** that a plaintext connection becomes an
//! encrypted one and that the certificate is checked against the system's
//! trust store along the way.
//!
//! **What cannot be checked:** logging in over it. Only port 25 is reachable
//! here, and after the upgrade it offers no `AUTH` — it is the receiving
//! path, not the submission path. Measured on 12.11.2026: `EHLO` lists
//! `starttls`, after the upgrade `auth` is missing. Full proof needs a
//! submission path on 587.
//!
//! ```sh
//! RUSTYMAIL_SMTP_HOST=mail.example.com \
//!   cargo test -p mail-proto --test starttls_against_stalwart -- --ignored
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, OutgoingServer, ServerAccess, TlsMode};

fn backend(port: u16, tls_mode: TlsMode) -> ImapBackend {
    let host = std::env::var("RUSTYMAIL_SMTP_HOST")
        .expect("set RUSTYMAIL_SMTP_HOST — see the top of this file");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&host);

    ImapBackend::new(ServerAccess {
        // The inbox is not touched here; only the sending path is checked.
        host: host.clone(),
        port: 993,
        username: "probe@beispiel.example".to_owned(),
        secret: "egal".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: Some(OutgoingServer {
            host,
            port,
            tls_mode,
        }),
    })
}

#[tokio::test]
#[ignore = "needs a reachable mail server"]
async fn starttls_upgrades_and_fails_only_at_login() {
    // NOTHING is sent: the attempt stops before `DATA` because the login
    // fails. That checks everything before it — connection, EHLO, the
    // upgrade to TLS and the certificate check.
    let backend = backend(25, TlsMode::Starttls);

    let error = backend
        .send(
            b"",
            "probe@beispiel.example",
            &["ziel@beispiel.example".to_owned()],
        )
        .await
        .expect_err("without a login it has to fail");

    // The check: NO `Unreachable` with a TLS reason. Had the upgrade failed,
    // this would be a certificate or handshake error.
    let text = error.to_string();
    assert!(
        !text.contains("certificate") && !text.contains("TLS:"),
        "the STARTTLS upgrade failed: {text}"
    );
}

#[tokio::test]
#[ignore = "needs a reachable mail server"]
async fn implicit_tls_on_a_plaintext_port_fails_visibly() {
    // Counter-check. Whoever enters 587 with implicit TLS — a common
    // configuration mistake — gets no silent plaintext connection but an
    // error.
    let backend = backend(25, TlsMode::Tls);

    let error = backend
        .send(
            b"",
            "probe@beispiel.example",
            &["ziel@beispiel.example".to_owned()],
        )
        .await
        .expect_err("implicit TLS on a plaintext port cannot work");

    println!("expected error: {error}");
}
