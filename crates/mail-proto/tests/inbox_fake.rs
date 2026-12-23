//! Der lückenlose Eingang (#11680) gegen nachgeahmte Server, ohne Netz: was
//! GreenMail und Stalwart nicht auf Zuruf zeigen. Ein abgelehnter Abruf, eine
//! Mail, die beim Blättern verschwindet, eine Fehlerseite statt der Mail.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::jmap::JmapBackend;
use mail_proto::{
    AccountBackend, AuthMethod, Location, ProtocolError, RawLookup, ServerAccess, TlsMode, checksum,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

#[test]
fn the_checksum_is_sha256() {
    assert_eq!(
        checksum(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

// --- IMAP -----------------------------------------------------------------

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
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(config))
}

/// Ein Ordner, UIDVALIDITY 1, mit den UIDs 3 und 7. UIDNEXT ist 12: Was
/// dazwischen lag, ist gelöscht. `fetch`: wie der Server FETCH beendet.
async fn imap(fetch: &'static str) -> (ImapBackend, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("Adresse").port();
    let commands: Arc<Mutex<Vec<String>>> = Arc::default();
    let transcript = commands.clone();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("Verbindung");
            let transcript = transcript.clone();
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                let _ = stream.write_all(b"* OK bereit\r\n").await;
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let (cursor, command) = line.trim_end().split_once(' ').expect("Befehl");
                    if command.starts_with("UID") {
                        transcript.lock().unwrap().push(command.to_owned());
                    }
                    let response = if command.starts_with("EXAMINE") {
                        format!(
                            "* 2 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n\
                             * OK [UIDNEXT 12] ok\r\n{cursor} OK fertig\r\n"
                        )
                    } else if let Some(question) = command.strip_prefix("UID SEARCH ") {
                        let matches_found = match question {
                            "ALL" => " 3 7",
                            // `n:*` nennt immer die höchste, auch unter n.
                            "UID 8:*" | "UID 7" => " 7",
                            _ => "",
                        };
                        format!("* SEARCH{matches_found}\r\n{cursor} OK fertig\r\n")
                    } else if command.starts_with("UID FETCH") {
                        format!("{cursor} {fetch}\r\n")
                    } else {
                        format!("{cursor} OK fertig\r\n")
                    };
                    let _ = stream.write_all(response.as_bytes()).await;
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

fn location(uid: &str, uidvalidity: u32) -> Location {
    Location {
        id: uid.into(),
        uidvalidity: Some(uidvalidity),
    }
}

#[tokio::test]
async fn imap_the_cursor_follows_the_highest_seen_uid() {
    let (backend, commands) = imap("OK fertig").await;
    let list = backend.ids("INBOX").await.expect("Kennungen");
    assert_eq!(list.ids, ["3", "7"]);
    assert_eq!(
        list.cursor.as_deref(),
        Some("8"),
        "nicht 12: 8 bis 11 hat der Server nie gezeigt"
    );

    let new_ids_result = backend.new_ids("INBOX", Some(1), "8").await;
    let new_ids_result = new_ids_result.expect("Runde").expect("gleicher Bestand");
    assert!(new_ids_result.ids.is_empty(), "7 liegt unter der Marke");
    assert_eq!(new_ids_result.cursor.as_deref(), Some("8"));

    // Steht UIDNEXT nicht über der Marke, reicht EXAMINE.
    commands.lock().unwrap().clear();
    let new_ids_result = backend.new_ids("INBOX", Some(1), "12").await;
    assert_eq!(
        new_ids_result.unwrap().unwrap().cursor.as_deref(),
        Some("12")
    );
    assert!(commands.lock().unwrap().is_empty());

    let other_validity = backend.new_ids("INBOX", Some(2), "8").await;
    assert_eq!(other_validity.expect("Runde"), None);
}

#[tokio::test]
async fn imap_a_rejected_fetch_is_an_error() {
    let (backend, _) = imap("NO gerade nicht").await;
    let uids = ["7".to_owned()];
    let header = backend.headers_of("INBOX", Some(1), &uids).await;
    assert!(
        matches!(header, Err(ProtocolError::Unexpected(_))),
        "{header:?}"
    );
    let raw = backend.raw_message_at("INBOX", &location("7", 1)).await;
    assert!(matches!(raw, Err(ProtocolError::Unexpected(_))), "{raw:?}");
}

#[tokio::test]
async fn imap_gone_and_uidvalidity_changed_are_different() {
    let (backend, _) = imap("OK fertig").await;
    let gone = backend.raw_message_at("INBOX", &location("5", 1)).await;
    assert_eq!(gone.expect("lesen"), RawLookup::Gone);
    let other_validity = backend.raw_message_at("INBOX", &location("7", 9)).await;
    assert_eq!(
        other_validity.expect("lesen"),
        RawLookup::UidValidityChanged
    );
    let header = backend.headers_of("INBOX", Some(9), &["7".into()]).await;
    assert!(header.expect("Kopfzeilen").is_none());
}

// --- JMAP -----------------------------------------------------------------

type Script = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;

/// `blob`: Status und Rumpf beim Herunterladen.
async fn jmap(blob: (u16, &'static str), script: Script) -> JmapBackend {
    let http_listener = TcpListener::bind("127.0.0.1:0").await.expect("binden");
    let base_url = format!("http://{}", http_listener.local_addr().expect("Adresse"));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = http_listener.accept().await {
            let (mut buffer, mut chunk) = (Vec::new(), [0u8; 4096]);
            let (header, body) = loop {
                let n = stream.read(&mut chunk).await.unwrap_or(0);
                buffer.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buffer).into_owned();
                if let Some((header, body)) = text.split_once("\r\n\r\n") {
                    let length = header
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, digits)| digits.trim().parse().unwrap());
                    if body.len() >= length {
                        break (header.to_owned(), body.to_owned());
                    }
                }
                if n == 0 {
                    break Default::default();
                }
            };
            let (status, text) = if header.starts_with("GET /blob") {
                (blob.0, blob.1.to_owned())
            } else if header.starts_with("GET") {
                let session = json!({
                    "apiUrl": "/api", "downloadUrl": "/blob/{blobId}",
                    "primaryAccounts": { "urn:ietf:params:jmap:mail": "k" }
                });
                (200, session.to_string())
            } else {
                let question: Value = serde_json::from_str(&body).expect("JSON");
                let method = question["methodCalls"][0][0].as_str().unwrap();
                let result = script(method, &question["methodCalls"][0][1]);
                let name = if result.get("type").is_some() {
                    "error"
                } else {
                    method
                };
                let response = json!({ "methodResponses": [[name, result, "0"]] });
                (200, response.to_string())
            };
            let response = format!(
                "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    JmapBackend::new(base_url, "u".into(), "p".into())
}

/// Blättert zu dritt und kann `anchor`.
fn page(contents: &[String], question: &Value) -> Value {
    let start_at = match question.get("anchor").and_then(Value::as_str) {
        None => question["position"].as_u64().unwrap_or(0) as usize,
        Some(anchor) => match contents.iter().position(|id| id == anchor) {
            None => return json!({ "type": "anchorNotFound" }),
            Some(index) => index + question["anchorOffset"].as_u64().unwrap_or(0) as usize,
        },
    };
    let ids: Vec<&String> = contents.iter().skip(start_at).take(3).collect();
    json!({ "ids": ids })
}

/// Während des Blätterns verschwindet `weg` (nach der ersten Seite).
async fn paged(gone: &'static str) -> Vec<String> {
    let contents: Mutex<Vec<String>> = Mutex::new((0..8).map(|n| format!("e{n}")).collect());
    let backend = jmap(
        (200, ""),
        Arc::new(move |method, question| {
            if method == "Email/get" {
                return json!({ "state": "s1", "list": [] });
            }
            let mut contents = contents.lock().unwrap();
            let response = page(&contents, question);
            contents.retain(|id| id != gone);
            response
        }),
    )
    .await;
    let list = backend.ids("m1").await.expect("Kennungen");
    assert_eq!(list.cursor.as_deref(), Some("s1"));
    list.ids
}

/// Verschwindet e0, rückt e3 an die Stelle 2 und läge damit auf einer schon
/// gelesenen Seite. Verschwindet e2, ist der Anker selbst weg.
#[tokio::test]
async fn jmap_nothing_slips_through_while_paging() {
    let all = ["e7", "e6", "e5", "e4", "e3", "e2", "e1", "e0"];
    assert_eq!(paged("e0").await, all);
    let without_e2: Vec<_> = all.into_iter().filter(|id| *id != "e2").collect();
    assert_eq!(paged("e2").await, without_e2);
}

#[tokio::test]
async fn jmap_broken_lists_are_an_error_not_an_empty_folder() {
    // Ein Server, der `anchor` übergeht, liefert ewig dieselbe Seite.
    let without_anchor: Script = Arc::new(|_, _| json!({ "ids": ["a"], "state": "s" }));
    let without_ids: Script = Arc::new(|_, _| json!({ "state": "s" }));
    for script in [without_anchor, without_ids] {
        let list = jmap((200, ""), script).await.ids("m1").await;
        assert!(
            matches!(list, Err(ProtocolError::Unexpected(_))),
            "{list:?}"
        );
    }
}

#[tokio::test]
async fn jmap_new_is_what_is_in_the_folder_oldest_first() {
    let email = |id: &str, folders: &str, day: u32| {
        json!({ "id": id, "mailboxIds": { folders: true },
                "receivedAt": format!("2026-12-{day}T10:00:00Z") })
    };
    let backend = jmap(
        (200, ""),
        Arc::new(
            move |method, question| match (method, &question["sinceState"]) {
                ("Email/changes", Value::String(s)) if s == "alt" => {
                    json!({ "type": "cannotCalculateChanges" })
                }
                ("Email/changes", Value::String(s)) if s == "s1" => json!({
                    "created": ["z"], "updated": ["x"], "destroyed": ["w"],
                    "newState": "s2", "hasMoreChanges": true
                }),
                ("Email/changes", _) => json!({
                    "created": ["y"], "updated": [], "destroyed": [], "newState": "s3"
                }),
                _ => json!({ "list": [
                email("x", "m1", 12), email("y", "gesendet", 13), email("z", "m1", 11)
            ] }),
            },
        ),
    )
    .await;
    let new_ids_result = backend.new_ids("m1", None, "s1").await;
    let new_ids_result = new_ids_result.expect("Runde").expect("berechenbar");
    assert_eq!(new_ids_result.ids, ["z", "x"]);
    assert_eq!(new_ids_result.cursor.as_deref(), Some("s3"));
    let old = backend.new_ids("m1", None, "alt").await;
    assert_eq!(old.expect("Runde"), None);
}

/// Bis hierher galt die Fehlerseite als Rohfassung der Mail, auf beiden Wegen.
#[tokio::test]
async fn jmap_an_error_page_is_not_a_mail() {
    let script: Script = Arc::new(|_, question| match question["ids"][0].as_str() {
        Some("da") => json!({ "list": [
            { "id": "da", "blobId": "b", "mailboxIds": { "m1": true } }
        ] }),
        Some("woanders") => json!({ "list": [
            { "id": "woanders", "blobId": "b", "mailboxIds": { "m2": true } }
        ] }),
        _ => json!({ "list": [], "notFound": ["weg"] }),
    });
    let place = |id: &str| Location {
        id: id.into(),
        uidvalidity: None,
    };
    type Predicate = fn(&ProtocolError) -> bool;
    let cases: [(u16, Predicate); 4] = [
        (401, |f| matches!(f, ProtocolError::LoginRejected(_))),
        (404, |f| matches!(f, ProtocolError::Unexpected(_))),
        (429, |f| matches!(f, ProtocolError::Unreachable(_))),
        (503, |f| matches!(f, ProtocolError::Unreachable(_))),
    ];
    for (status, predicate) in cases {
        let backend = jmap((status, "<h1>Fehler</h1>"), script.clone()).await;
        let raw = backend.raw_message("m1", "da").await.map(|_| ());
        assert!(raw.as_ref().is_err_and(predicate), "{status}: {raw:?}");
        let raw = backend.raw_message_at("m1", &place("da")).await.map(|_| ());
        assert!(raw.as_ref().is_err_and(predicate), "{status}: {raw:?}");
    }
    let backend = jmap((200, "Subject: x\r\n\r\ny"), script).await;
    let raw = backend.raw_message_at("m1", &place("da")).await;
    assert_eq!(
        raw.unwrap(),
        RawLookup::Found(b"Subject: x\r\n\r\ny".to_vec())
    );
    for gone in ["weg", "woanders"] {
        let raw = backend.raw_message_at("m1", &place(gone)).await;
        assert_eq!(raw.unwrap(), RawLookup::Gone, "{gone}");
    }
}
