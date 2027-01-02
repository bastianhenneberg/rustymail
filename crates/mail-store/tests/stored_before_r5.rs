//! A database written before the English names (#11774, R5, at 0ee43fb) must
//! read the same after migration 017: every row of every table, value for
//! value, and every search.
//!
//! `fixtures/before_r5` was made once with that old code
//! (`fixtures/before_r5/generator.rs.txt`): two accounts (IMAP and JMAP), a
//! folder below another, messages with body, attachments, search text,
//! references, a draft with a file, an image, copies and a submission, a
//! finished draft, snoozes, remote content permissions, three assistant
//! sources with one chosen and one consent, a signature image and the queue.
//! The test reads all of it with the old names first, straight from a copy,
//! then opens the copy with the store of today and compares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mail_store::{BACKUP_SUFFIX, MARKER_SUFFIX, Store, expression, sibling};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const IMAP: &str = "f563966b-5906-43f6-ab5c-f66716c2a269";

/// Every table: old name, new name, and the columns that change (old, new).
/// Columns not listed keep their name. Written down here on its own, not
/// taken from 017: a name the migration forgets must make this test fail.
/// Old name, new name.
type Rename = (&'static str, &'static str);

const TABLES: &[(&str, &str, &[Rename])] = &[
    (
        "konten",
        "accounts",
        &[
            ("beschriftung", "label"),
            ("adresse", "address"),
            ("protokoll", "protocol"),
            ("zugang_json", "server_access_json"),
            ("tresor_kennung", "keyring_id"),
            ("zuletzt_geprueft_am", "last_checked_at"),
            ("gesundheit", "health"),
            ("absendername", "sender_name"),
            ("signatur", "signature"),
            ("signatur_art", "signature_kind"),
            ("signatur_html", "signature_html"),
            ("formatiert", "formatted"),
        ],
    ),
    (
        "ordner",
        "folders",
        &[
            ("konto_id", "account_id"),
            ("pfad", "path"),
            ("trenner", "delimiter"),
            ("rolle", "role"),
            ("gesamt", "total"),
            ("ungelesen", "unread"),
            ("abgeglichen_am", "synced_at"),
            ("server_anzahl", "server_count"),
            ("zustand", "state"),
            ("sortierung", "sort_order"),
            ("vollstaendig", "complete"),
        ],
    ),
    (
        "nachrichten",
        "messages",
        &[
            ("konto_id", "account_id"),
            ("ordner_id", "folder_id"),
            ("server_kennung", "server_id"),
            ("thread_schluessel", "thread_key"),
            ("betreff", "subject"),
            ("von_name", "from_name"),
            ("von_adresse", "from_address"),
            ("gesendet_am", "sent_at"),
            ("empfangen_am", "received_at"),
            ("groesse", "size"),
            ("flaggen", "flags"),
            ("hat_anhang", "has_attachment"),
            ("koerper_geholt", "body_fetched"),
            ("gelesen", "seen"),
            ("markiert", "flagged"),
            ("betreff_normalisiert", "subject_normalized"),
            ("empfaenger", "recipients"),
            ("bezuege_bekannt", "references_known"),
            ("anhang_bekannt", "attachment_checked"),
        ],
    ),
    (
        "koerper",
        "bodies",
        &[("nachricht_id", "local_id"), ("roh", "raw")],
    ),
    (
        "anhaenge",
        "attachments",
        &[
            ("nachricht_id", "local_id"),
            ("dateiname", "filename"),
            ("medientyp", "media_type"),
            ("groesse", "size"),
            ("pfad", "path"),
        ],
    ),
    (
        "ausstehend",
        "queue",
        &[
            ("konto_id", "account_id"),
            ("art", "kind"),
            ("nutzlast_json", "payload_json"),
            ("angelegt_am", "created_at"),
            ("versuche", "attempts"),
            ("letzter_fehler", "last_error"),
        ],
    ),
    (
        "entwuerfe",
        "drafts",
        &[
            ("konto_id", "account_id"),
            ("art", "kind"),
            ("bezug_nachricht_id", "reference_id"),
            ("bezug_offen", "reference_pending"),
            ("antwort_auf", "in_reply_to"),
            ("kette_json", "chain_json"),
            ("an", "to_addresses"),
            ("kopie", "cc_addresses"),
            ("blindkopie", "bcc_addresses"),
            ("betreff", "subject"),
            ("stand", "version"),
            ("aenderung", "revision"),
            ("hochgeladen", "uploaded_revision"),
            ("versuche", "attempts"),
            ("zustand", "state"),
            ("geaendert_am", "changed_at"),
            ("versand_message_id", "submission_message_id"),
            ("versand_am", "submitted_at"),
            ("mit_signatur", "with_signature"),
        ],
    ),
    (
        "entwurf_dateien",
        "draft_files",
        &[
            ("entwurf_id", "draft_id"),
            ("stelle", "position"),
            ("dateiname", "filename"),
            ("medientyp", "media_type"),
            ("inhalt", "content"),
        ],
    ),
    (
        "entwurf_kopien",
        "draft_copies",
        &[
            ("entwurf_id", "draft_id"),
            ("ordner_id", "folder_id"),
            ("eigene_message_id", "own_message_id"),
            ("kennung", "remote_id"),
            ("aktuell", "is_current"),
            ("gesehen", "seen"),
            ("versuche", "attempts"),
        ],
    ),
    (
        "schlummernd",
        "snoozed",
        &[
            ("konto_id", "account_id"),
            ("thread_schluessel", "thread_key"),
            ("bis", "until"),
            ("schluesselwort", "keyword"),
            ("geweckt_am", "woken_at"),
        ],
    ),
    (
        "signatur_bilder",
        "signature_images",
        &[
            ("konto_id", "account_id"),
            ("stelle", "position"),
            ("dateiname", "filename"),
            ("medientyp", "media_type"),
            ("inhalt", "content"),
        ],
    ),
    (
        "suchtext",
        "search_text",
        &[
            ("zeile", "id"),
            ("nachricht_id", "local_id"),
            ("betreff", "subject"),
            ("von", "sender"),
            ("an", "recipients"),
        ],
    ),
    (
        "suche",
        "search",
        &[
            ("betreff", "subject"),
            ("von", "sender"),
            ("an", "recipients"),
        ],
    ),
    (
        "bilderfreigaben",
        "remote_content_permissions",
        &[("absender", "sender"), ("seit", "since")],
    ),
    (
        "bezuege",
        "message_references",
        &[("nachricht_id", "local_id")],
    ),
    ("assistent", "assistant", &[("gewaehlt", "selected")]),
    (
        "assistent_quellen",
        "assistant_sources",
        &[
            ("kennung", "id"),
            ("art", "kind"),
            ("adresse", "address"),
            ("modell", "model"),
        ],
    ),
    (
        "assistent_konten",
        "assistant_accounts",
        &[("konto_id", "account_id"), ("seit", "since")],
    ),
    (
        "wanderungen",
        "migrations",
        &[("gelaufen_am", "applied_at")],
    ),
];

/// Indexes and triggers: old name, new name.
const INDEXES: &[Rename] = &[
    ("nachrichten_thread", "messages_thread"),
    ("nachrichten_ordner_zeit", "messages_folder_time"),
    ("nachrichten_message_id", "messages_message_id"),
    ("nachrichten_ungelesen", "messages_unread"),
    ("nachrichten_betreff_norm", "messages_subject_normalized"),
    ("nachrichten_anhang_offen", "messages_attachment_unchecked"),
    ("entwuerfe_konto", "drafts_account"),
    ("entwurf_dateien_entwurf", "draft_files_draft"),
    ("entwurf_kopien_entwurf", "draft_copies_draft"),
    ("entwurf_kopien_ort", "draft_copies_location"),
    ("schlummernd_faellig", "snoozed_due"),
    ("bezuege_message_id", "message_references_message_id"),
    ("suchtext_zur_nachricht", "search_text_to_message"),
];
const TRIGGERS: &[Rename] = &[
    ("suchtext_eingefuegt", "search_text_inserted"),
    ("suchtext_geloescht", "search_text_deleted"),
    ("suchtext_geaendert", "search_text_updated"),
];

/// What is searched before and after. Umlauts and their spellings, words from
/// subject, sender, recipients and text, and one that finds nothing.
const INPUTS: &[&str] = &[
    "Grüße",
    "Gruesse",
    "Mueller",
    "Angebot",
    "Rechnung",
    "eva",
    "Straße",
    "Projekt",
    "Newsletter",
    "kunde",
    "anpassen",
    "zahlen",
    "gibtesnicht",
];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/before_r5/data/postfach.sqlite3")
}

/// A copy in a directory of its own, so the test never writes into the fixture.
fn copy(name: &str) -> (PathBuf, PathBuf) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "rm-before-r5-{name}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("directory");
    let path = dir.join("postfach.sqlite3");
    std::fs::copy(fixture(), &path).expect("copy");
    (dir, path)
}

fn value(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(v) => format!("i{v}"),
        ValueRef::Real(v) => format!("r{v}"),
        ValueRef::Text(v) => format!("t{}", String::from_utf8_lossy(v)),
        ValueRef::Blob(v) => format!(
            "b{}",
            v.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ),
    }
}

/// The columns in their order, and every row, sorted.
fn table(connection: &Connection, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let columns: Vec<String> = connection
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .expect("columns")
        .query_map([name], |row| row.get(0))
        .expect("columns")
        .collect::<rusqlite::Result<_>>()
        .expect("columns");
    assert!(!columns.is_empty(), "table {name} is missing");
    let order = (1..=columns.len())
        .map(|i| i.to_string())
        .collect::<Vec<_>>();
    let mut query = connection
        .prepare(&format!(
            "SELECT {} FROM \"{name}\" ORDER BY {}",
            columns
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", "),
            order.join(", ")
        ))
        .expect(name);
    let rows = query
        .query_map([], |row| {
            Ok((0..columns.len())
                .map(|i| value(row.get_ref(i).expect("value")))
                .collect())
        })
        .expect(name)
        .collect::<rusqlite::Result<_>>()
        .expect(name);
    (columns, rows)
}

fn hits(connection: &Connection, fts: &str, input: &str) -> Vec<i64> {
    let Some(expression) = expression(input) else {
        return Vec::new();
    };
    connection
        .prepare(&format!(
            "SELECT rowid FROM {fts} WHERE {fts} MATCH ?1 ORDER BY rowid"
        ))
        .expect("search")
        .query_map([expression], |row| row.get(0))
        .expect("search")
        .collect::<rusqlite::Result<_>>()
        .expect("search")
}

fn strings(connection: &Connection, sql: &str) -> Vec<String> {
    connection
        .prepare(sql)
        .expect(sql)
        .query_map([], |row| row.get(0))
        .expect(sql)
        .collect::<rusqlite::Result<_>>()
        .expect(sql)
}

/// The structure of an index: per key column its name, order and collation,
/// and whether it is unique and partial.
fn index(connection: &Connection, name: &str, renamed: &BTreeMap<&str, &str>) -> String {
    let columns: Vec<String> = connection
        .prepare("SELECT name, desc, coll, key FROM pragma_index_xinfo(?1) ORDER BY seqno")
        .expect("xinfo")
        .query_map([name], |row| {
            let column: Option<String> = row.get(0)?;
            let column = column.unwrap_or_else(|| "<rowid>".into());
            let column = renamed
                .get(column.as_str())
                .map_or(column.clone(), |c| (*c).to_owned());
            Ok(format!(
                "{column} desc={} coll={} key={}",
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?
            ))
        })
        .expect("xinfo")
        .collect::<rusqlite::Result<_>>()
        .expect("xinfo");
    let (table, unique, partial): (String, i64, i64) = connection
        .query_row(
            "SELECT m.tbl_name, l.\"unique\", l.partial
             FROM sqlite_master m, pragma_index_list(m.tbl_name) l
             WHERE m.name = ?1 AND l.name = ?1",
            [name],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("index list");
    let _ = table;
    format!("unique={unique} partial={partial} {}", columns.join("; "))
}

/// Every row of every table and every search, before and after.
#[test]
fn every_row_and_every_search_is_as_before() {
    let (dir, path) = copy("rows");
    let old = Connection::open(&path).expect("open old");
    let before: Vec<_> = TABLES
        .iter()
        .filter(|(old_name, ..)| *old_name != "suche")
        .map(|(old_name, ..)| table(&old, old_name))
        .collect();
    let sequence_before = table(&old, "sqlite_sequence").1;
    let hits_before: Vec<Vec<i64>> = INPUTS
        .iter()
        .map(|input| hits(&old, "suche", input))
        .collect();
    let row_to_message: BTreeMap<i64, String> = old
        .prepare("SELECT zeile, nachricht_id FROM suchtext")
        .expect("search text")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("search text")
        .collect::<rusqlite::Result<_>>()
        .expect("search text");
    drop(old);
    for name in [
        "konten",
        "nachrichten",
        "entwuerfe",
        "assistent_quellen",
        "ausstehend",
    ] {
        let index = TABLES
            .iter()
            .filter(|(o, ..)| *o != "suche")
            .position(|(o, ..)| *o == name);
        assert!(
            !before[index.expect(name)].1.is_empty(),
            "fixture: {name} is empty"
        );
    }
    assert!(
        hits_before[0].len() >= 2,
        "fixture: \"Grüße\" finds too little"
    );
    assert_eq!(
        hits_before[0], hits_before[1],
        "Grüße and Gruesse find each other"
    );

    let store = Store::open(&path).expect("migrate");
    let new = store.connection();

    for ((old_name, new_name, renamed), (columns, rows)) in TABLES
        .iter()
        .filter(|(old_name, ..)| *old_name != "suche")
        .zip(&before)
    {
        let (columns_after, mut rows_after) = table(new, new_name);
        let mut expected: Vec<String> = columns
            .iter()
            .map(|c| {
                renamed
                    .iter()
                    .find(|(o, _)| o == c)
                    .map_or(c.clone(), |(_, n)| (*n).to_owned())
            })
            .collect();
        if *new_name == "folders" {
            // 018 appends one column, 0 in every row; the rest stays.
            expected.push("unread_at_server".to_owned());
            for row in &mut rows_after {
                assert_eq!(row.pop().as_deref(), Some("i0"), "018 starts at 0");
            }
        }
        if *new_name == "accounts" {
            // 019 appends one column, 'private' in every row; the rest stays.
            expected.push("area".to_owned());
            for row in &mut rows_after {
                assert_eq!(row.pop().as_deref(), Some("tprivate"), "019: private");
            }
        }
        if *new_name == "messages" {
            // 020 appends one column, empty in every row; the rest stays.
            expected.push("auto_submitted".to_owned());
            for row in &mut rows_after {
                assert_eq!(row.pop().as_deref(), Some("NULL"), "020: never read");
            }
        }
        assert_eq!(
            columns_after, expected,
            "columns of {old_name} → {new_name}"
        );
        if *new_name == "migrations" {
            // 017 to 020 add their own rows; the 16 before stay as they were.
            for name in [
                "t017_english_names",
                "t018_unread_at_server",
                "t019_account_area",
                "t020_auto_submitted",
            ] {
                let before = rows_after.len();
                rows_after.retain(|row| row[0] != name);
                assert_eq!(before - rows_after.len(), 1, "{name} is recorded once");
            }
        }
        assert_eq!(&rows_after, rows, "rows of {old_name} → {new_name}");
    }

    let sequence_after = table(new, "sqlite_sequence").1;
    let renamed_sequence: Vec<Vec<String>> = sequence_before
        .iter()
        .map(|row| {
            let name = if row[0] == "tausstehend" {
                "tqueue".to_owned()
            } else {
                row[0].clone()
            };
            vec![name, row[1].clone()]
        })
        .collect();
    assert_eq!(
        sequence_after, renamed_sequence,
        "AUTOINCREMENT goes on where it was"
    );

    for (input, before) in INPUTS.iter().zip(&hits_before) {
        assert_eq!(&hits(new, "search", input), before, "search for {input:?}");
        let expected: BTreeSet<&str> = before
            .iter()
            .map(|row| row_to_message[row].as_str())
            .collect();
        let found = store.search_messages(IMAP, input, 50).expect("search");
        for hit in &found {
            assert!(
                expected.contains(hit.local_id.as_str()),
                "{input:?}: {}",
                hit.local_id
            );
        }
        let imap_expected = expected.iter().any(|id| id.starts_with(IMAP));
        assert_eq!(
            !found.is_empty(),
            imap_expected,
            "{input:?} through the store"
        );
    }
    new.execute(
        "INSERT INTO search (search, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .expect("the rebuilt index matches search_text");

    // The store reads what the old code wrote.
    assert_eq!(store.accounts().expect("accounts").len(), 2);
    let draft = store.draft("d-1").expect("read").expect("draft");
    assert_eq!(draft.fields.to, "kunde@beispiel.de, Eva <eva@beispiel.de");
    assert_eq!(draft.state, "offen");
    assert!(draft.submission.is_some());
    assert_eq!(store.draft_files("d-1").expect("files").len(), 1);
    assert_eq!(store.draft_images("d-1").expect("images").len(), 1);
    assert_eq!(
        store.signature_images(IMAP).expect("images")[0].content,
        [0x89, b'P', b'N', b'G', 0, 0xff, 0xfe, 7]
    );
    let source = store
        .assistant_source("claude_abo")
        .expect("read")
        .expect("source");
    assert_eq!(source.kind, "claude_abo");
    assert_eq!(
        store
            .selected_assistant()
            .expect("read")
            .map(|s| s.id)
            .as_deref(),
        Some("claude_abo")
    );
    assert_eq!(store.remote_content().expect("read").len(), 2);
    let jobs = store.jobs(IMAP, 10).expect("jobs");
    assert!(
        jobs[0].payload_json.contains("\"Verschieben\""),
        "serde keys stay German"
    );
    assert!(
        store
            .snooze_entry(IMAP, "m4@beispiel.de")
            .expect("read")
            .is_some()
    );

    // The backup holds the old database, unchanged.
    let backup = Connection::open(sibling(&path, BACKUP_SUFFIX)).expect("backup");
    assert_eq!(table(&backup, "nachrichten"), before[2]);
    assert!(!sibling(&path, MARKER_SUFFIX).exists());
    drop((store, backup));
    let _ = std::fs::remove_dir_all(&dir);
}

/// After 017 there is no German name left: the set of tables, indexes and
/// triggers is exactly the English one, and every index has the same
/// columns, order, collation, uniqueness and condition as before.
#[test]
fn only_english_names_are_left() {
    let (dir, path) = copy("names");
    let old = Connection::open(&path).expect("open old");
    let renamed_columns: BTreeMap<&str, BTreeMap<&str, &str>> = TABLES
        .iter()
        .map(|(o, _, columns)| (*o, columns.iter().copied().collect()))
        .collect();
    let index_tables: BTreeMap<String, String> = strings(
        &old,
        "SELECT name || '|' || tbl_name FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL",
    )
    .into_iter()
    .map(|line| {
        let (index, table) = line.split_once('|').expect("pair");
        (index.to_owned(), table.to_owned())
    })
    .collect();
    let indexes_before: Vec<String> = INDEXES
        .iter()
        .map(|(o, _)| {
            let table = index_tables
                .get(*o)
                .unwrap_or_else(|| panic!("fixture: index {o}"));
            index(&old, o, &renamed_columns[table.as_str()])
        })
        .collect();
    drop(old);

    let store = Store::open(&path).expect("migrate");
    let new = store.connection();
    let legacy: bool = new
        .query_row("PRAGMA legacy_alter_table", [], |row| row.get(0))
        .expect("pragma");
    assert!(!legacy);

    let objects: BTreeSet<String> = strings(
        new,
        "SELECT name FROM sqlite_master
         WHERE name NOT LIKE 'sqlite_autoindex_%' AND name <> 'sqlite_sequence'",
    )
    .into_iter()
    .collect();
    let mut expected: BTreeSet<String> = TABLES.iter().map(|(_, n, _)| (*n).to_owned()).collect();
    expected.extend(INDEXES.iter().map(|(_, n)| (*n).to_owned()));
    expected.extend(TRIGGERS.iter().map(|(_, n)| (*n).to_owned()));
    expected.extend(
        [
            "search_config",
            "search_data",
            "search_docsize",
            "search_idx",
        ]
        .map(String::from),
    );
    // New since then: 020.
    expected.insert("messages_auto_submitted_open".to_owned());
    assert_eq!(objects, expected, "tables, indexes and triggers");
    let autoindexes = strings(
        new,
        "SELECT name FROM sqlite_master WHERE name LIKE 'sqlite_autoindex_%'",
    );
    for name in &autoindexes {
        let owner = name
            .trim_start_matches("sqlite_autoindex_")
            .rsplit_once('_')
            .expect("n")
            .0;
        assert!(expected.contains(owner), "{name}");
    }

    let old_columns: BTreeSet<&str> = TABLES
        .iter()
        .flat_map(|(_, _, columns)| columns.iter().map(|(o, _)| *o))
        .collect();
    for (_, new_name, _) in TABLES {
        for column in strings(
            new,
            &format!("SELECT name FROM pragma_table_info('{new_name}')"),
        ) {
            assert!(
                !old_columns.contains(column.as_str()),
                "{new_name}.{column}"
            );
        }
    }

    for ((_, new_name), before) in INDEXES.iter().zip(&indexes_before) {
        assert_eq!(
            &index(new, new_name, &BTreeMap::new()),
            before,
            "index {new_name}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The three triggers keep the rebuilt index in step: a new message is found,
/// a changed text is found by its new words only, a removed message no more.
#[test]
fn the_triggers_keep_the_rebuilt_index_current() {
    let (dir, path) = copy("triggers");
    let mut store = Store::open(&path).expect("migrate");
    let inbox = format!("{IMAP}/INBOX");
    let found = |store: &Store, input: &str| -> Vec<String> {
        store
            .search_messages(IMAP, input, 50)
            .expect("search")
            .into_iter()
            .map(|hit| hit.local_id)
            .collect()
    };
    assert_eq!(found(&store, "Rechnung"), [format!("{inbox}/3")]);

    store
        .set_search_body(&format!("{inbox}/3"), "", "Gutschrift statt Zahlung")
        .expect("update");
    assert_eq!(found(&store, "Gutschrift"), [format!("{inbox}/3")]);
    assert!(
        found(&store, "Anhang").is_empty(),
        "the old text is out of the index"
    );

    store
        .remove_messages(&inbox, &["3".to_owned()])
        .expect("remove");
    assert!(
        found(&store, "Rechnung").is_empty(),
        "removed with its message"
    );
    store
        .connection()
        .execute(
            "INSERT INTO search (search, rank) VALUES ('integrity-check', 1)",
            [],
        )
        .expect("integrity");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
