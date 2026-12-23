//! Geschlummerte Nachrichten — die Kopie auf dem Gerät von dem, was beim
//! Server im Ordner „Schlummern" liegt (siehe `schema/007_schlummern.sql`).

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// Das Präfix des Schlüsselworts, das die Weckzeit beim Server trägt.
pub const SNOOZE_PREFIX: &str = "$schlummer-";

/// Wie lange ein geweckter Eintrag die Sortierung noch hebt. Danach rutscht
/// das Gespräch auf den Platz seines Datums zurück, und die Zeile wird
/// aufgeräumt — nach einem Monat ist „wieder oben" keine Nachricht mehr.
pub const KEEP_WOKEN_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnoozeRow {
    pub account_id: String,
    pub message_id: String,
    pub thread_key: String,
    pub until: i64,
    /// Das Schlüsselwort beim Server. Leer, wenn der Server keine eigenen
    /// behält: Dann kennt nur dieses Gerät die Weckzeit — und nur dieses
    /// weckt. Ein anderes lässt das Gespräch liegen, statt zu raten.
    pub keyword: String,
    pub woken_at: Option<i64>,
}

/// Das Schlüsselwort für eine Weckzeit in Millisekunden. Sekunden, nicht
/// Millisekunden: kürzer, und genauer weckt ohnehin niemand.
pub fn keyword_for(until_ms: i64) -> String {
    format!("{SNOOZE_PREFIX}{}", until_ms.div_euclid(1000))
}

/// Liest die Weckzeit (Millisekunden) aus einer Flaggenliste, wie sie in
/// `nachrichten.flaggen` steht (durch Kommas getrennt). Groß- und
/// Kleinschreibung zählt nicht: IMAP-Schlüsselwörter sind davon unabhängig,
/// und mancher Server gibt sie anders zurück, als sie gesetzt wurden.
pub fn wake_at_from_flags(flags: &str) -> Option<(i64, String)> {
    flags.split(',').map(str::trim).find_map(|flag| {
        let lower = flag.to_ascii_lowercase();
        let digits = lower.strip_prefix(SNOOZE_PREFIX)?;
        let seconds: i64 = digits.parse().ok()?;
        Some((seconds.checked_mul(1000)?, flag.to_owned()))
    })
}

impl Store {
    /// Merkt eine Nachricht als geschlummert. Schlummert sie schon, gilt die
    /// neue Zeit — wer ein Gespräch noch einmal verschiebt, meint die neue.
    pub fn save_snooze(&self, row: &SnoozeRow) -> Result<()> {
        self.connection().execute(
            "INSERT INTO schlummernd
                 (konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (konto_id, message_id) DO UPDATE SET
                 thread_schluessel = excluded.thread_schluessel,
                 bis = excluded.bis,
                 schluesselwort = excluded.schluesselwort,
                 geweckt_am = excluded.geweckt_am",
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

    /// Übernimmt, was ein anderes Gerät geschlummert hat: Nachrichten im
    /// Schlummern-Ordner, deren Schlüsselwort hier noch keiner kennt. Gibt
    /// zurück, wie viele dazukamen.
    pub fn adopt_snoozes_from_folder(&self, account_id: &str, folder_id: &str) -> Result<u32> {
        let mut query = self.connection().prepare(
            "SELECT message_id, thread_schluessel, flaggen FROM nachrichten
             WHERE ordner_id = ?1 AND message_id IS NOT NULL
               AND lower(flaggen) LIKE '%$schlummer-%'",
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
            // Nur, was hier noch nicht schläft. Ein geweckter Eintrag mit
            // derselben Zeit heißt: hier schon geweckt, beim Server noch
            // nicht angekommen — nicht wieder einschläfern.
            fresh += self.connection().execute(
                "INSERT INTO schlummernd
                     (konto_id, message_id, thread_schluessel, bis, schluesselwort)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (konto_id, message_id) DO UPDATE SET
                     thread_schluessel = excluded.thread_schluessel,
                     bis = excluded.bis,
                     schluesselwort = excluded.schluesselwort,
                     geweckt_am = NULL
                 WHERE schlummernd.bis <> excluded.bis",
                params![account_id, message_id, thread_key, until, keyword],
            )? as u32;
        }
        Ok(fresh)
    }

    /// Der Eintrag einer Nachricht, falls sie schläft oder geschlafen hat.
    pub fn snooze_entry(&self, account_id: &str, message_id: &str) -> Result<Option<SnoozeRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am
                 FROM schlummernd WHERE konto_id = ?1 AND message_id = ?2",
                params![account_id, message_id],
                snooze_row,
            )
            .optional()?)
    }

    /// Je Gespräch die Message-ID der neuesten Nachricht unter `eintraege`,
    /// soweit sie im Ordner abgeglichen ist. Was dort nicht steht, fehlt in
    /// der Antwort.
    pub fn newest_per_thread(
        &self,
        folder_id: &str,
        entries: &[SnoozeRow],
    ) -> Result<std::collections::HashMap<String, String>> {
        let mut newest: std::collections::HashMap<String, (i64, String)> =
            std::collections::HashMap::new();
        let mut query = self.connection().prepare(
            "SELECT max(gesendet_am) FROM nachrichten WHERE ordner_id = ?1 AND message_id = ?2",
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

    /// Was bis `jetzt` fällig und noch nicht geweckt ist.
    pub fn due_snoozes(&self, account_id: &str, now: i64) -> Result<Vec<SnoozeRow>> {
        let mut query = self.connection().prepare(
            "SELECT konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am
             FROM schlummernd
             WHERE konto_id = ?1 AND geweckt_am IS NULL AND bis <= ?2
             ORDER BY bis ASC",
        )?;
        let rows = query
            .query_map(params![account_id, now], snooze_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Die nächste Weckzeit eines Kontos, falls etwas schläft.
    pub fn next_wake_at(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT min(bis) FROM schlummernd WHERE konto_id = ?1 AND geweckt_am IS NULL",
                [account_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Als geweckt merken. Die Zeile bleibt, damit das Gespräch oben steht.
    pub fn snooze_woken(&self, account_id: &str, message_id: &str, now: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE schlummernd SET geweckt_am = ?3 WHERE konto_id = ?1 AND message_id = ?2",
            params![account_id, message_id, now],
        )?;
        Ok(())
    }

    /// Ganz vergessen — für „Rückgängig" direkt nach dem Schlummern.
    pub fn forget_snooze(&self, account_id: &str, message_id: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM schlummernd WHERE konto_id = ?1 AND message_id = ?2",
            params![account_id, message_id],
        )?;
        Ok(())
    }

    /// Räumt geweckte Einträge auf, die älter als `GEWECKT_HALTEN_MS` sind.
    pub fn clean_up_snoozes(&self, now: i64) -> Result<usize> {
        Ok(self.connection().execute(
            "DELETE FROM schlummernd WHERE geweckt_am IS NOT NULL AND geweckt_am < ?1",
            [now - KEEP_WOKEN_MS],
        )?)
    }

    /// Lokale Zeilen mit dieser Message-ID in einem Ordner vergessen — nach
    /// dem Wecken liegen sie nicht mehr in „Schlummern".
    pub fn forget_messages_with_message_id(
        &self,
        folder_id: &str,
        message_id: &str,
    ) -> Result<usize> {
        Ok(self.connection().execute(
            "DELETE FROM nachrichten WHERE ordner_id = ?1 AND message_id = ?2",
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
        let store = Store::in_memory().expect("Datenbank");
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
            .expect("Konto");
        store
            .save_folder("k/Schlummern", "k", "Schlummern", '/')
            .expect("Ordner");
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
        // Mancher Server gibt Schlüsselwörter in anderer Schreibung zurück.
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

        // Aufgeräumt wird erst nach der Haltezeit.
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

        // Hier geweckt, beim Server noch nicht angekommen: bleibt wach.
        store.snooze_woken("k", "<x@y>", 6_000).unwrap();
        assert_eq!(store.adopt_snoozes_from_folder("k", folder).unwrap(), 0);
        assert!(store.due_snoozes("k", 9_000).unwrap().is_empty());

        // Ein anderes Gerät schlummert es neu: gilt wieder.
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
            ..message("")
        };
        let fresh = MessageRow {
            id: "k/Schlummern/2".into(),
            server_id: "2".into(),
            message_id: Some("<neu@y>".into()),
            thread_key: "neu".into(),
            sent_at: 5_000,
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
        // Die Blättermarke rechnet mit demselben Wert.
        assert_eq!(
            store
                .threads("k/Schlummern", Some(9_500), 10)
                .unwrap()
                .len(),
            1
        );
    }
}
