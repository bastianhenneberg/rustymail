use super::*;
use crate::test_mailbox::{Fault, TestMailbox};

const ID: &str = "nanohive-a1@rustymail";
const RAW: &[u8] = b"From: me@example.org\r\nMessage-ID: <nanohive-a1@rustymail>\r\n\r\nReply\r\n";

async fn once(mail: &TestMailbox) -> Result<SaveOutcome> {
    let draft = Draft {
        message_id: ID.into(),
        raw: RAW.into(),
        date: 1_797_000_000_000,
    };
    save_in(mail, "Drafts", &draft).await
}

#[tokio::test]
async fn a_second_call_saves_nothing_twice() {
    // Even if the server's search lags behind.
    for search_blind in [false, true] {
        let mut mail = TestMailbox::new();
        mail.search_blind = search_blind;
        for _ in 0..2 {
            assert_eq!(once(&mail).await.unwrap(), SaveOutcome::Saved);
        }
        assert_eq!(mail.saved(), 1, "blind: {search_blind}");
    }
}

#[tokio::test]
async fn without_a_reliable_no_it_is_not_saved_a_second_time() {
    // Like Stalwart with a full folder: the search says nothing, and the
    // reply is behind the newest drafts.
    let mut mail = TestMailbox::new();
    mail.search_blind = true;
    assert_eq!(once(&mail).await.unwrap(), SaveOutcome::Saved);
    for number in 0..CHECK_NEWEST {
        let raw = format!("Message-ID: <other-{number}@rustymail>\r\n\r\nx\r\n");
        mail.append("Drafts", raw.as_bytes(), 0, &[]).await.unwrap();
    }
    assert!(matches!(
        once(&mail).await.unwrap(),
        SaveOutcome::Unclear { .. }
    ));
    assert_eq!(mail.saved(), 1 + CHECK_NEWEST as usize, "nothing twice");
}

#[tokio::test]
async fn broken_but_arrived_is_saved() {
    let mail = TestMailbox::new();
    mail.inject(Fault::BreaksAfter);
    assert_eq!(once(&mail).await.unwrap(), SaveOutcome::Saved);
    assert_eq!(mail.saved(), 1);
}

#[tokio::test]
async fn broken_and_not_found_is_unclear_and_not_retried() {
    for fault in [Fault::BreaksBefore, Fault::StaysGone] {
        let mail = TestMailbox::new();
        mail.inject(fault);
        assert!(matches!(
            once(&mail).await.unwrap(),
            SaveOutcome::Unclear { .. }
        ));
        assert_eq!(mail.saved(), 0, "no second attempt");
    }
}

#[tokio::test]
async fn a_rejected_login_is_a_reliable_no() {
    let mail = TestMailbox::new();
    mail.inject(Fault::Login);
    assert!(matches!(
        once(&mail).await,
        Err(Error::LoginRejected { .. })
    ));
}

#[test]
fn the_action_is_in_the_message_id() {
    assert_eq!(message_id("a1").unwrap(), ID);
    for bad in ["", "a b", "a>\r\nBcc: x", "a@b", &"x".repeat(129)] {
        assert!(message_id(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn foreign_header_lines_smuggle_in_none_of_their_own() {
    assert_eq!(
        single_line("Offer\r\nBcc: x@y.example"),
        "Offer  Bcc: x@y.example"
    );
    assert_eq!(
        clean_reference("<m1@b.example>").as_deref(),
        Some("m1@b.example")
    );
    assert_eq!(clean_reference("m1@b.example>\r\nBcc: x@y.example"), None);
    assert_eq!(clean_reference(" "), None);
}

#[test]
fn a_draft_only_with_a_usable_recipient_and_text() {
    let to = |address: &str| Address {
        name: Some("Eva\r\nBcc: x@y.example".into()),
        address: address.into(),
    };
    let (good, malicious) = (
        [to("eva@x.example")],
        [to("eva@x.example>\r\nBcc: x@y.example")],
    );
    let reply = Reply {
        action_id: "a1",
        from_name: None,
        from_address: "me@x.example",
        to: &good,
        subject: "Appointment",
        text: "Fine.",
        signature: Some("Bastian"),
        in_reply_to: Some("<m1@b.example>"),
        references: &[],
        date: 1_797_000_000_000,
    };
    let draft = reply.build().unwrap();
    let mail = mail_parser::MessageParser::default()
        .parse(&draft.raw)
        .unwrap();
    assert_eq!(mail.message_id(), Some(ID));
    assert_eq!(mail.subject(), Some("Re: Appointment"));
    assert!(mail.bcc().is_none());
    assert_eq!(
        mail.body_text(0).unwrap().replace("\r\n", "\n").trim_end(),
        "Fine.\n\n-- \nBastian"
    );
    assert_eq!(mail.parts().len(), 1, "text only");

    for bad in [
        Reply {
            to: &[],
            ..reply.clone()
        },
        Reply {
            to: &malicious,
            ..reply.clone()
        },
        Reply {
            text: " \n",
            ..reply.clone()
        },
    ] {
        assert!(matches!(bad.build(), Err(Error::InvalidInput { .. })));
    }
}

fn folder(path: &str, role: &str) -> mail_proto::Folder {
    mail_proto::Folder {
        path: path.into(),
        name: path.into(),
        delimiter: '/',
        parent: None,
        total: 0,
        unread: 0,
        role: Some(role.into()),
        uidvalidity: Some(1),
        highestmodseq: None,
    }
}

/// An account with a Drafts folder whose search only says "unclear" — like
/// Stalwart with a full folder.
pub(crate) fn drafts_without_reliable_search() -> TestMailbox {
    let mut mail = TestMailbox::new();
    mail.search_blind = true;
    mail.folders = Some(vec![folder("INBOX", "inbox"), folder("Drafts", "drafts")]);
    mail
}

/// Fills in so many foreign drafts that the newest headers do not show the
/// whole folder.
pub(crate) async fn more_than_one_page(mail: &TestMailbox) {
    for number in 0..=CHECK_NEWEST {
        let raw = format!("Message-ID: <other-{number}@rustymail>\r\n\r\nx\r\n");
        mail.append("Drafts", raw.as_bytes(), 0, &[]).await.unwrap();
    }
}

#[tokio::test]
async fn not_found_and_not_everything_asked_is_unclear() {
    let mail = drafts_without_reliable_search();
    more_than_one_page(&mail).await;
    assert_eq!(presence(&mail, ID).await.unwrap(), Presence::Unclear);
}

#[tokio::test]
async fn not_found_and_the_whole_folder_asked_is_absent() {
    let mail = drafts_without_reliable_search();
    assert_eq!(presence(&mail, ID).await.unwrap(), Presence::Absent);
}

#[tokio::test]
async fn found_in_the_newest_headers_is_present() {
    let mail = drafts_without_reliable_search();
    mail.append("Drafts", RAW, 0, &[]).await.unwrap();
    assert_eq!(presence(&mail, ID).await.unwrap(), Presence::Present);
}

#[tokio::test]
async fn without_a_drafts_folder_it_is_absent() {
    let mut mail = drafts_without_reliable_search();
    mail.folders = Some(vec![folder("INBOX", "inbox")]);
    assert_eq!(presence(&mail, ID).await.unwrap(), Presence::Absent);
}
