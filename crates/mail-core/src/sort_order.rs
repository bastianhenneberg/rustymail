//! Filtering and sorting the mail list (#11664) — here and not in the UIs,
//! so that desktop, Android and iOS show the same thing.
//!
//! - **Filters** apply to the thread and are not saved: whoever opens the
//!   inbox tomorrow should see everything.
//! - The core saves the **sort order** per folder.
//! - Both take effect before paging: "Älteste zuerst" starts with the oldest
//!   thread in the contents, not with the oldest one of the first page.
//!
//! What is shown is what lies on the device, and at first that is only the
//! newest mails of a folder. Whether older ones may be missing is told by
//! `ThreadPage::older_at_server`; `Core::backfill_older` fetches them
//! (#11666).
//!
//! Another filter needs a case in both `ListFilter`s and its condition in
//! `mail_store` (`list.rs`, `groups`) — nothing else. How "Mit Anhang" knows
//! what has one: `attachment_check`.

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use mail_store::{ListCursor, SenderInfo, ThreadRow, TimeOrder};

use crate::core::{Core, FIRST_WINDOW, parse, store_error};
use crate::correspondents;
use crate::error::{CoreError, Result};
use crate::info::{ThreadPage, ThreadSummary};

/// Which threads the list shows. A thread counts as unread or flagged as soon
/// as one of its messages is, and it has an attachment as soon as one has
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ListFilter {
    #[default]
    All,
    Unread,
    Flagged,
    WithAttachment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SortOrder {
    #[default]
    NewestFirst,
    OldestFirst,
    /// By the name shown in the row — in "Gesendet" that is the recipient.
    /// With equal names, the newest thread first.
    Sender,
}

impl SortOrder {
    /// This is how it is stored in `folders.sort_order`. Never rename.
    fn key(self) -> &'static str {
        match self {
            Self::NewestFirst => "neueste",
            Self::OldestFirst => "aelteste",
            Self::Sender => "absender",
        }
    }

    /// Anything unknown (from a newer version) counts as never chosen.
    fn from_key(key: &str) -> Self {
        [Self::OldestFirst, Self::Sender]
            .into_iter()
            .find(|kind| kind.key() == key)
            .unwrap_or_default()
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// One page of the mail list, filtered and in the folder's saved sort
    /// order — **from the database only**, like `threads`.
    ///
    /// `marker` is `None` for the first page and otherwise the `next_cursor`
    /// of the previous one. It is valid only for the same filter and the same
    /// sort order: after a change, start from the beginning.
    ///
    /// `keep` is the thread currently open. It stays in the list even when
    /// it no longer matches the filter — opened means seen, and otherwise it
    /// would vanish from "Ungelesen" while being read.
    pub async fn thread_list(
        &self,
        folder_id: String,
        filter: ListFilter,
        marker: Option<String>,
        count: u32,
        keep: Option<String>,
    ) -> Result<ThreadPage> {
        let sort_order = self.sort_order(folder_id.clone()).await?;
        self.read_list(
            &folder_id,
            filter,
            sort_order,
            marker.as_deref(),
            count,
            keep.as_deref(),
        )
    }

    /// A folder's saved sort order, otherwise newest first.
    pub async fn sort_order(&self, folder_id: String) -> Result<SortOrder> {
        Ok(self
            .store()?
            .sort_order(&folder_id)
            .map_err(store_error)?
            .as_deref()
            .map(SortOrder::from_key)
            .unwrap_or_default())
    }

    /// Saves this folder's sort order on this device.
    pub async fn set_sort_order(&self, folder_id: String, sort_order: SortOrder) -> Result<()> {
        let (account_id, path) = parse(&folder_id)?;
        let store = self.store()?;
        // Before its first sync a folder is not in the database yet, but a
        // sort order can be chosen all the same.
        store
            .save_folder(&folder_id, &account_id, &path, '/')
            .map_err(store_error)?;
        store
            .save_sort_order(&folder_id, sort_order.key())
            .map_err(store_error)
    }
}

/// The place of a row in the list, as a paging cursor. The name is empty
/// where sorting is by time.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Slot {
    name: String,
    last: i64,
    thread: String,
}

impl Slot {
    fn as_cursor(&self) -> String {
        serde_json::json!([self.name, self.last, self.thread]).to_string()
    }

    fn from_cursor(marker: &str) -> Result<Self> {
        let (name, last, thread) =
            serde_json::from_str(marker).map_err(|_| CoreError::NotFound {
                what: mail_texts::what_page_marker(marker),
            })?;
        Ok(Self { name, last, thread })
    }

    /// By name, without a name last; within that the newest first.
    fn by_sender(&self, other: &Self) -> Ordering {
        let rank = |slot: &Self| {
            (
                slot.name.is_empty(),
                slot.name.clone(),
                Reverse(slot.last),
                slot.thread.clone(),
            )
        };
        rank(self).cmp(&rank(other))
    }
}

impl Core {
    pub(crate) fn read_list(
        &self,
        folder_id: &str,
        filter: ListFilter,
        sort_order: SortOrder,
        marker: Option<&str>,
        count: u32,
        keep: Option<&str>,
    ) -> Result<ThreadPage> {
        let to = marker.map(Slot::from_cursor).transpose()?;
        let count = count.max(1);
        let filtered = match filter {
            ListFilter::All => mail_store::ListFilter::All,
            ListFilter::Unread => mail_store::ListFilter::Unread,
            ListFilter::Flagged => mail_store::ListFilter::Flagged,
            ListFilter::WithAttachment => mail_store::ListFilter::HasAttachment,
        };
        let by_time = |order| -> Result<Vec<(Slot, ThreadRow)>> {
            let marker = to.as_ref().map(|slot| ListCursor {
                last_message_at: slot.last,
                thread_key: slot.thread.clone(),
            });
            Ok(self
                .store()?
                .thread_page(folder_id, filtered, order, marker.as_ref(), keep, count)
                .map_err(store_error)?
                .into_iter()
                .map(|row| (slot(String::new(), &row), row))
                .collect())
        };
        let rows = match sort_order {
            SortOrder::NewestFirst => by_time(TimeOrder::NewestFirst)?,
            SortOrder::OldestFirst => by_time(TimeOrder::OldestFirst)?,
            SortOrder::Sender => self.by_sender(folder_id, filtered, to.as_ref(), count, keep)?,
        };

        // Only set when the page was full — otherwise the UI pages into
        // nothing and shows a "more" button with nothing behind it.
        let next_cursor = (rows.len() >= count as usize)
            .then(|| rows.last().map(|(slot, _)| slot.as_cursor()))
            .flatten();
        let rows = rows
            .into_iter()
            .map(|(_, row)| self.list_row(folder_id, row))
            .collect::<Result<_>>()?;
        let older_at_server = self
            .store()?
            .may_have_older(folder_id, FIRST_WINDOW)
            .map_err(store_error)?;
        Ok(ThreadPage {
            rows,
            next_cursor,
            older_at_server,
        })
    }

    fn list_row(&self, folder_id: &str, row: ThreadRow) -> Result<ThreadSummary> {
        let correspondents = self.correspondents(folder_id, &row.thread_key)?;
        let count = self.count_with_sent(folder_id, &row.thread_key, row.count)?;
        let answered = self.is_answered(folder_id, &row.thread_key)?;
        Ok(ThreadSummary {
            sender_avatar: correspondents.image,
            participants: correspondents.names,
            thread_id: row.thread_key,
            subject: if row.subject.trim().is_empty() {
                mail_texts::no_subject().to_owned()
            } else {
                row.subject
            },
            // Follows with the text body.
            preview: String::new(),
            last_message_at: row.last_message_at,
            count,
            unread: row.unread,
            flagged: row.flagged,
            answered,
            has_attachment: row.has_attachment,
            snoozed_until: row.snoozed_until,
        })
    }

    /// The count the reading view will show: including the own replies from
    /// "Gesendet" that `thread` adds. If "Gesendet" is unknown or is itself
    /// the open folder, it stays at the folder's count.
    pub(crate) fn count_with_sent(
        &self,
        folder_id: &str,
        thread_id: &str,
        in_folder: u32,
    ) -> Result<u32> {
        let (account_id, _) = parse(folder_id)?;
        let Some(sent) = self
            .new_mail_ledger
            .sent(&account_id)
            .filter(|sent| sent != folder_id)
        else {
            return Ok(in_folder);
        };
        self.store()?
            .thread_message_count(folder_id, Some(&sent), thread_id)
            .map_err(store_error)
    }

    /// Ordering by the shown name cannot be done in SQL: it is built from all
    /// senders of the thread (`correspondents::short_names`). So name every
    /// thread of the folder, order them, and finish only the page.
    fn by_sender(
        &self,
        folder_id: &str,
        filter: mail_store::ListFilter,
        to: Option<&Slot>,
        count: u32,
        keep: Option<&str>,
    ) -> Result<Vec<(Slot, ThreadRow)>> {
        let (groups, details) = {
            let store = self.store()?;
            (
                store
                    .threads_without_subject(folder_id, filter, keep)
                    .map_err(store_error)?,
                store.sender_infos(folder_id).map_err(store_error)?,
            )
        };
        let mut per_thread: HashMap<&str, Vec<&SenderInfo>> = HashMap::new();
        for info in &details {
            per_thread.entry(&info.thread_key).or_default().push(info);
        }

        let view = self.folder_owner(folder_id)?;
        let mut rows = Vec::with_capacity(groups.len());
        for row in groups {
            let details = per_thread
                .get(row.thread_key.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            let names = match view.names(details) {
                Some(names) => names,
                // Where an old sent mail went only the thread knows. Asked
                // one by one, since there are few of them.
                None => self.correspondents(folder_id, &row.thread_key)?.names,
            };
            rows.push((slot(sort_form(&names.join(", ")), &row), row));
        }
        rows.sort_by(|(one, _), (other, _)| one.by_sender(other));
        if let Some(to) = to {
            rows.retain(|(slot, _)| slot.by_sender(to).is_gt());
        }
        rows.truncate(count as usize);

        let store = self.store()?;
        for (_, row) in &mut rows {
            store
                .fill_in_subjects(folder_id, std::slice::from_mut(row))
                .map_err(store_error)?;
        }
        Ok(rows)
    }
}

fn slot(name: String, row: &ThreadRow) -> Slot {
    Slot {
        name,
        last: row.last_message_at,
        thread: row.thread_key.clone(),
    }
}

/// A name as the phone book orders it (DIN 5007-1): case does not count,
/// ä goes with a and ß with ss, punctuation and pictographs in front do not
/// count. Without the "An: " from "Gesendet" — otherwise everyone there
/// would be under A.
///
/// Not `mail_store::search_form`: that also turns "ae" into "a", so that the
/// search finds both spellings, and would order "Michael" before "Micha".
fn sort_form(name: &str) -> String {
    let name = name
        .strip_prefix(correspondents::to_prefix())
        .unwrap_or(name);
    let mut form = String::with_capacity(name.len());
    for chars in name
        .trim_start_matches(|z: char| !z.is_alphanumeric())
        .chars()
        .filter(|z| !('\u{0300}'..='\u{036F}').contains(z))
        .flat_map(char::to_lowercase)
    {
        match chars {
            'à'..='å' => form.push('a'),
            'æ' => form.push_str("ae"),
            'ç' | 'ć' | 'č' => form.push('c'),
            'è'..='ë' | 'ę' | 'ě' => form.push('e'),
            'ì'..='ï' | 'ı' => form.push('i'),
            'ł' => form.push('l'),
            'ñ' | 'ń' | 'ň' => form.push('n'),
            'ò'..='ö' | 'ø' | 'ő' => form.push('o'),
            'œ' => form.push_str("oe"),
            'ř' => form.push('r'),
            'ś' | 'ş' | 'š' => form.push('s'),
            'ß' => form.push_str("ss"),
            'ù'..='ü' | 'ů' | 'ű' => form.push('u'),
            'ý' | 'ÿ' => form.push('y'),
            'ź' | 'ż' | 'ž' => form.push('z'),
            other => form.push(other),
        }
    }
    form
}

#[cfg(test)]
#[path = "sort_order_tests.rs"]
mod tests;
