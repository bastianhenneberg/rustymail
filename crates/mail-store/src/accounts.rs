//! Konten lesen und schreiben.
//!
//! Was hier NICHT durchgeht: das Geheimnis. Diese Tabelle kennt nur die
//! `tresor_kennung` — den Namen, unter dem Passwort oder Token im Tresor der
//! Plattform liegen. Eine SQLite-Datei im Benutzerverzeichnis ist für jedes
//! andere Programm desselben Benutzers lesbar; ein Postfachpasswort hat darin
//! nichts zu suchen.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub label: String,
    pub address: String,
    /// `imap` oder `jmap`.
    pub protocol: String,
    /// Host, Port, Benutzer, Verschlüsselung — als JSON, weil IMAP und JMAP
    /// verschiedene Felder brauchen und eine Spalte je Feld bei jedem neuen
    /// Protokoll eine Wanderung kostet.
    pub server_access_json: Option<String>,
    pub keyring_id: Option<String>,
    pub last_checked_at: Option<i64>,
    pub health: Option<String>,
    /// Der Name im „Von" ausgehender Mails. Leer: nur die Adresse.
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

    /// Anlegen oder ersetzen: Ein zweiter Aufruf mit derselben Kennung soll
    /// nicht scheitern, sondern denselben Stand hinterlassen.
    ///
    /// **Nicht `INSERT OR REPLACE`.** Das löscht die alte Zeile, bevor es die
    /// neue schreibt — und das Löschen nimmt über `ON DELETE CASCADE` alle
    /// Ordner und Nachrichten des Kontos mit. Jede Änderung an einem Konto
    /// leerte so das Postfach. Aufgefallen am 13.12.2026 beim ersten Test
    /// für „Konto bearbeiten".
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

    /// Merkt sich das Ergebnis einer Verbindungsprüfung.
    pub fn save_health(&self, id: &str, health: &str, at: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE konten SET gesundheit = ?2, zuletzt_geprueft_am = ?3 WHERE id = ?1",
            params![id, health, at],
        )?;
        Ok(())
    }

    /// Wirft alles weg, was vom Server eines Kontos stammt — Ordner,
    /// Nachrichten, ausstehende Aufträge —, das Konto selbst bleibt.
    ///
    /// Nötig, wenn ein Konto auf einen anderen Server oder ein anderes
    /// Protokoll umgestellt wird: Die gespeicherten Kennungen (IMAP-UIDs,
    /// JMAP-Ids) gelten dort nicht, und ein Auftrag „markiere UID 17" träfe
    /// auf dem neuen Server eine beliebige andere Nachricht.
    pub fn clear_account_contents(&self, id: &str) -> Result<()> {
        let connection = self.connection();
        connection.execute("DELETE FROM ausstehend WHERE konto_id = ?1", [id])?;
        // Die Suche geht über die Kaskade mit: ordner → nachrichten →
        // suchtext, und deren Auslöser nimmt den Index mit (Fassung 5).
        connection.execute("DELETE FROM ordner WHERE konto_id = ?1", [id])?;
        // Entwürfe sind kein Bestand vom Server und bleiben.
        self.forget_draft_copies(id)?;
        Ok(())
    }

    /// Löscht das Konto samt allem, was daran hängt — Ordner, Nachrichten,
    /// Entwürfe, Geschlummertes. Das übernehmen die Fremdschlüssel, aber nur
    /// weil `foreign_keys` eingeschaltet ist; ohne das Pragma bliebe hier
    /// alles liegen und tauchte beim nächsten Konto mit derselben Kennung
    /// wieder auf.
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
        let store = Store::in_memory().expect("Datenbank");
        store.write_account(&row("a")).expect("schreiben");
        store.write_account(&row("b")).expect("schreiben");

        assert_eq!(store.accounts().expect("lesen").len(), 2);
        assert_eq!(
            store.account("a").expect("lesen").map(|k| k.address),
            Some("a@beispiel.de".to_owned())
        );

        assert!(store.delete_account("a").expect("loeschen"));
        assert!(
            !store.delete_account("a").expect("loeschen"),
            "zweites Löschen meldet false"
        );
        assert_eq!(store.accounts().expect("lesen").len(), 1);
    }

    #[test]
    fn second_write_replaces_instead_of_failing() {
        let store = Store::in_memory().expect("Datenbank");
        store.write_account(&row("a")).expect("schreiben");

        let mut changed = row("a");
        changed.label = "Umbenannt".to_owned();
        store.write_account(&changed).expect("zweites Schreiben");

        let accounts = store.accounts().expect("lesen");
        assert_eq!(accounts.len(), 1, "kein zweiter Eintrag");
        assert_eq!(accounts[0].label, "Umbenannt");
    }

    #[test]
    fn the_secret_is_nowhere_in_the_file() {
        // Kein Test der Verschlüsselung, sondern des Datenmodells: Es gibt
        // keine Spalte, in die ein Passwort passen würde. Fällt diese Zusage,
        // schlägt der Test fehl, bevor jemand sie aus Bequemlichkeit bricht.
        let store = Store::in_memory().expect("Datenbank");
        let columns: Vec<String> = store
            .connection()
            .prepare("SELECT name FROM pragma_table_info('konten')")
            .expect("pragma")
            .query_map([], |z| z.get(0))
            .expect("abfrage")
            .collect::<rusqlite::Result<_>>()
            .expect("sammeln");

        for forbidden in ["passwort", "password", "geheimnis", "token", "secret"] {
            assert!(
                !columns.iter().any(|s| s.contains(forbidden)),
                "Spalte „{forbidden}“ gehört nicht in die Kontentabelle: {columns:?}"
            );
        }
    }

    #[test]
    fn second_write_does_not_take_the_folders_along() {
        let store = Store::in_memory().expect("Datenbank");
        store.write_account(&row("a")).expect("schreiben");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("ordner");
        store.write_account(&row("a")).expect("zweites Schreiben");
        let folder: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM ordner", [], |z| z.get(0))
            .expect("zaehlen");
        assert_eq!(
            folder, 1,
            "das Ersetzen der Kontozeile hat die Ordner gelöscht"
        );
    }

    #[test]
    fn clearing_contents_keeps_the_account() {
        let store = Store::in_memory().expect("Datenbank");
        store.write_account(&row("a")).expect("schreiben");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("ordner");
        store.clear_account_contents("a").expect("leeren");
        let folder: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM ordner", [], |z| z.get(0))
            .expect("zaehlen");
        assert_eq!(folder, 0);
        assert!(
            store.account("a").expect("lesen").is_some(),
            "das Konto selbst bleibt"
        );
    }

    #[test]
    fn a_deleted_account_takes_its_messages_along() {
        let store = Store::in_memory().expect("Datenbank");
        store.write_account(&row("a")).expect("schreiben");
        store
            .connection()
            .execute(
                "INSERT INTO ordner (id, konto_id, pfad) VALUES ('o1', 'a', 'INBOX')",
                [],
            )
            .expect("ordner");
        store
            .connection()
            .execute(
                "INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('n1', 'a', 'o1', '1', 't1', 0)",
                [],
            )
            .expect("nachricht");

        store.delete_account("a").expect("loeschen");

        let leftover: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM nachrichten", [], |z| z.get(0))
            .expect("zaehlen");
        assert_eq!(
            leftover, 0,
            "Nachrichten eines gelöschten Kontos bleiben liegen"
        );
    }
}
