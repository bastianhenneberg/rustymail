//! Full-text search over the locally stored mail.
//!
//! Two rules decide everything here:
//!
//! 1. **Index and input go through the same function** ([`search_form`]).
//!    Hardly anyone types umlauts on a phone, and mails contain both
//!    spellings: "Grüße", "Gruesse", "Grusse" must find each other. Whoever
//!    normalizes only one side just moves the problem.
//! 2. **The input never reaches `MATCH` raw.** FTS5 has its own query
//!    language: `"`, `-`, `*`, `NEAR`, `OR`, column filters. A quote in the
//!    search field would otherwise be a syntax error, a `betreff:` a filter
//!    nobody wanted. The input is split into words, and every word goes in as
//!    a string with a prefix star.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// At most this many words from one input. Whoever pastes a whole paragraph
/// into the search field is not searching, and every word is its own index run.
const MAX_TERMS: usize = 8;

/// The search form of a text: lowercased, German transliteration and umlaut
/// folded to the same vowel, accents removed.
///
/// - "ä", "ae" → "a"; "ö", "oe" → "o"; "ü", "ue" → "u"; "ß" → "ss".
///   This way "Grüße", "Gruesse" and "Grusse" find each other: folding to the
///   bare vowel is the only one that matches all three. "ä" → "ae" (the usual
///   direction) would not find "grusse".
/// - Decomposed characters (a + U+0308, from macOS file names and PDFs) lose
///   their mark here and not only in the tokenizer: otherwise "u" + U+0308
///   + "e" would stay a "ue" that the folding no longer sees.
/// - Remaining accents (é, ç, ñ) in precomposed form are then removed by the
///   tokenizer (`remove_diacritics 2`).
///
/// The price: words with a genuine "ae/oe/ue" get folded too ("Michael" →
/// "michal", "Poet" → "pot"). That affects index and input alike and costs at
/// most a surplus hit; a search that does not find "grusse" costs the mail
/// one is looking for.
pub fn search_form(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for ch in text.chars() {
        if ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }
        for lower in ch.to_lowercase() {
            match lower {
                'ä' => folded.push('a'),
                'ö' => folded.push('o'),
                'ü' => folded.push('u'),
                'ß' => folded.push_str("ss"),
                other => folded.push(other),
            }
        }
    }

    let mut result = String::with_capacity(folded.len());
    let mut ch = folded.chars().peekable();
    while let Some(current) = ch.next() {
        result.push(current);
        if matches!(current, 'a' | 'o' | 'u') && ch.peek() == Some(&'e') {
            ch.next();
        }
    }
    result
}

/// The words of an input in search form, in order, without duplicates.
///
/// A word is what the `unicode61` tokenizer also sees as a word: letters and
/// digits. Everything else separates, and so drops out, including every
/// character with a meaning in the FTS5 query language.
pub fn search_terms(input: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in search_form(input).split(|ch: char| !ch.is_alphanumeric()) {
        if term.is_empty() || terms.iter().any(|existing| existing == term) {
            continue;
        }
        terms.push(term.to_owned());
        if terms.len() == MAX_TERMS {
            break;
        }
    }
    terms
}

/// The FTS5 expression for an input: every word as a prefix, all must occur,
/// in any column and order. `None` if no word is left: then there is nothing
/// to search, and an empty query to FTS5 would be an error.
pub fn expression(input: &str) -> Option<String> {
    let terms = search_terms(input);
    if terms.is_empty() {
        return None;
    }
    // In quotes a word is a string and never a keyword (`OR`, `NOT`,
    // `NEAR`). After `search_terms` a `"` can no longer be in it; it is
    // doubled anyway so that this line does not depend on the splitting
    // above.
    Some(
        terms
            .iter()
            .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// A hit: a thread in a folder, with the newest matching message in it. If
/// the same thread is in two folders (Inbox and Sent), those are two hits: a
/// thread is always opened in one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    pub folder_id: String,
    pub folder_path: String,
    pub thread_key: String,
    /// The newest message of the thread that the search matches.
    pub local_id: String,
    /// Subject of this message, not the newest one of the thread: it should
    /// show WHY the thread was found.
    pub subject: String,
    /// Its text as stored; `None` without a fetched body.
    pub text: Option<String>,
    /// Its HTML, if there is no text part.
    pub html: Option<String>,
    pub participants: Vec<String>,
    pub last_message_at: i64,
    pub count: u32,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachment: bool,
}

impl Store {
    /// Fills in the headers of at most `count` messages without a search row,
    /// newest first, and says how many there were.
    ///
    /// For data from before version 5, which had no search rows, and for
    /// everything that got in past `write_messages`. In batches, each one
    /// committed on its own: if the app is closed halfway, only the rest is
    /// missing next time.
    pub fn fill_in_search_headers(&mut self, count: u32) -> Result<usize> {
        let missing: Vec<(String, String, Option<String>, String)> = {
            let mut query = self.connection().prepare(
                "SELECT n.id, n.betreff, n.von_name, n.von_adresse FROM nachrichten n
                 WHERE NOT EXISTS (SELECT 1 FROM suchtext s WHERE s.nachricht_id = n.id)
                 ORDER BY n.gesendet_am DESC
                 LIMIT ?1",
            )?;
            query
                .query_map([count], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if missing.is_empty() {
            return Ok(0);
        }

        let tx = self.connection.transaction()?;
        {
            let mut statement = tx
                .prepare("INSERT INTO suchtext (nachricht_id, betreff, von) VALUES (?1, ?2, ?3)")?;
            for (id, subject, from_name, from_address) in &missing {
                statement.execute(params![
                    id,
                    search_form(subject),
                    search_form_of(from_name.as_deref(), from_address)
                ])?;
            }
        }
        tx.commit()?;
        tracing::info!(count = missing.len(), "search: headers filled in");
        Ok(missing.len())
    }

    /// Puts recipients and text of a message into the index. `to` and `text`
    /// in plain text: this function computes the search form itself.
    ///
    /// If the search row is missing (the message is gone by now), nothing
    /// happens: a body that arrives after deletion is not an error.
    pub fn set_search_body(&self, local_id: &str, to: &str, text: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE suchtext SET an = ?2, text = ?3 WHERE nachricht_id = ?1",
            params![local_id, search_form(to), search_form(text)],
        )?;
        Ok(())
    }

    /// Messages whose body is fetched but whose text is not in the index yet,
    /// with their raw message from which the core extracts it. For the one-off
    /// rebuild on devices with data from before version 5, and as a safety net
    /// for a crash between body and index.
    pub fn bodies_pending_search(&self, count: u32) -> Result<Vec<(String, Vec<u8>)>> {
        let mut query = self.connection().prepare(
            "SELECT n.id, k.roh FROM nachrichten n
             JOIN suchtext s ON s.nachricht_id = n.id
             JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.koerper_geholt = 1 AND s.text IS NULL AND k.roh IS NOT NULL
             ORDER BY n.gesendet_am DESC
             LIMIT ?1",
        )?;
        let rows = query
            .query_map([count], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Marks a message as "body in index", without text, for a raw message
    /// that cannot be parsed. Otherwise it would be first in line again at
    /// every rebuild.
    pub fn set_search_without_body(&self, local_id: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE suchtext SET an = coalesce(an, ''), text = '' WHERE nachricht_id = ?1",
            [local_id],
        )?;
        Ok(())
    }

    /// Searches all folders of an account. Newest hits first.
    ///
    /// An empty input or one without words returns nothing, not an error.
    pub fn search_messages(
        &self,
        account_id: &str,
        input: &str,
        count: u32,
    ) -> Result<Vec<SearchRow>> {
        self.search_messages_with(account_id, input, count, &[])
    }

    /// Like [`Store::search_messages`], plus the threads of the messages in
    /// `extra`: the hits of a search at the server. They appear even when the
    /// local index does not match them: their body may not be fetched, and the
    /// server searches substrings where the index searches word starts. So
    /// there is ONE hit list, wherever a hit comes from.
    ///
    /// `count` limits only the index hits; the server hits are all added.
    /// Otherwise older server hits would drop behind newer local hits, and the
    /// search at the server would seem to have achieved nothing.
    pub fn search_messages_with(
        &self,
        account_id: &str,
        input: &str,
        count: u32,
        extra: &[String],
    ) -> Result<Vec<SearchRow>> {
        let mut groups = match expression(input) {
            Some(expression) => self.groups_in_index(account_id, &expression, count)?,
            None => Vec::new(),
        };
        if !extra.is_empty() {
            let mut lookup = self.connection().prepare_cached(
                "SELECT n.ordner_id, o.pfad, n.thread_schluessel, n.id, n.gesendet_am
                 FROM nachrichten n JOIN ordner o ON o.id = n.ordner_id
                 WHERE n.id = ?1 AND n.konto_id = ?2",
            )?;
            for local_id in extra {
                let Some(group) = lookup
                    .query_row(params![local_id, account_id], Group::from_row)
                    .optional()?
                else {
                    continue;
                };
                // One row per folder and thread; the newest matching message
                // carries the subject.
                match groups.iter_mut().find(|existing| {
                    existing.folder_id == group.folder_id && existing.thread_key == group.thread_key
                }) {
                    Some(existing) if existing.newest_at >= group.newest_at => {}
                    Some(existing) => *existing = group,
                    None => groups.push(group),
                }
            }
            groups.sort_by_key(|group| std::cmp::Reverse(group.newest_at));
        }
        self.rows_for(groups)
    }

    /// The threads the index matches for `expression`, newest first.
    fn groups_in_index(
        &self,
        account_id: &str,
        expression: &str,
        count: u32,
    ) -> Result<Vec<Group>> {
        // First the threads, then their figures. Grouping is per folder AND
        // thread; the newest matching message carries the subject. The join
        // with `nachrichten` is also the bolt against ghost hits: what is
        // missing there does not appear.
        let mut query = self.connection().prepare(
            // `id` next to `max(gesendet_am)`: SQLite takes a bare column from
            // the row that max() returns, i.e. the newest matching message,
            // without searching the hits of each group a second time. (A
            // subquery on the CTE at this point repeated the FTS run per
            // group: 400 ms instead of 10.)
            "WITH passend AS MATERIALIZED (SELECT rowid AS zeile FROM suche WHERE suche MATCH ?1)
             SELECT n.ordner_id, o.pfad, n.thread_schluessel, n.id, max(n.gesendet_am) AS juengster
             FROM passend p
             JOIN suchtext s INDEXED BY suchtext_zur_nachricht ON s.zeile = p.zeile
             JOIN nachrichten n ON n.id = s.nachricht_id
             JOIN ordner o ON o.id = n.ordner_id
             WHERE n.konto_id = ?2
             GROUP BY n.ordner_id, n.thread_schluessel
             ORDER BY juengster DESC
             LIMIT ?3",
        )?;
        let groups = query
            .query_map(
                params![expression, account_id, count.max(1)],
                Group::from_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(groups)
    }

    /// The figures and the matching message per thread.
    fn rows_for(&self, groups: Vec<Group>) -> Result<Vec<SearchRow>> {
        // `+ordner_id`: without it SQLite picks the index on folder and time
        // and walks the whole folder, 50 times for 50 hits. Via the thread it
        // is a handful of rows.
        let mut stats = self.connection().prepare_cached(
            "SELECT max(gesendet_am),
                    count(*),
                    max(CASE WHEN gelesen = 0 THEN 1 ELSE 0 END),
                    max(markiert),
                    max(hat_anhang),
                    group_concat(DISTINCT von_adresse)
             FROM nachrichten
             WHERE +ordner_id = ?1 AND thread_schluessel = ?2",
        )?;
        let mut message = self.connection().prepare_cached(
            "SELECT n.betreff, k.text, k.html FROM nachrichten n
             LEFT JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.id = ?1",
        )?;

        let mut list = Vec::with_capacity(groups.len());
        for Group {
            folder_id,
            folder_path,
            thread_key,
            local_id,
            ..
        } in groups
        {
            let (latest, count, unread, flagged, has_attachment, participants) =
                stats.query_row(params![&folder_id, &thread_key], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, u32>(1)?,
                        row.get::<_, i32>(2)? == 1,
                        row.get::<_, i32>(3)? == 1,
                        row.get::<_, i32>(4)? == 1,
                        row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    ))
                })?;
            let Some((subject, text, html)) = message
                .query_row([&local_id], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?
            else {
                continue;
            };

            list.push(SearchRow {
                folder_id,
                folder_path,
                thread_key,
                local_id,
                subject,
                text,
                html,
                participants: participants
                    .split(',')
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect(),
                last_message_at: latest,
                count,
                unread,
                flagged,
                has_attachment,
            });
        }
        Ok(list)
    }
}

/// A matched thread in a folder, before the figures.
struct Group {
    folder_id: String,
    folder_path: String,
    thread_key: String,
    /// The newest matching message.
    local_id: String,
    newest_at: i64,
}

impl Group {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            folder_id: row.get(0)?,
            folder_path: row.get(1)?,
            thread_key: row.get(2)?,
            local_id: row.get(3)?,
            newest_at: row.get(4)?,
        })
    }
}

/// The search form of the sender: name and address, so that both find it.
pub(crate) fn search_form_of(name: Option<&str>, address: &str) -> String {
    match name {
        Some(name) if !name.trim().is_empty() => search_form(&format!("{name} {address}")),
        _ => search_form(address),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountRow, MessageRow};

    #[test]
    fn search_form_folds_umlaut_and_transliteration_alike() {
        assert_eq!(search_form("Grüße"), "grusse");
        assert_eq!(search_form("Gruesse"), "grusse");
        assert_eq!(search_form("grusse"), "grusse");
        assert_eq!(search_form("MÜLLER"), "muller");
        assert_eq!(search_form("Göttingen"), search_form("goettingen"));
        assert_eq!(search_form("Bäckerei"), search_form("baeckerei"));
        // Decomposed: u + U+0308.
        assert_eq!(search_form("Gru\u{0308}sse"), "grusse");
        assert_eq!(search_form("Gru\u{0308}e"), search_form("grü"));
    }

    #[test]
    fn input_becomes_terms_without_query_syntax() {
        assert_eq!(expression("  "), None);
        assert_eq!(expression("\"*-:()"), None);
        assert_eq!(
            expression("Angebot \"Müller\" -NOT betreff:x*").as_deref(),
            Some("\"angebot\"* \"muller\"* \"not\"* \"betreff\"* \"x\"*")
        );
        assert_eq!(search_terms("a a b A").len(), 2, "duplicates are dropped");
        assert_eq!(
            search_terms(
                &"wort "
                    .repeat(3)
                    .chars()
                    .chain("a b c d e f g h i j".chars())
                    .collect::<String>()
            )
            .len(),
            MAX_TERMS
        );
    }

    fn store() -> Store {
        let store = Store::in_memory().expect("database");
        for account in ["k1", "k2"] {
            store
                .write_account(&AccountRow {
                    id: account.into(),
                    label: "Test".into(),
                    address: format!("{account}@beispiel.de"),
                    protocol: "imap".into(),
                    server_access_json: None,
                    keyring_id: None,
                    last_checked_at: None,
                    health: None,
                    sender_name: None,
                })
                .expect("account");
            for path in ["INBOX", "Archiv"] {
                store
                    .save_folder(&format!("{account}/{path}"), account, path, '/')
                    .expect("folder");
            }
        }
        store
    }

    fn row(folder: &str, remote_id: &str, thread: &str, subject: &str, at: i64) -> MessageRow {
        let account = folder.split('/').next().expect("account").to_owned();
        MessageRow {
            id: format!("{folder}/{remote_id}"),
            account_id: account,
            folder_id: folder.into(),
            server_id: remote_id.into(),
            message_id: None,
            thread_key: thread.into(),
            subject: subject.into(),
            subject_normalized: subject.to_lowercase(),
            from_name: Some("Jürgen Weiß".into()),
            from_address: format!("absender{remote_id}@beispiel.de"),
            sent_at: at,
            size: 1,
            flags: String::new(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }
    }

    fn hits(store: &Store, account: &str, input: &str) -> Vec<String> {
        store
            .search_messages(account, input, 50)
            .expect("search")
            .into_iter()
            .map(|row| row.local_id)
            .collect()
    }

    #[test]
    fn server_hits_appear_even_without_index_hits() {
        let mut store = store();
        store
            .write_messages(&[
                // Found locally, new.
                row("k1/INBOX", "1", "t1", "Rechnung Dezember", 9_000),
                // The server found "rechnung" in the middle of a word; the
                // index searches word starts and does not match it.
                row("k1/Archiv", "7", "t7", "Sammelrechnung 2019", 1_000),
                // In the same thread as 1, older: no second row.
                row("k1/INBOX", "2", "t1", "Rechnung Dezember", 5_000),
                // Foreign account: never included, not even as a server hit.
                row("k2/INBOX", "9", "t9", "Sammelrechnung", 3_000),
            ])
            .expect("write");

        let local = hits(&store, "k1", "rechnung");
        assert_eq!(local, ["k1/INBOX/1"]);

        let combined: Vec<String> = store
            .search_messages_with(
                "k1",
                "rechnung",
                1,
                &[
                    "k1/Archiv/7".into(),
                    "k1/INBOX/2".into(),
                    "k2/INBOX/9".into(),
                    "k1/INBOX/gibtsnicht".into(),
                ],
            )
            .expect("search")
            .into_iter()
            .map(|row| row.local_id)
            .collect();
        // Newest first; thread t1 once, with its newest matching message; the
        // server hit from the archive added, although `count` is already used
        // up by the index.
        assert_eq!(combined, ["k1/INBOX/1", "k1/Archiv/7"]);

        // Without a word for the index (only punctuation) only the server hits count.
        let only_server_hits = store
            .search_messages_with("k1", "„…“", 10, &["k1/Archiv/7".into()])
            .expect("search");
        assert_eq!(only_server_hits.len(), 1);
        assert_eq!(only_server_hits[0].subject, "Sammelrechnung 2019");
        assert_eq!(only_server_hits[0].folder_path, "Archiv");
    }

    #[test]
    fn headers_and_body_are_found() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Angebot Dachsanierung", 1_000),
                row("k1/INBOX", "2", "t2", "Rechnung März", 2_000),
            ])
            .expect("write");

        assert_eq!(hits(&store, "k1", "dachsan"), ["k1/INBOX/1"], "prefix");
        assert_eq!(hits(&store, "k1", "Marz"), ["k1/INBOX/2"]);
        assert_eq!(hits(&store, "k1", "juergen weiss").len(), 2, "sender name");
        assert_eq!(hits(&store, "k1", "absender2"), ["k1/INBOX/2"], "address");
        assert!(hits(&store, "k1", "Ziegel").is_empty());

        store
            .write_body(
                "k1/INBOX/1",
                Some("Die Ziegel kommen Montag."),
                None,
                b"roh",
            )
            .expect("body");
        store
            .set_search_body(
                "k1/INBOX/1",
                "Bauleitung <bau@firma.de>",
                "Die Ziegel kommen Montag.\nViele Grüße",
            )
            .expect("index");
        assert_eq!(hits(&store, "k1", "ziegel"), ["k1/INBOX/1"], "text");
        assert_eq!(
            hits(&store, "k1", "bauleitung"),
            ["k1/INBOX/1"],
            "recipient"
        );
        assert_eq!(
            hits(&store, "k1", "grusse"),
            ["k1/INBOX/1"],
            "Grüße ↔ grusse"
        );
        assert_eq!(hits(&store, "k1", "Gruesse"), ["k1/INBOX/1"]);
        assert_eq!(
            hits(&store, "k1", "ziegel angebot"),
            ["k1/INBOX/1"],
            "AND across columns"
        );
        assert!(hits(&store, "k1", "ziegel rechnung").is_empty());
    }

    #[test]
    fn special_characters_are_no_error() {
        let mut store = store();
        store
            .write_messages(&[row(
                "k1/INBOX",
                "1",
                "t1",
                "Re: \"Angebot\" (v2) -- AND/OR",
                1,
            )])
            .expect("write");
        for input in [
            "\"",
            "\"angebot",
            "angebot\"",
            "-",
            "*",
            "a*b",
            "NOT",
            "OR",
            "AND",
            "NEAR(",
            "betreff:",
            "^",
            "(",
            ")",
            "{}",
            "'",
            "\\",
            "%",
            "_",
            "\0",
            "v2)",
        ] {
            store
                .search_messages("k1", input, 10)
                .unwrap_or_else(|error| panic!("'{input}' led to {error}"));
        }
        assert_eq!(hits(&store, "k1", "\"angebot\""), ["k1/INBOX/1"]);
        assert_eq!(hits(&store, "k1", "or"), ["k1/INBOX/1"], "OR is a word");
        assert!(hits(&store, "k1", "  ").is_empty());
    }

    #[test]
    fn deleted_and_moved_disappear_from_search() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Kündigung", 1),
                row("k1/INBOX", "2", "t2", "Kündigung Nachtrag", 2),
                row("k1/Archiv", "3", "t3", "Kündigung alt", 3),
            ])
            .expect("write");
        assert_eq!(hits(&store, "k1", "kundigung").len(), 3);

        // The sync removes what the server no longer has.
        store
            .remove_messages("k1/INBOX", &["1".to_owned()])
            .expect("remove");
        // Move: forgotten locally, new in the target.
        store.forget_message("k1/INBOX/2").expect("forget");
        store
            .write_messages(&[row("k1/Archiv", "9", "t2", "Kündigung Nachtrag", 2)])
            .expect("write");
        assert_eq!(
            hits(&store, "k1", "kundigung"),
            ["k1/Archiv/3", "k1/Archiv/9"]
        );

        // UIDVALIDITY changed: folder empty.
        store.reset_folder("k1/Archiv", 7).expect("reset");
        assert!(hits(&store, "k1", "kundigung").is_empty());

        // And nothing is left in the index itself either, not just hidden by the join.
        let in_index: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM suche WHERE suche MATCH '\"kundigung\"'",
                [],
                |z| z.get(0),
            )
            .expect("count");
        assert_eq!(in_index, 0);
    }

    #[test]
    fn clearing_and_deleting_an_account_take_the_index_along() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Vertrag", 1),
                row("k2/INBOX", "1", "t1", "Vertrag", 1),
            ])
            .expect("write");
        assert_eq!(
            hits(&store, "k1", "vertrag"),
            ["k1/INBOX/1"],
            "only the own account"
        );

        store.clear_account_contents("k1").expect("clear");
        assert!(hits(&store, "k1", "vertrag").is_empty());
        assert_eq!(hits(&store, "k2", "vertrag"), ["k2/INBOX/1"]);

        store.delete_account("k2").expect("delete");
        let rows: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM suchtext", [], |z| z.get(0))
            .expect("count");
        assert_eq!(rows, 0);
    }

    #[test]
    fn another_sync_changes_the_subject_in_the_index() {
        let mut store = store();
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Entwurf", 1)])
            .expect("write");
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Endfassung", 1)])
            .expect("write");
        assert!(hits(&store, "k1", "entwurf").is_empty());
        assert_eq!(hits(&store, "k1", "endfassung"), ["k1/INBOX/1"]);
    }

    #[test]
    fn thread_with_several_hits_is_one_row_per_folder() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Angebot", 1),
                row("k1/INBOX", "2", "t1", "Re: Angebot", 5),
                row("k1/INBOX", "3", "t1", "Re: Termin", 9),
                row("k1/Archiv", "4", "t1", "Re: Angebot", 3),
            ])
            .expect("write");
        let rows = store.search_messages("k1", "angebot", 10).expect("search");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].folder_path, "INBOX");
        assert_eq!(
            rows[0].local_id, "k1/INBOX/2",
            "newest MATCHING, not newest"
        );
        assert_eq!(rows[0].count, 3);
        assert_eq!(rows[0].last_message_at, 9);
        assert_eq!(rows[1].folder_path, "Archiv");
    }

    #[test]
    fn data_from_before_version_5_is_filled_in() {
        let mut store = store();
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Altbestand", 1)])
            .expect("write");
        store
            .write_body(
                "k1/INBOX/1",
                Some("x"),
                None,
                b"Subject: Altbestand\r\n\r\nx",
            )
            .expect("body");
        // This is what a device looks like that is just getting version 5.
        store
            .connection()
            .execute("DELETE FROM suchtext", [])
            .expect("clear");
        assert!(hits(&store, "k1", "altbestand").is_empty());

        assert_eq!(store.fill_in_search_headers(100).expect("fill in"), 1);
        assert_eq!(
            store.fill_in_search_headers(100).expect("fill in"),
            0,
            "only once"
        );
        assert_eq!(hits(&store, "k1", "altbestand"), ["k1/INBOX/1"]);

        let pending = store.bodies_pending_search(10).expect("pending");
        assert_eq!(pending.len(), 1);
        store
            .set_search_without_body("k1/INBOX/1")
            .expect("mark");
        assert!(store.bodies_pending_search(10).expect("pending").is_empty());
    }

    /// Folding ae/oe/ue also hits words in which the letters are not a
    /// transliteration. This shows what that means in practice: every word
    /// finds itself and its prefixes, but none of the neighbouring words it
    /// could be confused with.
    #[test]
    fn folding_produces_no_absurd_hits() {
        let mut store = store();
        let terms = [
            "Feuer", "Michael", "Israel", "Mauer", "Poet", "Queue", "Fuer", "Muesli", "Steuer",
            "Boeing",
        ];
        let rows: Vec<_> = terms
            .iter()
            .enumerate()
            .map(|(position, term)| {
                row(
                    "k1/INBOX",
                    &position.to_string(),
                    &format!("t{position}"),
                    term,
                    position as i64,
                )
            })
            .collect();
        store.write_messages(&rows).expect("write");
        let subjects = |input: &str| -> Vec<String> {
            let mut list: Vec<String> = store
                .search_messages("k1", input, 50)
                .expect("search")
                .into_iter()
                .map(|row| row.subject)
                .collect();
            list.sort();
            list
        };

        for term in terms {
            assert_eq!(
                subjects(term),
                [term],
                "{term} finds itself and only itself"
            );
        }
        // Expected side effect: "für" and "Fuer" are the same word.
        assert_eq!(subjects("für"), ["Fuer"]);
        assert_eq!(subjects("Müsli"), ["Muesli"]);
        // No spill-over onto similar but different words.
        for (input, excluded) in [
            ("feuerwehr", "Feuer"),
            ("Mauser", "Mauer"),
            ("Pott", "Poet"),
            ("Israelit", "Israel"),
            ("Micha", ""),
            ("Fur", ""),
            ("Stur", "Steuer"),
            ("Mus", ""),
            ("Bong", "Boeing"),
        ] {
            let found = subjects(input);
            if !excluded.is_empty() {
                assert!(
                    !found.contains(&excluded.to_owned()),
                    "'{input}' found {found:?}"
                );
            }
        }
        // The known edge cases of folding, explicitly: prefixes that match in
        // the search form.
        assert_eq!(subjects("Micha"), ["Michael"], "same as without folding");
        assert_eq!(subjects("Fur"), ["Fuer"], "'fur' is 'für'");
        assert_eq!(
            subjects("Mus"),
            ["Muesli"],
            "'mus' is the start of 'müsli'"
        );
        assert_eq!(
            subjects("Pot"),
            ["Poet"],
            "Poet folds to 'pot': a false hit"
        );
    }
}
