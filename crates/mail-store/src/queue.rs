//! What happened locally but has not reached the server yet.
//!
//! The reason for this table is everyday life: someone marks three mails as
//! read on the train, the network is gone, and the next time they open the app
//! the mails are unread again. Without a queue the local change is lost as soon
//! as the server answers next time: the sync overwrites it with the state from
//! there.
//!
//! Every operation must be **idempotently repeatable**. The network drops in
//! the middle of sending, and at the next start nobody knows whether the server
//! saw it. "Mark as read" twice is harmless; "move one place further" is not,
//! which is why every operation carries its target and not a direction.

use rusqlite::params;

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub account_id: String,
    pub kind: String,
    pub payload_json: String,
    pub attempts: u32,
    /// Unix milliseconds.
    pub created_at: i64,
}

/// After how many failed attempts a job gets stuck.
///
/// Not unlimited: a job that fails permanently (deleted message, revoked
/// permissions) would otherwise block every sync and produce an error message
/// on every attempt. Once at the cap it stays put and is visible, instead of
/// going round in circles.
pub const MAX_ATTEMPTS: u32 = 5;

impl Store {
    pub fn create_job(&self, account_id: &str, kind: &str, payload_json: &str) -> Result<i64> {
        self.connection().execute(
            "INSERT INTO queue (account_id, kind, payload_json, created_at)
             VALUES (?1, ?2, ?3, unixepoch() * 1000)",
            params![account_id, kind, payload_json],
        )?;
        Ok(self.connection().last_insert_rowid())
    }

    /// The next pending jobs, oldest first.
    ///
    /// The order is part of the promise: whoever first moves a mail and then
    /// marks it as read must not see the reverse order at the server, otherwise
    /// the second operation points at a folder the message is no longer in.
    pub fn jobs(&self, account_id: &str, count: u32) -> Result<Vec<Job>> {
        let mut query = self.connection().prepare(
            "SELECT id, account_id, kind, payload_json, attempts, created_at
             FROM queue
             WHERE account_id = ?1 AND attempts < ?2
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
                    created_at: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn job_done(&self, id: i64) -> Result<()> {
        self.connection()
            .execute("DELETE FROM queue WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn job_failed(&self, id: i64, error: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE queue
             SET attempts = attempts + 1, last_error = ?2
             WHERE id = ?1",
            params![id, error],
        )?;
        Ok(())
    }

    /// The server could not be asked: the reason is kept, but it is no failed
    /// attempt. Otherwise a day without network would use them up.
    pub fn job_waits(&self, id: i64, reason: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE queue SET last_error = ?2 WHERE id = ?1",
            params![id, reason],
        )?;
        Ok(())
    }

    /// Jobs that have reached the cap and are stuck.
    pub fn stuck_jobs(&self, account_id: &str) -> Result<Vec<Job>> {
        let mut query = self.connection().prepare(
            "SELECT id, account_id, kind, payload_json, attempts, created_at
             FROM queue WHERE account_id = ?1 AND attempts >= ?2 ORDER BY id ASC",
        )?;
        let rows = query
            .query_map(params![account_id, MAX_ATTEMPTS], |row| {
                Ok(Job {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    kind: row.get(2)?,
                    payload_json: row.get(3)?,
                    attempts: row.get(4)?,
                    created_at: row.get(5)?,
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
        let store = Store::in_memory().expect("database");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.example".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        store
    }

    #[test]
    fn jobs_come_back_in_the_order_they_were_created() {
        let store = store();
        let first = store
            .create_job("k1", "verschieben", "{}")
            .expect("create");
        let then = store.create_job("k1", "flagge", "{}").expect("create");

        let pending = store.jobs("k1", 10).expect("read");
        assert_eq!(
            pending.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![first, then]
        );
    }

    #[test]
    fn done_jobs_disappear() {
        let store = store();
        let id = store.create_job("k1", "flagge", "{}").expect("create");
        store.job_done(id).expect("done");
        assert!(store.jobs("k1", 10).expect("read").is_empty());
    }

    #[test]
    fn after_too_many_attempts_a_job_gets_stuck() {
        let store = store();
        let id = store.create_job("k1", "flagge", "{}").expect("create");

        for _ in 0..MAX_ATTEMPTS {
            assert_eq!(store.jobs("k1", 10).expect("read").len(), 1);
            store
                .job_failed(id, "nicht erreichbar")
                .expect("failed");
        }

        // Now it is out of circulation, but not gone.
        assert!(
            store.jobs("k1", 10).expect("read").is_empty(),
            "a permanently failing job blocks every sync"
        );
        let stuck = store.stuck_jobs("k1").expect("read");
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
                address: "zwei@beispiel.example".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");

        store.create_job("k1", "flagge", "{}").expect("create");
        store.create_job("k2", "flagge", "{}").expect("create");

        assert_eq!(store.jobs("k1", 10).expect("read").len(), 1);
        assert_eq!(store.jobs("k2", 10).expect("read").len(), 1);
    }

    #[test]
    fn a_deleted_account_takes_its_jobs_along() {
        let store = store();
        store.create_job("k1", "flagge", "{}").expect("create");
        store.delete_account("k1").expect("delete");
        assert!(store.jobs("k1", 10).expect("read").is_empty());
    }
}
