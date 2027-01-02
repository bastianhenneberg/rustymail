//! The local store. SQLite, offline-first.
//!
//! The app must be readable on a plane and accept drafts on a train. That is
//! why the database is not a cache in front of the server but the source the
//! UI ALWAYS reads from; sync writes into it. A UI that hangs directly on the
//! network has no state it can show when the network is gone.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OptionalExtension};

mod accounts;
mod assistant;
mod attachment;
mod auto_submitted;
mod backfill;
mod correspondents;
mod drafts;
mod list;
mod messages;
mod queue;
mod remote_content;
mod search;
mod signatures;
mod snooze;
pub use accounts::AccountRow;
pub use assistant::SourceRow;
pub use attachment::Unchecked;
pub use auto_submitted::Arrival;
pub use backfill::References;
pub use correspondents::{RecipientRow, SenderRow};
pub use drafts::{
    DraftCopy, DraftFields, DraftFile, DraftFileContent, DraftHeader, DraftImage, DraftRow, Saved,
    ServerDraft, Submission,
};
pub use list::{ListCursor, ListFilter, SenderInfo, TimeOrder};
pub use messages::{
    AttachmentRow, FlagState, FolderSyncState, MessageDetail, MessagePlace, MessageRow,
    ThreadMessage, ThreadRow,
};
pub use queue::{Job, MAX_ATTEMPTS};
pub use search::{SearchRow, expression, search_form, search_terms};
pub use signatures::{SignatureImageRow, SignatureRow};
pub use snooze::{KEEP_WOKEN_MS, SNOOZE_PREFIX, SnoozeRow, keyword_for, wake_at_from_flags};

/// The migrations, in order. New ones are appended, existing ones never
/// changed: a changed migration does not run again on devices that have
/// already applied it, and there a schema arises that exists nowhere else.
const MIGRATIONS: &[(&str, &str)] = &[
    (
        "001_grundgeruest",
        include_str!("schema/001_grundgeruest.sql"),
    ),
    (
        "002_flaggen_spalten",
        include_str!("schema/002_flaggen_spalten.sql"),
    ),
    (
        "003_absendername",
        include_str!("schema/003_absendername.sql"),
    ),
    (
        "004_abgleich_stand",
        include_str!("schema/004_abgleich_stand.sql"),
    ),
    ("005_suche", include_str!("schema/005_suche.sql")),
    ("006_entwuerfe", include_str!("schema/006_entwuerfe.sql")),
    ("007_schlummern", include_str!("schema/007_schlummern.sql")),
    (
        "008_entwurf_versand",
        include_str!("schema/008_entwurf_versand.sql"),
    ),
    (
        "009_html_signatur",
        include_str!("schema/009_html_signatur.sql"),
    ),
    ("010_formatiert", include_str!("schema/010_formatiert.sql")),
    ("011_empfaenger", include_str!("schema/011_empfaenger.sql")),
    (
        "012_bilderfreigaben",
        include_str!("schema/012_bilderfreigaben.sql"),
    ),
    ("013_sortierung", include_str!("schema/013_sortierung.sql")),
    ("014_nachholen", include_str!("schema/014_nachholen.sql")),
    ("015_anhang", include_str!("schema/015_anhang.sql")),
    ("016_assistent", include_str!("schema/016_assistent.sql")),
    (ENGLISH_NAMES, include_str!("schema/017_english_names.sql")),
    (
        "018_unread_at_server",
        include_str!("schema/018_unread_at_server.sql"),
    ),
    (
        "019_account_area",
        include_str!("schema/019_account_area.sql"),
    ),
    (
        "020_auto_submitted",
        include_str!("schema/020_auto_submitted.sql"),
    ),
];

/// The migration that renames every table, column, index and trigger. Before
/// it runs on a database that already holds data, the store writes a backup.
const ENGLISH_NAMES: &str = "017_english_names";

/// The backup before [`ENGLISH_NAMES`], beside the database file.
pub const BACKUP_SUFFIX: &str = ".vor-017";

/// Set by a later start that found the migration done and the backup there.
pub const MARKER_SUFFIX: &str = ".vor-017.geprueft";

/// How long the backup stays after a later start has seen the migration done.
/// Not a count of starts: the store is opened by every command, every test and
/// maybe several times per process, and after minutes the backup would be gone.
pub const KEEP_BACKUP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// A migration failed and was rolled back: the database is as before.
    #[error("{}", mail_texts::store_migration_failed(.name, .source))]
    Migration {
        name: &'static str,
        source: rusqlite::Error,
    },

    /// The backup before a migration could not be written. Nothing migrated.
    #[error("{}", mail_texts::store_backup_failed(.name, .reason))]
    Backup { name: &'static str, reason: String },
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Where the list of applied migrations lives: under its old name until 017
/// has run, then under the new one.
struct Ledger {
    table: &'static str,
    applied_at: &'static str,
}

impl Ledger {
    const BEFORE_017: Self = Self {
        table: "wanderungen",
        applied_at: "gelaufen_am",
    };
    const SINCE_017: Self = Self {
        table: "migrations",
        applied_at: "applied_at",
    };

    fn find(connection: &Connection) -> rusqlite::Result<Option<Self>> {
        let table: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name IN ('migrations', 'wanderungen')
                 ORDER BY name = 'migrations' DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match table.as_deref() {
            Some("migrations") => Some(Self::SINCE_017),
            Some(_) => Some(Self::BEFORE_017),
            None => None,
        })
    }
}

/// `<database><suffix>`, beside the database file.
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// After 017: a later start sets the marker, and once the marker is older
/// than [`KEEP_BACKUP`] the backup and the marker go. Errors are only logged:
/// a backup left lying around harms nothing.
fn tidy_backup(path: &Path, now: SystemTime) {
    let backup = sibling(path, BACKUP_SUFFIX);
    let marker = sibling(path, MARKER_SUFFIX);
    if !backup.exists() {
        if marker.exists()
            && let Err(error) = std::fs::remove_file(&marker)
        {
            tracing::warn!(%error, "marker without backup not removed");
        }
        return;
    }
    let marked_at = std::fs::metadata(&marker).and_then(|meta| meta.modified());
    match marked_at {
        Err(_) => match std::fs::File::create(&marker) {
            Ok(_) => tracing::info!(marker = %marker.display(), "migration seen done, backup kept"),
            Err(error) => tracing::warn!(%error, "marker not written"),
        },
        Ok(marked_at) => {
            // A marker from the future (clock set back) counts as new.
            let old = now
                .duration_since(marked_at)
                .is_ok_and(|age| age >= KEEP_BACKUP);
            if !old {
                return;
            }
            match std::fs::remove_file(&backup) {
                Ok(()) => {
                    tracing::info!(backup = %backup.display(), "backup removed");
                    if let Err(error) = std::fs::remove_file(&marker) {
                        tracing::warn!(%error, "marker not removed");
                    }
                }
                Err(error) => tracing::warn!(%error, "backup not removed"),
            }
        }
    }
}

pub struct Store {
    connection: Connection,
    /// Local ids `forget_message` took out since the store was opened.
    forgotten: std::cell::RefCell<Vec<String>>,
}

impl Store {
    /// Opens the database at `path` and migrates it to the current state. The
    /// path comes from the platform: on mobile the core must not pick a
    /// directory itself.
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        Self::set_up(connection, Some(path), MIGRATIONS)
    }

    /// In memory, for tests.
    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        Self::set_up(connection, None, MIGRATIONS)
    }

    fn set_up(
        connection: Connection,
        path: Option<&Path>,
        migrations: &[(&'static str, &str)],
    ) -> Result<Self> {
        // WAL: reading does not block while sync writes. Without it the list
        // freezes as long as entries are written in the background.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // Foreign keys are switched off per connection in SQLite. Without this
        // line every ON DELETE CASCADE above is decoration.
        connection.pragma_update(None, "foreign_keys", true)?;

        let mut store = Self {
            connection,
            forgotten: Default::default(),
        };
        let backup_written = store.migrate(path, migrations)?;
        if let Some(path) = path
            && !backup_written
        {
            tidy_backup(path, SystemTime::now());
        }
        Ok(store)
    }

    /// Applies what is missing. Returns whether a backup was written.
    fn migrate(
        &mut self,
        path: Option<&Path>,
        migrations: &[(&'static str, &str)],
    ) -> Result<bool> {
        let ledger = self.ledger()?;
        let applied_before: i64 = self.connection.query_row(
            &format!("SELECT count(*) FROM {}", ledger.table),
            [],
            |row| row.get(0),
        )?;
        let mut backup_written = false;

        for &(name, sql) in migrations {
            let ledger = self.ledger()?;
            let already: bool = self.connection.query_row(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM {} WHERE name = ?1)",
                    ledger.table
                ),
                [name],
                |row| row.get(0),
            )?;
            if already {
                continue;
            }

            // A database that already holds data gets a copy before its names
            // change. A new one has nothing to lose.
            if name == ENGLISH_NAMES
                && applied_before > 0
                && let Some(path) = path
            {
                self.write_backup(path, name)?;
                backup_written = true;
            }

            // A migration has run completely or not at all. Without the
            // transaction an error in the middle of the file leaves half a
            // schema behind, and the next start takes it for finished.
            let failed = |source| StoreError::Migration { name, source };
            let tx = self.connection.transaction()?;
            tx.execute_batch(sql).map_err(failed)?;
            // 017 renames the ledger itself, so look again.
            let ledger = Ledger::find(&tx)
                .map_err(failed)?
                .unwrap_or(Ledger::BEFORE_017);
            tx.execute(
                &format!(
                    "INSERT INTO {} (name, {}) VALUES (?1, unixepoch() * 1000)",
                    ledger.table, ledger.applied_at
                ),
                [name],
            )
            .map_err(failed)?;
            tx.commit().map_err(failed)?;
            tracing::info!(migration = name, "applied");
        }

        Ok(backup_written)
    }

    /// The list of applied migrations. Created on a new database.
    fn ledger(&self) -> Result<Ledger> {
        if let Some(ledger) = Ledger::find(&self.connection)? {
            return Ok(ledger);
        }
        // A new database starts with the list under its old name, like every
        // device before 017; 017 renames it. So a new and a migrated device
        // have the same schema.
        self.connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS wanderungen (
                name        TEXT PRIMARY KEY,
                gelaufen_am INTEGER NOT NULL
            ) STRICT;",
        )?;
        Ok(Ledger::BEFORE_017)
    }

    /// Writes `<database>.vor-017` with `VACUUM INTO`: a consistent copy of
    /// the database including what is still in the WAL, which a file copy of
    /// an open database would miss.
    fn write_backup(&self, path: &Path, name: &'static str) -> Result<()> {
        let failed = |reason: String| StoreError::Backup { name, reason };
        let backup = sibling(path, BACKUP_SUFFIX);
        // Left over from an attempt that did not get through 017: that one
        // never migrated, so the database is still what it was then or newer.
        for stale in [&backup, &sibling(path, MARKER_SUFFIX)] {
            match std::fs::remove_file(stale) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(failed(format!("{}: {error}", stale.display()))),
            }
        }
        let target = backup
            .to_str()
            .ok_or_else(|| failed(mail_texts::store_not_utf8(backup.display())))?;
        self.connection
            .execute("VACUUM INTO ?1", [target])
            .map_err(|error| failed(error.to_string()))?;
        tracing::info!(backup = %backup.display(), "backup written before migration");
        Ok(())
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_is_created_and_migrates_only_once() {
        let store = Store::in_memory().expect("database");
        let tables: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'messages'",
                [],
                |z| z.get(0),
            )
            .expect("query");
        assert_eq!(tables, 1);

        // A second run must not fail, otherwise every second app start
        // breaks.
        let applied: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM migrations", [], |z| z.get(0))
            .expect("query");
        assert_eq!(applied, MIGRATIONS.len() as i64);
    }

    /// A device at version 11 that already has mail: the permissions are
    /// added, the existing data stays.
    #[test]
    fn version_twelve_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("database");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("migrations");
        for (name, sql) in &MIGRATIONS[..11] {
            connection.execute_batch(sql).expect(name);
            connection
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        connection
            .execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k1', 'Ich', 'ich@beispiel.example', 'imap')",
                [],
            )
            .expect("existing data");

        let store = Store::set_up(connection, None, MIGRATIONS).expect("migrate");
        assert!(store.remote_content().expect("empty").is_empty());
        store.set_remote_content("b@x.example").expect("set");
        store.set_remote_content("a@x.example").expect("set");
        store.set_remote_content("a@x.example").expect("duplicate");
        assert_eq!(
            store.remote_content().expect("read"),
            ["a@x.example", "b@x.example"]
        );
        assert!(store.account("k1").expect("read").is_some());
    }

    /// A device at version 12: every folder stays, and none has a sort order
    /// yet.
    #[test]
    fn version_thirteen_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("database");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("migrations");
        for (name, sql) in &MIGRATIONS[..12] {
            connection.execute_batch(sql).expect(name);
            connection
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        connection
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                   VALUES ('k1', 'Ich', 'ich@beispiel.example', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad, uidnext)
                   VALUES ('k1/INBOX', 'k1', 'INBOX', 7), ('k1/Sent', 'k1', 'Sent', 9);",
            )
            .expect("existing data");

        let store = Store::set_up(connection, None, MIGRATIONS).expect("migrate");
        assert_eq!(store.sort_order("k1/INBOX").expect("read"), None);
        store.save_sort_order("k1/INBOX", "absender").expect("save");
        assert_eq!(
            store.sort_order("k1/INBOX").expect("read").as_deref(),
            Some("absender")
        );
        assert_eq!(store.sort_order("k1/Sent").expect("read"), None);
        let version = store.folder_sync_state("k1/INBOX").expect("read");
        assert_eq!(version.expect("existing data").uidnext, Some(7));
    }

    /// A device at version 14: its mail is still unchecked, each one is asked
    /// about once, and the finding of a loaded mail stays.
    #[test]
    fn version_fifteen_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("database");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("migrations");
        for (name, sql) in &MIGRATIONS[..14] {
            connection.execute_batch(sql).expect(name);
            connection
                .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                .expect(name);
        }
        connection
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                   VALUES ('k', 'b', 'a', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad) VALUES ('o', 'k', 'INBOX');
                 INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('o/1', 'k', 'o', '1', 't1', 1), ('o/2', 'k', 'o', '2', 't2', 2),
                        ('o/3', 'k', 'o', '3', 't3', 3);",
            )
            .expect("existing data");

        let mut store = Store::set_up(connection, None, MIGRATIONS).expect("migrate");
        let pending = |store: &Store, count, offset| -> Vec<String> {
            let pending = store
                .without_attachment_check("o", count, offset)
                .expect("read");
            pending.into_iter().map(|mail| mail.server_id).collect()
        };
        assert_eq!(pending(&store, 2, 0), ["3", "2"], "newest first");
        assert_eq!(pending(&store, 2, 1), ["2", "1"]);

        // Mail 3 is loaded while the server is still being asked.
        store.write_attachments("o/3", &[], false).expect("body");
        let findings = [("3".to_owned(), true), ("2".to_owned(), true)];
        let fresh = store.write_attachment_checks("o", &findings);
        assert_eq!(fresh.expect("write"), 1);
        assert_eq!(pending(&store, 9, 0), ["1"]);
        let shown = store.threads("o", None, 9).expect("list");
        let shown: Vec<_> = shown.iter().map(|row| row.has_attachment).collect();
        assert_eq!(shown, [false, true, false]);
    }

    /// A temporary directory of its own per test.
    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let dir = std::env::temp_dir().join(format!("rm-r5-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        dir
    }

    /// A device before R5: migrations 001–016 under the old ledger, with mail,
    /// a search entry, a job in the queue and a chosen assistant. Built with
    /// the old SQL on purpose.
    fn device_before_017(path: &Path) {
        let connection = Connection::open(path).expect("open");
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .expect("wal");
        // Word for word what the code before R5 wrote, so that the stored
        // schema is the one of a real device.
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS wanderungen (
                name        TEXT PRIMARY KEY,
                gelaufen_am INTEGER NOT NULL
            ) STRICT;",
            )
            .expect("ledger");
        let before_017 = MIGRATIONS
            .iter()
            .take_while(|(name, _)| *name != ENGLISH_NAMES);
        for (name, sql) in before_017 {
            connection.execute_batch(sql).expect(name);
            connection
                .execute("INSERT INTO wanderungen VALUES (?1, 7)", [name])
                .expect(name);
        }
        connection
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                   VALUES ('k', 'Ich', 'ich@beispiel.example', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad) VALUES ('k/INBOX', 'k', 'INBOX');
                 INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, betreff, gesendet_am)
                 VALUES ('k/INBOX/1', 'k', 'k/INBOX', '1', 't1', 'Grüße', 1);
                 INSERT INTO suchtext (nachricht_id, betreff, von) VALUES ('k/INBOX/1', 'grusse', 'eva');
                 INSERT INTO ausstehend (konto_id, art, nutzlast_json, angelegt_am)
                   VALUES ('k', 'Verschieben', '{\"Verschieben\":{}}', 2);
                 INSERT INTO entwuerfe (id, konto_id, art, geaendert_am) VALUES ('d', 'k', 'neu', 3);
                 INSERT INTO assistent_quellen (kennung, art) VALUES ('claude_abo', 'claude_abo');
                 INSERT INTO assistent (id, gewaehlt) VALUES (1, 'claude_abo');",
            )
            .expect("existing data");
    }

    /// Every row of every table (shadow tables and `sqlite_sequence`
    /// included), each value with its type, blobs as hex.
    fn rows(connection: &Connection) -> Vec<String> {
        let tables: Vec<String> = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .expect("tables")
            .query_map([], |row| row.get(0))
            .expect("tables")
            .collect::<rusqlite::Result<_>>()
            .expect("tables");
        let mut all = Vec::new();
        for table in tables {
            let mut query = connection
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .expect(&table);
            let columns = query.column_count();
            let mut lines: Vec<String> = query
                .query_map([], |row| {
                    let values = (0..columns)
                        .map(|i| match row.get_ref(i).expect("value") {
                            rusqlite::types::ValueRef::Null => "NULL".to_owned(),
                            rusqlite::types::ValueRef::Integer(v) => format!("i{v}"),
                            rusqlite::types::ValueRef::Real(v) => format!("r{v}"),
                            rusqlite::types::ValueRef::Text(v) => {
                                format!("t{}", String::from_utf8_lossy(v))
                            }
                            rusqlite::types::ValueRef::Blob(v) => format!(
                                "b{}",
                                v.iter().map(|b| format!("{b:02x}")).collect::<String>()
                            ),
                        })
                        .collect::<Vec<_>>();
                    Ok(format!("{table}: {}", values.join(" | ")))
                })
                .expect(&table)
                .collect::<rusqlite::Result<_>>()
                .expect(&table);
            lines.sort();
            all.extend(lines);
        }
        all
    }

    /// The stored schema, line by line.
    fn schema(connection: &Connection) -> Vec<String> {
        connection
            .prepare(
                "SELECT type || ' ' || name || ' ' || tbl_name || ' ' || coalesce(sql, '')
                 FROM sqlite_master ORDER BY type, name",
            )
            .expect("schema")
            .query_map([], |row| row.get(0))
            .expect("schema")
            .collect::<rusqlite::Result<_>>()
            .expect("schema")
    }

    fn rowids(connection: &Connection, table: &str, words: &str) -> Vec<i64> {
        connection
            .prepare(&format!(
                "SELECT rowid FROM {table} WHERE {table} MATCH ?1 ORDER BY rowid"
            ))
            .expect("search")
            .query_map([words], |row| row.get(0))
            .expect("search")
            .collect::<rusqlite::Result<_>>()
            .expect("search")
    }

    /// A new device and a migrated one end with the same schema, and RENAME
    /// rewrote the references (it would not with `legacy_alter_table`).
    #[test]
    fn a_new_and_a_migrated_device_have_the_same_schema() {
        let dir = temp_dir("schema");
        let path = dir.join("postfach.sqlite3");
        device_before_017(&path);
        let migrated = Store::open(&path).expect("migrate");
        let new = Store::in_memory().expect("new");

        let legacy: bool = migrated
            .connection()
            .query_row("PRAGMA legacy_alter_table", [], |row| row.get(0))
            .expect("pragma");
        assert!(!legacy, "RENAME would leave references to the old names");
        assert_eq!(schema(migrated.connection()), schema(new.connection()));
        let ledger: Vec<String> = migrated
            .connection()
            .prepare("SELECT name FROM migrations ORDER BY name")
            .expect("ledger")
            .query_map([], |row| row.get(0))
            .expect("ledger")
            .collect::<rusqlite::Result<_>>()
            .expect("ledger");
        let all: Vec<&str> = MIGRATIONS.iter().map(|(name, _)| *name).collect();
        assert_eq!(ledger, all);
        let sequence: String = migrated
            .connection()
            .query_row("SELECT name FROM sqlite_sequence", [], |row| row.get(0))
            .expect("sequence");
        assert_eq!(sequence, "queue");
        assert_eq!(rowids(migrated.connection(), "search", "gru*"), [1]);
        let check: String = migrated
            .connection()
            .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
            .optional()
            .expect("check")
            .unwrap_or_else(|| "ok".to_owned());
        assert_eq!(check, "ok");
        drop(migrated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An error in the middle of 017, after the search index is gone and half
    /// the names are new: everything is as before, and the backup is there.
    #[test]
    fn an_error_in_migration_17_leaves_the_old_database() {
        let dir = temp_dir("abort");
        let path = dir.join("postfach.sqlite3");
        device_before_017(&path);
        let (schema_before, rows_before) = {
            let connection = Connection::open(&path).expect("open");
            (schema(&connection), rows(&connection))
        };

        let real = include_str!("schema/017_english_names.sql");
        let middle = "ALTER TABLE drafts RENAME COLUMN konto_id TO account_id;";
        assert_eq!(real.matches(middle).count(), 1);
        let broken_sql = real.replace(
            middle,
            &format!("INSERT INTO gibt_es_nicht VALUES (1);\n{middle}"),
        );
        let mut broken: Vec<(&'static str, &str)> = MIGRATIONS.to_vec();
        let is_017 = |(name, _): &&mut (&str, &str)| *name == ENGLISH_NAMES;
        broken.iter_mut().find(is_017).expect("017").1 = &broken_sql;

        let connection = Connection::open(&path).expect("open");
        let failure = Store::set_up(connection, Some(&path), &broken)
            .err()
            .expect("the broken migration must fail");
        assert!(
            matches!(
                failure,
                StoreError::Migration {
                    name: ENGLISH_NAMES,
                    ..
                }
            ),
            "{failure:?}"
        );
        assert!(failure.to_string().contains("unverändert"), "{failure}");

        let connection = Connection::open(&path).expect("open");
        assert_eq!(schema(&connection), schema_before);
        assert_eq!(rows(&connection), rows_before);
        assert_eq!(rowids(&connection, "suche", "gru*"), [1]);
        let backup = Connection::open(sibling(&path, BACKUP_SUFFIX)).expect("backup");
        assert_eq!(rows(&backup), rows_before, "the backup holds the old data");
        drop((connection, backup));

        // The next start with the real migration gets through.
        let store = Store::open(&path).expect("migrate");
        assert!(store.account("k").expect("read").is_some());
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A device at version 17 with mail: right after the update the number is
    /// what it was, and with the first answer of the server it is the
    /// server's. `folders.unread` is not read and stays as it is.
    #[test]
    fn the_unread_number_survives_the_step_from_version_17() {
        let dir = temp_dir("unread");
        let path = dir.join("postfach.sqlite3");
        let until_17 = MIGRATIONS
            .iter()
            .position(|(name, _)| *name == ENGLISH_NAMES)
            .expect("017");
        let connection = Connection::open(&path).expect("open");
        let old = Store::set_up(connection, Some(&path), &MIGRATIONS[..=until_17]).expect("017");
        old.connection()
            .execute_batch(
                "INSERT INTO accounts (id, label, address, protocol)
                   VALUES ('k', 'Ich', 'ich@beispiel.example', 'imap');
                 INSERT INTO folders (id, account_id, path, unread)
                   VALUES ('k/INBOX', 'k', 'INBOX', 99), ('k/Leer', 'k', 'Leer', 99);
                 INSERT INTO messages (id, account_id, folder_id, server_id, thread_key, sent_at, seen)
                   VALUES ('k/INBOX/1', 'k', 'k/INBOX', '1', 't1', 1, 0),
                          ('k/INBOX/2', 'k', 'k/INBOX', '2', 't2', 2, 0),
                          ('k/INBOX/3', 'k', 'k/INBOX', '3', 't3', 3, 1);",
            )
            .expect("contents");
        drop(old);

        let store = Store::open(&path).expect("migrate");
        let number = |folder: &str| store.unread_per_folder("k").expect("count")[folder];
        assert_eq!((number("k/INBOX"), number("k/Leer")), (2, 0));

        store.save_server_unread("k/INBOX", 7).expect("save");
        assert_eq!(number("k/INBOX"), 7);
        store.save_seen("k/INBOX/1", true).expect("seen");
        assert_eq!(number("k/INBOX"), 6);
        store.unread_came_here("k/INBOX", 2).expect("backfill");
        assert_eq!(number("k/INBOX"), 4, "two changed sides, none is here yet");

        let old_column: Vec<u32> = store
            .connection()
            .prepare("SELECT unread FROM folders")
            .expect("query")
            .query_map([], |row| row.get(0))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("rows");
        assert_eq!(old_column, [99, 99]);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A device at version 18 with accounts: after the update each of them is
    /// private, and nothing else about them changed.
    #[test]
    fn accounts_from_version_18_are_private() {
        let dir = temp_dir("area");
        let path = dir.join("postfach.sqlite3");
        let until_18 = MIGRATIONS
            .iter()
            .position(|(name, _)| *name == "018_unread_at_server")
            .expect("018");
        let connection = Connection::open(&path).expect("open");
        let old = Store::set_up(connection, Some(&path), &MIGRATIONS[..=until_18]).expect("018");
        old.connection()
            .execute_batch(
                "INSERT INTO accounts (id, label, address, protocol, health, sender_name, formatted)
                   VALUES ('a', 'Ich', 'ich@beispiel.example', 'imap', 'gut', 'Lena', 0),
                          ('b', 'Büro', 'buero@beispiel.example', 'jmap', NULL, NULL, 1);",
            )
            .expect("contents");
        let accounts_before = old.accounts().expect("read");
        drop(old);

        let store = Store::open(&path).expect("migrate");
        assert_eq!(
            store.account_areas().expect("areas"),
            [("a", "private"), ("b", "private")]
                .map(|(id, area)| (id.to_owned(), area.to_owned()))
                .into()
        );
        assert_eq!(store.accounts().expect("read"), accounts_before);
        assert_eq!(store.formatted("a").expect("read"), Some(false));
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Start 1 writes the backup, start 2 sets the marker and changes nothing
    /// else, the backup goes only once the marker is older than seven days.
    #[test]
    fn the_backup_stays_until_the_marker_is_seven_days_old() {
        let dir = temp_dir("backup");
        let path = dir.join("postfach.sqlite3");
        let backup = sibling(&path, BACKUP_SUFFIX);
        let marker = sibling(&path, MARKER_SUFFIX);
        device_before_017(&path);
        let rows_before = rows(&Connection::open(&path).expect("open"));

        drop(Store::open(&path).expect("start 1"));
        assert!(backup.exists(), "start 1 writes the backup");
        assert!(!marker.exists(), "start 1 sets no marker");
        assert_eq!(
            rows(&Connection::open(&backup).expect("backup")),
            rows_before
        );
        let backup_written = std::fs::metadata(&backup)
            .and_then(|m| m.modified())
            .expect("mtime");

        let store = Store::open(&path).expect("start 2");
        let applied: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
            .expect("ledger");
        assert_eq!(applied, MIGRATIONS.len() as i64, "start 2 applies nothing");
        drop(store);
        assert!(marker.exists(), "start 2 sets the marker");
        let written_again = std::fs::metadata(&backup)
            .and_then(|m| m.modified())
            .expect("mtime");
        assert_eq!(
            written_again, backup_written,
            "start 2 does not write a backup"
        );

        // Many starts within the seven days: the backup stays.
        for _ in 0..3 {
            drop(Store::open(&path).expect("later start"));
        }
        assert!(backup.exists() && marker.exists());

        // Six days: still there.
        let file = std::fs::File::options()
            .write(true)
            .open(&marker)
            .expect("marker");
        file.set_modified(SystemTime::now() - Duration::from_secs(6 * 24 * 60 * 60))
            .expect("mtime");
        drop(Store::open(&path).expect("after six days"));
        assert!(backup.exists() && marker.exists());

        // Eight days: gone, both.
        file.set_modified(SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60))
            .expect("mtime");
        drop(file);
        drop(Store::open(&path).expect("after eight days"));
        assert!(!backup.exists(), "the backup goes after seven days");
        assert!(!marker.exists(), "the marker goes with it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new device has nothing to lose: no backup, no marker.
    #[test]
    fn a_new_device_gets_no_backup() {
        let dir = temp_dir("new");
        let path = dir.join("postfach.sqlite3");
        drop(Store::open(&path).expect("new"));
        drop(Store::open(&path).expect("again"));
        assert!(!sibling(&path, BACKUP_SUFFIX).exists());
        assert!(!sibling(&path, MARKER_SUFFIX).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let store = Store::in_memory().expect("database");
        // Without foreign keys switched on this would go through.
        let failure = store.connection().execute(
            "INSERT INTO folders (id, account_id, path) VALUES ('o1', 'gibtesnicht', 'INBOX')",
            [],
        );
        assert!(failure.is_err(), "foreign keys are not enforced");
    }
}
