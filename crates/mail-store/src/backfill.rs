//! What backfilling older headers needs (`schema/014_nachholen.sql`).

use rusqlite::params;

use crate::{Result, Store};

/// What a message replies to. The Message-IDs without angle brackets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct References {
    pub server_id: String,
    pub message_ids: Vec<String>,
}

impl Store {
    /// Replaces the references of these messages. Whatever is not (or no longer)
    /// in the folder is silently skipped.
    pub fn write_references(&mut self, folder_id: &str, references: &[References]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut gone = tx.prepare(
                "DELETE FROM message_references WHERE local_id =
                    (SELECT id FROM messages WHERE folder_id = ?1 AND server_id = ?2)",
            )?;
            let mut extra = tx.prepare(
                "INSERT OR IGNORE INTO message_references (local_id, message_id)
                 SELECT id, ?3 FROM messages WHERE folder_id = ?1 AND server_id = ?2",
            )?;
            let mut known = tx.prepare(
                "UPDATE messages SET references_known = 1
                 WHERE folder_id = ?1 AND server_id = ?2",
            )?;
            for entry in references {
                gone.execute(params![folder_id, entry.server_id])?;
                for message_id in &entry.message_ids {
                    extra.execute(params![folder_id, entry.server_id, message_id])?;
                }
                known.execute(params![folder_id, entry.server_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The threads in which someone replies to `message_id`.
    pub fn threads_referencing(&self, message_id: &str) -> Result<Vec<String>> {
        let threads = self
            .connection()
            .prepare_cached(
                "SELECT DISTINCT n.thread_key
                 FROM message_references b JOIN messages n ON n.id = b.local_id
                 WHERE b.message_id = ?1 ORDER BY 1",
            )?
            .query_map([message_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(threads)
    }

    /// Server ids of the messages whose references were never read.
    pub fn without_references(&self, folder_id: &str) -> Result<Vec<String>> {
        let remote_ids = self
            .connection()
            .prepare(
                "SELECT server_id FROM messages
                 WHERE folder_id = ?1 AND references_known = 0",
            )?
            .query_map([folder_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(remote_ids)
    }

    /// Records whether everything from the folder is on the device.
    pub fn save_complete(&self, folder_id: &str, complete: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET complete = ?2 WHERE id = ?1",
            params![folder_id, complete],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_replaced_and_go_with_the_message() {
        let mut store = Store::in_memory().expect("database");
        store
            .connection()
            .execute_batch(
                "INSERT INTO accounts (id, label, address, protocol)
                 VALUES ('k', 'b', 'a', 'imap');
                 INSERT INTO folders (id, account_id, path) VALUES ('o', 'k', 'INBOX');
                 INSERT INTO messages
                    (id, account_id, folder_id, server_id, thread_key, sent_at)
                 VALUES ('o/1', 'k', 'o', '1', 't1', 0), ('o/2', 'k', 'o', '2', 't2', 0);",
            )
            .expect("contents");
        let references = |remote_id: &str, ids: &[&str]| References {
            server_id: remote_id.into(),
            message_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        assert_eq!(store.without_references("o").expect("read"), ["1", "2"]);

        // Named twice (In-Reply-To is also in References), one without
        // references, one that no longer exists.
        let written = [
            references("1", &["a", "a", "b"]),
            references("2", &[]),
            references("3", &["a"]),
        ];
        store.write_references("o", &written).expect("write");
        assert!(store.without_references("o").expect("read").is_empty());
        assert_eq!(store.threads_referencing("a").expect("a"), ["t1"]);

        store
            .write_references("o", &[references("1", &["b"])])
            .expect("replace");
        assert!(store.threads_referencing("a").expect("a").is_empty());
        store.forget_message("o/1").expect("gone");
        assert!(store.threads_referencing("b").expect("b").is_empty());
    }
}
