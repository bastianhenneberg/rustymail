//! Emptying the trash against a fake IMAP server that keeps its messages and
//! `\Deleted` marks — without network.
//!
//! GreenMail supports UIDPLUS; what happens without it only a fake can show.
#![cfg(feature = "test-support")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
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

/// The trash, UIDVALIDITY 7: UID and whether it is marked `\Deleted`.
#[derive(Default)]
struct Trash {
    messages: BTreeMap<u32, bool>,
    uidplus: bool,
    /// EXPUNGE answers OK and does nothing.
    stubborn: bool,
    commands: Vec<String>,
}

fn in_set(set: &str, uid: u32) -> bool {
    set.split(',').any(|part| {
        let (from, to) = part.split_once(':').unwrap_or((part, part));
        (from.parse().expect("UID")..=to.parse().expect("UID")).contains(&uid)
    })
}

impl Trash {
    fn answer(&mut self, tag: &str, command: &str) -> String {
        let command = command.to_ascii_uppercase();
        let words: Vec<&str> = command.split(' ').collect();
        let mut untagged = String::new();
        match words.as_slice() {
            ["CAPABILITY"] => {
                let uidplus = if self.uidplus { " UIDPLUS" } else { "" };
                untagged = format!("* CAPABILITY IMAP4rev1{uidplus}\r\n");
            }
            ["SELECT", ..] => {
                untagged = format!(
                    "* {} EXISTS\r\n* OK [UIDVALIDITY 7] valid\r\n",
                    self.messages.len()
                );
            }
            ["UID", "STORE", set, change, _] => {
                for (uid, marked) in &mut self.messages {
                    if in_set(set, *uid) {
                        *marked = change.starts_with('+');
                    }
                }
            }
            ["UID", "EXPUNGE", set] if !self.stubborn => {
                self.messages
                    .retain(|uid, marked| !(*marked && in_set(set, *uid)));
            }
            ["EXPUNGE"] if !self.stubborn => self.messages.retain(|_, marked| !*marked),
            ["UID", "SEARCH", key @ ..] => {
                let hits: String = self
                    .messages
                    .iter()
                    .filter(|(uid, marked)| match key {
                        ["DELETED"] => **marked,
                        ["UID", set] => in_set(set, **uid),
                        other => panic!("unexpected search {other:?}"),
                    })
                    .map(|(uid, _)| format!(" {uid}"))
                    .collect();
                untagged = format!("* SEARCH{hits}\r\n");
            }
            _ => {}
        }
        self.commands.push(command);
        format!("{untagged}{tag} OK done\r\n")
    }
}

async fn serve(trash: Arc<Mutex<Trash>>) -> ImapBackend {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let trash = trash.clone();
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
                    let Some((tag, command)) = line.trim_end().split_once(' ') else {
                        return;
                    };
                    let answer = trash.lock().expect("trash").answer(tag, command);
                    let _ = stream.write_all(answer.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: "ich".to_owned(),
        secret: "egal".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    })
}

/// UIDs 1 to 5; 4 and 5 arrived after the question, and another program has
/// marked 5 as deleted.
fn trash(uidplus: bool) -> Arc<Mutex<Trash>> {
    Arc::new(Mutex::new(Trash {
        messages: [(1, false), (2, true), (3, false), (4, false), (5, true)].into(),
        uidplus,
        ..Trash::default()
    }))
}

fn asked() -> Vec<String> {
    ["1", "2", "3"].map(str::to_owned).to_vec()
}

fn messages(trash: &Arc<Mutex<Trash>>) -> Vec<(u32, bool)> {
    let trash = trash.lock().expect("trash");
    trash.messages.iter().map(|(u, m)| (*u, *m)).collect()
}

fn has(trash: &Arc<Mutex<Trash>>, command: &str) -> bool {
    let trash = trash.lock().expect("trash");
    trash.commands.iter().any(|sent| sent == command)
}

#[tokio::test]
async fn with_uidplus_exactly_the_asked_ones_go() {
    let trash = trash(true);
    let backend = serve(trash.clone()).await;
    let deletion = backend
        .delete_from_trash("Trash", Some(7), &asked())
        .await
        .expect("delete")
        .expect("same epoch");
    assert_eq!(deletion.gone, asked());
    assert_eq!(deletion.refused, None);
    assert_eq!(messages(&trash), [(4, false), (5, true)]);
    assert!(has(&trash, "UID EXPUNGE 1:3"));
    assert!(!has(&trash, "EXPUNGE"));
}

/// The bare EXPUNGE would take UID 5 along.
#[tokio::test]
async fn without_uidplus_what_others_marked_survives_with_its_mark() {
    let trash = trash(false);
    let backend = serve(trash.clone()).await;
    let deletion = backend
        .delete_from_trash("Trash", Some(7), &asked())
        .await
        .expect("delete")
        .expect("same epoch");
    assert_eq!(deletion.gone, asked());
    assert_eq!(messages(&trash), [(4, false), (5, true)]);
    assert!(has(&trash, "EXPUNGE"));
}

#[tokio::test]
async fn in_another_epoch_nothing_is_touched() {
    let trash = trash(true);
    let backend = serve(trash.clone()).await;
    let deletion = backend
        .delete_from_trash("Trash", Some(6), &asked())
        .await
        .expect("answer");
    assert_eq!(deletion, None);
    assert_eq!(messages(&trash).len(), 5);
    assert!(!has(&trash, "UID STORE 1:3 +FLAGS.SILENT (\\DELETED)"));
}

#[tokio::test]
async fn an_ok_without_a_deletion_is_not_believed() {
    let trash = trash(true);
    trash.lock().expect("trash").stubborn = true;
    let backend = serve(trash.clone()).await;
    let deletion = backend
        .delete_from_trash("Trash", Some(7), &asked())
        .await
        .expect("answer")
        .expect("same epoch");
    assert!(deletion.gone.is_empty());
    assert!(deletion.refused.is_some());
}
