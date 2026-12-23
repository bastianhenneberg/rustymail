//! Was lokal passiert ist, aber noch nicht beim Server angekommen.
//!
//! Der Grund für diese Tabelle steht im Alltag: Jemand markiert im Zug drei
//! Mails als gelesen, das Netz ist weg, und beim nächsten Öffnen sind sie
//! wieder ungelesen. Ohne Warteschlange ist die lokale Änderung verloren,
//! sobald der Server das nächste Mal antwortet — der Abgleich überschreibt
//! sie mit dem Stand von dort.
//!
//! Jede Operation muss **idempotent wiederholbar** sein. Das Netz bricht
//! mitten im Senden weg, und beim nächsten Start weiss niemand, ob der
//! Server sie gesehen hat. „Als gelesen markieren" zweimal ist harmlos;
//! „eine Stelle weiter verschieben" nicht — deshalb trägt jede Operation ihr
//! Ziel und keine Richtung.

use rusqlite::params;

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub account_id: String,
    pub kind: String,
    pub payload_json: String,
    pub attempts: u32,
}

/// Nach wie vielen Fehlversuchen ein Auftrag liegen bleibt.
///
/// Nicht unbegrenzt: Ein Auftrag, der dauerhaft scheitert — gelöschte
/// Nachricht, entzogene Rechte —, würde sonst jeden Abgleich blockieren und
/// bei jedem Versuch eine Fehlermeldung erzeugen. Nach dem Deckel bleibt er
/// stehen und ist sichtbar, statt im Kreis zu laufen.
pub const MAX_ATTEMPTS: u32 = 5;

impl Store {
    pub fn create_job(&self, account_id: &str, kind: &str, payload_json: &str) -> Result<i64> {
        self.connection().execute(
            "INSERT INTO ausstehend (konto_id, art, nutzlast_json, angelegt_am)
             VALUES (?1, ?2, ?3, unixepoch() * 1000)",
            params![account_id, kind, payload_json],
        )?;
        Ok(self.connection().last_insert_rowid())
    }

    /// Die nächsten offenen Aufträge, älteste zuerst.
    ///
    /// Die Reihenfolge ist Teil der Zusage: Wer eine Mail erst verschiebt und
    /// dann als gelesen markiert, darf nicht die umgekehrte Reihenfolge am
    /// Server sehen — die zweite Operation zeigt sonst auf einen Ordner, in
    /// dem die Nachricht nicht mehr liegt.
    pub fn jobs(&self, account_id: &str, count: u32) -> Result<Vec<Job>> {
        let mut query = self.connection().prepare(
            "SELECT id, konto_id, art, nutzlast_json, versuche
             FROM ausstehend
             WHERE konto_id = ?1 AND versuche < ?2
             ORDER BY id ASC
             LIMIT ?3",
        )?;
        let rows = query
            .query_map(params![account_id, MAX_ATTEMPTS, count], |row| {
                Ok(Job {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    kind: row.get(2)?,
                    payload_json: row.get(3)?,
                    attempts: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn job_done(&self, id: i64) -> Result<()> {
        self.connection()
            .execute("DELETE FROM ausstehend WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn job_failed(&self, id: i64, error: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE ausstehend
             SET versuche = versuche + 1, letzter_fehler = ?2
             WHERE id = ?1",
            params![id, error],
        )?;
        Ok(())
    }

    /// Aufträge, die den Deckel erreicht haben und liegen bleiben.
    pub fn stuck_jobs(&self, account_id: &str) -> Result<Vec<Job>> {
        let mut query = self.connection().prepare(
            "SELECT id, konto_id, art, nutzlast_json, versuche
             FROM ausstehend WHERE konto_id = ?1 AND versuche >= ?2 ORDER BY id ASC",
        )?;
        let rows = query
            .query_map(params![account_id, MAX_ATTEMPTS], |row| {
                Ok(Job {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    kind: row.get(2)?,
                    payload_json: row.get(3)?,
                    attempts: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountRow;

    fn store() -> Store {
        let store = Store::in_memory().expect("Datenbank");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.de".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("Konto");
        store
    }

    #[test]
    fn jobs_come_back_in_the_order_they_were_created() {
        let store = store();
        let first = store
            .create_job("k1", "verschieben", "{}")
            .expect("anlegen");
        let then = store.create_job("k1", "flagge", "{}").expect("anlegen");

        let pending = store.jobs("k1", 10).expect("lesen");
        assert_eq!(
            pending.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![first, then]
        );
    }

    #[test]
    fn done_jobs_disappear() {
        let store = store();
        let id = store.create_job("k1", "flagge", "{}").expect("anlegen");
        store.job_done(id).expect("erledigt");
        assert!(store.jobs("k1", 10).expect("lesen").is_empty());
    }

    #[test]
    fn after_too_many_attempts_a_job_gets_stuck() {
        let store = store();
        let id = store.create_job("k1", "flagge", "{}").expect("anlegen");

        for _ in 0..MAX_ATTEMPTS {
            assert_eq!(store.jobs("k1", 10).expect("lesen").len(), 1);
            store
                .job_failed(id, "nicht erreichbar")
                .expect("gescheitert");
        }

        // Jetzt ist er aus dem Umlauf — aber nicht weg.
        assert!(
            store.jobs("k1", 10).expect("lesen").is_empty(),
            "ein dauerhaft scheiternder Auftrag blockiert jeden Abgleich"
        );
        let stuck = store.stuck_jobs("k1").expect("lesen");
        assert_eq!(stuck.len(), 1);
        assert_eq!(stuck[0].attempts, MAX_ATTEMPTS);
    }

    #[test]
    fn jobs_of_other_accounts_stay_untouched() {
        let store = store();
        store
            .write_account(&AccountRow {
                id: "k2".into(),
                label: "Zweit".into(),
                address: "zwei@beispiel.de".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("Konto");

        store.create_job("k1", "flagge", "{}").expect("anlegen");
        store.create_job("k2", "flagge", "{}").expect("anlegen");

        assert_eq!(store.jobs("k1", 10).expect("lesen").len(), 1);
        assert_eq!(store.jobs("k2", 10).expect("lesen").len(), 1);
    }

    #[test]
    fn a_deleted_account_takes_its_jobs_along() {
        let store = store();
        store.create_job("k1", "flagge", "{}").expect("anlegen");
        store.delete_account("k1").expect("löschen");
        assert!(store.jobs("k1", 10).expect("lesen").is_empty());
    }
}
