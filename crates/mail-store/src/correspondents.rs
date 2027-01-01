//! Who a thread is held with, for the sender avatar in the mail list.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// This much from the start of a mail is enough for its headers. The rest is
/// attachments, and SQLite would otherwise read them whole for every list row.
const MAX_HEADER_BYTES: u32 = 64 * 1024;

/// Who sent a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderRow {
    pub name: Option<String>,
    pub address: String,
    /// The start of the raw message, only for data from before version 11 that
    /// has not been filled in yet. Back then the sync did not store names.
    pub header: Option<Vec<u8>>,
}

/// Whom a message went to, as JSON, or, where that is not stored yet, the start
/// of its raw message. Both `None`: not known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipientRow {
    pub recipients: Option<String>,
    pub header: Option<Vec<u8>>,
}

impl Store {
    /// The senders of a thread except `own_address`, each once, the latest
    /// first. With `folder_id` only from that folder, otherwise from the whole
    /// account. At most ten: no row holds more names.
    pub fn other_senders(
        &self,
        account_id: &str,
        folder_id: Option<&str>,
        thread_key: &str,
        own_address: &str,
    ) -> Result<Vec<SenderRow>> {
        // `+`: via the thread it is a handful of rows; via the folder SQLite
        // would walk all of it (as in `search.rs`). The raw messages are joined
        // only after grouping, otherwise it would also read those of the older
        // mails. Next to `max()`, `id` is the one of the newest.
        let sender = self
            .connection()
            .prepare_cached(
                "SELECT n.from_name, n.from_address,
                        CASE WHEN n.from_name IS NULL AND n.recipients IS NULL
                             THEN substr(k.raw, 1, ?5) END
                 FROM (SELECT id, max(sent_at) AS newest FROM messages
                       WHERE thread_key = ?1 AND +account_id = ?2
                         AND (?3 IS NULL OR +folder_id = ?3)
                         AND trim(from_address) <> ''
                         AND lower(trim(from_address)) <> lower(trim(?4))
                       GROUP BY lower(trim(from_address))
                       ORDER BY newest DESC LIMIT 10) latest
                 JOIN messages n ON n.id = latest.id
                 LEFT JOIN bodies k ON k.local_id = n.id
                 ORDER BY latest.newest DESC",
            )?
            .query_map(
                params![
                    thread_key,
                    account_id,
                    folder_id,
                    own_address,
                    MAX_HEADER_BYTES
                ],
                |row| {
                    Ok(SenderRow {
                        name: row.get(0)?,
                        address: row.get(1)?,
                        header: row.get(2)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sender)
    }

    /// Whom the newest message of a thread in a folder went to.
    pub fn recipients_of_newest(&self, folder_id: &str, thread_key: &str) -> Result<RecipientRow> {
        let row = self
            .connection()
            .prepare_cached(
                "SELECT n.recipients,
                        CASE WHEN n.recipients IS NULL THEN substr(k.raw, 1, ?3) END
                 FROM messages n
                 LEFT JOIN bodies k ON k.local_id = n.id
                 WHERE n.thread_key = ?1 AND +n.folder_id = ?2
                 ORDER BY n.sent_at DESC LIMIT 1",
            )?
            .query_row(params![thread_key, folder_id, MAX_HEADER_BYTES], |row| {
                Ok(RecipientRow {
                    recipients: row.get(0)?,
                    header: row.get(1)?,
                })
            })
            .optional()?;
        Ok(row.unwrap_or_default())
    }

    /// Data from before version 11 whose raw message is present: id, sender
    /// address and the start of the mail, newest first.
    pub fn without_recipients(&self, count: u32) -> Result<Vec<(String, String, Vec<u8>)>> {
        let rows = self
            .connection()
            .prepare(
                "SELECT n.id, n.from_address, substr(k.raw, 1, ?2) FROM messages n
                 JOIN bodies k ON k.local_id = n.id
                 WHERE n.recipients IS NULL AND k.raw IS NOT NULL
                 ORDER BY n.sent_at DESC LIMIT ?1",
            )?
            .query_map(params![count, MAX_HEADER_BYTES], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Fills in recipients and sender names where they are missing. What the
    /// sync stored stays.
    pub fn fill_in_recipients(
        &self,
        local_id: &str,
        recipients: &str,
        from_name: Option<&str>,
    ) -> Result<()> {
        self.connection()
            .prepare_cached(
                "UPDATE messages SET recipients = ?2, from_name = coalesce(from_name, ?3)
                 WHERE id = ?1 AND recipients IS NULL",
            )?
            .execute(params![local_id, recipients, from_name])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXISTING_DATA: &str = "
        INSERT INTO konten (id, beschriftung, adresse, protokoll)
          VALUES ('k', 'Ich', 'ich@beispiel.example', 'imap');
        INSERT INTO ordner (id, konto_id, pfad) VALUES ('k/Sent', 'k', 'Sent');
        INSERT INTO nachrichten (id, konto_id, ordner_id, server_kennung, thread_schluessel,
                                 betreff, von_adresse, gesendet_am, koerper_geholt)
          VALUES ('geholt', 'k', 'k/Sent', '1', 't1', 'Eins', 'ich@beispiel.example', 1, 1),
                 ('offen', 'k', 'k/Sent', '2', 't2', 'Zwei', 'ich@beispiel.example', 2, 0);
        INSERT INTO koerper (nachricht_id, text, roh)
          VALUES ('geholt', 'Hallo', CAST('To: eva@beispiel.example' AS BLOB));";

    /// A database as it was before version 11: everything stays, the recipients
    /// are unknown at first, and only what can be read is filled in. Opening a
    /// second time does not migrate again.
    #[test]
    fn migration_011_keeps_existing_data() {
        let dir = std::env::temp_dir().join(format!("rm-wanderung-011-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("alt.sqlite");
        {
            let connection = rusqlite::Connection::open(&path).expect("open");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("table");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "011_empfaenger")
            {
                connection.execute_batch(sql).expect(name);
                connection
                    .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("record");
            }
            connection
                .execute_batch(EXISTING_DATA)
                .expect("existing data");
        }

        let s = Store::open(&path).expect("migrate");
        let list = s.threads("k/Sent", None, 10).expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].subject, "Zwei");
        assert_eq!(
            s.recipients_of_newest("k/Sent", "t2").expect("read"),
            RecipientRow::default()
        );
        let pending = s.without_recipients(10).expect("pending");
        assert_eq!(
            pending.len(),
            1,
            "without a raw message there is nothing to fill in"
        );
        assert_eq!(pending[0].0, "geholt");
        assert_eq!(pending[0].2, b"To: eva@beispiel.example");

        s.fill_in_recipients("geholt", "[[],[]]", Some("Ich"))
            .expect("fill in");
        s.fill_in_recipients("geholt", "anders", Some("Anders"))
            .expect("second attempt");
        assert!(s.without_recipients(10).expect("pending").is_empty());
        drop(s);

        let s = Store::open(&path).expect("open again");
        let row = s.recipients_of_newest("k/Sent", "t1").expect("read");
        assert_eq!(
            row.recipients.as_deref(),
            Some("[[],[]]"),
            "the first one counts"
        );
        assert_eq!(row.header, None, "the raw message is no longer read");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
