//! XOAUTH2 against the real Stalwart.
//!
//! The successful login is now checked by `oauth_gegen_greenmail` in
//! mail-core: since the credentials are sent on the same line (SASL-IR),
//! GreenMail accepts them. Stalwart handles both forms (measured on
//! 12.11.2026); what stays here is the real certificate and the real
//! rejection.
//!
//! Why not against a mock: a home-made IMAP server ends up checking our own
//! understanding of the protocol, not the server's. The first version of
//! this test did exactly that — and hung.
//!
//! **What this test shows:** TLS against a real certificate, the negotiation
//! of `AUTHENTICATE XOAUTH2`, the handling of the empty challenge and the
//! translation of the rejection into `LoginRejected`.
//! **What it cannot show:** a successful login — that needs a real OAuth
//! token, which requires a registered application at Google or Microsoft.
//!
//! ```sh
//! RUSTYMAIL_IMAP_HOST=mail.example.com RUSTYMAIL_IMAP_USER=post@example.com \
//!   cargo test -p mail-proto --test xoauth2_against_stalwart -- --ignored
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};

fn access(secret: &str, auth_method: AuthMethod) -> ServerAccess {
    let host = std::env::var("RUSTYMAIL_IMAP_HOST")
        .expect("set RUSTYMAIL_IMAP_HOST — see the top of this file");
    // Whoever sets the variable means this server.
    mail_proto::test_net::allow_host(&host);
    ServerAccess {
        host,
        port: 993,
        username: std::env::var("RUSTYMAIL_IMAP_USER").expect("set RUSTYMAIL_IMAP_USER"),
        secret: secret.to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method,
        send: None,
    }
}

#[tokio::test]
#[ignore = "needs a reachable real IMAP server"]
async fn an_invalid_token_arrives_as_a_login_error() {
    // The path up to here is the actual check: TLS with certificate
    // validation against the system store, `AUTHENTICATE XOAUTH2`, the empty
    // challenge, the response in the prescribed format — and only at the very
    // end the rejection.
    //
    // For the UI the KIND of error matters: only for `LoginRejected` does it
    // show "log in again" instead of "try again later". To the server an
    // expired token looks just like this made-up one.
    let backend = ImapBackend::new(access("kein-gueltiges-token", AuthMethod::XOauth2));

    let error = backend.folders().await.expect_err("must fail");
    assert!(
        matches!(error, mail_proto::ProtocolError::LoginRejected(_)),
        "wrong kind of error — the UI would then show the wrong thing: {error:?}"
    );
}

#[tokio::test]
#[ignore = "needs a reachable real IMAP server"]
async fn a_wrong_password_is_reported_differently_from_an_outage() {
    // Counter-check with password login, so that both paths return the same
    // kind of error.
    let backend = ImapBackend::new(access("falsch", AuthMethod::Password));

    let error = backend.folders().await.expect_err("must fail");
    assert!(
        matches!(error, mail_proto::ProtocolError::LoginRejected(_)),
        "wrong kind of error: {error:?}"
    );
}
