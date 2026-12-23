//! `nach_message_id` gegen einen nachgeahmten IMAP-Server, ohne Netz.
//!
//! Stalwart durchsucht die Kopfzeile Message-ID nicht: `UID SEARCH HEADER
//! Message-ID …` ist dort immer leer (#1964, gemessen am 21.12.2026 im
//! Container und am echten Server). Die Nachahmung antwortet genauso und
//! liefert auf `FETCH` die Message-ID jeder Nachricht. Gegen echte Server
//! prüft `message_id_gegen_server.rs`.
#![cfg(feature = "test-support")]

use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, Lookup, ServerAccess, TlsMode};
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
        .expect("Testzertifikat");
    TlsAcceptor::from(Arc::new(config))
}

type CommandLog = Arc<Mutex<Vec<String>>>;

/// Die Nachricht mit der Nummer `nummer` hat UID `nummer + 100`.
const UID_OFFSET: u32 = 100;

/// Ein Ordner mit `anzahl` Nachrichten, Nummer und UID wie oben. Nummer `n` trägt `<m{n}@x>`, es sei
/// denn, `besondere` nennt für sie eine andere Message-ID. `suche_kann`: Die
/// Suche nach der Kopfzeile trifft (wie GreenMail und Dovecot) statt immer
/// leer zu sein (wie Stalwart).
async fn server(
    seen: CommandLog,
    count: u32,
    special: &'static [(u32, &'static str)],
    search_works: bool,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("Adresse").port();
    let message_id = move |number: u32| {
        special
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, id)| (*id).to_owned())
            .unwrap_or_else(|| format!("m{number}@x"))
    };
    tokio::spawn(async move {
        loop {
            let (tcp, _) = listener.accept().await.expect("Verbindung");
            let seen = seen.clone();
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
                    let command = line.trim_end().to_owned();
                    let Some((cursor, rest)) = command.split_once(' ') else {
                        return;
                    };
                    seen.lock().expect("Protokoll").push(rest.to_owned());
                    let upper = rest.to_ascii_uppercase();
                    let response = if upper.starts_with("CAPABILITY") {
                        format!("* CAPABILITY IMAP4rev1 UIDPLUS\r\n{cursor} OK\r\n")
                    } else if upper.starts_with("EXAMINE") || upper.starts_with("SELECT") {
                        format!(
                            "* {count} EXISTS\r\n* OK [UIDVALIDITY 7] gültig\r\n\
                             {cursor} OK [READ-ONLY] gewählt\r\n"
                        )
                    } else if upper.starts_with("UID SEARCH HEADER MESSAGE-ID") {
                        let wanted = rest.rsplit('"').nth(1).unwrap_or_default();
                        let uids: String = (1..=count)
                            .filter(|n| search_works && message_id(*n).contains(wanted))
                            .map(|n| format!(" {}", n + UID_OFFSET))
                            .collect();
                        format!("* SEARCH{uids}\r\n{cursor} OK\r\n")
                    } else if let Some((uid, set)) = upper
                        .strip_prefix("UID FETCH ")
                        .map(|set| (true, set))
                        .or_else(|| upper.strip_prefix("FETCH ").map(|set| (false, set)))
                    {
                        // Nummern bei FETCH, UIDs bei UID FETCH.
                        let offset = if uid { UID_OFFSET } else { 0 };
                        let numbers = set
                            .split(' ')
                            .next()
                            .unwrap_or_default()
                            .split(',')
                            .flat_map(|part| {
                                let (from, until) = part.split_once(':').unwrap_or((part, part));
                                let from: u32 = from.parse().expect("von");
                                let until: u32 = until.parse().expect("bis");
                                (from - offset)..=(until - offset).min(count)
                            })
                            .collect::<Vec<_>>();
                        let mut text = String::new();
                        for number in numbers {
                            let header = format!("Message-ID: <{}>\r\n\r\n", message_id(number));
                            text.push_str(&format!(
                                "* {number} FETCH (UID {} BODY[HEADER.FIELDS (MESSAGE-ID)] {{{}}}\r\n{header})\r\n",
                                number + UID_OFFSET,
                                header.len()
                            ));
                        }
                        format!("{text}{cursor} OK\r\n")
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

fn fetches(seen: &CommandLog) -> Vec<String> {
    seen.lock()
        .expect("Protokoll")
        .iter()
        .filter(|command| command.to_ascii_uppercase().starts_with("FETCH "))
        .map(|command| command.split(' ').nth(1).unwrap_or_default().to_owned())
        .collect()
}

async fn lookup(port: u16, message_id: &str) -> Lookup {
    backend(port)
        .find_by_message_id("Drafts", message_id)
        .await
        .expect("suchen")
}

async fn uids(port: u16, message_id: &str) -> Vec<String> {
    let lookup = lookup(port, message_id).await;
    assert!(matches!(lookup, Lookup::Found(_)), "{lookup:?}");
    lookup
        .locations()
        .into_iter()
        .map(|location| {
            assert_eq!(location.uidvalidity, Some(7));
            location.id
        })
        .collect()
}

#[tokio::test]
async fn finds_it_even_if_the_server_search_says_nothing() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5, &[(3, "nanohive-a1@rustymail")], false).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["103"]);
    // Mit spitzen Klammern gesucht ist es dieselbe Kennung.
    assert_eq!(uids(port, "<nanohive-a1@rustymail>").await, ["103"]);
    assert_eq!(fetches(&seen), ["1:5", "1:5"]);
}

#[tokio::test]
async fn only_the_exact_id_is_a_hit() {
    let seen = CommandLog::default();
    let special = &[
        (2, "nanohive-a1@rustymail.de"),
        (3, "xnanohive-a1@rustymail"),
        (4, "nanohive-a10@rustymail"),
    ];
    let port = server(seen.clone(), 5, special, false).await;

    // Fünf Nachrichten, alle angesehen: Das Nein ist sicher.
    assert_eq!(lookup(port, "nanohive-a1@rustymail").await, Lookup::Absent);
    assert_eq!(lookup(port, "nanohive-a1").await, Lookup::Absent);
}

#[tokio::test]
async fn even_from_the_server_search_only_the_exact_one_counts() {
    // Wie GreenMail und Dovecot: HEADER sucht einen Teil und trifft auch
    // Nummer 3 und 4.
    let seen = CommandLog::default();
    let special = &[
        (2, "nanohive-a1@rustymail"),
        (3, "xnanohive-a1@rustymail"),
        (4, "nanohive-a1@rustymail.de"),
    ];
    let port = server(seen.clone(), 5, special, true).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["102"]);
}

#[tokio::test]
async fn two_with_the_same_id_both_arrive() {
    let seen = CommandLog::default();
    let special = &[(1, "doppelt@rustymail"), (4, "doppelt@rustymail")];
    let port = server(seen.clone(), 5, special, false).await;

    assert_eq!(uids(port, "doppelt@rustymail").await, ["101", "104"]);
}

#[tokio::test]
async fn if_the_search_finds_something_the_folder_is_not_walked() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5, &[(3, "nanohive-a1@rustymail")], true).await;

    assert_eq!(uids(port, "nanohive-a1@rustymail").await, ["103"]);
    assert!(fetches(&seen).is_empty(), "{:?}", fetches(&seen));
}

#[tokio::test]
async fn from_the_newest_page_on_and_at_most_five_thousand() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5_600, &[(5_000, "neu@rustymail")], false).await;

    assert_eq!(uids(port, "neu@rustymail").await, ["5100"]);
    let expected: Vec<String> = (0..10)
        .map(|page| format!("{}:{}", 5_101 - page * 500, 5_600 - page * 500))
        .collect();
    assert_eq!(fetches(&seen), expected);
}

#[tokio::test]
async fn further_back_it_stays_empty_rather_than_wrong() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5_600, &[(600, "alt@rustymail")], false).await;

    // Nicht „nicht da": Wer bei 5000 aufhört, weiss es nicht.
    assert_eq!(lookup(port, "alt@rustymail").await, Lookup::Unclear);
}

#[tokio::test]
async fn up_to_five_thousand_not_found_is_certain() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5_000, &[], false).await;

    assert_eq!(
        lookup(port, "gibt-es-nicht@rustymail").await,
        Lookup::Absent
    );
    assert_eq!(fetches(&seen).len(), 10);
}

#[tokio::test]
async fn an_id_that_does_not_fit_the_command_is_unclear() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 5, &[], false).await;

    assert_eq!(lookup(port, "a\"b@rustymail").await, Lookup::Unclear);
}

#[tokio::test]
async fn an_empty_folder_fetches_nothing() {
    let seen = CommandLog::default();
    let port = server(seen.clone(), 0, &[], false).await;

    assert_eq!(lookup(port, "nanohive-a1@rustymail").await, Lookup::Absent);
    assert!(fetches(&seen).is_empty());
}
