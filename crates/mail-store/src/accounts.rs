//! Reading and writing accounts.
//!
//! What does NOT pass through here: the secret. This table only knows the
//! `tresor_kennung` (the keyring id): the name under which password or token sit in the
//! platform's vault. An SQLite file in the user's directory is readable by every
//! other program of the same user; a mailbox password has no business in it.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub label: String,
    pub address: String,
    /// `imap` or `jmap`.
    pub protocol: String,
    /// Host, port, user, encryption, as JSON, because IMAP and JMAP need
    /// different fields, and one column per field would cost a migration for
    /// every new protocol.
    pub server_access_json: Option<String>,
    pub keyring_id: Option<String>,
    pub last_checked_at: Option<i64>,
    pub health: Option<String>,
    /// The name in the "From" of outgoing mail. Empty: only the address.
    pub sender_name: Option<String>,
}

impl Store {
    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        let mut query = self.connection().prepare(
            "SELECT id, beschriftung, adresse, protokoll, zugang_json,
                    tresor_kennung, zuletzt_geprueft_am, gesundheit, absendername
             FROM konten ORDER BY beschriftung",
        )?;
        let rows = query
            .query_map([], read_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn account(&self, id: &str) -> Result<Option<AccountRow>> {
        let row = self
            .connection()
            .query_row(
                "SELECT id, beschriftung, adresse, protokoll, zugang_json,
                        tresor_kennung, zuletzt_geprueft_am, gesundheit, absendername
                 FROM konten WHERE id = ?1",
                [id],
                read_row,
            )
            .optional()?;
        Ok(row)
    }

    /// Create or replace: a second call with the same id must not fail, but
    /// leave the same state behind.
    ///
    /// **Not `INSERT OR REPLACE`.** That deletes the old row before it writes
    /// the new one, and the delete takes all folders and messages of the
    /// account along via `ON DELETE CASCADE`. Every change to an account thus
    /// emptied the mailbox. Noticed on 13.12.2026 in the first test for
    /// "edit account".
    pub fn write_account(&self, account: &AccountRow) -> Result<()> {
        self.connection().execute(
            "INSERT INTO konten
                (id, beschriftung, adresse, protokoll, zugang_json,
                 tresor_kennung, zuletzt_geprueft_am, gesundheit, absendername)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (id) DO UPDATE SET
                beschriftung = excluded.beschriftung,
                adresse = excluded.adresse,
                protokoll = excluded.protokoll,
                zugang_json = excluded.zugang_json,
                tresor_kennung = excluded.tresor_kennung,
                zuletzt_geprueft_am = excluded.zuletzt_geprueft_am,
                gesundheit = excluded.gesundheit,
                absendername = excluded.absendername",
            params![
                account.id,
                account.label,
                account.address,
                account.protocol,
                account.server_access_json,
                account.keyring_id,
                account.last_checked_at,
                account.health,
                account.sender_name,
            ],
        )?;
        Ok(())
    }

    /// Remembers the result of a connection check.
    pub fn save_health(&self, id: &str, health: &str, at: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE konten SET gesundheit = ?2, zuletzt_geprueft_am = ?3 WHERE id = ?1",
            params![id, health, at],
        )?;
        Ok(())
    }

    /// Throws away everything that came from an account's server (folders,
    /// messages, pending jobs); the account itself stays.
    ///
    /// Needed when an account is switched to another server or another
    /// protocol: the stored ids (IMAP UIDs, JMAP ids) do not hold there, and a
    /// job "flag UID 17" would hit some arbitrary other message on the new
    /// server.
    pub fn clear_account_contents(&self, id: &str) -> Result<()> {
        let connection = self.connection();
        connection.execute("DELETE FROM ausstehend WHERE konto_id = ?1", [id])?;
        // Search goes along via the cascade: ordner → nachrichten →
        // suchtext, and its trigger takes the index along (version 5).
        connection.execute("DELETE FROM ordner WHERE konto_id = ?1", [id])?;
        // Drafts are not data from the server and stay.
        self.forget_draft_copies(id)?;
        Ok(())
    }

    /// Deletes the account with everything attached to it: folders, messages,
    /// drafts, snoozed mail. The foreign keys take care of that, but only
    /// because `foreign_keys` is switched on; without the pragma everything
    /// would stay behind here and reappear with the next account that has the
    /// same id.
    pub fn delete_account(&self, id: &str) -> Result<bool> {
        let affected = self
            .connection()
            .execute("DELETE FROM konten WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }
}

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AccountRow> {
    Ok(AccountRow {
        id: row.get(0)?,
        label: row.get(1)?,
        address: row.get(2)?,
        protocol: row.get(3)?,
        server_access_json: row.get(4)?,
        keyring_id: row.get(5)?,
        last_checked_at: row.get(6)?,
        health: row.get(7)?,
        sender_name: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> AccountRow {
        AccountRow {
            id: id.to_owned(),
            label: format!("Postfach {id}"),
            address: format!("{id}@beispiel.de"),
            protocol: "imap".to_owned(),
            server_access_json: Some(r#"{"host":"mail.beispiel.de","port":993}"#.to_owned()),
            keyring_id: Some(format!("konto:{id}:zugang")),
            last_checked_at: None,
            health: None,
            sender_name: None,
        }
    }

    #[test]
    fn write_read_delete() {
        let store = Store::in_memory().expect("database");
        store.write_account(&row("a")).expect("write");
        store.write_account(&row("b")).expect("write");

        assert_eq!(store.accounts().expect("read").len(), 2);
        assert_eq!(
            store.account("a").expect("read").map(|k| k.address),
            Some("a@beispiel.de".to_owned())
        );

        assert!(store.delete_account("a").expect("delete"));
        assert!(
            !store.delete_account("a").expect("delete"),
            "second delete reports false"
        );
        assert_eq!(store.accounts().expect("read").len(), 1);
    }

    #[test]
    fn second_write_replaces_instead_of_failing() {
        let store = Store::in_memory().expect("database");
        store.write_account(&row("a")).expect("write");

        let mut changed = row("a");
        changed.label = "Umbenannt".to_owned();
        store.write_account(&changed).expect("second write");

        let accounts = store.accounts().expect("read");
        assert_eq!(accounts.len(), 1, "no second entry");
        assert_eq!(accounts[0].label, "Umbenannt");
    }

    #[test]
    fn the_secret_is_nowhere_in_the_file() {
        // Not a test of encryption but of the data model: there is no column
        // a password would fit into. If this promise falls, the test fails
        // before someone breaks it out of convenience.
        let store = Store::in_memory().expect("database");
        let columns: Vec<String> = store
            .connection()
            .prepare("SELECT name FROM pragma_table_info('konten')")
            .expect("pragma")
            .query_map([], |z| z.get(0))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("collect");

        for forbidden in ["passwort", "password", "geheimnis", "token", "secret"] {
            assert!(
                !columns.iter().any(|s| s.contains(forbidden)),
                "column \"{forbidden}\" does not belong in the accounts table: {columns:?}"
            );
        }
    }

    #[test]
    fn second_write_does_not_take_the_folders_along() {
        let store = Store::in_memory().expect("database");
        store.write_account(&row("a")).expect("write");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("folder");
        store.write_account(&row("a")).expect("second write");
        let folder: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM ordner", [], |z| z.get(0))
            .expect("count");
        assert_eq!(
            folder, 1,
            "replacing the account row deleted the folders"
        );
    }

    #[test]
    fn clearing_contents_keeps_the_account() {
        let store = Store::in_memory().expect("database");
        store.write_account(&row("a")).expect("write");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("folder");
        store.clear_account_contents("a").expect("clear");
        let folder: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM ordner", [], |z| z.get(0))
            .expect("count");
        assert_eq!(folder, 0);
        assert!(
            store.account("a").expect("read").is_some(),
            "the account itself stays"
        );
    }

    #[test]
    fn a_deleted_account_takes_its_messages_along() {
        let store = Store::in_memory().expect("database");
        store.write_account(&row("a")).expect("write");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("folder");
        store
            .connection()
            .execute(
                "INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('n1', 'a', 'o1', '1', 't1', 0)",
                [],
            )
            .expect("message");

        store.delete_account("a").expect("delete");

        let leftover: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM nachrichten", [], |z| z.get(0))
            .expect("count");
        assert_eq!(
            leftover, 0,
            "messages of a deleted account stay behind"
        );
    }
}
