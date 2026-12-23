//! The thread list of a folder: filter, sort, page (#11664).
//!
//! The filter applies to the **thread**, not the message: "Unread" shows every
//! thread with at least one unread message, with its full count. And the filter
//! runs before the `LIMIT`, otherwise a half page would come out, or an empty
//! one, although there is more further back.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store, ThreadRow};

/// Which threads the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListFilter {
    #[default]
    All,
    Unread,
    Flagged,
    HasAttachment,
}

/// By the time of the newest message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeOrder {
    #[default]
    NewestFirst,
    OldestFirst,
}

/// The last row of the previous page. The thread is part of it: with two in the
/// same second at the page boundary, the second would otherwise never come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListCursor {
    pub last_message_at: i64,
    pub thread_key: String,
}

/// What sorting by sender needs, per message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderInfo {
    pub thread_key: String,
    pub from_name: Option<String>,
    pub from_address: String,
    /// To and Cc as JSON (see `schema/011_empfaenger.sql`).
    pub recipients: Option<String>,
}

impl Store {
    /// One page of the thread list, by time.
    ///
    /// No OFFSET: mail can arrive between two pages, and then OFFSET skips
    /// exactly as many rows as were added.
    ///
    /// `keep` is a thread that is included even when it no longer matches the
    /// filter: the open one. It is marked seen when opened and would otherwise
    /// vanish from "Unread" while it is being read.
    pub fn thread_page(
        &self,
        folder_id: &str,
        filter: ListFilter,
        order: TimeOrder,
        after: Option<&ListCursor>,
        keep: Option<&str>,
        count: u32,
    ) -> Result<Vec<ThreadRow>> {
        let mut rows = self.groups(folder_id, filter, order, after, keep, i64::from(count))?;
        self.fill_in_subjects(folder_id, &mut rows)?;
        Ok(rows)
    }

    /// How many messages the thread has in the reading view: those of the
    /// folder and one's own replies from `sent` (#11760). The same message in
    /// both (a copy to oneself) counts once, as in `Kern::gespraech`. Without
    /// this the list would say "3", and opened it would be six.
    pub fn thread_message_count(
        &self,
        folder_id: &str,
        sent: Option<&str>,
        thread_key: &str,
    ) -> Result<u32> {
        let mut query = self.connection().prepare_cached(
            "SELECT count(DISTINCT coalesce(message_id, id))
             FROM messages
             WHERE thread_key = ?1 AND (folder_id = ?2 OR folder_id = ?3)",
        )?;
        let count = query.query_row(params![thread_key, folder_id, sent], |row| row.get(0))?;
        Ok(count)
    }

    /// All threads of a folder, newest first, still without subject. For an
    /// order SQL does not know: only the page shown in the end needs the
    /// subject (`fill_in_subjects`).
    pub fn threads_without_subject(
        &self,
        folder_id: &str,
        filter: ListFilter,
        keep: Option<&str>,
    ) -> Result<Vec<ThreadRow>> {
        // -1: no limit.
        self.groups(folder_id, filter, TimeOrder::NewestFirst, None, keep, -1)
    }

    fn groups(
        &self,
        folder_id: &str,
        filter: ListFilter,
        order: TimeOrder,
        after: Option<&ListCursor>,
        keep: Option<&str>,
        limit: i64,
    ) -> Result<Vec<ThreadRow>> {
        let filter_sql = match filter {
            ListFilter::All => "1",
            ListFilter::Unread => "unread = 1",
            ListFilter::Flagged => "any_flagged = 1",
            ListFilter::HasAttachment => "any_attachment = 1",
        };
        let (comparison, direction) = match order {
            TimeOrder::NewestFirst => ("<", "DESC"),
            TimeOrder::OldestFirst => (">", "ASC"),
        };
        let mut query = self.connection().prepare_cached(&format!(
            // `last_at` is the later of the newest mail and the return from
            // snooze: a move keeps the mail's date, and a woken matter should be
            // at the top, not where it was three weeks ago. The page cursor
            // uses the same value.
            "SELECT n.thread_key,
                    max(max(n.sent_at), coalesce(max(s.woken_at), 0)) AS last_at,
                    count(*)                                           AS message_count,
                    max(CASE WHEN n.seen = 0 THEN 1 ELSE 0 END)        AS unread,
                    max(n.flagged)                                     AS any_flagged,
                    max(n.has_attachment)                              AS any_attachment,
                    group_concat(DISTINCT n.from_address)              AS participants,
                    max(CASE WHEN s.woken_at IS NULL THEN s.until END) AS snoozed_until
             FROM messages n
             LEFT JOIN snoozed s
                    ON s.account_id = n.account_id AND s.message_id = n.message_id
             WHERE n.folder_id = ?1
             GROUP BY n.thread_key
             HAVING ({filter_sql} OR n.thread_key = ?2)
                AND (?3 IS NULL OR (last_at, n.thread_key) {comparison} (?3, ?4))
             ORDER BY last_at {direction}, n.thread_key {direction}
             LIMIT ?5",
        ))?;
        let rows = query
            .query_map(
                params![
                    folder_id,
                    keep,
                    after.map(|cursor| cursor.last_message_at),
                    after.map(|cursor| cursor.thread_key.as_str()),
                    limit,
                ],
                |row| {
                    Ok(ThreadRow {
                        thread_key: row.get(0)?,
                        subject: String::new(),
                        last_message_at: row.get(1)?,
                        count: row.get(2)?,
                        unread: row.get::<_, i32>(3)? == 1,
                        flagged: row.get::<_, i32>(4)? == 1,
                        has_attachment: row.get::<_, i32>(5)? == 1,
                        participants: row
                            .get::<_, Option<String>>(6)?
                            .unwrap_or_default()
                            .split(',')
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        snoozed_until: row.get(7)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The subject comes from the NEWEST message of the thread, not the
    /// oldest: when a matter is renamed ("Re: Angebot" → "Auftrag 1147"), the
    /// list should show the new name.
    pub fn fill_in_subjects(&self, folder_id: &str, rows: &mut [ThreadRow]) -> Result<()> {
        // `+`: via the thread it is a handful of rows. Otherwise SQLite takes
        // the folder by time and walks it from the newest mail; with "Oldest
        // first" almost entirely, per row (20 000 mails: 163 ms instead of the
        // time of the list itself).
        let mut query = self.connection().prepare_cached(
            "SELECT subject FROM messages
             WHERE +folder_id = ?1 AND thread_key = ?2
             ORDER BY sent_at DESC LIMIT 1",
        )?;
        for row in rows {
            row.subject = query
                .query_row(params![folder_id, row.thread_key], |row| row.get(0))
                .optional()?
                .unwrap_or_default();
        }
        Ok(())
    }

    /// Sender and recipients of all messages of a folder, newest first. In one
    /// go instead of per thread: sorting by sender needs every one.
    pub fn sender_infos(&self, folder_id: &str) -> Result<Vec<SenderInfo>> {
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT thread_key, from_name, from_address, recipients
                 FROM messages WHERE folder_id = ?1 ORDER BY sent_at DESC",
            )?
            .query_map([folder_id], |row| {
                Ok(SenderInfo {
                    thread_key: row.get(0)?,
                    from_name: row.get(1)?,
                    from_address: row.get(2)?,
                    recipients: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Whether the server may hold older mail that is not stored here: the
    /// first sync only fetches the newest ones. Once a sync or the backfill
    /// has reached the end, it is settled (`complete`). Otherwise IMAP gives
    /// the count at the server. JMAP gives none, and a database from before
    /// version 14 never recorded `complete`: then nobody knows, and the
    /// backfill has to ask, which settles it. The number of mails here says
    /// nothing, archiving one of the first 200 is enough to fall below it.
    /// A folder that was never synced has nothing to continue from.
    pub fn may_have_older(&self, folder_id: &str) -> Result<bool> {
        let (complete, server, synced, here): (Option<bool>, Option<u32>, bool, u32) =
            self.connection().query_row(
                "SELECT (SELECT complete FROM folders WHERE id = ?1),
                        (SELECT server_count FROM folders WHERE id = ?1),
                        EXISTS (SELECT 1 FROM folders
                                WHERE id = ?1 AND synced_at IS NOT NULL),
                        (SELECT count(*) FROM messages WHERE folder_id = ?1)",
                [folder_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
        Ok(match (complete, server) {
            (Some(true), _) => false,
            (_, Some(server)) => server > here,
            (Some(false), None) => true,
            (None, None) => synced,
        })
    }

    /// The saved sort order of a folder (`schema/013_sortierung.sql`).
    pub fn sort_order(&self, folder_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT sort_order FROM folders WHERE id = ?1",
                [folder_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Saves it. The folder must exist (`save_folder`).
    pub fn save_sort_order(&self, folder_id: &str, sort_order: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE folders SET sort_order = ?2 WHERE id = ?1",
            params![folder_id, sort_order],
        )?;
        Ok(())
    }
}
