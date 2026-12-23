//! IMAP against a real server — GreenMail in a container.
//!
//! Why not against one of the 16 production mailboxes: they hold customer
//! mail. A test that moves messages and sets flags has no business there, and
//! a test that only reads checks half the interface.
//!
//! All tests here are `#[ignore]`: they need the container. A test that is
//! red without it gets switched off sooner or later instead of read.
//!
//! ```sh
//! docker run -d --name rustymail-greenmail -p 3025:3025 -p 3143:3143 -p 3993:3993 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.users=test:geheim@localhost -Dgreenmail.hostname=0.0.0.0' \
//!   greenmail/standalone:latest
//! cargo test -p mail-proto --features test-support --test imap_against_greenmail -- --ignored --nocapture
//! ```

use mail_proto::imap::ImapBackend;
use mail_proto::{AccountBackend, Flag, ServerAccess, TlsMode};

fn access() -> ServerAccess {
    ServerAccess {
        host: "localhost".to_owned(),
        port: 3993,
        // GreenMail creates the user as test@localhost, but the LOGIN name is
        // "test" — with the address as the name it refuses.
        username: "test".to_owned(),
        secret: "geheim".to_owned(),
        tls_mode: TlsMode::Tls,
        auth_method: mail_proto::AuthMethod::Password,
        send: Some(mail_proto::OutgoingServer {
            host: "localhost".to_owned(),
            port: 3465,
            tls_mode: TlsMode::Tls,
        }),
    }
}

fn backend() -> ImapBackend {
    // Unverified certificate: GreenMail issues its own. This door only
    // exists with `--features test-support`.
    ImapBackend::new_unverified(access())
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn folders_arrive() {
    let backend = backend();
    let folders = backend.folders().await.expect("folder list");

    assert!(!folders.is_empty(), "not a single folder");
    assert!(
        folders.iter().any(|o| o.path.eq_ignore_ascii_case("INBOX")),
        "INBOX missing: {:?}",
        folders.iter().map(|o| &o.path).collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn headers_arrive_decoded() {
    let backend = backend();
    let page = backend.headers("INBOX", None, 50).await.expect("headers");

    assert!(
        page.headers.len() >= 3,
        "too few messages: {}",
        page.headers.len()
    );

    // Newest first — the UI relies on that.
    let uids: Vec<u32> = page
        .headers
        .iter()
        .filter_map(|k| k.id.parse().ok())
        .collect();
    let mut descending = uids.clone();
    descending.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(uids, descending, "order is not descending");

    // The actual check: the subject came over the wire as `=?utf-8?q?…?=`.
    // If there is still a `=?` here, the header is not decoded — and that is
    // exactly what shows up as gibberish in the UI.
    let subjects: Vec<&str> = page.headers.iter().map(|k| k.subject.as_str()).collect();
    assert!(
        subjects.iter().any(|b| b.contains("Grünflächenpflege")),
        "umlaut subject not decoded: {subjects:?}"
    );
    assert!(
        !subjects.iter().any(|b| b.contains("=?")),
        "header passed through raw: {subjects:?}"
    );

    // Sender, date and size must be filled, otherwise the list sorts to 1970.
    for line in &page.headers {
        assert!(!line.from.is_empty(), "sender missing for UID {}", line.id);
        assert!(line.sent_at > 0, "date missing for UID {}", line.id);
        assert!(line.size > 0, "size missing for UID {}", line.id);
    }

    // The reply carries References — conversation threading depends on that
    // later. Specifically THIS reply, not "the first one with Re:". The mailbox
    // now holds several replies (other tests send some), and a test that grabs
    // the first one it finds checks something different depending on the
    // order — and eventually fails for no apparent reason.
    let response = page
        .headers
        .iter()
        .find(|k| k.subject.starts_with("Re: ") && k.subject.contains("Grünflächenpflege"))
        .expect("the reply to the offer is missing");
    assert_eq!(
        response.in_reply_to.as_deref(),
        Some("erste@beispiel.example")
    );
    assert!(
        response
            .references
            .iter()
            .any(|r| r.contains("erste@beispiel.example")),
        "References empty: {:?}",
        response.references
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn paging_does_not_overlap() {
    let backend = backend();

    let first_entry = backend.headers("INBOX", None, 2).await.expect("first page");
    assert_eq!(first_entry.headers.len(), 2);
    let cursor = first_entry.next_cursor.clone().expect("there must be more");

    let second_page = backend
        .headers("INBOX", Some(&cursor), 2)
        .await
        .expect("second page");

    let first_ids: Vec<&str> = first_entry.headers.iter().map(|k| k.id.as_str()).collect();
    for line in &second_page.headers {
        assert!(
            !first_ids.contains(&line.id.as_str()),
            "id {} is on both pages",
            line.id
        );
    }
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn the_raw_message_is_a_whole_message() {
    let backend = backend();
    let page = backend.headers("INBOX", None, 50).await.expect("headers");
    let has_attachments = page
        .headers
        .iter()
        .find(|k| k.subject.contains("Rechnung"))
        .expect("invoice not found");

    let raw_data = backend
        .raw_message("INBOX", &has_attachments.id)
        .await
        .expect("raw message");

    let text = String::from_utf8_lossy(&raw_data);
    assert!(text.contains("Message-ID"), "no headers in the raw message");
    assert!(text.contains("zahlen.csv"), "the attachment is missing");
    assert!(
        raw_data.len() as u32 >= has_attachments.size / 2,
        "raw message is suspiciously short: {} instead of ~{}",
        raw_data.len(),
        has_attachments.size
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn reading_does_not_set_seen() {
    let backend = backend();

    // Fetch the same message twice. Whoever works with SELECT and BODY[]
    // instead of EXAMINE and BODY.PEEK[] turns unread into read the first
    // time — and never notices, because the list is right afterwards.
    let before = backend.headers("INBOX", None, 1).await.expect("headers");
    let uid = before.headers[0].id.clone();

    // Establish the initial state OURSELVES instead of assuming it. Other
    // tests and the application set flags in this mailbox; a test that
    // assumes "surely still unread" turns red at some point and then says
    // nothing about the code.
    backend
        .set_flags("INBOX", &uid, &[], &[Flag::Seen])
        .await
        .expect("establish initial state");

    backend
        .raw_message("INBOX", &uid)
        .await
        .expect("raw message");

    let after = backend.headers("INBOX", None, 1).await.expect("headers");
    assert!(
        !after.headers[0].flags.contains(&Flag::Seen),
        "opening set \\Seen"
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn set_and_remove_flags() {
    let backend = backend();
    let page = backend.headers("INBOX", None, 1).await.expect("headers");
    let uid = page.headers[0].id.clone();

    backend
        .set_flags("INBOX", &uid, &[Flag::Flagged], &[])
        .await
        .expect("set");

    let flagged = backend.headers("INBOX", None, 1).await.expect("headers");
    assert!(
        flagged.headers[0].flags.contains(&Flag::Flagged),
        "flag did not arrive: {:?}",
        flagged.headers[0].flags
    );

    backend
        .set_flags("INBOX", &uid, &[], &[Flag::Flagged])
        .await
        .expect("remove");

    let clean = backend.headers("INBOX", None, 1).await.expect("headers");
    assert!(
        !clean.headers[0].flags.contains(&Flag::Flagged),
        "flag stayed set"
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn append_keeps_the_given_date() {
    let backend = backend();

    // Deliberately WITHOUT a Date header: then the date the list shows is
    // solely the server's internaldate — and that is exactly what APPEND is
    // supposed to set. With a Date header the test would miss the point.
    let raw_data = b"From: alt@beispiel.example\r\n\
To: test@localhost\r\n\
Subject: Aus dem Archiv\r\n\
Message-ID: <archiv-pruefung@beispiel.example>\r\n\
\r\n\
Eine alte Nachricht.\r\n";

    // 1 July 2021, 12:00:00 UTC.
    let past: i64 = 1_625_140_800_000;

    backend
        .append("Gesendet", raw_data, past, &[Flag::Seen])
        .await
        .expect("APPEND");

    let page = backend
        .headers("Gesendet", None, 50)
        .await
        .expect("headers");

    let appended = page
        .headers
        .iter()
        .find(|line| line.subject == "Aus dem Archiv")
        .expect("the appended message is missing");

    // The actual check. Without internaldate this would be the time of the
    // append — i.e. today — and the message would jump to the top of a list
    // sorted by date, as if it were new.
    let deviation = (appended.sent_at - past).abs();
    assert!(
        deviation < 1000,
        "date not taken over: expected {past}, got {} (deviation {deviation} ms)",
        appended.sent_at
    );

    assert!(
        appended.flags.contains(&Flag::Seen),
        "the flag did not come along: {:?}",
        appended.flags
    );
}

#[tokio::test]
#[ignore = "needs the GreenMail container"]
async fn each_uid_carries_its_own_headers() {
    // The check that was missing so far: the previous tests checked THAT
    // fields are filled — not that they belong to the right message. An
    // off-by-one shift goes unnoticed that way.
    let backend = backend();
    let page = backend.headers("INBOX", None, 100).await.expect("headers");

    let mut seen: Vec<(u32, String, Option<String>)> = page
        .headers
        .iter()
        .filter_map(|line| {
            Some((
                line.id.parse().ok()?,
                line.subject.clone(),
                line.message_id.clone(),
            ))
        })
        .collect();
    seen.sort_by_key(|(uid, _, _)| *uid);

    for (uid, subject, message_id) in &seen {
        println!("uid={uid} subject={subject:?} id={message_id:?}");
    }

    // No id may occur twice — two UIDs with the same Message-Id mean that a
    // reply got the headers of its neighbour.
    let mut ids: Vec<&String> = seen.iter().filter_map(|(_, _, id)| id.as_ref()).collect();
    let before = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(
        ids.len(),
        before,
        "two UIDs carry the same Message-Id: {seen:?}"
    );

    // And the test mail must be complete.
    let subjects: Vec<&str> = seen.iter().map(|(_, b, _)| b.as_str()).collect();
    for expected in ["Notiz an mich", "Rechnung 2026-1147"] {
        assert!(
            subjects.iter().any(|b| b.contains(expected)),
            "{expected:?} missing: {subjects:?}"
        );
    }
}

// XOAUTH2 can NOT be checked here: GreenMail requires the credentials on the
// same line (SASL-IR), `async-imap` only sends them after the server's
// continuation request. Both forms are allowed, Gmail and Outlook support
// both — GreenMail only the one.
//
// A test against it would also have been green for the wrong reason:
// GreenMail's rejection "Missing argument" arrives as `LoginRejected`, just
// like an expired token. It would have passed without showing anything.
//
// XOAUTH2 is therefore checked in `xoauth2_fake.rs` against our own server,
// which records what really goes over the wire.
