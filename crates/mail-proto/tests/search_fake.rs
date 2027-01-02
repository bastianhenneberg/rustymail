//! Server-side search over IMAP, against a fake server — without network.
//!
//! Two things GreenMail does not show on its own: that a word with an umlaut
//! goes as a literal and the client WAITS for the `+` continuation for it
//! (without LITERAL+ it must not send the bytes earlier), and that a folder
//! that rejects the command does not drag the others down with it.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, ServerAccess, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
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

/// What the server has seen.
#[derive(Default)]
struct Transcript {
    /// Every search command, literals inserted in their place.
    search: Vec<String>,
    /// Bytes of a literal arrived before the server said `+`.
    too_early: bool,
    /// How often someone logged in.
    logins: usize,
}

const HEADER: &str = "Subject: =?UTF-8?Q?Gr=C3=BC=C3=9Fe?=\r\nFrom: a@b.example\r\n\
                    Date: Mon, 14 Dec 2026 10:00:00 +0000\r\nMessage-ID: <m@b.example>\r\n\
                    Auto-Submitted: Auto-Replied (vacation);\r\n x=y\r\n\r\n";

/// A server with three folders: INBOX searches, "Kaputt" rejects the search
/// (`NO [BADCHARSET]`), "Gesperrt" cannot be opened.
async fn imap(transcript: Arc<Mutex<Transcript>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("connection");
            let transcript = transcript.clone();
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                let _ = stream.write_all(b"* OK bereit\r\n").await;
                let mut selected = String::new();
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut command = line.trim_end().to_owned();
                    // Collect literals: `{n}` at the end means n bytes
                    // follow — but only after our `+`.
                    while let Some(length) = command
                        .strip_suffix('}')
                        .and_then(|head| head.rsplit_once('{'))
                        .and_then(|(_, digits)| digits.parse::<usize>().ok())
                    {
                        let early =
                            tokio::time::timeout(Duration::from_millis(100), stream.fill_buf())
                                .await
                                .is_ok_and(|fetched| fetched.is_ok_and(|b| !b.is_empty()));
                        if early {
                            transcript.lock().unwrap().too_early = true;
                        }
                        let _ = stream.write_all(b"+ weiter\r\n").await;
                        let _ = stream.flush().await;
                        let mut literal = vec![0u8; length];
                        if stream.read_exact(&mut literal).await.is_err() {
                            return;
                        }
                        let mut rest = String::new();
                        if stream.read_line(&mut rest).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let end = command.rfind('{').expect("brace");
                        command.truncate(end);
                        command.push_str(&String::from_utf8_lossy(&literal));
                        command.push_str(rest.trim_end());
                    }

                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    let upper = rest.to_ascii_uppercase();
                    let response = if upper.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1\r\n{cursor} OK\r\n")
                    } else if upper.starts_with("LOGIN") {
                        transcript.lock().unwrap().logins += 1;
                        format!("{cursor} OK angemeldet\r\n")
                    } else if upper.starts_with("EXAMINE") || upper.starts_with("SELECT") {
                        selected = rest
                            .split_once(' ')
                            .map(|(_, path)| path.trim_matches('"').to_owned())
                            .unwrap_or_default();
                        if selected == "Gesperrt" {
                            format!("{cursor} NO kein Zugriff\r\n")
                        } else {
                            format!(
                                "* FLAGS (\\Seen)\r\n* 9 EXISTS\r\n\
                                 * OK [UIDVALIDITY 7] gültig\r\n\
                                 {cursor} OK [READ-ONLY] gewählt\r\n"
                            )
                        }
                    } else if upper.starts_with("UID SEARCH") {
                        transcript.lock().unwrap().search.push(rest.to_owned());
                        if selected == "Kaputt" {
                            format!("{cursor} NO [BADCHARSET (US-ASCII)] nicht hier\r\n")
                        } else {
                            // Unsolicited responses in between do no harm.
                            format!("* 10 EXISTS\r\n* SEARCH 3 9 5\r\n{cursor} OK gesucht\r\n")
                        }
                    } else if upper.starts_with("UID FETCH") {
                        let set = rest.split(' ').nth(2).unwrap_or_default().to_owned();
                        let mut text = String::new();
                        for (index, uid) in set.split(',').enumerate() {
                            text.push_str(&format!(
                                "* {} FETCH (UID {uid} FLAGS (\\Seen) \
                                 INTERNALDATE \"15-Dec-2026 12:30:00 +0200\" RFC822.SIZE 100 \
                                 BODY[HEADER.FIELDS (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES AUTO-SUBMITTED)] {{{}}}\r\n{HEADER})\r\n",
                                index + 1,
                                HEADER.len()
                            ));
                        }
                        format!("{text}{cursor} OK geholt\r\n")
                    } else if upper.starts_with("LOGOUT") {
                        format!("* BYE\r\n{cursor} OK\r\n")
                    } else {
                        format!("{cursor} OK\r\n")
                    };
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    port
}

fn backend(port: u16) -> ImapBackend {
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

#[tokio::test]
async fn umlauts_go_as_literal_and_only_after_the_continuation() {
    let transcript = Arc::new(Mutex::new(Transcript::default()));
    let port = imap(transcript.clone()).await;
    let result = backend(port)
        .search(&["INBOX".into()], "Grüße \"Rechnung\" Grüße", 2)
        .await
        .expect("search");

    let transcript = transcript.lock().unwrap();
    assert!(
        !transcript.too_early,
        "literal sent before the continuation"
    );
    // As typed (no case folding), the duplicate word once, quotes escaped,
    // CHARSET only because a word is not ASCII.
    assert_eq!(
        transcript.search,
        vec![r#"UID SEARCH CHARSET UTF-8 TEXT Grüße TEXT "\"Rechnung\"""#.to_owned()]
    );

    // The newest two of the three hits (9, 5), with their headers.
    let mut ids: Vec<&str> = result
        .hits
        .iter()
        .map(|hit| hit.headers.id.as_str())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["5", "9"]);
    assert!(result.hits.iter().all(|hit| hit.path == "INBOX"));
    assert!(result.hits.iter().all(|hit| hit.uidvalidity == Some(7)));
    assert_eq!(result.hits[0].headers.subject, "Grüße");
}

#[tokio::test]
async fn the_headers_say_when_it_arrived_and_that_a_program_sent_it() {
    let port = imap(Arc::default()).await;
    let result = backend(port)
        .search(&["INBOX".into()], "Rechnung", 1)
        .await
        .expect("search");
    let headers = &result.hits[0].headers;
    // 14.12.2026 10:00 UTC by the sender's clock, 15.12. 10:30 at the server.
    assert_eq!(headers.sent_at, 1_797_242_400_000);
    assert_eq!(headers.received_at, Some(1_797_330_600_000));
    assert_eq!(headers.auto_submitted, "auto-replied");
}

#[tokio::test]
async fn pure_ascii_without_charset_and_without_literal() {
    let transcript = Arc::new(Mutex::new(Transcript::default()));
    let port = imap(transcript.clone()).await;
    backend(port)
        .search(&["INBOX".into()], "Rechnung 2026", 10)
        .await
        .expect("search");
    assert_eq!(
        transcript.lock().unwrap().search,
        vec![r#"UID SEARCH TEXT "Rechnung" TEXT "2026""#.to_owned()]
    );
}

#[tokio::test]
async fn a_rejecting_folder_does_not_abort_the_search() {
    let transcript = Arc::new(Mutex::new(Transcript::default()));
    let port = imap(transcript.clone()).await;
    let result = backend(port)
        .search(
            &["Kaputt".into(), "Gesperrt".into(), "INBOX".into()],
            "Grüße",
            10,
        )
        .await
        .expect("search");

    assert_eq!(
        result.rejected,
        vec!["Kaputt".to_owned(), "Gesperrt".to_owned()]
    );
    assert_eq!(result.hits.len(), 3);
    assert!(result.hits.iter().all(|hit| hit.path == "INBOX"));
    // Everything on ONE connection: a NO does not discard the session.
    assert_eq!(transcript.lock().unwrap().logins, 1);
}
