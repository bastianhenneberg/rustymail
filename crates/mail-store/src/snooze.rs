//! Snoozed messages: the copy on the device of what lies in the "Schlummern"
//! folder at the server (see `schema/007_schlummern.sql`).

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// The prefix of the keyword that carries the wake time at the server.
pub const SNOOZE_PREFIX: &str = "$schlummer-";

/// How long a woken entry still lifts the sort order. After that the thread
/// slides back to the place of its date and the row is cleaned up: after a
/// month, "back on top" is no longer news.
pub const KEEP_WOKEN_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnoozeRow {
    pub account_id: String,
    pub message_id: String,
    pub thread_key: String,
    pub until: i64,
    /// The keyword at the server. Empty if the server keeps no custom
    /// keywords: then only this device knows the wake time, and only this one
    /// wakes it. Another device leaves the thread alone instead of guessing.
    pub keyword: String,
    pub woken_at: Option<i64>,
}

/// The keyword for a wake time in milliseconds. Seconds, not milliseconds:
/// shorter, and nobody wakes more precisely anyway.
pub fn keyword_for(until_ms: i64) -> String {
    format!("{SNOOZE_PREFIX}{}", until_ms.div_euclid(1000))
}

/// Reads the wake time (milliseconds) from a flag list as stored in
/// `messages.flags` (comma separated). Case does not matter: IMAP
/// keywords are case-insensitive, and some servers return them differently
/// from how they were set.
pub fn wake_at_from_flags(flags: &str) -> Option<(i64, String)> {
    flags.split(',').map(str::trim).find_map(|flag| {
        let lower = flag.to_ascii_lowercase();
        let digits = lower.strip_prefix(SNOOZE_PREFIX)?;
        let seconds: i64 = digits.parse().ok()?;
        Some((seconds.checked_mul(1000)?, flag.to_owned()))
    })
}

impl Store {
    /// Saves a message as snoozed. If it is already snoozed, the new time
    /// applies: whoever postpones a thread again means the new one.
    pub fn save_snooze(&self, row: &SnoozeRow) -> Result<()> {
        self.connection().execute(
            "INSERT INTO snoozed
                 (account_id, message_id, thread_key, until, keyword, woken_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (account_id, message_id) DO UPDATE SET
                 thread_key = excluded.thread_key,
                 until = excluded.until,
                 keyword = excluded.keyword,
                 woken_at = excluded.woken_at",
            params![
                row.account_id,
                row.message_id,
                row.thread_key,
                row.until,
                row.keyword,
                row.woken_at,
            ],
        )?;
        Ok(())
    }

    /// Adopts what another device has snoozed: messages in the snooze folder
    /// whose keyword nobody here knows yet. Returns how many were added.
    pub fn adopt_snoozes_from_folder(&self, account_id: &str, folder_id: &str) -> Result<u32> {
        let mut query = self.connection().prepare(
            "SELECT message_id, thread_key, flags FROM messages
             WHERE folder_id = ?1 AND message_id IS NOT NULL
               AND lower(flags) LIKE '%$schlummer-%'",
        )?;
        let rows = query
            .query_map([folder_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut fresh = 0;
        for (message_id, thread_key, flags) in rows {
            let Some((until, keyword)) = wake_at_from_flags(&flags) else {
                continue;
            };
            // Only what is not asleep here yet. A woken entry with the same
            // time means: already woken here, not yet arrived at the server.
            // Do not put it back to sleep.
            fresh += self.connection().execute(
                "INSERT INTO snoozed
                     (account_id, message_id, thread_key, until, keyword)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (account_id, message_id) DO UPDATE SET
                     thread_key = excluded.thread_key,
                     until = excluded.until,
                     keyword = excluded.keyword,
                     woken_at = NULL
                 WHERE snoozed.until <> excluded.until",
                params![account_id, message_id, thread_key, until, keyword],
            )? as u32;
        }
        Ok(fresh)
    }

    /// The entry of a message, if it is asleep or has been.
    pub fn snooze_entry(&self, account_id: &str, message_id: &str) -> Result<Option<SnoozeRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT account_id, message_id, thread_key, until, keyword, woken_at
                 FROM snoozed WHERE account_id = ?1 AND message_id = ?2",
                params![account_id, message_id],
                snooze_row,
            )
            .optional()?)
    }

    /// Per thread, the Message-ID of the newest message among `entries`, as
    /// far as it is synced in the folder. Whatever is not there is missing
    /// from the result.
    pub fn newest_per_thread(
        &self,
        folder_id: &str,
        entries: &[SnoozeRow],
    ) -> Result<std::collections::HashMap<String, String>> {
        let mut newest: std::collections::HashMap<String, (i64, String)> =
            std::collections::HashMap::new();
        let mut query = self.connection().prepare(
            "SELECT max(sent_at) FROM messages WHERE folder_id = ?1 AND message_id = ?2",
        )?;
        for entry in entries {
            let sent: Option<i64> = query
                .query_row(params![folder_id, entry.message_id], |row| row.get(0))
                .optional()?
                .flatten();
            let Some(sent) = sent else { continue };
            let previous = newest.get(&entry.thread_key);
            if previous.is_none_or(|(sent_time, _)| sent > *sent_time) {
                newest.insert(entry.thread_key.clone(), (sent, entry.message_id.clone()));
            }
        }
        Ok(newest
            .into_iter()
            .map(|(thread, (_, message_id))| (thread, message_id))
            .collect())
    }

    /// What is due by `now` and not woken yet.
    pub fn due_snoozes(&self, account_id: &str, now: i64) -> Result<Vec<SnoozeRow>> {
        let mut query = self.connection().prepare(
            "SELECT account_id, message_id, thread_key, until, keyword, woken_at
             FROM snoozed
             WHERE account_id = ?1 AND woken_at IS NULL AND until <= ?2
             ORDER BY until ASC",
        )?;
        let rows = query
            .query_map(params![account_id, now], snooze_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The next wake time of an account, if anything is asleep.
    pub fn next_wake_at(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT min(until) FROM snoozed WHERE account_id = ?1 AND woken_at IS NULL",
                [account_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Records it as woken. The row stays so that the thread is on top.
    pub fn snooze_woken(&self, account_id: &str, message_id: &str, now: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE snoozed SET woken_at = ?3 WHERE account_id = ?1 AND message_id = ?2",
            params![account_id, message_id, now],
        )?;
        Ok(())
    }

    /// Forgets it entirely, for "Undo" right after snoozing.
    pub fn forget_snooze(&self, account_id: &str, message_id: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM snoozed WHERE account_id = ?1 AND message_id = ?2",
            params![account_id, message_id],
        )?;
        Ok(())
    }

    /// Cleans up woken entries older than `KEEP_WOKEN_MS`.
    pub fn clean_up_snoozes(&self, now: i64) -> Result<usize> {
        Ok(self.connection().execute(
            "DELETE FROM snoozed WHERE woken_at IS NOT NULL AND woken_at < ?1",
            [now - KEEP_WOKEN_MS],
        )?)
    }

    /// Forgets local rows with this Message-ID in a folder: after waking they
    /// are no longer in "Schlummern".
    pub fn forget_messages_with_message_id(
        &self,
        folder_id: &str,
        message_id: &str,
    ) -> Result<usize> {
        Ok(self.connection().execute(
            "DELETE FROM messages WHERE folder_id = ?1 AND message_id = ?2",
            params![folder_id, message_id],
        )?)
    }
}

fn snooze_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SnoozeRow> {
    Ok(SnoozeRow {
        account_id: row.get(0)?,
        message_id: row.get(1)?,
        thread_key: row.get(2)?,
        until: row.get(3)?,
        keyword: row.get(4)?,
        woken_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountRow, MessageRow};

    fn store_with_account() -> Store {
        let store = Store::in_memory().expect("database");
        store
            .write_account(&AccountRow {
                id: "k".into(),
                label: "Test".into(),
                address: "a@b".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("account");
        store
            .save_folder("k/Schlummern", "k", "Schlummern", '/')
            .expect("folder");
        store
    }

    fn message(flags: &str) -> MessageRow {
        MessageRow {
            id: "k/Schlummern/7".into(),
            account_id: "k".into(),
            folder_id: "k/Schlummern".into(),
            server_id: "7".into(),
            message_id: Some("<x@y>".into()),
            thread_key: "t1".into(),
            subject: "Hallo".into(),
            subject_normalized: "hallo".into(),
            from_name: None,
            from_address: "x@y".into(),
            sent_at: 1_000,
            received_at: None,
            auto_submitted: None,
            size: 1,
            flags: flags.into(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }
    }

    fn row(message_id: &str, until: i64) -> SnoozeRow {
        SnoozeRow {
            account_id: "k".into(),
            message_id: message_id.into(),
            thread_key: format!("t-{message_id}"),
            until,
            keyword: keyword_for(until),
            woken_at: None,
        }
    }

    #[test]
    fn keyword_carries_the_time_there_and_back() {
        let term = keyword_for(1_765_843_200_123);
        assert_eq!(term, "$schlummer-1765843200");
        assert_eq!(
            wake_at_from_flags(&format!("gelesen,{term},markiert")),
            Some((1_765_843_200_000, term.clone()))
        );
        // Some servers return keywords in a different case.
        assert_eq!(
            wake_at_from_flags("$Schlummer-10").map(|(until, _)| until),
            Some(10_000)
        );
        assert_eq!(wake_at_from_flags("gelesen,$schlummer-abc"), None);
        assert_eq!(wake_at_from_flags(""), None);
    }

    #[test]
    fn only_expired_and_not_woken_is_due() {
        let store = store_with_account();
        store.save_snooze(&row("a", 100)).unwrap();
        store.save_snooze(&row("b", 200)).unwrap();
        store.save_snooze(&row("c", 300)).unwrap();

        let due = store.due_snoozes("k", 200).unwrap();
        assert_eq!(
            due.iter()
                .map(|z| z.message_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(store.next_wake_at("k").unwrap(), Some(100));

        store.snooze_woken("k", "a", 250).unwrap();
        assert_eq!(store.due_snoozes("k", 200).unwrap().len(), 1);
        assert_eq!(store.next_wake_at("k").unwrap(), Some(200));

        // Cleaned up only after the keep time.
        assert_eq!(store.clean_up_snoozes(250).unwrap(), 0);
        assert_eq!(store.clean_up_snoozes(250 + KEEP_WOKEN_MS + 1).unwrap(), 1);
    }

    #[test]
    fn foreign_snoozed_is_adopted_but_not_snoozed_again() {
        let mut store = store_with_account();
        let folder = "k/Schlummern";
        store
            .write_messages(&[message("gelesen,$schlummer-5")])
            .unwrap();

        assert_eq!(store.adopt_snoozes_from_folder("k", folder).unwrap(), 1);
        let due = store.due_snoozes("k", 5_000).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].thread_key, "t1");

        // Woken here, not yet arrived at the server: stays awake.
        store.snooze_woken("k", "<x@y>", 6_000).unwrap();
        assert_eq!(store.adopt_snoozes_from_folder("k", folder).unwrap(), 0);
        assert!(store.due_snoozes("k", 9_000).unwrap().is_empty());

        // Another device snoozes it anew: applies again.
        store.write_messages(&[message("$schlummer-20")]).unwrap();
        assert_eq!(store.adopt_snoozes_from_folder("k", folder).unwrap(), 1);
        assert_eq!(store.next_wake_at("k").unwrap(), Some(20_000));
    }

    #[test]
    fn woken_is_on_top_and_sleeping_shows_its_time() {
        let mut store = store_with_account();
        let old = MessageRow {
            id: "k/Schlummern/1".into(),
            server_id: "1".into(),
            message_id: Some("<alt@y>".into()),
            thread_key: "alt".into(),
            sent_at: 1_000,
            received_at: None,
            auto_submitted: None,
            ..message("")
        };
        let fresh = MessageRow {
            id: "k/Schlummern/2".into(),
            server_id: "2".into(),
            message_id: Some("<neu@y>".into()),
            thread_key: "neu".into(),
            sent_at: 5_000,
            received_at: None,
            auto_submitted: None,
            ..message("")
        };
        store.write_messages(&[old, fresh]).unwrap();

        let sequence = |store: &Store| {
            store
                .threads("k/Schlummern", None, 10)
                .unwrap()
                .into_iter()
                .map(|z| (z.thread_key, z.last_message_at, z.snoozed_until))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sequence(&store),
            [("neu".into(), 5_000, None), ("alt".into(), 1_000, None)]
        );

        store.save_snooze(&row("<alt@y>", 9_000)).unwrap();
        assert_eq!(sequence(&store)[1], ("alt".into(), 1_000, Some(9_000)));

        store.snooze_woken("k", "<alt@y>", 9_500).unwrap();
        assert_eq!(
            sequence(&store),
            [("alt".into(), 9_500, None), ("neu".into(), 5_000, None)]
        );
        // The page cursor uses the same value.
        assert_eq!(
            store
                .threads("k/Schlummern", Some(9_500), 10)
                .unwrap()
                .len(),
            1
        );
    }
}
