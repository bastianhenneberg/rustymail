//! What a sync asks a server with a change log (CONDSTORE, QRESYNC) and one
//! without (#11673). Against a fake IMAP server that behaves like Dovecot: it
//! names no HIGHESTMODSEQ until a client has switched the log on.
#![cfg(feature = "test-support")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, AuthMethod, Changes, Flag, ServerAccess, SyncState, TlsMode};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

#[derive(Default)]
struct Mailbox {
    /// UID → flags and the MODSEQ of the last change.
    mails: BTreeMap<u32, (&'static str, u64)>,
    /// Deleted UIDs with the MODSEQ of the deletion.
    vanished: Vec<(u32, u64)>,
    modseq: u64,
    /// Commands without their tag, from the first EXAMINE on.
    log: Vec<String>,
    reject_log_questions: bool,
    /// The next FETCHes for headers get a NO.
    reject_headers: usize,
    /// UIDs the next FETCH for headers leaves out, answering OK all the same.
    leave_out_once: Vec<u32>,
    /// UIDs no FETCH ever returns.
    never_handed_out: Vec<u32>,
    /// `UID FETCH … (UID)` gets a NO.
    reject_uid_questions: bool,
    /// SEARCH finds nothing, and the log says all are deleted.
    names_nothing: bool,
}

impl Mailbox {
    fn flag(&mut self, uid: u32, flags: &'static str) {
        self.modseq += 1;
        self.mails.insert(uid, (flags, self.modseq));
    }

    fn delete(&mut self, uid: u32) {
        self.modseq += 1;
        self.mails.remove(&uid).expect("present");
        self.vanished.push((uid, self.modseq));
    }

    fn answer(&mut self, command: &str, enabled: &str) -> Option<String> {
        if self.reject_uid_questions && command.ends_with(" (UID)") {
            return None;
        }
        let mut left_out = self.never_handed_out.clone();
        if command.starts_with("UID FETCH") && command.contains("BODY.PEEK[HEADER") {
            if self.reject_headers > 0 {
                self.reject_headers -= 1;
                return None;
            }
            left_out.append(&mut self.leave_out_once);
        }
        if command.starts_with("EXAMINE") {
            let next = self.mails.keys().max().unwrap_or(&0) + 1;
            let modseq = match enabled {
                "" => String::new(),
                _ => format!("* OK [HIGHESTMODSEQ {}] Highest\r\n", self.modseq),
            };
            return Some(format!(
                "* {} EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT {next}] ok\r\n{modseq}",
                self.mails.len()
            ));
        }
        if command.starts_with("UID SEARCH") {
            let uids: Vec<String> = match self.names_nothing {
                true => Vec::new(),
                false => self.mails.keys().map(u32::to_string).collect(),
            };
            return Some(format!("* SEARCH {}\r\n", uids.join(" ")));
        }
        if !command.starts_with("UID FETCH") {
            return Some(String::new());
        }
        let since = match command.split_once("(CHANGEDSINCE ") {
            Some(_) if self.reject_log_questions => return None,
            Some((_, rest)) => rest
                .split([' ', ')'])
                .next()
                .and_then(|value| value.parse().ok())
                .expect("MODSEQ"),
            None => 0,
        };
        let mut answer = String::new();
        if command.contains("VANISHED") {
            assert_eq!(enabled, "QRESYNC", "VANISHED needs QRESYNC (RFC 7162)");
            let gone: Vec<String> = self
                .vanished
                .iter()
                .filter(|(_, modseq)| *modseq > since)
                .map(|(uid, _)| uid.to_string())
                .collect();
            if !gone.is_empty() {
                answer += &format!("* VANISHED (EARLIER) {}\r\n", gone.join(","));
            }
        }
        for (index, (uid, (flags, modseq))) in self.mails.iter().enumerate() {
            if *modseq > since && !left_out.contains(uid) {
                answer += &format!("* {} FETCH (UID {uid} FLAGS ({flags}))\r\n", index + 1);
            }
        }
        Some(answer)
    }
}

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

/// A server with UIDs 1 to 9, all seen.
async fn server(capabilities: &'static str) -> (ImapBackend, Arc<Mutex<Mailbox>>) {
    let mut mailbox = Mailbox::default();
    for uid in 1..=9 {
        mailbox.flag(uid, "\\Seen");
    }
    let mailbox = Arc::new(Mutex::new(mailbox));
    let shared = mailbox.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("Port");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mailbox = shared.clone();
            tokio::spawn(async move {
                let Ok(stream) = tls().accept(tcp).await else {
                    return;
                };
                let mut stream = BufReader::new(stream);
                let _ = stream.write_all(b"* OK ready\r\n").await;
                let (mut enabled, mut selected) = (String::new(), false);
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let Some((tag, command)) = line.trim_end().split_once(' ') else {
                        return;
                    };
                    selected |= command.starts_with("EXAMINE");
                    let answer = if command == "CAPABILITY" {
                        Some(format!("* CAPABILITY IMAP4rev1 {capabilities}\r\n"))
                    } else if let Some(extension) = command.strip_prefix("ENABLE ") {
                        assert!(!selected, "ENABLE only before a folder is open (RFC 5161)");
                        enabled = extension.to_owned();
                        Some(format!("* ENABLED {extension}\r\n"))
                    } else {
                        let mut mailbox = mailbox.lock().expect("mailbox");
                        if selected {
                            mailbox.log.push(command.to_owned());
                        }
                        mailbox.answer(command, &enabled)
                    };
                    let answer = match answer {
                        Some(answer) => format!("{answer}{tag} OK done\r\n"),
                        None => format!("{tag} NO [SERVERBUG] not now\r\n"),
                    };
                    let _ = stream.write_all(answer.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    let backend = ImapBackend::new_unverified(ServerAccess {
        host: "localhost".to_owned(),
        port,
        username: "me".to_owned(),
        secret: "any".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: AuthMethod::Password,
        send: None,
    });
    (backend, mailbox)
}

/// The state after a sync in which everything was read.
async fn synced(backend: &ImapBackend, mailbox: &Mutex<Mailbox>) -> SyncState {
    let page = backend.headers("INBOX", None, 1).await.expect("page");
    mailbox.lock().expect("mailbox").log.clear();
    page.sync_state.expect("state")
}

/// Syncs with UIDs 1 to 9 on the device; returns also what was asked after
/// the EXAMINE.
async fn sync(
    backend: &ImapBackend,
    mailbox: &Mutex<Mailbox>,
    state: &SyncState,
) -> (Changes, Vec<String>) {
    let known: Vec<String> = (1..=9).map(|uid: u32| uid.to_string()).collect();
    let changes = backend
        .changes("INBOX", state, &known)
        .await
        .expect("sync")
        .expect("changes");
    let mut asked = std::mem::take(&mut mailbox.lock().expect("mailbox").log);
    assert!(asked.remove(0).starts_with("EXAMINE"));
    (changes, asked)
}

const ALL: &str = "ENABLE CONDSTORE QRESYNC";
const FLAGS_ONLY: &str = "ENABLE CONDSTORE";

#[tokio::test]
async fn an_unchanged_folder_costs_only_the_examine() {
    for capabilities in [ALL, FLAGS_ONLY] {
        let (backend, mailbox) = server(capabilities).await;
        let state = synced(&backend, &mailbox).await;
        assert_eq!(state.highestmodseq, Some(9), "{capabilities}");
        let (changes, asked) = sync(&backend, &mailbox, &state).await;
        assert!(changes.flags.is_empty() && changes.removed.is_empty());
        assert_eq!(asked, Vec::<String>::new(), "{capabilities}");
    }
}

#[tokio::test]
async fn one_changed_flag_brings_one_line() {
    for (capabilities, question) in [
        (ALL, "UID FETCH 1:9 (UID FLAGS) (CHANGEDSINCE 9 VANISHED)"),
        (FLAGS_ONLY, "UID FETCH 1:9 (UID FLAGS) (CHANGEDSINCE 9)"),
    ] {
        let (backend, mailbox) = server(capabilities).await;
        let state = synced(&backend, &mailbox).await;
        mailbox.lock().unwrap().flag(2, "\\Flagged $label");
        let (changes, asked) = sync(&backend, &mailbox, &state).await;
        assert_eq!(asked, [question]);
        let expected = vec![Flag::Flagged, Flag::Keyword("$label".into())];
        assert_eq!(changes.flags, [("2".to_owned(), expected)]);
        assert_eq!(changes.removed, Vec::<String>::new());
        assert_eq!(changes.sync_state.highestmodseq, Some(10));
    }
}

/// CHANGEDSINCE alone says nothing about deletions: with QRESYNC the server
/// names them, otherwise the count gives them away and the search finds them.
#[tokio::test]
async fn deletions_are_noticed_with_either_log() {
    for (capabilities, commands) in [(ALL, 1), (FLAGS_ONLY, 2)] {
        let (backend, mailbox) = server(capabilities).await;
        let state = synced(&backend, &mailbox).await;
        mailbox.lock().unwrap().delete(3);
        mailbox.lock().unwrap().flag(5, "");
        mailbox.lock().unwrap().delete(7);
        let (changes, asked) = sync(&backend, &mailbox, &state).await;
        assert_eq!(changes.removed, ["3", "7"], "{capabilities}");
        assert_eq!(changes.flags, [("5".to_owned(), Vec::new())]);
        assert_eq!(asked.len(), commands, "{asked:?}");
    }
}

/// No change log, or none that can be used from here: all flags are compared.
#[tokio::test]
async fn otherwise_all_flags_are_compared() {
    for (capabilities, old_modseq, reject) in [
        ("IDLE", None, false),
        // CONDSTORE without ENABLE cannot be switched on this way.
        ("CONDSTORE", None, false),
        // The first sync after the update: the device has no value yet.
        (ALL, None, false),
        // The server lost its index and counts from the start again.
        (ALL, Some(4_000), false),
        (ALL, Some(9), true),
    ] {
        let (backend, mailbox) = server(capabilities).await;
        let mut state = synced(&backend, &mailbox).await;
        state.highestmodseq = old_modseq;
        {
            let mut mailbox = mailbox.lock().unwrap();
            mailbox.flag(2, "\\Flagged");
            mailbox.delete(3);
            mailbox.reject_log_questions = reject;
        }
        let (changes, asked) = sync(&backend, &mailbox, &state).await;
        assert!(asked.iter().any(|c| c == "UID FETCH 1:9 (UID FLAGS)"));
        assert_eq!(changes.removed, ["3"], "{capabilities} {old_modseq:?}");
        assert_eq!(changes.flags.len(), 8);
        assert!(
            changes
                .flags
                .contains(&("2".to_owned(), vec![Flag::Flagged]))
        );
    }
}

fn ids(headers: &[mail_proto::Headers]) -> Vec<&str> {
    headers.iter().map(|line| line.id.as_str()).collect()
}

/// #2006: whatever the FETCH leaves out is asked for again before the state
/// moves on; nobody would ever ask for it later.
#[tokio::test]
async fn a_new_mail_left_out_is_fetched_after_all() {
    for (reject, leave_out) in [(0, vec![10]), (0, vec![10, 11]), (1, vec![])] {
        let (backend, mailbox) = server(ALL).await;
        let state = synced(&backend, &mailbox).await;
        {
            let mut mailbox = mailbox.lock().unwrap();
            mailbox.flag(10, "");
            mailbox.flag(11, "");
            mailbox.reject_headers = reject;
            mailbox.leave_out_once = leave_out.clone();
        }
        let (changes, _) = sync(&backend, &mailbox, &state).await;
        assert_eq!(
            ids(&changes.headers),
            ["11", "10"],
            "{reject} {leave_out:?}"
        );
        assert_eq!(changes.sync_state.uidnext, Some(12));
    }
}

/// Stalwart: "NO [LIMIT] Too many requests". No state may come of it.
#[tokio::test]
async fn a_rejected_fetch_is_an_error_and_not_an_empty_answer() {
    let (backend, mailbox) = server(ALL).await;
    let state = synced(&backend, &mailbox).await;
    mailbox.lock().unwrap().flag(10, "");
    mailbox.lock().unwrap().reject_headers = usize::MAX;
    mailbox.lock().unwrap().never_handed_out = vec![10];
    mailbox.lock().unwrap().reject_uid_questions = true;
    let known: Vec<String> = (1..=9).map(|uid: u32| uid.to_string()).collect();
    assert!(backend.changes("INBOX", &state, &known).await.is_err());
    // The full sync would clear the folder on the device.
    assert!(backend.headers("INBOX", None, 200).await.is_err());
}

/// One damaged message must not stop the folder.
#[tokio::test]
async fn a_mail_the_server_never_hands_out_does_not_stop_the_others() {
    let (backend, mailbox) = server(ALL).await;
    let state = synced(&backend, &mailbox).await;
    {
        let mut mailbox = mailbox.lock().unwrap();
        mailbox.flag(10, "");
        mailbox.flag(11, "");
        mailbox.never_handed_out = vec![10];
    }
    let (changes, _) = sync(&backend, &mailbox, &state).await;
    assert_eq!(ids(&changes.headers), ["11"]);
}

/// The usual case costs nothing more, deleted ones in between one SEARCH.
#[tokio::test]
async fn new_mail_costs_one_fetch() {
    let (backend, mailbox) = server(ALL).await;
    let state = synced(&backend, &mailbox).await;
    mailbox.lock().unwrap().flag(10, "");
    mailbox.lock().unwrap().flag(11, "");
    let (_, asked) = sync(&backend, &mailbox, &state).await;
    let searches = |asked: &[String]| asked.iter().filter(|c| c.contains("SEARCH")).count();
    assert_eq!((asked.len(), searches(&asked)), (2, 0), "{asked:?}");
    mailbox.lock().unwrap().delete(10);
    let (changes, asked) = sync(&backend, &mailbox, &state).await;
    assert_eq!(ids(&changes.headers), ["11"]);
    assert_eq!((asked.len(), searches(&asked)), (3, 1), "{asked:?}");
}

/// The server counts mails (EXISTS) and names none: nothing may be deleted on
/// the device, and no state may be remembered.
#[tokio::test]
async fn a_folder_that_is_suddenly_empty_is_not_believed() {
    for capabilities in [ALL, FLAGS_ONLY, "IDLE"] {
        let (backend, mailbox) = server(capabilities).await;
        let state = synced(&backend, &mailbox).await;
        {
            let mut mailbox = mailbox.lock().unwrap();
            for uid in 1..=9 {
                mailbox.delete(uid);
            }
            mailbox.flag(4, "");
            mailbox.never_handed_out = vec![4];
            mailbox.names_nothing = true;
        }
        let known: Vec<String> = (1..=9).map(|uid: u32| uid.to_string()).collect();
        let changes = backend.changes("INBOX", &state, &known).await;
        assert!(changes.is_err(), "{capabilities}: {changes:?}");
        assert!(backend.headers("INBOX", None, 200).await.is_err());
    }
}

/// After a long absence (#11978): every batch carries the state from which the
/// next one goes on, also after a new start of the app.
#[tokio::test]
async fn a_big_block_comes_in_batches_and_none_is_left_out() {
    for capabilities in [ALL, FLAGS_ONLY, ""] {
        let (backend, mailbox) = server(capabilities).await;
        let mut state = synced(&backend, &mailbox).await;
        let new: Vec<u32> = (0..450).map(|number| 1000 + 7 * number).collect();
        {
            let mut mailbox = mailbox.lock().expect("mailbox");
            for uid in &new {
                mailbox.flag(*uid, "");
            }
            mailbox.flag(3, "\\Flagged");
            mailbox.delete(4);
        }
        let mut known: Vec<String> = (1..=9).map(|uid: u32| uid.to_string()).collect();
        let mut sizes = Vec::new();
        loop {
            let changes = backend.changes("INBOX", &state, &known).await;
            let changes = changes.expect("sync").expect("changes");
            sizes.push(changes.headers.len());
            known.extend(changes.headers.iter().map(|header| header.id.clone()));
            state = changes.sync_state;
            if !changes.more {
                assert_eq!(changes.removed, ["4"], "{capabilities}");
                let flagged = ("3".to_owned(), vec![Flag::Flagged]);
                assert!(changes.flags.contains(&flagged), "{capabilities}");
                break;
            }
            assert!(changes.removed.is_empty() && changes.flags.is_empty());
            // Not the server's count: a deletion would go unnoticed.
            assert_eq!(state.count, Some(known.len() as u32), "{capabilities}");
        }
        assert_eq!(sizes, [200, 200, 50], "{capabilities}");
        let mut arrived: Vec<u32> = known[9..].iter().map(|id| id.parse().unwrap()).collect();
        arrived.sort_unstable();
        assert_eq!(arrived, new, "{capabilities}");
        assert_eq!(state.count, Some(8 + 450), "{capabilities}");
    }
}
