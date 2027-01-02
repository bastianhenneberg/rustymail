//! When a message arrived and whether a program sent it, filled in for what
//! was stored before (`schema/020_auto_submitted.sql`).

use rusqlite::params;

use crate::{Result, Store};

/// What the server says about the arrival of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    pub server_id: String,
    pub received_at: Option<i64>,
    pub auto_submitted: String,
}

impl Store {
    /// Server ids of the newest messages of a folder whose headers were never
    /// read for `Auto-Submitted`.
    pub fn without_auto_submitted(&self, folder_id: &str, count: u32) -> Result<Vec<String>> {
        let server_ids = self
            .connection()
            .prepare_cached(
                "SELECT server_id FROM messages
                 WHERE folder_id = ?1 AND auto_submitted IS NULL
                 ORDER BY sent_at DESC LIMIT ?2",
            )?
            .query_map(params![folder_id, count], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(server_ids)
    }

    /// Fills in both values where they are missing, and nothing else about the
    /// message. Whatever is no longer in the folder is skipped. Returns how
    /// many messages were filled in.
    pub fn fill_in_arrivals(&mut self, folder_id: &str, arrivals: &[Arrival]) -> Result<usize> {
        let mut filled = 0;
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "UPDATE messages SET auto_submitted = ?3,
                                     received_at = coalesce(received_at, ?4)
                 WHERE folder_id = ?1 AND server_id = ?2 AND auto_submitted IS NULL",
            )?;
            for arrival in arrivals {
                filled += statement.execute(params![
                    folder_id,
                    arrival.server_id,
                    arrival.auto_submitted,
                    arrival.received_at
                ])?;
            }
        }
        tx.commit()?;
        Ok(filled)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::{MIGRATIONS, MessageRow};

    const FOLDER: &str = "k/INBOX";

    /// A device at version 19 with three mails, then updated.
    fn updated_device() -> Store {
        let until_19 = MIGRATIONS
            .iter()
            .position(|(name, _)| *name == "019_account_area")
            .expect("019");
        let connection = Connection::open_in_memory().expect("open");
        let old = Store::set_up(connection, None, &MIGRATIONS[..=until_19]).expect("019");
        old.connection()
            .execute_batch(
                "INSERT INTO accounts (id, label, address, protocol)
                   VALUES ('k', 'Ich', 'ich@beispiel.example', 'imap');
                 INSERT INTO folders (id, account_id, path) VALUES ('k/INBOX', 'k', 'INBOX');
                 INSERT INTO messages
                    (id, account_id, folder_id, server_id, thread_key, subject, sent_at)
                 VALUES ('k/INBOX/1', 'k', 'k/INBOX', '1', 't1', 'eins', 10),
                        ('k/INBOX/2', 'k', 'k/INBOX', '2', 't2', 'zwei', 30),
                        ('k/INBOX/3', 'k', 'k/INBOX', '3', 't3', 'drei', 20);",
            )
            .expect("contents");
        Store::set_up(old.connection, None, MIGRATIONS).expect("migrate")
    }

    /// (server id, subject, received_at, auto_submitted)
    type Stored = (String, String, Option<i64>, Option<String>);

    fn stored(store: &Store) -> Vec<Stored> {
        store
            .connection()
            .prepare(
                "SELECT server_id, subject, received_at, auto_submitted
                 FROM messages ORDER BY server_id",
            )
            .expect("query")
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .expect("rows")
            .collect::<rusqlite::Result<_>>()
            .expect("rows")
    }

    fn expected(id: &str, subject: &str, received: Option<i64>, word: Option<&str>) -> Stored {
        (id.into(), subject.into(), received, word.map(Into::into))
    }

    fn arrival(id: &str, received_at: Option<i64>, word: &str) -> Arrival {
        Arrival {
            server_id: id.into(),
            received_at,
            auto_submitted: word.into(),
        }
    }

    #[test]
    fn mail_from_version_19_is_open_until_it_is_filled_in() {
        let mut store = updated_device();
        assert_eq!(
            stored(&store),
            [
                expected("1", "eins", None, None),
                expected("2", "zwei", None, None),
                expected("3", "drei", None, None),
            ]
        );
        // The newest first.
        let open = |store: &Store, count| {
            store
                .without_auto_submitted(FOLDER, count)
                .expect("still open")
        };
        assert_eq!(open(&store, 2), ["2", "3"]);

        let arrivals = [
            arrival("2", Some(31), "auto-replied"),
            // The server names no time: settled all the same.
            arrival("3", None, "no"),
            arrival("99", Some(5), "no"),
        ];
        let filled = store.fill_in_arrivals(FOLDER, &arrivals).expect("fill in");
        assert_eq!(filled, 2);
        assert_eq!(open(&store, 200), ["1"]);

        // What is there is not overwritten.
        let again = [arrival("2", Some(77), "no")];
        assert_eq!(store.fill_in_arrivals(FOLDER, &again).expect("again"), 0);
        assert_eq!(
            stored(&store),
            [
                expected("1", "eins", None, None),
                expected("2", "zwei", Some(31), Some("auto-replied")),
                expected("3", "drei", None, Some("no")),
            ]
        );
    }

    #[test]
    fn writing_a_message_stores_both_and_unknown_replaces_nothing() {
        let mut store = updated_device();
        let row = |received_at, auto_submitted: Option<&str>| MessageRow {
            id: "k/INBOX/4".into(),
            account_id: "k".into(),
            folder_id: FOLDER.into(),
            server_id: "4".into(),
            message_id: None,
            thread_key: "t4".into(),
            subject: "vier".into(),
            subject_normalized: "vier".into(),
            from_name: None,
            from_address: "a@beispiel.example".into(),
            sent_at: 40,
            received_at,
            auto_submitted: auto_submitted.map(Into::into),
            size: 1,
            flags: String::new(),
            seen: false,
            flagged: false,
            has_attachment: false,
            recipients: None,
        };
        let mut write = |received_at, word| {
            store
                .write_messages(&[row(received_at, word)])
                .expect("write");
            stored(&store).pop().expect("the fourth")
        };
        let first = expected("4", "vier", Some(41), Some("auto-generated"));
        assert_eq!(write(Some(41), Some("auto-generated")), first);
        assert_eq!(write(None, None), first);
        assert_eq!(
            write(Some(42), Some("no")),
            expected("4", "vier", Some(42), Some("no"))
        );
    }

    /// Asked after every sync of every folder.
    #[test]
    fn the_question_for_open_ones_uses_the_partial_index() {
        let plan: String = updated_device()
            .connection()
            .query_row(
                "EXPLAIN QUERY PLAN SELECT server_id FROM messages
                 WHERE folder_id = 'x' AND auto_submitted IS NULL
                 ORDER BY sent_at DESC LIMIT 200",
                [],
                |row| row.get(3),
            )
            .expect("plan");
        assert!(plan.contains("messages_auto_submitted_open"), "{plan}");
    }
}
