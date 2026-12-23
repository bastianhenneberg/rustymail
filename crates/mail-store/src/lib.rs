//! Der lokale Speicher. SQLite, offline-first.
//!
//! Die App muss im Flugzeug lesbar sein und im Zug Entwürfe annehmen. Deshalb
//! ist die Datenbank nicht ein Zwischenspeicher vor dem Server, sondern die
//! Quelle, aus der die Oberfläche IMMER liest; der Abgleich schreibt hinein.
//! Eine Oberfläche, die direkt am Netz hängt, hat keinen Zustand, den sie
//! anzeigen kann, wenn das Netz fehlt.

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

/// Die Wanderungen, in Reihenfolge. Nach vorne wird angehängt, Bestehendes
/// nie geändert: Eine veränderte Wanderung läuft auf Geräten, die sie schon
/// angewandt haben, nicht erneut — dort entsteht dann ein Schema, das es
/// nirgends sonst gibt.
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
    /// Öffnet die Datenbank unter `pfad` und wandert sie auf den aktuellen
    /// Stand. Der Pfad kommt von der Plattform — auf Mobile darf sich der
    /// Kern kein Verzeichnis aussuchen.
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        Self::set_up(connection)
    }

    /// Im Speicher, für Tests.
    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        Self::set_up(connection)
    }

    fn set_up(connection: Connection) -> Result<Self> {
        // WAL: Lesen blockiert nicht, während der Abgleich schreibt. Ohne das
        // steht die Liste still, solange im Hintergrund eingetragen wird.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // Fremdschlüssel sind in SQLite je Verbindung abgeschaltet. Ohne
        // diese Zeile sind alle ON DELETE CASCADE oben Dekoration.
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

            // Eine Wanderung ist ganz oder gar nicht gelaufen. Ohne die
            // Transaktion bleibt bei einem Fehler in der Mitte der Datei ein
            // halbes Schema zurück, und der nächste Start hält es für fertig.
            let tx = self.connection.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO wanderungen (name, gelaufen_am) VALUES (?1, unixepoch() * 1000)",
                [name],
            )?;
            tx.commit()?;
            tracing::info!(migration = name, "angewandt");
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
        let store = Store::in_memory().expect("Datenbank");
        let tables: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'nachrichten'",
                [],
                |z| z.get(0),
            )
            .expect("Abfrage");
        assert_eq!(tables, 1);

        // Ein zweiter Lauf darf nicht scheitern — sonst bricht jeder zweite
        // App-Start.
        let applied: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM wanderungen", [], |z| z.get(0))
            .expect("Abfrage");
        assert_eq!(applied, MIGRATIONS.len() as i64);
    }

    /// Ein Gerät, das bei Fassung 11 steht und schon Post hat: Die Freigaben
    /// kommen dazu, der Bestand bleibt.
    #[test]
    fn version_twelve_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("Datenbank");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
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
            .expect("Bestand");

        let store = Store::set_up(connection).expect("wandern");
        assert!(store.remote_content().expect("leer").is_empty());
        store.set_remote_content("b@x.de").expect("setzen");
        store.set_remote_content("a@x.de").expect("setzen");
        store.set_remote_content("a@x.de").expect("doppelt");
        assert_eq!(store.remote_content().expect("lesen"), ["a@x.de", "b@x.de"]);
        assert!(store.account("k1").expect("lesen").is_some());
    }

    /// Ein Gerät, das bei Fassung 12 steht: Jeder Ordner bleibt, und keiner
    /// hat schon eine Sortierung.
    #[test]
    fn version_thirteen_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("Datenbank");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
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
            .expect("Bestand");

        let store = Store::set_up(connection).expect("wandern");
        assert_eq!(store.sort_order("k1/INBOX").expect("lesen"), None);
        store
            .save_sort_order("k1/INBOX", "absender")
            .expect("merken");
        assert_eq!(
            store.sort_order("k1/INBOX").expect("lesen").as_deref(),
            Some("absender")
        );
        assert_eq!(store.sort_order("k1/Sent").expect("lesen"), None);
        let version = store.folder_sync_state("k1/INBOX").expect("lesen");
        assert_eq!(version.expect("Bestand").uidnext, Some(7));
    }

    /// Ein Gerät, das bei Fassung 14 steht: Seine Post ist noch offen, jede
    /// wird einmal gefragt, und der Befund einer geladenen Mail bleibt.
    #[test]
    fn version_fifteen_applies_to_an_existing_database() {
        let connection = Connection::open_in_memory().expect("Datenbank");
        connection
            .execute_batch(
                "CREATE TABLE wanderungen (
                    name TEXT PRIMARY KEY, gelaufen_am INTEGER NOT NULL) STRICT;",
            )
            .expect("Wanderungen");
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
            .expect("Bestand");

        let mut store = Store::set_up(connection).expect("wandern");
        let pending = |store: &Store, count, offset| -> Vec<String> {
            let pending = store
                .without_attachment_check("o", count, offset)
                .expect("lesen");
            pending.into_iter().map(|mail| mail.server_id).collect()
        };
        assert_eq!(pending(&store, 2, 0), ["3", "2"], "neueste zuerst");
        assert_eq!(pending(&store, 2, 1), ["2", "1"]);

        // Mail 3 wird geladen, während der Server noch gefragt wird.
        store.write_attachments("o/3", &[], false).expect("Körper");
        let findings = [("3".to_owned(), true), ("2".to_owned(), true)];
        let fresh = store.write_attachment_checks("o", &findings);
        assert_eq!(fresh.expect("schreiben"), 1);
        assert_eq!(pending(&store, 9, 0), ["1"]);
        let shown = store.threads("o", None, 9).expect("Liste");
        let shown: Vec<_> = shown.iter().map(|row| row.has_attachment).collect();
        assert_eq!(shown, [false, true, false]);
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let store = Store::in_memory().expect("Datenbank");
        // Ohne eingeschaltete Fremdschlüssel ginge das durch.
        let failure = store.connection().execute(
            "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'gibtesnicht', 'INBOX')",
            [],
        );
        assert!(failure.is_err(), "Fremdschlüssel sind nicht aktiv");
    }
}
