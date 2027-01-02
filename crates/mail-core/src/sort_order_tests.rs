use std::sync::Arc;

use mail_store::MessageRow;

use super::*;
use crate::core::CoreConfig;
use crate::event::{Event, EventListener};
use crate::keyring::Keyring;

struct Fake;

impl Keyring for Fake {
    fn read(&self, _id: String) -> Result<Option<String>> {
        Ok(None)
    }
    fn write(&self, _id: String, _secret: String) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _id: String) -> Result<()> {
        Ok(())
    }
}

impl EventListener for Fake {
    fn on_event(&self, _event: Event) {}
}

const INBOX: &str = "k1/INBOX";
const SENT: &str = "k1/Sent";
const ME: &str = "ich@beispiel.example";

fn open(dir: &tempfile::TempDir) -> Arc<Core> {
    let core = Core::new(
        CoreConfig {
            data_dir: dir.path().to_string_lossy().into_owned(),
        },
        Arc::new(Fake),
        Arc::new(Fake),
    )
    .expect("core");
    core.new_mail_ledger.save_sent("k1", SENT);
    core
}

fn mailbox() -> (Arc<Core>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("directory");
    let core = open(&dir);
    {
        let store = core.store().expect("store");
        store
            .write_account(&mail_store::AccountRow {
                id: "k1".into(),
                label: "Ich".into(),
                address: ME.into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        for (id, path) in [(INBOX, "INBOX"), (SENT, "Sent")] {
            store.save_folder(id, "k1", path, '/').expect("folder");
        }
    }
    (core, dir)
}

/// A seen mail. `number` is the server id.
fn mail(folder: &str, number: u32, thread_key: &str, at: i64, from: &str) -> MessageRow {
    MessageRow {
        id: format!("{folder}/{number}"),
        account_id: "k1".into(),
        folder_id: folder.into(),
        server_id: number.to_string(),
        message_id: Some(format!("{number}@{folder}")),
        thread_key: thread_key.into(),
        subject: format!("Betreff {thread_key}"),
        subject_normalized: String::new(),
        from_name: (!from.contains('@')).then(|| from.to_owned()),
        from_address: if from.contains('@') {
            from.to_owned()
        } else {
            format!("{}@x.example", from.to_lowercase().replace([' ', ','], ""))
        },
        sent_at: at,
        received_at: None,
        auto_submitted: None,
        size: 1,
        flags: String::new(),
        seen: true,
        flagged: false,
        has_attachment: false,
        recipients: Some("[[],[]]".into()),
    }
}

fn save(core: &Core, mails: &[MessageRow]) {
    core.store()
        .expect("store")
        .write_messages(mails)
        .expect("write");
}

/// Pages through the whole list, `page` rows at a time.
async fn all(core: &Core, folder: &str, filter: ListFilter, page: u32) -> Vec<String> {
    let mut threads = Vec::new();
    let mut marker = None;
    loop {
        let state = core
            .thread_list(folder.into(), filter, marker, page, None)
            .await
            .expect("list");
        assert!(state.rows.len() <= page as usize);
        threads.extend(state.rows.into_iter().map(|row| row.thread_id));
        marker = state.next_cursor;
        if marker.is_none() {
            return threads;
        }
    }
}

async fn set(core: &Core, folder: &str, sort_order: SortOrder) {
    core.set_sort_order(folder.into(), sort_order)
        .await
        .expect("save");
}

#[tokio::test]
async fn oldest_first_starts_with_the_oldest_of_the_folder() {
    let (core, _folder) = mailbox();
    let mails: Vec<_> = (1..=250)
        .map(|n| mail(INBOX, n, &format!("t{n:03}"), i64::from(n) * 10, "Eva"))
        .collect();
    save(&core, &mails);
    set(&core, INBOX, SortOrder::OldestFirst).await;

    let page = core
        .thread_list(INBOX.into(), ListFilter::All, None, 3, None)
        .await
        .expect("list");
    let first: Vec<_> = page.rows.iter().map(|z| z.thread_id.as_str()).collect();
    assert_eq!(
        first,
        ["t001", "t002", "t003"],
        "not those of the newest page"
    );

    let expected: Vec<String> = (1..=250).map(|n| format!("t{n:03}")).collect();
    assert_eq!(all(&core, INBOX, ListFilter::All, 100).await, expected);
}

/// One round of the server easily writes ten mails in the same second.
#[tokio::test]
async fn same_time_at_the_page_boundary_loses_nothing() {
    let (core, _folder) = mailbox();
    let mails: Vec<_> = (1..=7)
        .map(|n| mail(INBOX, n, &format!("t{n}"), 1_000, "Eva"))
        .collect();
    save(&core, &mails);
    for sort_order in [
        SortOrder::NewestFirst,
        SortOrder::OldestFirst,
        SortOrder::Sender,
    ] {
        set(&core, INBOX, sort_order).await;
        let mut threads = all(&core, INBOX, ListFilter::All, 2).await;
        threads.sort();
        assert_eq!(
            threads,
            ["t1", "t2", "t3", "t4", "t5", "t6", "t7"],
            "{sort_order:?}"
        );
    }
}

#[tokio::test]
async fn filters_apply_to_the_thread_and_fill_the_page() {
    let (core, _folder) = mailbox();
    // Every twentieth thread is unread, every thirtieth flagged.
    let mut mails: Vec<_> = (1..=200)
        .map(|n| {
            let mut mail = mail(INBOX, n, &format!("t{n:03}"), i64::from(n) * 10, "Eva");
            mail.seen = n % 20 != 0;
            mail.flagged = n % 30 == 0;
            mail.has_attachment = n % 40 == 0;
            mail
        })
        .collect();
    // A seen reply in the unread thread t020.
    mails.push(mail(INBOX, 900, "t020", 205, "Max"));
    save(&core, &mails);

    let page = core
        .thread_list(INBOX.into(), ListFilter::Unread, None, 5, None)
        .await
        .expect("list");
    assert_eq!(page.rows.len(), 5, "filtering happens before the limit");
    assert!(page.rows.iter().all(|row| row.unread));

    let unread = all(&core, INBOX, ListFilter::Unread, 3).await;
    let expected: Vec<String> = (1..=10).rev().map(|n| format!("t{:03}", n * 20)).collect();
    assert_eq!(unread, expected);
    let flagged = all(&core, INBOX, ListFilter::Flagged, 4).await;
    assert_eq!(flagged, ["t180", "t150", "t120", "t090", "t060", "t030"]);
    let with_attachment = all(&core, INBOX, ListFilter::WithAttachment, 2).await;
    assert_eq!(with_attachment, ["t200", "t160", "t120", "t080", "t040"]);

    // The full count, not only the unread ones.
    let page = core
        .thread_list(INBOX.into(), ListFilter::Unread, None, 50, None)
        .await
        .expect("list");
    let t020 = page.rows.iter().find(|z| z.thread_id == "t020");
    assert_eq!(t020.expect("t020").count, 2);
}

#[tokio::test]
async fn filter_and_sort_order_work_together() {
    let (core, _folder) = mailbox();
    let mut mails = vec![
        mail(INBOX, 1, "a", 10, "Zoe"),
        mail(INBOX, 2, "b", 20, "Anna"),
        mail(INBOX, 3, "c", 30, "Max"),
        mail(INBOX, 4, "d", 40, "Bert"),
    ];
    for position in [0, 1, 2] {
        mails[position].seen = false;
    }
    save(&core, &mails);
    for (sort_order, expected) in [
        (SortOrder::NewestFirst, ["c", "b", "a"]),
        (SortOrder::OldestFirst, ["a", "b", "c"]),
        (SortOrder::Sender, ["b", "c", "a"]),
    ] {
        set(&core, INBOX, sort_order).await;
        for page in [1, 2, 10] {
            assert_eq!(
                all(&core, INBOX, ListFilter::Unread, page).await,
                expected,
                "{sort_order:?}, {page} per page"
            );
        }
    }
}

/// Ordering is by exactly the value the row shows, with every filter and
/// across pages. The unread or flagged mail here is never the newest of its
/// thread: if its time counted, the order would be wrong.
#[tokio::test]
async fn with_a_filter_the_list_follows_the_shown_time() {
    let (core, _folder) = mailbox();
    let mut mails = Vec::new();
    for n in 1..=9_u32 {
        let thread_key = format!("t{n}");
        // The smaller `n`, the older the conspicuous mail and the newer the thread.
        let mut conspicuous = mail(INBOX, n, &thread_key, i64::from(n), "Eva");
        conspicuous.seen = n % 3 == 0;
        conspicuous.flagged = n % 2 == 0;
        conspicuous.has_attachment = n % 4 == 0;
        mails.push(conspicuous);
        mails.push(mail(
            INBOX,
            100 + n,
            &thread_key,
            1_000 - i64::from(n),
            "Eva",
        ));
    }
    save(&core, &mails);
    for (filter, newest_first) in [
        (ListFilter::All, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]),
        (ListFilter::Unread, vec![1, 2, 4, 5, 7, 8]),
        (ListFilter::Flagged, vec![2, 4, 6, 8]),
        (ListFilter::WithAttachment, vec![4, 8]),
    ] {
        for sort_order in [SortOrder::NewestFirst, SortOrder::OldestFirst] {
            set(&core, INBOX, sort_order).await;
            let mut expected: Vec<i64> = newest_first.iter().map(|n| 1_000 - n).collect();
            if sort_order == SortOrder::OldestFirst {
                expected.reverse();
            }
            for page in [1, 2, 50] {
                let mut shown = Vec::new();
                let mut marker = None;
                loop {
                    let state = core
                        .thread_list(INBOX.into(), filter, marker, page, None)
                        .await
                        .expect("list");
                    shown.extend(state.rows.iter().map(|row| row.last_message_at));
                    marker = state.next_cursor;
                    if marker.is_none() {
                        break;
                    }
                }
                assert_eq!(
                    shown, expected,
                    "{filter:?}, {sort_order:?}, {page} per page"
                );
            }
        }
    }
}

/// Opened means seen: the open thread stays in the list nonetheless.
#[tokio::test]
async fn the_open_thread_stays_in_the_filter() {
    let (core, _folder) = mailbox();
    let mut mails: Vec<_> = (1..=3)
        .map(|n| mail(INBOX, n, &format!("t{n}"), i64::from(n), "Eva"))
        .collect();
    mails[2].seen = false;
    save(&core, &mails);
    for sort_order in [SortOrder::NewestFirst, SortOrder::Sender] {
        set(&core, INBOX, sort_order).await;
        let page = core
            .thread_list(
                INBOX.into(),
                ListFilter::Unread,
                None,
                10,
                Some("t1".into()),
            )
            .await
            .expect("list");
        let threads: Vec<_> = page.rows.iter().map(|z| z.thread_id.as_str()).collect();
        assert_eq!(threads, ["t3", "t1"], "{sort_order:?}");
    }
}

#[tokio::test]
async fn sender_sorts_by_the_shown_name() {
    let (core, _folder) = mailbox();
    save(
        &core,
        &[
            mail(INBOX, 1, "oezlem", 1, "Özlem Ünal"),
            mail(INBOX, 2, "otto", 2, "otto Alt"),
            mail(INBOX, 3, "pia", 3, "Pia Neu"),
            mail(INBOX, 4, "muster", 4, "Muster, Max"),
            mail(INBOX, 5, "adresse", 5, "info@laden.example"),
            mail(INBOX, 6, "bild", 6, "🎉 Agentur"),
            mail(INBOX, 7, "pia-neu", 7, "Pia Neu"),
            // The last other sender counts, not oneself.
            mail(INBOX, 8, "selbst", 8, "Bea"),
            mail(INBOX, 9, "selbst", 9, ME),
        ],
    );
    set(&core, INBOX, SortOrder::Sender).await;
    let expected = [
        "bild", "selbst", "adresse", "muster", "otto", "oezlem", "pia-neu", "pia",
    ];
    for page in [1, 3, 50] {
        assert_eq!(all(&core, INBOX, ListFilter::All, page).await, expected);
    }
}

#[tokio::test]
async fn in_sent_the_recipient_counts() {
    let (core, _folder) = mailbox();
    let to = |number, thread_key: &str, recipients: Option<&str>| {
        let mut mail = mail(SENT, number, thread_key, i64::from(number), ME);
        mail.recipients = recipients.map(|name| format!(r#"[[["{name}","x@y.example"]],[]]"#));
        mail
    };
    save(
        &core,
        &[
            to(1, "zoe", Some("Zoe")),
            to(2, "anna", Some("Anna")),
            // Old contents: who wrote is only in the inbox …
            to(3, "bert", None),
            mail(INBOX, 4, "bert", 1, "Bert"),
            // … or nowhere. Then to the end.
            to(5, "unbekannt", None),
        ],
    );
    set(&core, SENT, SortOrder::Sender).await;
    assert_eq!(
        all(&core, SENT, ListFilter::All, 2).await,
        ["anna", "bert", "zoe", "unbekannt"]
    );
}

#[tokio::test]
async fn saved_per_folder_and_across_restart() {
    let (core, dir) = mailbox();
    assert_eq!(
        core.sort_order(INBOX.into()).await.expect("read"),
        SortOrder::NewestFirst,
        "default"
    );
    set(&core, INBOX, SortOrder::OldestFirst).await;
    set(&core, SENT, SortOrder::Sender).await;
    // Never synced yet, so not in the database.
    set(&core, "k1/Neu", SortOrder::Sender).await;
    drop(core);

    let core = open(&dir);
    for (folder, expected) in [
        (INBOX, SortOrder::OldestFirst),
        (SENT, SortOrder::Sender),
        ("k1/Neu", SortOrder::Sender),
        ("k1/Archiv", SortOrder::NewestFirst),
    ] {
        let actual = core.sort_order(folder.into()).await.expect("read");
        assert_eq!(actual, expected, "{folder}");
    }
    // A sync creates the folder again and must not delete the choice.
    core.store()
        .expect("store")
        .save_folder(INBOX, "k1", "INBOX", '/')
        .expect("folder");
    assert_eq!(
        core.sort_order(INBOX.into()).await.expect("read"),
        SortOrder::OldestFirst
    );
    set(&core, INBOX, SortOrder::NewestFirst).await;
    assert_eq!(
        core.sort_order(INBOX.into()).await.expect("read"),
        SortOrder::NewestFirst
    );
}

#[tokio::test]
async fn a_broken_cursor_is_an_error() {
    let (core, _folder) = mailbox();
    let result = core
        .thread_list(
            INBOX.into(),
            ListFilter::All,
            Some("quatsch".into()),
            5,
            None,
        )
        .await;
    assert!(matches!(result, Err(CoreError::NotFound { .. })));
}

/// "Älteste zuerst" must not claim to know the oldest of the folder when
/// the server has more.
#[tokio::test]
async fn the_page_says_when_the_server_may_hold_older_mail() {
    let (core, _folder) = mailbox();
    let mails: Vec<_> = (1..=200)
        .map(|n| mail(INBOX, n, &format!("t{n}"), i64::from(n), "Eva"))
        .collect();
    save(&core, &mails[..199]);
    let possible = async || {
        core.thread_list(INBOX.into(), ListFilter::Unread, None, 5, None)
            .await
            .expect("list")
            .older_at_server
    };
    // Never synced: nothing is known to be missing.
    assert!(!possible().await);
    // JMAP gives no count. However many are here, only the server knows.
    core.store()
        .expect("store")
        .connection()
        .execute("UPDATE folders SET synced_at = 1 WHERE id = ?1", [INBOX])
        .expect("synced");
    assert!(possible().await);
    save(&core, &mails[199..]);
    assert!(possible().await);
    // IMAP gives it.
    for (at_server, expected) in [(200, false), (201, true)] {
        core.store()
            .expect("store")
            .connection()
            .execute(
                "UPDATE folders SET server_count = ?1 WHERE id = ?2",
                (at_server, INBOX),
            )
            .expect("count");
        assert_eq!(possible().await, expected, "{at_server} at the server");
    }
}

/// 20 000 mails in one folder, 2 per thread, a page of 100.
/// `cargo test --release -p mail-core --lib sort_order::tests::load_time --
/// --ignored --nocapture`
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn load_time_with_twenty_thousand_mails() {
    let (core, _folder) = mailbox();
    let mails: Vec<_> = (0..20_000_u32)
        .map(|n| {
            let customer = n.wrapping_mul(7_919) % 3_000;
            let mut mail = mail(
                INBOX,
                n,
                &format!("t{}", n % 10_000),
                i64::from(n) * 1_000,
                &format!("Kunde{customer} Nachname{}", customer % 700),
            );
            mail.seen = n % 50 != 0;
            mail.flagged = n % 200 == 0;
            mail
        })
        .collect();
    save(&core, &mails);
    let median = |mut times: Vec<std::time::Duration>| {
        times.sort();
        times[times.len() / 2]
    };
    let mut times = Vec::new();
    for _ in 0..21 {
        let start = std::time::Instant::now();
        let page = core.threads(INBOX.into(), None, 100).await;
        times.push(start.elapsed());
        assert_eq!(page.expect("list").rows.len(), 100);
    }
    println!("threads (wie bisher): {:?}", median(times));
    for sort_order in [
        SortOrder::NewestFirst,
        SortOrder::OldestFirst,
        SortOrder::Sender,
    ] {
        set(&core, INBOX, sort_order).await;
        for filter in [ListFilter::All, ListFilter::Unread, ListFilter::Flagged] {
            let mut times = Vec::new();
            for _ in 0..21 {
                let start = std::time::Instant::now();
                let page = core
                    .thread_list(INBOX.into(), filter, None, 100, None)
                    .await;
                times.push(start.elapsed());
                assert!(!page.expect("list").rows.is_empty());
            }
            println!("{sort_order:?}, {filter:?}: {:?}", median(times));
        }
    }
}

/// #11760: The list counts what the reading view shows — including the own
/// replies from "Gesendet". A copy to oneself counts once. And the view
/// returns the same messages, oldest first.
#[tokio::test]
async fn count_includes_own_replies_from_sent() {
    let (core, _folder) = mailbox();
    let mut cc_to_me = mail(INBOX, 5, "t1", 40, ME);
    cc_to_me.message_id = Some(format!("4@{SENT}"));
    let mails = [
        mail(INBOX, 1, "t1", 10, "Eva"),
        mail(SENT, 2, "t1", 20, ME),
        mail(INBOX, 3, "t1", 30, "Eva"),
        mail(SENT, 4, "t1", 40, ME),
        cc_to_me,
        mail(INBOX, 6, "t2", 50, "Max"),
        // Another thread in "Gesendet" counts nowhere.
        mail(SENT, 7, "t3", 60, ME),
    ];
    save(&core, &mails);
    {
        let mut store = core.store().expect("store");
        for row in &mails {
            store
                .write_body(&row.id, Some("Text"), None, b"")
                .expect("body");
        }
    }

    let page = core
        .thread_list(INBOX.into(), ListFilter::All, None, 10, None)
        .await
        .expect("list");
    let count: Vec<(&str, u32)> = page
        .rows
        .iter()
        .map(|row| (row.thread_id.as_str(), row.count))
        .collect();
    assert_eq!(count, [("t2", 1), ("t1", 4)]);

    let thread = core
        .thread(INBOX.into(), "t1".into())
        .await
        .expect("thread");
    let order: Vec<(i64, bool)> = thread
        .iter()
        .map(|message| (message.sent_at, message.from_me))
        .collect();
    assert_eq!(
        order,
        [(10, false), (20, true), (30, false), (40, true)],
        "oldest first, the copy to me only once"
    );
    assert_eq!(thread.len() as u32, count[1].1);

    // In "Gesendet" itself only what is stored there counts.
    let sent = core
        .thread_list(SENT.into(), ListFilter::All, None, 10, None)
        .await
        .expect("list");
    let t1 = sent
        .rows
        .iter()
        .find(|row| row.thread_id == "t1")
        .expect("t1");
    assert_eq!(t1.count, 2);
}

/// #11760: What does it cost that the count includes "Gesendet"? 2 000
/// threads, each with 3 mails in the inbox and 2 own replies in "Gesendet".
/// Measured: the first page (100) and the whole list in pages of 100.
/// `cargo test --release -p mail-core --lib sort_order::tests::load_time_with_sent
/// -- --ignored --nocapture`
#[tokio::test]
#[ignore = "Messung, kein Urteil"]
async fn load_time_with_sent_at_two_thousand_threads() {
    let (core, _folder) = mailbox();
    let mut mails = Vec::new();
    for thread in 0..2_000_u32 {
        for order in 0..5_u32 {
            let number = thread * 5 + order;
            let at = i64::from(number) * 1_000;
            let thread_key = format!("t{thread}");
            mails.push(if order % 2 == 1 {
                mail(SENT, number, &thread_key, at, ME)
            } else {
                mail(
                    INBOX,
                    number,
                    &thread_key,
                    at,
                    &format!("Kunde{}", thread % 300),
                )
            });
        }
    }
    save(&core, &mails);
    let median = |mut times: Vec<std::time::Duration>| {
        times.sort();
        times[times.len() / 2]
    };

    let mut first = Vec::new();
    for _ in 0..21 {
        let start = std::time::Instant::now();
        let page = core
            .thread_list(INBOX.into(), ListFilter::All, None, 100, None)
            .await
            .expect("list");
        first.push(start.elapsed());
        assert_eq!(page.rows.len(), 100);
    }
    let mut whole = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        assert_eq!(all(&core, INBOX, ListFilter::All, 100).await.len(), 2_000);
        whole.push(start.elapsed());
    }
    // The new query alone, once per thread.
    let start = std::time::Instant::now();
    {
        let store = core.store().expect("store");
        for thread in 0..2_000_u32 {
            let counted = store
                .thread_message_count(INBOX, Some(SENT), &format!("t{thread}"))
                .expect("count");
            assert_eq!(counted, 5);
        }
    }
    let per_query = start.elapsed() / 2_000;
    // Before and after `thread_message_count`, in the same run and
    // alternating, so that the machine's load hits both equally: the store's
    // list query alone, and the same plus the count per row.
    let (without_page, with_page, without_full, with_full) = {
        let store = core.store().expect("store");
        let list = |to: Option<&ListCursor>| {
            store
                .thread_page(
                    INBOX,
                    mail_store::ListFilter::All,
                    TimeOrder::NewestFirst,
                    to,
                    None,
                    100,
                )
                .expect("list")
        };
        let count_rows = |rows: &[ThreadRow]| {
            for row in rows {
                let counted = store
                    .thread_message_count(INBOX, Some(SENT), &row.thread_key)
                    .expect("count");
                assert_eq!(counted, 5);
            }
        };
        let whole = |with: bool| {
            let mut to: Option<ListCursor> = None;
            let mut seen = 0;
            loop {
                let rows = list(to.as_ref());
                if with {
                    count_rows(&rows);
                }
                seen += rows.len();
                match rows.last() {
                    Some(last) if rows.len() == 100 => {
                        to = Some(ListCursor {
                            last_message_at: last.last_message_at,
                            thread_key: last.thread_key.clone(),
                        })
                    }
                    _ => break,
                }
            }
            assert_eq!(seen, 2_000);
        };
        let (mut without_page, mut with_page, mut without_full, mut with_full) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for _ in 0..41 {
            let start = std::time::Instant::now();
            list(None);
            without_page.push(start.elapsed());
            let start = std::time::Instant::now();
            count_rows(&list(None));
            with_page.push(start.elapsed());
            let start = std::time::Instant::now();
            whole(false);
            without_full.push(start.elapsed());
            let start = std::time::Instant::now();
            whole(true);
            with_full.push(start.elapsed());
        }
        (
            median(without_page),
            median(with_page),
            median(without_full),
            median(with_full),
        )
    };
    println!(
        "Speicher, erste Seite: ohne Anzahl {without_page:?}, mit {with_page:?}; \
         alle 20 Seiten: ohne {without_full:?}, mit {with_full:?}"
    );
    let count = core
        .thread_list(INBOX.into(), ListFilter::All, None, 1, None)
        .await
        .expect("list")
        .rows[0]
        .count;
    println!(
        "erste Seite: {:?}, alle 20 Seiten: {:?}, Anzahl je Gespräch: {count}, \
         gespraech_anzahl allein: {per_query:?} je Gespräch",
        median(first),
        median(whole)
    );
}
