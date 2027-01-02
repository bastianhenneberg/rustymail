//! Writing messages and reading them as threads.
//!
//! The UI **always** reads here and **never** from the network. That is not
//! convenience: a list that hangs on the network has nothing to show when the
//! network is gone, and it shows gaps while paging as soon as someone else
//! moves something in the mailbox.

use rusqlite::{OptionalExtension, params};

use crate::{ListCursor, ListFilter, Result, Store, TimeOrder};

/// A message as it comes out of the headers. Without body text: that follows
/// when the message is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub id: String,
    pub account_id: String,
    pub folder_id: String,
    pub server_id: String,
    pub message_id: Option<String>,
    pub thread_key: String,
    pub subject: String,
    /// Without reply prefixes, lowercased; computed by `mail-sync`.
    pub subject_normalized: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub sent_at: i64,
    /// When the server took the message in. `None`: not known; a value already
    /// stored then stays.
    pub received_at: Option<i64>,
    /// The keyword of `Auto-Submitted` (see `schema/020_auto_submitted.sql`).
    /// `None`: not read; a value already stored then stays.
    pub auto_submitted: Option<String>,
    pub size: u32,
    pub flags: String,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    /// To and Cc as JSON (see `schema/011_empfaenger.sql`). `None`: not
    /// known; a value already stored then stays.
    pub recipients: Option<String>,
}

/// One row of the thread list, computed by the SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRow {
    pub thread_key: String,
    pub subject: String,
    pub participants: Vec<String>,
    pub last_message_at: i64,
    pub count: u32,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    /// Until when the thread sleeps; set only in the "Snooze" folder (and
    /// wherever else a snoozed message still lies).
    pub snoozed_until: Option<i64>,
}

impl Store {
    /// Creates a folder if it is missing, and returns its id.
    ///
    /// Messages hang on the folder by foreign key; without this row every
    /// insert fails, with a message that points at the message and not at the
    /// missing folder.
    pub fn save_folder(
        &self,
        id: &str,
        account_id: &str,
        path: &str,
        delimiter: char,
    ) -> Result<()> {
        self.connection().execute(
            "INSERT INTO folders (id, account_id, path, delimiter)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET path = excluded.path",
            params![id, account_id, path, delimiter.to_string()],
        )?;
        Ok(())
    }

    /// Writes messages in one go.
    ///
    /// One transaction for all: 100 single `INSERT`s are 100 fsyncs, and that
    /// is the difference between a list that appears and one that trickles in.
    pub fn write_messages(&mut self, rows: &[MessageRow]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO messages
                    (id, account_id, folder_id, server_id, message_id, thread_key,
                     subject, subject_normalized, from_name, from_address, sent_at,
                     size, flags, seen, flagged, has_attachment, recipients,
                     received_at, auto_submitted)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                         ?18, ?19)
                 ON CONFLICT (folder_id, server_id) DO UPDATE SET
                    message_id = excluded.message_id,
                    thread_key = excluded.thread_key,
                    subject = excluded.subject,
                    subject_normalized = excluded.subject_normalized,
                    from_name = excluded.from_name,
                    from_address = excluded.from_address,
                    sent_at = excluded.sent_at,
                    size = excluded.size,
                    flags = excluded.flags,
                    seen = excluded.seen,
                    flagged = excluded.flagged,
                    recipients = coalesce(excluded.recipients, recipients),
                    received_at = coalesce(excluded.received_at, received_at),
                    auto_submitted = coalesce(excluded.auto_submitted, auto_submitted)",
            )?;
            // The search row hangs on the id that is in the table; on a
            // conflict that is the old one, not the one passed in.
            let mut search = tx.prepare(
                "INSERT INTO search_text (local_id, subject, sender)
                 SELECT id, ?3, ?4 FROM messages WHERE folder_id = ?1 AND server_id = ?2
                 ON CONFLICT (local_id) DO UPDATE SET
                    subject = excluded.subject, sender = excluded.sender",
            )?;

            for row in rows {
                statement.execute(params![
                    row.id,
                    row.account_id,
                    row.folder_id,
                    row.server_id,
                    row.message_id,
                    row.thread_key,
                    row.subject,
                    row.subject_normalized,
                    row.from_name,
                    row.from_address,
                    row.sent_at,
                    row.size,
                    row.flags,
                    row.seen as i32,
                    row.flagged as i32,
                    row.has_attachment as i32,
                    row.recipients,
                    row.received_at,
                    row.auto_submitted,
                ])?;
                search.execute(params![
                    row.folder_id,
                    row.server_id,
                    crate::search::search_form(&row.subject),
                    crate::search::search_form_of(row.from_name.as_deref(), &row.from_address),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The newest messages of a folder whose body has not been fetched yet:
    /// id and server id, newest first. For preloading: whoever opens a mail
    /// should not wait for the server.
    pub fn without_body(&self, folder_id: &str, count: u32) -> Result<Vec<(String, String)>> {
        let mut query = self.connection().prepare(
            "SELECT id, server_id FROM messages
             WHERE folder_id = ?1 AND body_fetched = 0
             ORDER BY sent_at DESC
             LIMIT ?2",
        )?;
        let rows = query.query_map(params![folder_id, count], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut missing = Vec::new();
        for row in rows {
            missing.push(row?);
        }
        Ok(missing)
    }

    /// The unread number of every folder of an account: what lies here unread
    /// plus what only the server has (`schema/018_unread_at_server.sql`).
    /// Without asking the server, and right at once when something is marked
    /// as seen. Folders without unread mail are in it with 0.
    pub fn unread_per_folder(
        &self,
        account_id: &str,
    ) -> Result<std::collections::HashMap<String, u32>> {
        let per_folder = self
            .connection()
            .prepare(
                "SELECT id, unread_at_server + (SELECT count(*) FROM messages
                                                WHERE folder_id = folders.id AND seen = 0)
                 FROM folders WHERE account_id = ?1",
            )?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(per_folder)
    }

    /// Unread messages of a folder on this device.
    pub fn unread_here(&self, folder_id: &str) -> Result<u32> {
        Ok(self.connection().query_row(
            "SELECT count(*) FROM messages WHERE folder_id = ?1 AND seen = 0",
            [folder_id],
            |row| row.get(0),
        )?)
    }

    /// Notes the server's unread number of a folder. The caller makes sure
    /// that it belongs to the messages stored here right now.
    pub fn save_server_unread(&self, folder_id: &str, unread: u32) -> Result<()> {
        let at_server = unread.saturating_sub(self.unread_here(folder_id)?);
        self.connection().execute(
            "UPDATE folders SET unread_at_server = ?2
             WHERE id = ?1 AND unread_at_server <> ?2",
            params![folder_id, at_server],
        )?;
        Ok(())
    }

    /// So many unread messages that only the server had are now here as well.
    pub fn unread_came_here(&self, folder_id: &str, count: u32) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET unread_at_server = max(0, unread_at_server - ?2) WHERE id = ?1",
            params![folder_id, count],
        )?;
        Ok(())
    }

    /// Creates the folders the server lists and that have no row yet, so that
    /// their unread number has a place before anyone opens them. Each with
    /// id, path and delimiter.
    pub fn save_listed_folders(
        &mut self,
        account_id: &str,
        folders: &[(String, String, char)],
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO folders (id, account_id, path, delimiter)
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
            )?;
            for (id, path, delimiter) in folders {
                statement.execute(params![id, account_id, path, delimiter.to_string()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// What the core uses which folder for: (id, role). Replaces what was
    /// stored for the account, so a folder that is no longer it loses its role.
    pub fn save_folder_roles(
        &mut self,
        account_id: &str,
        roles: &[(String, String)],
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "UPDATE folders SET role = NULL WHERE account_id = ?1 AND role IS NOT NULL",
            [account_id],
        )?;
        for (id, role) in roles {
            tx.execute("UPDATE folders SET role = ?2 WHERE id = ?1", [id, role])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The role stored for a folder (`save_folder_roles`).
    pub fn folder_role(&self, folder_id: &str) -> Result<Option<String>> {
        let role = self
            .connection()
            .query_row(
                "SELECT role FROM folders WHERE id = ?1",
                [folder_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(role.flatten())
    }

    /// The id of the folder with this stored role.
    pub fn folder_with_stored_role(&self, account_id: &str, role: &str) -> Result<Option<String>> {
        let id = self
            .connection()
            .query_row(
                "SELECT id FROM folders WHERE account_id = ?1 AND role = ?2 LIMIT 1",
                [account_id, role],
                |row| row.get(0),
            )
            .optional()?;
        Ok(id)
    }

    /// The calendar year of a time in the device's time zone. SQLite asks the
    /// system for the zone, on the phones as well. `None` if it is out of
    /// range.
    pub fn local_year(&self, at_ms: i64) -> Result<Option<i32>> {
        let year = self.connection().query_row(
            "SELECT CAST(strftime('%Y', ?1, 'unixepoch', 'localtime') AS INTEGER)",
            [at_ms.div_euclid(1000)],
            |row| row.get(0),
        )?;
        Ok(year)
    }

    /// Id and path of every folder of an account.
    pub fn folder_paths(&self, account_id: &str) -> Result<Vec<(String, String)>> {
        let folders = self
            .connection()
            .prepare("SELECT id, path FROM folders WHERE account_id = ?1 ORDER BY id")?
            .query_map([account_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(folders)
    }

    /// The thread key of a known Message-Id.
    pub fn thread_by_message_id(&self, message_id: &str) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT thread_key FROM messages WHERE message_id = ?1 LIMIT 1",
                [message_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hits)
    }

    /// The thread key for a normalized subject, within a time window.
    ///
    /// The window is the safeguard: a subject like "Angebot" (offer) turns up
    /// several times in two years, and without a limit a reply from today
    /// would hang on a matter from 2024. And conversely a backfilled one from
    /// 2024 on one from today.
    pub fn thread_by_subject(
        &self,
        normalized_subject: &str,
        not_older_than: i64,
        not_newer_than: i64,
    ) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT thread_key FROM messages
                 WHERE subject_normalized = ?1 AND sent_at BETWEEN ?2 AND ?3
                 ORDER BY sent_at DESC LIMIT 1",
                params![normalized_subject, not_older_than, not_newer_than],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hits)
    }

    /// Merges two threads into one.
    pub fn merge_threads(&self, from: &[String], into_thread: &str) -> Result<usize> {
        let mut affected = 0;
        for old in from {
            affected += self.connection().execute(
                "UPDATE messages SET thread_key = ?1 WHERE thread_key = ?2",
                params![into_thread, old],
            )?;
        }
        Ok(affected)
    }

    /// The thread list of a folder, newest first.
    ///
    /// The plain form of `thread_page`: only what lies before
    /// `before_timestamp`. For paging the core uses `thread_page`, because
    /// with equal timestamps the timestamp alone is not enough.
    pub fn threads(
        &self,
        folder_id: &str,
        before_timestamp: Option<i64>,
        count: u32,
    ) -> Result<Vec<ThreadRow>> {
        // Before every thread at this timestamp: no key is empty.
        let cursor = before_timestamp.map(|last_message_at| ListCursor {
            last_message_at,
            thread_key: String::new(),
        });
        self.thread_page(
            folder_id,
            ListFilter::All,
            TimeOrder::NewestFirst,
            cursor.as_ref(),
            None,
            count,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountRow;

    #[test]
    fn a_folder_keeps_its_stored_role_until_the_next_list() {
        let mut store = store_with_folder();
        let folder = |id: &str| (id.to_owned(), id.to_owned(), '/');
        let listed = [folder("k1/A"), folder("k1/B")];
        store.save_listed_folders("k1", &listed).expect("list");
        let role = |id: &str, role: &str| (id.to_owned(), role.to_owned());
        let find = |store: &Store, role| store.folder_with_stored_role("k1", role).expect("read");

        store
            .save_folder_roles("k1", &[role("k1/A", "archive")])
            .expect("write");
        assert_eq!(
            store.folder_role("k1/A").expect("read").as_deref(),
            Some("archive")
        );
        assert_eq!(find(&store, "archive").as_deref(), Some("k1/A"));

        store
            .save_folder_roles("k1", &[role("k1/B", "archive")])
            .expect("write");
        assert_eq!(store.folder_role("k1/A").expect("read"), None);
        assert_eq!(find(&store, "archive").as_deref(), Some("k1/B"));
        assert_eq!(find(&store, "trash"), None);
        assert_eq!(store.folder_role("k1/unknown").expect("read"), None);
    }

    /// The zone belongs to the process, so each one gets its own.
    #[test]
    fn the_year_is_the_one_on_the_clock_here() {
        // 31.12.2024, 23:30 UTC.
        const NEW_YEARS_EVE: i64 = 1_735_687_800_000;
        if let Ok(expected) = std::env::var("RUSTYMAIL_TEST_YEAR") {
            let store = Store::in_memory().expect("store");
            let year = store.local_year(NEW_YEARS_EVE).expect("year");
            assert_eq!(year, expected.parse().ok());
            assert_eq!(store.local_year(i64::MAX).expect("no error"), None);
            return;
        }
        for (zone, year) in [("Europe/Berlin", "2025"), ("America/New_York", "2024")] {
            let child = std::process::Command::new(std::env::current_exe().expect("test"))
                .args(["the_year_is_the_one_on_the_clock_here", "--nocapture"])
                .env("TZ", zone)
                .env("RUSTYMAIL_TEST_YEAR", year)
                .output()
                .expect("run");
            assert!(child.status.success(), "{zone}: {child:?}");
        }
    }

    #[test]
    fn message_id_elsewhere_only_sees_other_folders_of_the_same_account() {
        let mut store = store_with_folder();
        store
            .save_folder("k1/Archiv", "k1", "Archiv", '/')
            .expect("folder");
        let mut archived = row("9", "t9", "Alt", 1_000);
        archived.id = "k1/Archiv/9".into();
        archived.folder_id = "k1/Archiv".into();
        archived.message_id = Some("zurueck@beispiel.example".into());
        let mut moved_back = row("4", "t9", "Alt", 1_000);
        moved_back.message_id = Some("zurueck@beispiel.example".into());
        let mut without = row("5", "t5", "Ohne", 1_000);
        without.message_id = None;
        store
            .write_messages(&[archived, moved_back, row("6", "t6", "Neu", 2_000), without])
            .expect("write");

        assert!(store.message_id_elsewhere("k1/INBOX/4").expect("read"));
        assert!(!store.message_id_elsewhere("k1/INBOX/6").expect("read"));
        assert!(!store.message_id_elsewhere("k1/INBOX/5").expect("read"));
        assert!(!store.message_id_elsewhere("k1/INBOX/fehlt").expect("read"));
        assert_eq!(
            store.message_id_of("k1/INBOX/4").expect("read").as_deref(),
            Some("zurueck@beispiel.example")
        );
        assert_eq!(store.message_id_of("k1/INBOX/5").expect("read"), None);
    }

    fn store_with_folder() -> Store {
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
            .save_folder("k1/INBOX", "k1", "INBOX", '/')
            .expect("folder");
        store
    }

    fn row(remote_id: &str, thread: &str, subject: &str, timestamp: i64) -> MessageRow {
        MessageRow {
            id: format!("k1/INBOX/{remote_id}"),
            account_id: "k1".into(),
            folder_id: "k1/INBOX".into(),
            server_id: remote_id.into(),
            message_id: Some(format!("{remote_id}@beispiel.example")),
            thread_key: thread.into(),
            subject: subject.into(),
            subject_normalized: subject.to_lowercase(),
            from_name: None,
            from_address: format!("{remote_id}@absender.example"),
            sent_at: timestamp,
            received_at: None,
            auto_submitted: None,
            size: 100,
            flags: String::new(),
            seen: false,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }
    }

    #[test]
    fn messages_become_threads() {
        let mut store = store_with_folder();
        store
            .write_messages(&[
                row("1", "t1", "Angebot", 1_000),
                row("2", "t1", "Re: Angebot", 2_000),
                row("3", "t2", "Rechnung", 1_500),
            ])
            .expect("write");

        let threads = store.threads("k1/INBOX", None, 10).expect("read");

        assert_eq!(threads.len(), 2, "three messages become two threads");
        // Newest first.
        assert_eq!(threads[0].thread_key, "t1");
        assert_eq!(threads[0].count, 2);
        assert_eq!(threads[0].last_message_at, 2_000);
        // The subject comes from the NEWEST message.
        assert_eq!(threads[0].subject, "Re: Angebot");
        // Both senders appear.
        assert_eq!(threads[0].participants.len(), 2);
    }

    #[test]
    fn without_body_lists_newest_first_and_leaves_out_fetched() {
        let mut store = store_with_folder();
        store
            .write_messages(&[
                row("1", "t1", "Alt", 1_000),
                row("2", "t2", "Mitte", 2_000),
                row("3", "t3", "Neu", 3_000),
            ])
            .expect("write");
        store
            .write_body("k1/INBOX/3", Some("Text"), None, b"roh")
            .expect("body");

        let missing = store.without_body("k1/INBOX", 10).expect("read");
        let remote_ids: Vec<&str> = missing.iter().map(|(_, k)| k.as_str()).collect();
        assert_eq!(
            remote_ids,
            ["2", "1"],
            "fetched ones are missing, newest first"
        );

        let one = store.without_body("k1/INBOX", 1).expect("read");
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn unread_counts_messages_not_threads() {
        let mut store = store_with_folder();
        let mut seen = row("1", "t1", "Angebot", 1_000);
        seen.seen = true;
        let mut second = row("2", "t1", "Re: Angebot", 2_000);
        second.seen = false;
        let mut third = row("3", "t2", "Rechnung", 3_000);
        third.seen = false;
        store.write_messages(&[seen, second, third]).expect("write");

        let per_folder = store.unread_per_folder("k1").expect("count");
        assert_eq!(per_folder.get("k1/INBOX"), Some(&2));

        store.save_seen("k1/INBOX/3", true).expect("save");
        let per_folder = store.unread_per_folder("k1").expect("count");
        assert_eq!(
            per_folder.get("k1/INBOX"),
            Some(&1),
            "marking counts immediately"
        );
    }

    #[test]
    fn unread_flagged_and_attachment_carry_over_to_the_thread() {
        let mut store = store_with_folder();
        let mut seen = row("1", "t1", "Angebot", 1_000);
        seen.seen = true;
        let mut second = row("2", "t1", "Re: Angebot", 2_000);
        second.seen = true;
        second.flagged = true;
        second.has_attachment = true;

        store.write_messages(&[seen, second]).expect("write");
        let threads = store.threads("k1/INBOX", None, 10).expect("read");
        assert!(!threads[0].unread, "all seen, still reported unread");
        assert!(threads[0].flagged);
        assert!(threads[0].has_attachment);

        // One unread message makes the whole thread unread; that is also how
        // one looks for it in the list.
        let mut third = row("3", "t1", "Re: Angebot", 3_000);
        third.seen = false;
        store.write_messages(&[third]).expect("write");
        let threads = store.threads("k1/INBOX", None, 10).expect("read");
        assert!(threads[0].unread);
    }

    #[test]
    fn writing_twice_creates_no_duplicates_and_updates_flags() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("first");

        let mut again = row("1", "t1", "Angebot", 1_000);
        again.seen = true;
        store.write_messages(&[again]).expect("again");

        let threads = store.threads("k1/INBOX", None, 10).expect("read");
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].count, 1, "the message is in the table twice");
        assert!(!threads[0].unread, "the flag was not updated");
    }

    #[test]
    fn same_uid_with_different_content_is_overwritten() {
        // The case that corrupted real data on 12.11.2026: after the mailbox
        // was rebuilt on the server, UID 3 points at a DIFFERENT message.
        // Whoever only updates the flags on conflict keeps the old subject
        // under the new id, and the real message is missing without an error
        // showing up anywhere.
        let mut store = store_with_folder();
        store
            .write_messages(&[row("3", "t-alt", "Rechnung", 1_000)])
            .expect("first");

        let mut fresh = row("3", "t-neu", "Notiz an mich", 2_000);
        fresh.message_id = Some("vierte@beispiel.example".into());
        store.write_messages(&[fresh]).expect("again");

        let threads = store.threads("k1/INBOX", None, 10).expect("read");
        assert_eq!(threads.len(), 1, "there must be only one message");
        assert_eq!(
            threads[0].subject, "Notiz an mich",
            "the old subject stayed"
        );
        assert_eq!(
            store
                .thread_by_message_id("vierte@beispiel.example")
                .expect("search"),
            Some("t-neu".to_owned()),
            "the id was not updated"
        );
    }

    #[test]
    fn a_changed_uidvalidity_empties_the_folder() {
        let mut store = store_with_folder();
        store
            .write_messages(&[
                row("1", "t1", "Angebot", 1_000),
                row("2", "t2", "Rechnung", 2_000),
            ])
            .expect("write");
        store.save_uidvalidity("k1/INBOX", 111).expect("save");
        assert_eq!(store.uidvalidity("k1/INBOX").expect("read"), Some(111));

        let deleted = store.reset_folder("k1/INBOX", 222).expect("reset");

        assert_eq!(deleted, 2);
        assert!(
            store
                .threads("k1/INBOX", None, 10)
                .expect("read")
                .is_empty()
        );
        assert_eq!(store.uidvalidity("k1/INBOX").expect("read"), Some(222));
    }

    #[test]
    fn paging_by_timestamp_skips_nothing() {
        let mut store = store_with_folder();
        let rows: Vec<_> = (1..=5)
            .map(|number| {
                row(
                    &number.to_string(),
                    &format!("t{number}"),
                    "Betreff",
                    number as i64 * 1_000,
                )
            })
            .collect();
        store.write_messages(&rows).expect("write");

        let first_page = store.threads("k1/INBOX", None, 2).expect("page 1");
        assert_eq!(first_page.len(), 2);
        let cursor = first_page.last().expect("last").last_message_at;

        let second = store.threads("k1/INBOX", Some(cursor), 2).expect("page 2");
        assert_eq!(second.len(), 2);

        let first_page_keys: Vec<&str> = first_page.iter().map(|z| z.thread_key.as_str()).collect();
        for row in &second {
            assert!(
                !first_page_keys.contains(&row.thread_key.as_str()),
                "{} is on both pages",
                row.thread_key
            );
        }
    }

    #[test]
    fn merging_makes_one_thread_of_two() {
        let mut store = store_with_folder();
        store
            .write_messages(&[
                row("1", "t1", "Angebot", 1_000),
                row("2", "t2", "Rechnung", 2_000),
            ])
            .expect("write");
        assert_eq!(store.threads("k1/INBOX", None, 10).expect("read").len(), 2);

        let affected = store
            .merge_threads(&["t2".to_owned()], "t1")
            .expect("merge");
        assert_eq!(affected, 1);

        let threads = store.threads("k1/INBOX", None, 10).expect("read");
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].count, 2);
    }

    #[test]
    fn the_subject_fallback_does_not_reach_into_the_distant_past() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("write");

        // Inside the window: found.
        assert_eq!(
            store
                .thread_by_subject("angebot", 500, 2_000)
                .expect("search"),
            Some("t1".to_owned())
        );
        // Outside: not found. Without this limit a reply from today hangs on
        // the matter of the same name from two years ago.
        assert_eq!(
            store
                .thread_by_subject("angebot", 2_000, 9_000)
                .expect("search"),
            None
        );
    }

    #[test]
    fn message_id_finds_its_thread() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("write");

        assert_eq!(
            store
                .thread_by_message_id("1@beispiel.example")
                .expect("search"),
            Some("t1".to_owned())
        );
        assert_eq!(
            store.thread_by_message_id("gibtesnicht").expect("search"),
            None
        );
    }
}

/// A message with everything the display needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDetail {
    pub id: String,
    pub server_id: String,
    pub message_id: Option<String>,
    pub subject: String,
    pub from_address: String,
    pub sent_at: i64,
    pub seen: bool,
    pub body_fetched: bool,
    pub text: Option<String>,
    pub html: Option<String>,
}

impl Store {
    /// All messages of a thread, oldest first; that is how one reads a
    /// history.
    pub fn messages_in_thread(
        &self,
        folder_id: &str,
        thread_key: &str,
    ) -> Result<Vec<MessageDetail>> {
        let mut query = self.connection().prepare(
            "SELECT n.id, n.server_id, n.subject, n.from_address, n.sent_at,
                    n.seen, n.body_fetched, k.text, k.html, n.message_id
             FROM messages n
             LEFT JOIN bodies k ON k.local_id = n.id
             WHERE n.folder_id = ?1 AND n.thread_key = ?2
             ORDER BY n.sent_at ASC",
        )?;

        let rows = query
            .query_map(params![folder_id, thread_key], |row| {
                Ok(MessageDetail {
                    id: row.get(0)?,
                    server_id: row.get(1)?,
                    message_id: row.get(9)?,
                    subject: row.get(2)?,
                    from_address: row.get(3)?,
                    sent_at: row.get(4)?,
                    seen: row.get::<_, i32>(5)? == 1,
                    body_fetched: row.get::<_, i32>(6)? == 1,
                    text: row.get(7)?,
                    html: row.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(rows)
    }

    /// Stores the body and notes on the header row that it is there.
    ///
    /// The raw message goes into storage too: it is the only source from
    /// which something can be gained later that nobody needs today: a
    /// signature check, a missing attachment, a header field. It cannot be
    /// fetched a second time once the message was deleted on the server.
    pub fn write_body(
        &mut self,
        local_id: &str,
        text: Option<&str>,
        html: Option<&str>,
        raw: &[u8],
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "INSERT INTO bodies (local_id, text, html, raw)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (local_id) DO UPDATE SET
                text = excluded.text, html = excluded.html, raw = excluded.raw",
            params![local_id, text, html, raw],
        )?;
        tx.execute(
            "UPDATE messages SET body_fetched = 1 WHERE id = ?1",
            [local_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The stored raw message of a message, together with its account.
    ///
    /// `None` if the message does not exist; `Some((account, None))` if it is
    /// there but its body has not been fetched yet. The two cases mean
    /// different things to the caller: "does not exist" versus "open it
    /// first".
    pub fn raw_message(&self, local_id: &str) -> Result<Option<(String, Option<Vec<u8>>)>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT n.account_id, k.raw
                 FROM messages n
                 LEFT JOIN bodies k ON k.local_id = n.id
                 WHERE n.id = ?1",
                [local_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Stores the attachments of a message. Replaces what was there before: a
    /// message does not change, but parsing it again must not leave duplicate
    /// rows.
    ///
    /// `has_attachment` is the finding from the whole mail and replaces what the
    /// server said about its structure (`schema/015_anhang.sql`).
    pub fn write_attachments(
        &mut self,
        local_id: &str,
        attachments: &[AttachmentRow],
        has_attachment: bool,
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute("DELETE FROM attachments WHERE local_id = ?1", [local_id])?;
        tx.execute(
            "UPDATE messages SET has_attachment = ?2, attachment_checked = 1 WHERE id = ?1",
            params![local_id, has_attachment],
        )?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO attachments
                    (id, local_id, filename, media_type, size, content_id, inline)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for attachment in attachments {
                statement.execute(params![
                    attachment.id,
                    local_id,
                    attachment.filename,
                    attachment.media_type,
                    attachment.size,
                    attachment.content_id,
                    attachment.inline as i32,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn attachments(&self, local_id: &str) -> Result<Vec<AttachmentRow>> {
        let mut query = self.connection().prepare(
            "SELECT id, filename, media_type, size, content_id, inline
             FROM attachments WHERE local_id = ?1 ORDER BY filename",
        )?;
        let rows = query
            .query_map([local_id], |row| {
                Ok(AttachmentRow {
                    id: row.get(0)?,
                    filename: row.get(1)?,
                    media_type: row.get(2)?,
                    size: row.get(3)?,
                    content_id: row.get(4)?,
                    inline: row.get::<_, i32>(5)? == 1,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The stored UIDVALIDITY of a folder.
    pub fn uidvalidity(&self, folder_id: &str) -> Result<Option<u32>> {
        let value = self
            .connection()
            .query_row(
                "SELECT uidvalidity FROM folders WHERE id = ?1",
                [folder_id],
                |row| row.get::<_, Option<u32>>(0),
            )
            .optional()?
            .flatten();
        Ok(value)
    }

    /// Throws away everything stored for a folder and remembers the new
    /// UIDVALIDITY.
    ///
    /// That is the only correct answer to a changed UIDVALIDITY: every stored
    /// UID then points at a DIFFERENT message, or at none at all. Whoever keeps
    /// writing instead keeps old subjects under new ids, and the list shows
    /// messages that never existed like that. Causes are server moves,
    /// restores from a backup and, with some providers, a change of plan.
    pub fn reset_folder(&self, folder_id: &str, uidvalidity: u32) -> Result<usize> {
        let deleted = self
            .connection()
            .execute("DELETE FROM messages WHERE folder_id = ?1", [folder_id])?;
        self.connection().execute(
            // The sync state belongs to the old UIDVALIDITY and goes too: a
            // UIDNEXT from the old folder would make the new sync skip
            // messages.
            "UPDATE folders SET uidvalidity = ?2, highestmodseq = NULL, uidnext = NULL,
                    server_count = NULL, state = NULL, complete = NULL,
                    unread_at_server = 0
             WHERE id = ?1",
            params![folder_id, uidvalidity],
        )?;
        Ok(deleted)
    }

    /// Lets the next sync read the folder completely. The messages stay.
    pub fn forget_sync_state(&self, folder_id: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET highestmodseq = NULL, uidnext = NULL, server_count = NULL,
                    state = NULL, complete = NULL
             WHERE id = ?1",
            [folder_id],
        )?;
        Ok(())
    }

    /// The saved sync state of a folder; `None` if the folder does not exist
    /// locally yet.
    pub fn folder_sync_state(&self, folder_id: &str) -> Result<Option<FolderSyncState>> {
        let version = self
            .connection()
            .query_row(
                "SELECT uidvalidity, uidnext, server_count, highestmodseq, state
                 FROM folders WHERE id = ?1",
                [folder_id],
                |row| {
                    Ok(FolderSyncState {
                        uidvalidity: row.get(0)?,
                        uidnext: row.get(1)?,
                        count: row.get(2)?,
                        highestmodseq: row.get::<_, Option<i64>>(3)?.map(|value| value as u64),
                        state: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(version)
    }

    /// When the sync state was last saved (Unix milliseconds).
    pub fn synced_at(&self, folder_id: &str) -> Result<Option<i64>> {
        let at = self
            .connection()
            .query_row(
                "SELECT synced_at FROM folders WHERE id = ?1",
                [folder_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(at.flatten())
    }

    /// Remembers the state after a successful sync.
    ///
    /// UIDVALIDITY stays out of this: only sync decides about it, with
    /// `save_uidvalidity` and `reset_folder`, so that there is only one place
    /// that can declare a folder "new".
    pub fn save_folder_sync_state(
        &self,
        folder_id: &str,
        state: &FolderSyncState,
        now_ms: i64,
    ) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET uidnext = ?2, server_count = ?3, highestmodseq = ?4,
                    state = ?5, synced_at = ?6
             WHERE id = ?1",
            params![
                folder_id,
                state.uidnext,
                state.count,
                state.highestmodseq.map(|value| value as i64),
                state.state,
                now_ms,
            ],
        )?;
        Ok(())
    }

    /// The folders of an account that have been synced at least once; only
    /// those can be checked cheaply in the background. A folder nobody has
    /// ever opened is not filled up by the background unasked.
    pub fn synced_folders(&self, account_id: &str) -> Result<Vec<String>> {
        let mut statement = self.connection().prepare(
            "SELECT id FROM folders WHERE account_id = ?1 AND synced_at IS NOT NULL ORDER BY id",
        )?;
        let folder = statement
            .query_map([account_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(folder)
    }

    /// The server ids of all messages that lie locally in a folder.
    pub fn server_ids(&self, folder_id: &str) -> Result<Vec<String>> {
        let mut statement = self
            .connection()
            .prepare("SELECT server_id FROM messages WHERE folder_id = ?1")?;
        let remote_ids = statement
            .query_map([folder_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(remote_ids)
    }

    /// The Message-ID of a message as it is stored (without angle brackets).
    /// `None` if the message carries none or does not exist.
    pub fn message_id_of(&self, local_id: &str) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT message_id FROM messages WHERE id = ?1",
                [local_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(hits.flatten())
    }

    /// The date under which a message is shown in the list: its `Date:`, or
    /// without one the server's arrival date. `None` if the message does not
    /// exist or has none.
    pub fn sent_at(&self, local_id: &str) -> Result<Option<i64>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT sent_at FROM messages WHERE id = ?1",
                [local_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(hits.filter(|at| *at > 0))
    }

    /// Whether the same message (same Message-ID) in the same account already
    /// lies in a DIFFERENT folder, for instance because another device moved it
    /// from the archive back to the inbox. Without Message-ID: no.
    pub fn message_id_elsewhere(&self, local_id: &str) -> Result<bool> {
        let found = self.connection().query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM messages AS this
                 JOIN messages AS other
                   ON other.account_id = this.account_id
                  AND other.message_id = this.message_id
                  AND other.folder_id <> this.folder_id
                 WHERE this.id = ?1 AND this.message_id IS NOT NULL AND this.message_id <> ''
             )",
            [local_id],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(found)
    }

    /// Removes messages the server no longer has in this folder.
    /// Ids that do not occur locally at all are silently skipped.
    /// Bodies and attachments go along via the foreign keys.
    pub fn remove_messages(&mut self, folder_id: &str, server_ids: &[String]) -> Result<usize> {
        let tx = self.connection.transaction()?;
        let mut removed = 0;
        {
            let mut statement =
                tx.prepare("DELETE FROM messages WHERE folder_id = ?1 AND server_id = ?2")?;
            for remote_id in server_ids {
                removed += statement.execute(params![folder_id, remote_id])?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Writes the flag state of known messages, and only that. Subject,
    /// thread and body stay as they are.
    pub fn update_flags(&mut self, folder_id: &str, flag_states: &[FlagState]) -> Result<usize> {
        let tx = self.connection.transaction()?;
        let mut changed = 0;
        {
            // Only write what differs: a row that does not change must not
            // count as changed either.
            let mut statement = tx.prepare(
                "UPDATE messages SET flags = ?3, seen = ?4, flagged = ?5
                 WHERE folder_id = ?1 AND server_id = ?2
                   AND (flags IS NOT ?3 OR seen IS NOT ?4 OR flagged IS NOT ?5)",
            )?;
            for state in flag_states {
                changed += statement.execute(params![
                    folder_id,
                    state.server_id,
                    state.flags,
                    state.seen as i32,
                    state.flagged as i32,
                ])?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn save_uidvalidity(&self, folder_id: &str, uidvalidity: u32) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET uidvalidity = ?2 WHERE id = ?1",
            params![folder_id, uidvalidity],
        )?;
        Ok(())
    }

    /// Sets the seen flag locally. The server learns of it via the queue; the
    /// UI must not wait for that.
    pub fn save_seen(&self, local_id: &str, seen: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE messages SET seen = ?2 WHERE id = ?1",
            params![local_id, seen as i32],
        )?;
        Ok(())
    }

    /// Removes a message from the local data.
    ///
    /// When moving: in the target folder it gets a new server id, and a made-up
    /// one would be a message that does not exist at the next sync. Body and
    /// attachments go along via the foreign keys.
    pub fn forget_message(&self, local_id: &str) -> Result<()> {
        self.connection()
            .execute("DELETE FROM messages WHERE id = ?1", [local_id])?;
        self.forgotten.borrow_mut().push(local_id.to_owned());
        Ok(())
    }

    /// Whether this message is in the local data.
    pub fn is_here(&self, local_id: &str) -> Result<bool> {
        Ok(self.connection().query_row(
            "SELECT EXISTS (SELECT 1 FROM messages WHERE id = ?1)",
            [local_id],
            |row| row.get(0),
        )?)
    }

    /// How many messages have been forgotten since the store was opened: a
    /// mark for [`Store::forgotten_since`].
    pub fn forgotten_count(&self) -> usize {
        self.forgotten.borrow().len()
    }

    /// The local ids forgotten since the mark, so that an answer the server
    /// gave before does not bring them back.
    pub fn forgotten_since(&self, mark: usize) -> Vec<String> {
        self.forgotten.borrow().get(mark..).unwrap_or(&[]).to_vec()
    }

    /// Sets or clears one word in `flags`; the others stay as they are.
    pub fn save_flag(&self, local_id: &str, flag: &str, set: bool) -> Result<()> {
        let Some(stored) = self
            .connection()
            .query_row(
                "SELECT flags FROM messages WHERE id = ?1",
                [local_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        else {
            return Ok(());
        };
        let mut words: Vec<&str> = stored
            .split(',')
            .filter(|word| !word.is_empty() && *word != flag)
            .collect();
        if set {
            words.push(flag);
        }
        self.connection().execute(
            "UPDATE messages SET flags = ?2 WHERE id = ?1",
            params![local_id, words.join(",")],
        )?;
        Ok(())
    }

    /// Where the message lies that a reply or a forward refers to: under its
    /// local id, or — if that one is no longer here — every message of the
    /// account with this Message-Id.
    pub fn locate_reference(
        &self,
        account_id: &str,
        local_id: Option<&str>,
        message_id: Option<&str>,
    ) -> Result<Vec<MessagePlace>> {
        let places = |condition: &str, value: &str| -> Result<Vec<MessagePlace>> {
            let rows = self
                .connection()
                .prepare(&format!(
                    "SELECT id, folder_id, thread_key FROM messages
                     WHERE +account_id = ?1 AND {condition} = ?2",
                ))?
                .query_map([account_id, value], |row| {
                    Ok(MessagePlace {
                        local_id: row.get(0)?,
                        folder_id: row.get(1)?,
                        thread_key: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(rows)
        };
        if let Some(local_id) = local_id {
            let here = places("id", local_id)?;
            if !here.is_empty() {
                return Ok(here);
            }
        }
        match message_id {
            Some(message_id) if !message_id.is_empty() => places("message_id", message_id),
            _ => Ok(Vec::new()),
        }
    }

    /// The messages of a thread in the folder and in `sent`, as far as
    /// "answered" needs them.
    pub fn thread_messages(
        &self,
        folder_id: &str,
        sent: Option<&str>,
        thread_key: &str,
    ) -> Result<Vec<ThreadMessage>> {
        // `+`: via the thread it is a handful of rows (as in `list.rs`).
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT folder_id, from_address, subject, flags, sent_at FROM messages
                 WHERE thread_key = ?1 AND (+folder_id = ?2 OR +folder_id = ?3)",
            )?
            .query_map(params![thread_key, folder_id, sent], |row| {
                Ok(ThreadMessage {
                    folder_id: row.get(0)?,
                    from_address: row.get(1)?,
                    subject: row.get(2)?,
                    flags: row.get(3)?,
                    sent_at: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn save_flagged(&self, local_id: &str, flagged: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE messages SET flagged = ?2 WHERE id = ?1",
            params![local_id, flagged as i32],
        )?;
        Ok(())
    }
}

/// Where a message lies locally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePlace {
    pub local_id: String,
    pub folder_id: String,
    pub thread_key: String,
}

/// A message of a thread without body, for `Store::thread_messages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMessage {
    pub folder_id: String,
    pub from_address: String,
    pub subject: String,
    /// The text list, as in `messages.flags`.
    pub flags: String,
    pub sent_at: i64,
}

/// The sync state of a folder, as it is in `folders`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderSyncState {
    pub uidvalidity: Option<u32>,
    pub uidnext: Option<u32>,
    pub count: Option<u32>,
    pub highestmodseq: Option<u64>,
    pub state: Option<String>,
}

/// The current flag state of a known message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagState {
    pub server_id: String,
    /// All flags as a text list, as in `messages.flags`.
    pub flags: String,
    pub seen: bool,
    pub flagged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentRow {
    pub id: String,
    pub filename: String,
    pub media_type: String,
    pub size: u32,
    pub content_id: Option<String>,
    pub inline: bool,
}
