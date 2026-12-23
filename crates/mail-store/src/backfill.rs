//! Was das Nachholen älterer Kopfzeilen braucht (`schema/014_nachholen.sql`).

use rusqlite::params;

use crate::{Result, Store};

/// Worauf eine Nachricht antwortet. Die Message-Ids ohne spitze Klammern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct References {
    pub server_id: String,
    pub message_ids: Vec<String>,
}

impl Store {
    /// Ersetzt die Bezüge dieser Nachrichten. Was es im Ordner nicht (mehr)
    /// gibt, wird still übergangen.
    pub fn write_references(&mut self, folder_id: &str, references: &[References]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut gone = tx.prepare(
                "DELETE FROM bezuege WHERE nachricht_id =
                    (SELECT id FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2)",
            )?;
            let mut extra = tx.prepare(
                "INSERT OR IGNORE INTO bezuege (nachricht_id, message_id)
                 SELECT id, ?3 FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2",
            )?;
            let mut known = tx.prepare(
                "UPDATE nachrichten SET bezuege_bekannt = 1
                 WHERE ordner_id = ?1 AND server_kennung = ?2",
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

    /// Die Gespräche, in denen jemand auf `message_id` antwortet.
    pub fn threads_referencing(&self, message_id: &str) -> Result<Vec<String>> {
        let threads = self
            .connection()
            .prepare_cached(
                "SELECT DISTINCT n.thread_schluessel
                 FROM bezuege b JOIN nachrichten n ON n.id = b.nachricht_id
                 WHERE b.message_id = ?1 ORDER BY 1",
            )?
            .query_map([message_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(threads)
    }

    /// Serverkennungen der Nachrichten, deren Bezüge noch nie gelesen wurden.
    pub fn without_references(&self, folder_id: &str) -> Result<Vec<String>> {
        let remote_ids = self
            .connection()
            .prepare(
                "SELECT server_kennung FROM nachrichten
                 WHERE ordner_id = ?1 AND bezuege_bekannt = 0",
            )?
            .query_map([folder_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(remote_ids)
    }

    /// Hält fest, ob alles aus dem Ordner auf dem Gerät liegt.
    pub fn save_complete(&self, folder_id: &str, complete: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE ordner SET vollstaendig = ?2 WHERE id = ?1",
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
        let mut store = Store::in_memory().expect("Datenbank");
        store
            .connection()
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k', 'b', 'a', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad) VALUES ('o', 'k', 'INBOX');
                 INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('o/1', 'k', 'o', '1', 't1', 0), ('o/2', 'k', 'o', '2', 't2', 0);",
            )
            .expect("Bestand");
        let references = |remote_id: &str, ids: &[&str]| References {
            server_id: remote_id.into(),
            message_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        assert_eq!(store.without_references("o").expect("lesen"), ["1", "2"]);

        // Doppelt genannt (In-Reply-To steht auch in References), eine ohne
        // Bezüge, eine, die es nicht mehr gibt.
        let written = [
            references("1", &["a", "a", "b"]),
            references("2", &[]),
            references("3", &["a"]),
        ];
        store.write_references("o", &written).expect("schreiben");
        assert!(store.without_references("o").expect("lesen").is_empty());
        assert_eq!(store.threads_referencing("a").expect("a"), ["t1"]);

        store
            .write_references("o", &[references("1", &["b"])])
            .expect("ersetzen");
        assert!(store.threads_referencing("a").expect("a").is_empty());
        store.forget_message("o/1").expect("weg");
        assert!(store.threads_referencing("b").expect("b").is_empty());
    }
}
