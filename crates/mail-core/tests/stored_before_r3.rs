//! A data directory and keyring written by the core before the English
//! rename (#11774, R3, at 8533d32) must still read the same.
//!
//! `fixtures/before_r3` was made once with that old core: two accounts
//! (IMAP with a password, JMAP with XOAUTH2), an HTML signature, the
//! formatted compose mode, the assistant set to Anthropic with a key and a
//! consent, and one sender allowed to load remote content. The keyring
//! next to it holds the entries the old core wrote, under their old keys.
mod support;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mail_core::*;
use support::{PocketKeyring, Recorder};

const IMAP: &str = "f563966b-5906-43f6-ab5c-f66716c2a269";
const JMAP: &str = "88bdd84b-d041-427b-9415-e44430c872c7";

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/before_r3"
    ))
}

/// A copy, so the test never writes into the fixture.
fn open_copy(dir: &Path) -> (Arc<Core>, Arc<PocketKeyring>) {
    std::fs::copy(
        fixture().join("data/postfach.sqlite3"),
        dir.join("postfach.sqlite3"),
    )
    .expect("copy database");
    let entries: HashMap<String, String> = serde_json::from_str(
        &std::fs::read_to_string(fixture().join("keyring.json")).expect("read keyring"),
    )
    .expect("parse keyring");
    let keyring = Arc::new(PocketKeyring(Mutex::new(entries)));
    let core = Core::new(
        CoreConfig {
            data_dir: dir.to_string_lossy().into(),
        },
        keyring.clone(),
        Arc::new(Recorder::default()),
    )
    .expect("core");
    (core, keyring)
}

fn stored_connection(dir: &Path, account_id: &str) -> serde_json::Value {
    let store = mail_store::Store::open(&dir.join("postfach.sqlite3")).expect("store");
    let row = store
        .account(account_id)
        .expect("read account")
        .expect("account exists");
    serde_json::from_str(&row.server_access_json.expect("connection json")).expect("json")
}

#[tokio::test]
async fn data_written_before_the_rename_still_reads() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (core, keyring) = open_copy(dir.path());

    let mut accounts = core.accounts().await.expect("accounts");
    accounts.sort_by(|a, b| a.address.cmp(&b.address));
    let addresses: Vec<_> = accounts.iter().map(|a| a.address.as_str()).collect();
    assert_eq!(addresses, ["du@example.com", "ich@example.org"]);

    let imap = core
        .account_settings(IMAP.into())
        .await
        .expect("imap settings");
    assert_eq!(imap.label, "Arbeit");
    assert_eq!(imap.address, "ich@example.org");
    assert_eq!(imap.sender_name.as_deref(), Some("Ich Selbst"));
    assert_eq!(imap.protocol, MailProtocol::Imap);
    assert_eq!(
        imap.connection,
        ConnectionSettings {
            host: "imap.example.org".into(),
            port: 143,
            username: "ich".into(),
            tls_mode: TlsMode::Starttls,
            jmap_session: None,
            auth_method: AuthMethod::Password,
            provider: None,
            smtp_host: Some("smtp.example.org".into()),
            smtp_port: Some(587),
        }
    );

    let jmap = core
        .account_settings(JMAP.into())
        .await
        .expect("jmap settings");
    assert_eq!(jmap.protocol, MailProtocol::Jmap);
    assert_eq!(
        jmap.connection,
        ConnectionSettings {
            host: "mail.example.com".into(),
            port: 443,
            username: "du@example.com".into(),
            tls_mode: TlsMode::Tls,
            jmap_session: Some("https://mail.example.com/.well-known/jmap".into()),
            auth_method: AuthMethod::XOauth2,
            provider: Some(Provider::Microsoft),
            smtp_host: None,
            smtp_port: None,
        }
    );

    let signature = core.signature(IMAP.into()).await.expect("signature");
    assert_eq!(signature.kind, SignatureKind::Html);
    assert_eq!(signature.html.as_deref(), Some("<p>Gruß<br><b>Ich</b></p>"));
    assert!(
        core.compose_format(IMAP.into())
            .await
            .expect("compose format")
    );

    assert_eq!(
        core.assistant_setting().expect("assistant"),
        AssistantSource::Anthropic {
            model: "claude-test".into()
        }
    );
    assert!(core.assistant_has_key().expect("assistant key"));
    assert!(
        core.assistant_consent(IMAP.into())
            .expect("consent")
            .is_some()
    );
    assert_eq!(
        core.remote_content_permissions()
            .await
            .expect("permissions"),
        ["eva@example.org"]
    );

    // An edit writes the stored JSON again; it must keep the old keys, or
    // an older app on another device of the same data could not read it.
    core.edit_account(
        IMAP.into(),
        AccountChange {
            label: imap.label.clone(),
            address: imap.address.clone(),
            sender_name: imap.sender_name.clone(),
            protocol: imap.protocol.clone(),
            connection: ConnectionSettings {
                port: 993,
                tls_mode: TlsMode::Tls,
                ..imap.connection.clone()
            },
            secret: None,
        },
    )
    .await
    .expect("edit account");
    drop(core);
    let json = stored_connection(dir.path(), IMAP);
    let mut keys: Vec<_> = json.as_object().expect("object").keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "anbieter",
            "anmeldeart",
            "benutzer",
            "host",
            "jmap_sitzung",
            "port",
            "smtp_host",
            "smtp_port",
            "verschluesselung",
        ]
    );
    assert_eq!(json["anmeldeart"], "Passwort");
    assert_eq!(json["port"], 993);

    // The secrets stay under the keys the old core wrote, and nothing new
    // was added next to them.
    let mut keys: Vec<_> = keyring.0.lock().expect("keyring").keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "assistent:anthropic".to_owned(),
            format!("konto:{JMAP}:zugang"),
            format!("konto:{IMAP}:zugang"),
        ]
    );
}
