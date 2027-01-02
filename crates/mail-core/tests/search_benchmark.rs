//! Measurement: how long does a search per keystroke take with 5000 mails?
//!
//! A search runs on every keystroke. Anything above ~16 ms here is noticeable
//! while typing. The measurement runs against a file (as on the device,
//! with WAL), not against an in-memory database, and includes snippet and
//! highlighting — what the UI really waits for.
//!
//! ```sh
//! cargo test --release -p mail-core --test search_benchmark -- --ignored --nocapture
//! ```

use std::time::Instant;

use mail_core::search;
use mail_store::{AccountRow, MessageRow, Store};

const MAILS: usize = 5000;

const WORDS: &[&str] = &[
    "Angebot",
    "Rechnung",
    "Termin",
    "Montag",
    "Dienstag",
    "Lieferung",
    "Ziegel",
    "Dach",
    "Baustelle",
    "Projekt",
    "Besprechung",
    "Unterlagen",
    "Vertrag",
    "Kündigung",
    "Grüße",
    "Freundliche",
    "Rückfrage",
    "Änderung",
    "Bestätigung",
    "Zahlung",
    "Mahnung",
    "Frist",
    "Übergabe",
    "Abnahme",
    "Gutachten",
    "Fenster",
    "Heizung",
    "Elektrik",
    "Statik",
    "Plan",
    "und",
    "der",
    "die",
    "das",
    "mit",
    "für",
    "bitte",
    "wir",
    "Sie",
    "Ihnen",
    "noch",
    "schon",
    "morgen",
    "heute",
    "Woche",
    "Kosten",
    "Preis",
    "Euro",
    "Anlage",
    "Datei",
    "Foto",
    "Müller",
    "Schmidt",
    "Weiß",
    "Köln",
    "München",
    "Göttingen",
    "Straße",
    "Haus",
    "Wohnung",
    "Mieter",
];

/// A small random generator without a crate of its own: linear
/// congruential, fixed seed — every measurement sees the same contents.
struct Random(u64);
impl Random {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize
    }
    fn word(&mut self) -> &'static str {
        WORDS[self.next() % WORDS.len()]
    }
    fn sentence(&mut self, words: usize) -> String {
        (0..words)
            .map(|_| self.word())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).expect("number"));
    values[values.len() / 2]
}

#[test]
#[ignore = "Messung, kein Test: mit --release und --nocapture laufen lassen"]
fn search_per_keystroke_with_5000_mails() {
    let folder = tempfile::tempdir().expect("directory");
    let mut store = Store::open(&folder.path().join("messung.db")).expect("database");
    store
        .write_account(&AccountRow {
            id: "k1".into(),
            label: "Messung".into(),
            address: "messung@beispiel.example".into(),
            protocol: "imap".into(),
            server_access_json: None,
            keyring_id: None,
            last_checked_at: None,
            health: None,
            sender_name: None,
        })
        .expect("account");
    for path in ["INBOX", "Sent", "Archiv"] {
        store
            .save_folder(&format!("k1/{path}"), "k1", path, '/')
            .expect("folder");
    }

    let mut random = Random(11395);
    let setup = Instant::now();
    let mut rows = Vec::with_capacity(MAILS);
    let mut texts = Vec::with_capacity(MAILS);
    for position in 0..MAILS {
        let folder = ["INBOX", "Sent", "Archiv"][position % 3];
        let subject = random.sentence(4);
        rows.push(MessageRow {
            id: format!("k1/{folder}/{position}"),
            account_id: "k1".into(),
            folder_id: format!("k1/{folder}"),
            server_id: position.to_string(),
            message_id: None,
            thread_key: format!("t{}", position / 3),
            subject_normalized: subject.to_lowercase(),
            subject,
            from_name: Some(format!("{} {}", random.word(), random.word())),
            from_address: format!("person{}@beispiel.example", position % 200),
            sent_at: position as i64 * 60_000,
            received_at: None,
            auto_submitted: None,
            size: 2000,
            flags: String::new(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        });
        // About 250 words, ~1.8 KB — an ordinary business mail.
        texts.push((format!("k1/{folder}/{position}"), random.sentence(250)));
    }
    store.write_messages(&rows).expect("write");
    for (id, text) in &texts {
        store.write_body(id, Some(text), None, b"").expect("body");
        store
            .set_search_body(id, "Bauleitung bau@firma.example", text)
            .expect("index");
    }
    println!(
        "Aufbau: {MAILS} Mails mit Körper in {:.0} ms",
        setup.elapsed().as_secs_f64() * 1000.0
    );
    // A rare word, so that a narrow hit is measured too.
    store
        .write_messages(&[MessageRow {
            id: "k1/INBOX/selten".into(),
            server_id: "selten".into(),
            subject: "Dachsanierung Göttingen".into(),
            ..rows[0].clone()
        }])
        .expect("write");

    // Typing, letter by letter — as in the search field.
    for input in [
        "Dachsanierung",
        "Grüße",
        "Kündigung Frist",
        "Bauleitung",
        "xyzquatsch",
    ] {
        let mut times = Vec::new();
        let mut last_hits = 0;
        for end in 1..=input.chars().count() {
            let part: String = input.chars().take(end).collect();
            let words = search::words(&part);
            let start = Instant::now();
            let hits = store.search_messages("k1", &part, 50).expect("search");
            for row in &hits {
                let _ = search::pieces(&row.subject, &words);
                if let Some(text) = &row.text {
                    let _ = search::snippet(text, &words);
                }
            }
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            last_hits = hits.len();
        }
        let highest = times.iter().cloned().fold(0.0, f64::max);
        println!(
            "„{input}“: {} Tastendrücke, Median {:.2} ms, höchstens {:.2} ms (erster: {:.2} ms), {last_hits} Treffer am Ende",
            times.len(),
            median(times.clone()),
            highest,
            times[0],
        );
    }

    for input in ["Grüße", "Bauleitung"] {
        let store_only: Vec<f64> = (0..20)
            .map(|_| {
                let start = Instant::now();
                store.search_messages("k1", input, 50).expect("search");
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        let match_only: Vec<f64> = (0..20)
            .map(|_| {
                let start = Instant::now();
                let _: i64 = store
                    .connection()
                    .query_row(
                        "SELECT count(*) FROM search WHERE search MATCH ?1",
                        [mail_store::expression(input).expect("expression")],
                        |z| z.get(0),
                    )
                    .expect("count");
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        println!(
            "„{input}“ aufgeteilt: nur Speicher {:.2} ms, nur MATCH {:.2} ms",
            median(store_only),
            median(match_only)
        );
    }
    let all: Vec<f64> = (0..20)
        .map(|_| {
            let start = Instant::now();
            store.search_messages("k1", "a", 50).expect("search");
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    println!(
        "Ein einzelner Buchstabe („a“, trifft fast alles): Median {:.2} ms",
        median(all)
    );
}
