//! What a person reads when the password is wrong (#11978), against a real
//! server.
//!
//! ```sh
//! RUSTYMAIL_REFUSED_IMAPS=18501 RUSTYMAIL_REFUSED_USER=block \
//!   cargo test -p mail-proto --features test-support \
//!   --test login_refused_against_servers -- --ignored --nocapture
//! ```
#![cfg(feature = "test-support")]

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ProtocolError, ServerAccess, TlsMode};

const WRONG: &str = "wrong\"pass\\word-7311";

#[tokio::test]
#[ignore = "needs a mail server"]
async fn a_wrong_password_is_told_in_a_sentence() {
    let setting = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name}"));
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port: setting("RUSTYMAIL_REFUSED_IMAPS").parse().expect("port"),
        username: setting("RUSTYMAIL_REFUSED_USER"),
        secret: WRONG.into(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    });
    let error = backend.folders().await.expect_err("a wrong password");
    println!("{error}");
    assert!(
        matches!(error, ProtocolError::LoginRejected(_)),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(text.contains(mail_texts::proto_credentials_refused().trim_end_matches('.')));
    for raw in [
        "code:",
        "info:",
        "Some(",
        "None",
        "7311",
        "AUTHENTICATIONFAILED",
    ] {
        assert!(!text.contains(raw), "{text}");
    }
}
