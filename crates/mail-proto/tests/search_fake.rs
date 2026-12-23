//! Suche beim Server über IMAP, gegen einen nachgeahmten Server — ohne Netz.
//!
//! Zwei Dinge zeigt GreenMail nicht von selbst: dass ein Wort mit Umlaut als
//! Literal geht und der Client dafür auf die Aufforderung `+` WARTET (ohne
//! LITERAL+ darf er die Bytes vorher nicht schicken), und dass ein Ordner,
//! der den Befehl ablehnt, die übrigen nicht mitreisst.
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
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(config))
}

/// Was der Server gesehen hat.
#[derive(Default)]
struct Transcript {
    /// Jeder Suchbefehl, Literale an ihrer Stelle eingesetzt.
    search: Vec<String>,
    /// Bytes eines Literals kamen, bevor der Server `+` gesagt hat.
    too_early: bool,
    /// Wie oft sich jemand angemeldet hat.
    logins: usize,
}

const HEADER: &str = "Subject: =?UTF-8?Q?Gr=C3=BC=C3=9Fe?=\r\nFrom: a@b.de\r\n\
                    Date: Mon, 14 Dec 2026 10:00:00 +0000\r\nMessage-ID: <m@b.de>\r\n\r\n";

/// Ein Server mit drei Ordnern: INBOX sucht, „Kaputt" lehnt die Suche ab
/// (`NO [BADCHARSET]`), „Gesperrt" lässt sich nicht öffnen.
async fn imap(transcript: Arc<Mutex<Transcript>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("Adresse").port();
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
                let mut selected = String::new();
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut command = line.trim_end().to_owned();
                    // Literale einsammeln: `{n}` am Ende heisst, n Bytes
                    // folgen — aber erst nach unserem `+`.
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
                        let end = command.rfind('{').expect("Klammer");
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
                            // Unaufgefordertes dazwischen stört nicht.
                            format!("* 10 EXISTS\r\n* SEARCH 3 9 5\r\n{cursor} OK gesucht\r\n")
                        }
                    } else if upper.starts_with("UID FETCH") {
                        let set = rest.split(' ').nth(2).unwrap_or_default().to_owned();
                        let mut text = String::new();
                        for (index, uid) in set.split(',').enumerate() {
                            text.push_str(&format!(
                                "* {} FETCH (UID {uid} FLAGS (\\Seen) \
                                 INTERNALDATE \"14-Dec-2026 10:00:00 +0000\" RFC822.SIZE 100 \
                                 BODY[HEADER.FIELDS (SUBJECT FROM TO CC DATE MESSAGE-ID IN-REPLY-TO REFERENCES)] {{{}}}\r\n{HEADER})\r\n",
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
        .expect("suchen");

    let transcript = transcript.lock().unwrap();
    assert!(
        !transcript.too_early,
        "Literal vor der Aufforderung geschickt"
    );
    // Wie getippt (kein Falten), doppeltes Wort einmal, Anführungszeichen
    // maskiert, CHARSET nur weil ein Wort nicht ASCII ist.
    assert_eq!(
        transcript.search,
        vec![r#"UID SEARCH CHARSET UTF-8 TEXT Grüße TEXT "\"Rechnung\"""#.to_owned()]
    );

    // Die neuesten zwei der drei Treffer (9, 5), mit ihren Kopfzeilen.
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
async fn pure_ascii_without_charset_and_without_literal() {
    let transcript = Arc::new(Mutex::new(Transcript::default()));
    let port = imap(transcript.clone()).await;
    backend(port)
        .search(&["INBOX".into()], "Rechnung 2026", 10)
        .await
        .expect("suchen");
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
        .expect("suchen");

    assert_eq!(
        result.rejected,
        vec!["Kaputt".to_owned(), "Gesperrt".to_owned()]
    );
    assert_eq!(result.hits.len(), 3);
    assert!(result.hits.iter().all(|hit| hit.path == "INBOX"));
    // Alles auf EINER Verbindung: Ein NO verwirft die Sitzung nicht.
    assert_eq!(transcript.lock().unwrap().logins, 1);
}
