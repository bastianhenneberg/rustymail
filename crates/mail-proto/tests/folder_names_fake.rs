//! Folder names with umlauts over IMAP (bug #2021), against a fake server:
//! the readable name for the person, the server's own spelling for the server.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::role::folder_with_role;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const LIST: &str = "* LIST () \"/\" INBOX\r\n\
    * LIST () \"/\" \"Kunden\"\r\n\
    * LIST () \"/\" \"Kunden/M&APw-ller\"\r\n\
    * LIST () \"/\" \"Kunden/&AMQ-rger &- Co\"\r\n\
    * LIST () \"/\" \"B&APw-ro/Alt\"\r\n\
    * LIST () \"/\" \"Entw&APw-rfe\"\r\n\
    * LIST () \"/\" \"Gel&APY-schte Elemente\"\r\n\
    * LIST () \"/\" \"R&D-Team\"\r\n";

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

/// Answers LIST with [`LIST`] and says yes to everything else. The second
/// value collects what was created or subscribed.
async fn server() -> (ImapBackend, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    let commands: Arc<Mutex<Vec<String>>> = Arc::default();
    let transcript = commands.clone();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let transcript = transcript.clone();
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                let _ = stream.write_all(b"* OK ready\r\n").await;
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let (tag, command) = line.trim_end().split_once(' ').expect("command");
                    if command.starts_with("CREATE") || command.starts_with("SUBSCRIBE") {
                        transcript.lock().unwrap().push(command.to_owned());
                    }
                    let list = if command.starts_with("LIST") {
                        LIST
                    } else {
                        ""
                    };
                    let _ = stream
                        .write_all(format!("{list}{tag} OK done\r\n").as_bytes())
                        .await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".into(),
        port,
        username: "test".into(),
        secret: "geheim".into(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    });
    (backend, commands)
}

#[tokio::test]
async fn the_name_is_readable_and_the_path_stays_as_the_server_wrote_it() {
    let (backend, _) = server().await;
    let folders = backend.folders().await.expect("folders");
    let seen: Vec<_> = folders
        .iter()
        .map(|folder| {
            (
                folder.name.as_str(),
                folder.path.as_str(),
                folder.parent.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("INBOX", "INBOX", None),
            ("Kunden", "Kunden", None),
            ("Müller", "Kunden/M&APw-ller", Some("Kunden")),
            ("Ärger & Co", "Kunden/&AMQ-rger &- Co", Some("Kunden")),
            ("Alt", "B&APw-ro/Alt", Some("B&APw-ro")),
            ("Entwürfe", "Entw&APw-rfe", None),
            ("Gelöschte Elemente", "Gel&APY-schte Elemente", None),
            ("R&D-Team", "R&D-Team", None),
        ]
    );
}

/// Without SPECIAL-USE only the name tells, and it has an umlaut in German.
#[tokio::test]
async fn drafts_and_trash_are_recognised_by_their_german_names() {
    let (backend, _) = server().await;
    let folders = backend.folders().await.expect("folders");
    assert_eq!(
        folder_with_role(&folders, "drafts").as_deref(),
        Some("Entw&APw-rfe")
    );
    assert_eq!(
        folder_with_role(&folders, "trash").as_deref(),
        Some("Gel&APY-schte Elemente")
    );
}

#[tokio::test]
async fn a_new_folder_is_named_in_the_servers_spelling() {
    let (backend, commands) = server().await;
    let folders = backend.folders().await.expect("folders");
    let parent = folders
        .iter()
        .find(|folder| folder.path == "Kunden/M&APw-ller")
        .expect("parent");
    for name in ["2024", "Verträge & Co"] {
        backend
            .create_folder_below(parent, name)
            .await
            .expect("create");
    }
    assert_eq!(
        *commands.lock().unwrap(),
        [
            "CREATE \"Kunden/M&APw-ller/2024\"",
            "SUBSCRIBE \"Kunden/M&APw-ller/2024\"",
            "CREATE \"Kunden/M&APw-ller/Vertr&AOQ-ge &- Co\"",
            "SUBSCRIBE \"Kunden/M&APw-ller/Vertr&AOQ-ge &- Co\"",
        ]
    );
}
