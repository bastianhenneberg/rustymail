//! The local store. SQLite, offline-first.
//!
//! The app must be readable on a plane and accept drafts on a train. That is
//! why the database is not a cache in front of the server but the source the
//! UI ALWAYS reads from; sync writes into it. A UI that hangs directly on the
//! network has no state it can show when the network is gone.

use std::path::Path;

use rusqlite::Connection;

mod accounts;
mod assistant;
mod attachment;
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
pub use backfill::References;
pub use correspondents::{RecipientRow, SenderRow};
pub use drafts::{
    DraftCopy, DraftFields, DraftFile, DraftFileContent, DraftHeader, DraftImage, DraftRow, Saved,
    ServerDraft, Submission,
};
pub use list::{ListCursor, ListFilter, SenderInfo, TimeOrder};
pub use messages::{
    AttachmentRow, FlagState, FolderSyncState, MessageDetail, MessageRow, ThreadRow,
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
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens the database at `path` and migrates it to the current state. The
    /// path comes from the platform: on mobile the core must not pick a
    /// directory itself.
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        Self::set_up(connection)
    }

    /// In memory, for tests.
    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        Self::set_up(connection)
    }

    fn set_up(connection: Connection) -> Result<Self> {
        // WAL: reading does not block while sync writes. Without it the list
        // freezes as long as entries are written in the background.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // Foreign keys are switched off per connection in SQLite. Without this
        // line every ON DELETE CASCADE above is decoration.
        connection.pragma_update(None, "foreign_keys", true)?;

        let mut store = Self { connection };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        self.connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS wanderungen (
                name        TEXT PRIMARY KEY,
                gelaufen_am INTEGER NOT NULL
            ) STRICT;",
        )?;

        for (name, sql) in MIGRATIONS {
            let already: bool = self.connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM wanderungen WHERE name = ?1)",
                [name],
                |row| row.get(0),
            )?;
            if already {
                continue;
            }

            // A migration has run completely or not at all. Without the
            // transaction an error in the middle of the file leaves half a
            // schema behind, and the next start takes it for finished.
            let tx = self.connection.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO wanderungen (name, gelaufen_am) VALUES (?1, unixepoch() * 1000)",
                [name],
            )?;
            tx.commit()?;
            tracing::info!(migration = name, "applied");
        }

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
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'nachrichten'",
                [],
                |z| z.get(0),
            )
            .expect("query");
        assert_eq!(tables, 1);

        // A second run must not fail, otherwise every second app start
        // breaks.
        let applied: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM wanderungen", [], |z| z.get(0))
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
                 VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
                [],
            )
            .expect("existing data");

        let store = Store::set_up(connection).expect("migrate");
        assert!(store.remote_content().expect("empty").is_empty());
        store.set_remote_content("b@x.de").expect("set");
        store.set_remote_content("a@x.de").expect("set");
        store.set_remote_content("a@x.de").expect("duplicate");
        assert_eq!(store.remote_content().expect("read"), ["a@x.de", "b@x.de"]);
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
                   VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad, uidnext)
                   VALUES ('k1/INBOX', 'k1', 'INBOX', 7), ('k1/Sent', 'k1', 'Sent', 9);",
            )
            .expect("existing data");

        let store = Store::set_up(connection).expect("migrate");
        assert_eq!(store.sort_order("k1/INBOX").expect("read"), None);
        store
            .save_sort_order("k1/INBOX", "absender")
            .expect("save");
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

        let mut store = Store::set_up(connection).expect("migrate");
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

    #[test]
    fn foreign_keys_are_enforced() {
        let store = Store::in_memory().expect("database");
        // Without foreign keys switched on this would go through.
        let failure = store.connection().execute(
            "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'gibtesnicht', 'INBOX')",
            [],
        );
        assert!(failure.is_err(), "foreign keys are not enforced");
    }
}
