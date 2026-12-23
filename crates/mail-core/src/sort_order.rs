//! Die Mailliste filtern und sortieren (#11664) — hier und nicht in den
//! Oberflächen, damit Desktop, Android und iOS dasselbe zeigen.
//!
//! - **Filter** gelten dem Gespräch und werden nicht gemerkt: Wer morgen den
//!   Posteingang öffnet, soll alles sehen.
//! - **Sortierung** merkt sich der Kern je Ordner.
//! - Beides wirkt vor dem Blättern: „Älteste zuerst" beginnt mit dem ältesten
//!   Gespräch im Bestand, nicht mit dem ältesten der ersten Seite.
//!
//! Gezeigt wird, was auf dem Gerät liegt, und das sind anfangs nur die
//! neuesten Mails eines Ordners. Ob ältere fehlen können, sagt
//! `ThreadSeite::aeltere_beim_server`; `Kern::aeltere_nachholen` holt sie
//! (#11666).
//!
//! Ein weiterer Filter braucht einen Fall in beiden `Listenfilter` und seine
//! Bedingung in `mail_store` (`liste.rs`, `gruppen`) — sonst nichts. Woher
//! „Mit Anhang" weiss, was einen hat: `anhangbefund`.

use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

use mail_store::{ListCursor, SenderInfo, ThreadRow, TimeOrder};

use crate::core::{Core, FIRST_WINDOW, parse, store_error};
use crate::correspondents;
use crate::error::{CoreError, Result};
use crate::info::{ThreadPage, ThreadSummary};

/// Welche Gespräche die Liste zeigt. Ein Gespräch gilt als ungelesen oder
/// markiert, sobald eine seiner Nachrichten es ist, und es hat einen Anhang,
/// sobald eine einen hat.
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
    /// Nach dem Namen, der in der Zeile steht — in „Gesendet" also nach dem
    /// Empfänger. Bei gleichem Namen das neueste Gespräch zuerst.
    Sender,
}

impl SortOrder {
    /// So steht sie in `ordner.sortierung`. Nie umbenennen.
    fn key(self) -> &'static str {
        match self {
            Self::NewestFirst => "neueste",
            Self::OldestFirst => "aelteste",
            Self::Sender => "absender",
        }
    }

    /// Unbekanntes (aus einer neueren Fassung) gilt als nie gewählt.
    fn from_key(key: &str) -> Self {
        [Self::OldestFirst, Self::Sender]
            .into_iter()
            .find(|kind| kind.key() == key)
            .unwrap_or_default()
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Eine Seite der Mailliste, gefiltert und in der gemerkten Sortierung
    /// des Ordners — **nur aus der Datenbank**, wie `threads`.
    ///
    /// `marke` ist `None` für die erste Seite und sonst die `weitere_marke`
    /// der vorigen. Sie gilt nur für denselben Filter und dieselbe
    /// Sortierung: Nach einem Wechsel von vorn beginnen.
    ///
    /// `behalten` ist das gerade offene Gespräch. Es bleibt in der Liste,
    /// auch wenn es dem Filter nicht mehr entspricht — geöffnet heisst
    /// gelesen, und sonst verschwände es aus „Ungelesen" beim Lesen.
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

    /// Die gemerkte Sortierung eines Ordners, sonst neueste zuerst.
    pub async fn sort_order(&self, folder_id: String) -> Result<SortOrder> {
        Ok(self
            .store()?
            .sort_order(&folder_id)
            .map_err(store_error)?
            .as_deref()
            .map(SortOrder::from_key)
            .unwrap_or_default())
    }

    /// Merkt die Sortierung dieses Ordners auf diesem Gerät.
    pub async fn set_sort_order(&self, folder_id: String, sort_order: SortOrder) -> Result<()> {
        let (account_id, path) = parse(&folder_id)?;
        let store = self.store()?;
        // Vor seinem ersten Abgleich steht ein Ordner noch nicht in der
        // Datenbank, gewählt werden kann trotzdem schon.
        store
            .save_folder(&folder_id, &account_id, &path, '/')
            .map_err(store_error)?;
        store
            .save_sort_order(&folder_id, sort_order.key())
            .map_err(store_error)
    }
}

/// Der Platz einer Zeile in der Liste, als Blättermarke. Der Name ist leer,
/// wo nach der Zeit sortiert wird.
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
                what: format!("Blättermarke „{marker}“"),
            })?;
        Ok(Self { name, last, thread })
    }

    /// Nach Name, ohne Namen zuletzt; darin das neueste zuerst.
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

        // Nur setzen, wenn die Seite voll war — sonst blättert die Oberfläche
        // ins Leere und zeigt einen Mehr-Knopf, hinter dem nichts ist.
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
        Ok(ThreadSummary {
            sender_avatar: correspondents.image,
            participants: correspondents.names,
            thread_id: row.thread_key,
            subject: if row.subject.trim().is_empty() {
                "(ohne Betreff)".to_owned()
            } else {
                row.subject
            },
            // Kommt mit dem Textkörper nach.
            preview: String::new(),
            last_message_at: row.last_message_at,
            count,
            unread: row.unread,
            flagged: row.flagged,
            has_attachment: row.has_attachment,
            snoozed_until: row.snoozed_until,
        })
    }

    /// Die Anzahl, die die Leseansicht zeigen wird: samt den eigenen
    /// Antworten aus „Gesendet“, die `gespraech` dazuholt. Ist „Gesendet“
    /// unbekannt oder selbst offen, bleibt es bei der des Ordners.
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

    /// Nach dem gezeigten Namen lässt sich nicht in SQL ordnen: Er entsteht
    /// aus allen Absendern des Gesprächs (`gegenueber::kurznamen`). Also
    /// jedes Gespräch des Ordners benennen, ordnen, und nur die Seite
    /// fertigstellen.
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
                // Wohin eine alte gesendete Mail ging, weiss nur das
                // Gespräch. Einzeln gefragt, denn davon gibt es wenige.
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

/// Ein Name, wie das Telefonbuch ihn ordnet (DIN 5007-1): Groß- und
/// Kleinschreibung zählen nicht, ä steht bei a und ß bei ss, Satzzeichen und
/// Bildchen davor zählen nicht. Ohne das „An: " aus „Gesendet" — sonst
/// stünden dort alle unter A.
///
/// Nicht `mail_store::suchform`: Die macht auch aus „ae" ein „a", damit die
/// Suche beide Schreibweisen findet, und ordnete „Michael" vor „Micha".
fn sort_form(name: &str) -> String {
    let name = name.strip_prefix(correspondents::TO).unwrap_or(name);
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
