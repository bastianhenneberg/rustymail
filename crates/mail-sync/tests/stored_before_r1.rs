//! A database written by the code before the English rename (#11774, R1, at
//! 9862e47) must still read in full: tables, columns, stored values and the
//! JSON of queued operations did not change, only the Rust names did.
//!
//! The fixture `fixtures/before_r1.sqlite` was created once with the old
//! code and is never regenerated. If this test fails, a rename reached
//! something that is stored.

use std::path::PathBuf;

use mail_store::{ListFilter, Store, TimeOrder};
use mail_sync::PendingOperation;

fn open_copy() -> (Store, PathBuf) {
    let dir = std::env::temp_dir().join(format!("rm-before-r1-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("store.sqlite");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/before_r1.sqlite");
    std::fs::copy(&fixture, &path).expect("copy fixture");
    (Store::open(&path).expect("open old database"), dir)
}

#[test]
fn database_from_before_r1_reads_completely() {
    let (store, dir) = open_copy();

    // Account
    let account = store.account("k1").expect("account").expect("k1 exists");
    assert_eq!(account.label, "Arbeit");
    assert_eq!(account.address, "ich@example.org");
    assert_eq!(account.protocol, "imap");
    assert_eq!(
        account.server_access_json.as_deref(),
        Some(r#"{"host":"imap.example.org","port":993}"#)
    );
    assert_eq!(account.keyring_id.as_deref(), Some("konto:k1"));
    assert_eq!(account.health.as_deref(), Some("anmeldung_noetig"));
    assert_eq!(account.sender_name.as_deref(), Some("Ich Selbst"));
    assert_eq!(store.accounts().expect("accounts").len(), 1);

    // Folders and their sync state
    assert_eq!(store.uidvalidity("o1").expect("uidvalidity"), Some(4711));
    let state = store
        .folder_sync_state("o1")
        .expect("state")
        .expect("o1 has a state");
    assert_eq!(
        (
            state.uidvalidity,
            state.uidnext,
            state.count,
            state.highestmodseq
        ),
        (Some(4711), Some(43), Some(2), Some(99))
    );
    assert_eq!(
        store.sort_order("o1").expect("sort order").as_deref(),
        Some("aelteste_zuerst")
    );
    assert_eq!(store.server_ids("o1").expect("server ids"), ["41", "42"]);
    assert_eq!(
        store.unread_per_folder("k1").expect("unread").get("o1"),
        Some(&1)
    );

    // Messages, body, attachments, references, search
    let messages = store.messages_in_thread("o1", "t1").expect("thread");
    assert_eq!(messages.len(), 2);
    let first = messages.iter().find(|m| m.id == "n1").expect("n1");
    assert_eq!(first.subject, "Grüße aus Köln");
    assert_eq!(first.from_address, "joerg@example.org");
    assert!(first.seen && first.body_fetched);
    assert_eq!(first.text.as_deref(), Some("Hallo Welt, schöne Grüße"));
    assert_eq!(first.html.as_deref(), Some("<p>Hallo</p>"));
    let (_, raw) = store.raw_message("n1").expect("raw").expect("n1 raw");
    assert_eq!(
        raw.as_deref(),
        Some(&b"From: joerg@example.org\r\n\r\nHallo"[..])
    );
    let attachments = store.attachments("n1").expect("attachments");
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0].filename, "Rechnung.pdf");
    assert_eq!(attachments[0].media_type, "application/pdf");
    assert_eq!(
        store
            .threads_referencing("a@example.org")
            .expect("references"),
        ["t1"]
    );
    let threads = store
        .thread_page(
            "o1",
            ListFilter::All,
            TimeOrder::NewestFirst,
            None,
            None,
            10,
        )
        .expect("thread page");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].count, 2);
    assert!(threads[0].unread && threads[0].flagged && threads[0].has_attachment);
    let hits = store.search_messages("k1", "köln", 10).expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].thread_key, "t1");

    // Snooze
    let snooze = store
        .snooze_entry("k1", "b@example.org")
        .expect("snooze")
        .expect("entry");
    assert_eq!(snooze.until, 1_700_000_900_000);
    assert_eq!(snooze.keyword, "$schlummer-1700000900000");
    assert_eq!(
        store.next_wake_at("k1").expect("wake"),
        Some(1_700_000_900_000)
    );

    // Signature
    let signature = store.signature_row("k1").expect("signature").expect("row");
    assert_eq!(signature.kind, "html");
    assert_eq!(signature.text.as_deref(), Some("-- \nIch"));
    assert_eq!(
        signature.html.as_deref(),
        Some("<p>Ich <img src=\"cid:logo\"></p>")
    );
    let images = store.signature_images("k1").expect("images");
    assert_eq!(images.len(), 1);
    assert_eq!(
        (images[0].content_id.as_str(), images[0].filename.as_str()),
        ("logo", "logo.png")
    );
    assert_eq!(store.formatted("k1").expect("formatted"), Some(false));

    // Remote content permission
    assert_eq!(
        store.remote_content().expect("remote content"),
        ["joerg@example.org"]
    );

    // Draft
    let draft = store.draft("e1").expect("draft").expect("e1");
    assert_eq!(draft.kind, "antwort");
    assert_eq!(draft.reference_id.as_deref(), Some("n1"));
    assert_eq!(draft.in_reply_to.as_deref(), Some("a@example.org"));
    assert_eq!(draft.chain_json, r#"["a@example.org"]"#);
    assert_eq!(draft.fields.to, "joerg@example.org");
    assert_eq!(draft.fields.cc, "c@example.org");
    assert_eq!(draft.fields.subject, "Re: Grüße aus Köln");
    assert_eq!(draft.fields.text, "Danke!");
    assert!(draft.fields.with_signature);
    assert_eq!(draft.fields.html.as_deref(), Some("<p>Danke!</p>"));
    let files = store.draft_files("e1").expect("files");
    assert_eq!(files.len(), 1);
    assert_eq!((files[0].filename.as_str(), files[0].size), ("Plan.txt", 4));
    let images = store.draft_images("e1").expect("draft images");
    assert_eq!(
        (images[0].content_id.as_str(), images[0].content.as_slice()),
        ("bild1", &[9, 9][..])
    );
    let submissions = store.drafts_in_submission("k1").expect("submission");
    assert_eq!(submissions.len(), 1);
    assert_eq!(submissions[0].0, "e1");
    assert_eq!(submissions[0].1.message_id, "gesendet.e1@rustymail");
    assert_eq!(submissions[0].1.at, 1_700_000_400_000);
    assert_eq!(
        store.draft_for_copy("o2", "7").expect("copy").as_deref(),
        Some("e1")
    );

    // Assistant sources and consent
    let selected = store
        .selected_assistant()
        .expect("selected")
        .expect("q1 selected");
    assert_eq!(selected.id, "q1");
    assert_eq!(selected.kind, "claude_abo");
    assert_eq!(selected.model.as_deref(), Some("sonnet"));
    let ollama = store.assistant_source("q2").expect("source").expect("q2");
    assert_eq!(ollama.kind, "ollama");
    assert_eq!(ollama.address.as_deref(), Some("http://localhost:11434"));
    assert_eq!(
        store.assistant_consent("k1").expect("consent"),
        Some(1_700_000_500_000)
    );

    // Queued operations: the JSON written by the old code deserializes.
    let mut jobs = store.jobs("k1", 10).expect("jobs");
    jobs.extend(store.stuck_jobs("k1").expect("stuck jobs"));
    jobs.sort_by_key(|job| job.id);
    jobs.dedup_by_key(|job| job.id);
    let operations: Vec<PendingOperation> = jobs
        .iter()
        .map(|job| serde_json::from_str(&job.payload_json).expect("old operation JSON"))
        .collect();
    assert_eq!(
        operations,
        [
            PendingOperation::SetFlag {
                local_id: "n1".into(),
                flag: "\\Seen".into(),
                set: true,
            },
            PendingOperation::Move {
                local_id: "n1".into(),
                to_folder_id: "o2".into(),
                year: None,
            },
            PendingOperation::Send {
                draft_id: "e1".into()
            },
            PendingOperation::CopyToSent {
                draft_id: "e1".into()
            },
            PendingOperation::MoveBack {
                message_id: "b@example.org".into(),
                from_folder_id: "o2".into(),
                to_folder_id: "o1".into(),
                unread: true,
                remove_keyword: Some("$schlummer-1700000900000".into()),
                set_keyword: None,
                year: None,
            },
        ]
    );
    // ... and the new code writes the same JSON back.
    for (job, operation) in jobs.iter().zip(&operations) {
        assert_eq!(
            serde_json::to_string(operation).expect("serialize"),
            job.payload_json
        );
    }

    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}
