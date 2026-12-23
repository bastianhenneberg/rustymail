//! Nachrichten schreiben und als Gespräche lesen.
//!
//! Die Oberfläche liest **immer** hier und **nie** aus dem Netz. Das ist
//! nicht Bequemlichkeit: Eine Liste, die am Netz hängt, hat nichts zu zeigen,
//! wenn das Netz fehlt — und sie zeigt beim Blättern Lücken, sobald jemand
//! anderes im Postfach etwas verschiebt.

use rusqlite::{OptionalExtension, params};

use crate::{ListCursor, ListFilter, Result, Store, TimeOrder};

/// Eine Nachricht, wie sie aus den Kopfzeilen entsteht. Ohne Textkörper — der
/// kommt beim Öffnen nach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub id: String,
    pub account_id: String,
    pub folder_id: String,
    pub server_id: String,
    pub message_id: Option<String>,
    pub thread_key: String,
    pub subject: String,
    /// Ohne Antwortpräfixe, kleingeschrieben — rechnet `mail-sync` aus.
    pub subject_normalized: String,
    pub from_name: Option<String>,
    pub from_address: String,
    pub sent_at: i64,
    pub size: u32,
    pub flags: String,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachment: bool,
    /// An und Kopie als JSON (siehe `schema/011_empfaenger.sql`). `None`:
    /// nicht bekannt — ein schon abgelegter Wert bleibt dann stehen.
    pub recipients: Option<String>,
}

/// Eine Zeile der Gesprächsliste, vom SQL zusammengerechnet.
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
    /// Bis wann das Gespräch schläft — gesetzt nur im Ordner „Schlummern"
    /// (und wo sonst eine geschlummerte Nachricht noch liegt).
    pub snoozed_until: Option<i64>,
}

impl Store {
    /// Legt einen Ordner an, falls er fehlt, und gibt seine Kennung zurück.
    ///
    /// Nachrichten hängen per Fremdschlüssel am Ordner; ohne diese Zeile
    /// schlägt jedes Einfügen fehl — mit einer Meldung, die auf die
    /// Nachricht zeigt und nicht auf den fehlenden Ordner.
    pub fn save_folder(
        &self,
        id: &str,
        account_id: &str,
        path: &str,
        delimiter: char,
    ) -> Result<()> {
        self.connection().execute(
            "INSERT INTO ordner (id, konto_id, pfad, trenner)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET pfad = excluded.pfad",
            params![id, account_id, path, delimiter.to_string()],
        )?;
        Ok(())
    }

    /// Schreibt Nachrichten in einem Rutsch.
    ///
    /// Eine Transaktion für alle: 100 einzelne `INSERT` sind 100 fsync, und
    /// das ist der Unterschied zwischen einer Liste, die erscheint, und
    /// einer, die tröpfelt.
    pub fn write_messages(&mut self, rows: &[MessageRow]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, message_id, thread_schluessel,
                     betreff, betreff_normalisiert, von_name, von_adresse, gesendet_am,
                     groesse, flaggen, gelesen, markiert, hat_anhang, empfaenger)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
                 ON CONFLICT (ordner_id, server_kennung) DO UPDATE SET
                    message_id = excluded.message_id,
                    thread_schluessel = excluded.thread_schluessel,
                    betreff = excluded.betreff,
                    betreff_normalisiert = excluded.betreff_normalisiert,
                    von_name = excluded.von_name,
                    von_adresse = excluded.von_adresse,
                    gesendet_am = excluded.gesendet_am,
                    groesse = excluded.groesse,
                    flaggen = excluded.flaggen,
                    gelesen = excluded.gelesen,
                    markiert = excluded.markiert,
                    empfaenger = coalesce(excluded.empfaenger, empfaenger)",
            )?;
            // Die Suchzeile hängt an der Kennung, die in der Tabelle steht —
            // bei einem Konflikt ist das die alte, nicht die übergebene.
            let mut search = tx.prepare(
                "INSERT INTO suchtext (nachricht_id, betreff, von)
                 SELECT id, ?3, ?4 FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2
                 ON CONFLICT (nachricht_id) DO UPDATE SET
                    betreff = excluded.betreff, von = excluded.von",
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

    /// Die neuesten Nachrichten eines Ordners, deren Körper noch nicht
    /// geholt ist — Kennung und Server-Kennung, neueste zuerst. Für das
    /// Vorladen: Wer eine Mail öffnet, soll nicht auf den Server warten.
    pub fn without_body(&self, folder_id: &str, count: u32) -> Result<Vec<(String, String)>> {
        let mut query = self.connection().prepare(
            "SELECT id, server_kennung FROM nachrichten
             WHERE ordner_id = ?1 AND koerper_geholt = 0
             ORDER BY gesendet_am DESC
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

    /// Ungelesene Nachrichten je Ordner eines Kontos, aus dem eigenen
    /// Bestand gezählt. IMAP liefert die Zahl nur auf eigene Nachfrage
    /// (STATUS je Ordner), und eine lokale Zählung stimmt sofort, wenn etwas
    /// als gelesen markiert wird — ohne erneute Rückfrage beim Server.
    /// Ordner ohne Ungelesenes fehlen in der Antwort.
    pub fn unread_per_folder(
        &self,
        account_id: &str,
    ) -> Result<std::collections::HashMap<String, u32>> {
        let mut query = self.connection().prepare(
            "SELECT ordner_id, count(*) FROM nachrichten
             WHERE konto_id = ?1 AND gelesen = 0
             GROUP BY ordner_id",
        )?;
        let rows = query.query_map([account_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
        })?;
        let mut per_folder = std::collections::HashMap::new();
        for row in rows {
            let (folder, count) = row?;
            per_folder.insert(folder, count);
        }
        Ok(per_folder)
    }

    /// Der Gesprächsschlüssel einer bekannten Message-Id.
    pub fn thread_by_message_id(&self, message_id: &str) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT thread_schluessel FROM nachrichten WHERE message_id = ?1 LIMIT 1",
                [message_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hits)
    }

    /// Der Gesprächsschlüssel zu einem normalisierten Betreff, innerhalb eines
    /// Zeitfensters.
    ///
    /// Das Fenster ist der Schutz: Ein Betreff wie „Angebot" taucht in zwei
    /// Jahren mehrfach auf, und ohne Grenze würde eine Antwort von heute an
    /// einem Vorgang von 2024 hängen. Und umgekehrt eine nachgeholte von
    /// 2024 an einem von heute.
    pub fn thread_by_subject(
        &self,
        normalized_subject: &str,
        not_older_than: i64,
        not_newer_than: i64,
    ) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT thread_schluessel FROM nachrichten
                 WHERE betreff_normalisiert = ?1 AND gesendet_am BETWEEN ?2 AND ?3
                 ORDER BY gesendet_am DESC LIMIT 1",
                params![normalized_subject, not_older_than, not_newer_than],
                |row| row.get(0),
            )
            .optional()?;
        Ok(hits)
    }

    /// Legt zwei Gespräche zu einem zusammen.
    pub fn merge_threads(&self, from: &[String], into_thread: &str) -> Result<usize> {
        let mut affected = 0;
        for old in from {
            affected += self.connection().execute(
                "UPDATE nachrichten SET thread_schluessel = ?1 WHERE thread_schluessel = ?2",
                params![into_thread, old],
            )?;
        }
        Ok(affected)
    }

    /// Die Gesprächsliste eines Ordners, neueste zuerst.
    ///
    /// Die schlichte Form von `gespraeche`: nur, was vor `vor_zeitpunkt`
    /// liegt. Zum Blättern nimmt der Kern `gespraeche`, denn bei gleichem
    /// Zeitpunkt reicht er allein nicht.
    pub fn threads(
        &self,
        folder_id: &str,
        before_timestamp: Option<i64>,
        count: u32,
    ) -> Result<Vec<ThreadRow>> {
        // Vor jedem Gespräch dieses Zeitpunkts: Kein Schlüssel ist leer.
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
    fn message_id_elsewhere_only_sees_other_folders_of_the_same_account() {
        let mut store = store_with_folder();
        store
            .save_folder("k1/Archiv", "k1", "Archiv", '/')
            .expect("Ordner");
        let mut archived = row("9", "t9", "Alt", 1_000);
        archived.id = "k1/Archiv/9".into();
        archived.folder_id = "k1/Archiv".into();
        archived.message_id = Some("zurueck@beispiel.de".into());
        let mut moved_back = row("4", "t9", "Alt", 1_000);
        moved_back.message_id = Some("zurueck@beispiel.de".into());
        let mut without = row("5", "t5", "Ohne", 1_000);
        without.message_id = None;
        store
            .write_messages(&[archived, moved_back, row("6", "t6", "Neu", 2_000), without])
            .expect("schreiben");

        assert!(store.message_id_elsewhere("k1/INBOX/4").expect("lesen"));
        assert!(!store.message_id_elsewhere("k1/INBOX/6").expect("lesen"));
        assert!(!store.message_id_elsewhere("k1/INBOX/5").expect("lesen"));
        assert!(!store.message_id_elsewhere("k1/INBOX/fehlt").expect("lesen"));
        assert_eq!(
            store.message_id_of("k1/INBOX/4").expect("lesen").as_deref(),
            Some("zurueck@beispiel.de")
        );
        assert_eq!(store.message_id_of("k1/INBOX/5").expect("lesen"), None);
    }

    fn store_with_folder() -> Store {
        let store = Store::in_memory().expect("Datenbank");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.de".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("Konto");
        store
            .save_folder("k1/INBOX", "k1", "INBOX", '/')
            .expect("Ordner");
        store
    }

    fn row(remote_id: &str, thread: &str, subject: &str, timestamp: i64) -> MessageRow {
        MessageRow {
            id: format!("k1/INBOX/{remote_id}"),
            account_id: "k1".into(),
            folder_id: "k1/INBOX".into(),
            server_id: remote_id.into(),
            message_id: Some(format!("{remote_id}@beispiel.de")),
            thread_key: thread.into(),
            subject: subject.into(),
            subject_normalized: subject.to_lowercase(),
            from_name: None,
            from_address: format!("{remote_id}@absender.de"),
            sent_at: timestamp,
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
            .expect("schreiben");

        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");

        assert_eq!(
            threads.len(),
            2,
            "aus drei Nachrichten werden zwei Gespräche"
        );
        // Neueste zuerst.
        assert_eq!(threads[0].thread_key, "t1");
        assert_eq!(threads[0].count, 2);
        assert_eq!(threads[0].last_message_at, 2_000);
        // Der Betreff kommt aus der NEUESTEN Nachricht.
        assert_eq!(threads[0].subject, "Re: Angebot");
        // Beide Absender erscheinen.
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
            .expect("schreiben");
        store
            .write_body("k1/INBOX/3", Some("Text"), None, b"roh")
            .expect("Körper");

        let missing = store.without_body("k1/INBOX", 10).expect("lesen");
        let remote_ids: Vec<&str> = missing.iter().map(|(_, k)| k.as_str()).collect();
        assert_eq!(remote_ids, ["2", "1"], "geholte fehlen, neueste zuerst");

        let one = store.without_body("k1/INBOX", 1).expect("lesen");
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
        store
            .write_messages(&[seen, second, third])
            .expect("schreiben");

        let per_folder = store.unread_per_folder("k1").expect("zählen");
        assert_eq!(per_folder.get("k1/INBOX"), Some(&2));

        store.save_seen("k1/INBOX/3", true).expect("merken");
        let per_folder = store.unread_per_folder("k1").expect("zählen");
        assert_eq!(
            per_folder.get("k1/INBOX"),
            Some(&1),
            "Markieren zählt sofort"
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

        store.write_messages(&[seen, second]).expect("schreiben");
        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");
        assert!(
            !threads[0].unread,
            "alles gelesen, trotzdem ungelesen gemeldet"
        );
        assert!(threads[0].flagged);
        assert!(threads[0].has_attachment);

        // Eine ungelesene Nachricht macht das ganze Gespräch ungelesen — so
        // sucht man es in der Liste auch.
        let mut third = row("3", "t1", "Re: Angebot", 3_000);
        third.seen = false;
        store.write_messages(&[third]).expect("schreiben");
        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");
        assert!(threads[0].unread);
    }

    #[test]
    fn writing_twice_creates_no_duplicates_and_updates_flags() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("erst");

        let mut again = row("1", "t1", "Angebot", 1_000);
        again.seen = true;
        store.write_messages(&[again]).expect("erneut");

        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");
        assert_eq!(threads.len(), 1);
        assert_eq!(
            threads[0].count, 1,
            "die Nachricht liegt doppelt in der Tabelle"
        );
        assert!(!threads[0].unread, "die Flagge wurde nicht nachgezogen");
    }

    #[test]
    fn same_uid_with_different_content_is_overwritten() {
        // Der Fall, der am 12.11.2026 echte Daten verfälscht hat: Nach einem
        // Neuaufbau des Postfachs auf dem Server zeigt UID 3 auf eine ANDERE
        // Nachricht. Wer beim Konflikt nur die Flaggen nachzieht, behält den
        // alten Betreff unter der neuen Kennung — und die echte Nachricht
        // fehlt, ohne dass irgendwo ein Fehler auftaucht.
        let mut store = store_with_folder();
        store
            .write_messages(&[row("3", "t-alt", "Rechnung", 1_000)])
            .expect("erst");

        let mut fresh = row("3", "t-neu", "Notiz an mich", 2_000);
        fresh.message_id = Some("vierte@beispiel.de".into());
        store.write_messages(&[fresh]).expect("erneut");

        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");
        assert_eq!(threads.len(), 1, "es darf nur eine Nachricht geben");
        assert_eq!(
            threads[0].subject, "Notiz an mich",
            "der alte Betreff blieb stehen"
        );
        assert_eq!(
            store
                .thread_by_message_id("vierte@beispiel.de")
                .expect("suchen"),
            Some("t-neu".to_owned()),
            "die Kennung wurde nicht nachgezogen"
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
            .expect("schreiben");
        store.save_uidvalidity("k1/INBOX", 111).expect("merken");
        assert_eq!(store.uidvalidity("k1/INBOX").expect("lesen"), Some(111));

        let deleted = store.reset_folder("k1/INBOX", 222).expect("zurücksetzen");

        assert_eq!(deleted, 2);
        assert!(
            store
                .threads("k1/INBOX", None, 10)
                .expect("lesen")
                .is_empty()
        );
        assert_eq!(store.uidvalidity("k1/INBOX").expect("lesen"), Some(222));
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
        store.write_messages(&rows).expect("schreiben");

        let first_page = store.threads("k1/INBOX", None, 2).expect("Seite 1");
        assert_eq!(first_page.len(), 2);
        let cursor = first_page.last().expect("letzte").last_message_at;

        let second = store.threads("k1/INBOX", Some(cursor), 2).expect("Seite 2");
        assert_eq!(second.len(), 2);

        let first_page_keys: Vec<&str> = first_page.iter().map(|z| z.thread_key.as_str()).collect();
        for row in &second {
            assert!(
                !first_page_keys.contains(&row.thread_key.as_str()),
                "{} steht auf beiden Seiten",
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
            .expect("schreiben");
        assert_eq!(store.threads("k1/INBOX", None, 10).expect("lesen").len(), 2);

        let affected = store
            .merge_threads(&["t2".to_owned()], "t1")
            .expect("zusammenlegen");
        assert_eq!(affected, 1);

        let threads = store.threads("k1/INBOX", None, 10).expect("lesen");
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].count, 2);
    }

    #[test]
    fn the_subject_fallback_does_not_reach_into_the_distant_past() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("schreiben");

        // Innerhalb des Fensters: gefunden.
        assert_eq!(
            store
                .thread_by_subject("angebot", 500, 2_000)
                .expect("suchen"),
            Some("t1".to_owned())
        );
        // Ausserhalb: nicht gefunden. Ohne diese Grenze hängt eine Antwort
        // von heute am gleichnamigen Vorgang von vorletztem Jahr.
        assert_eq!(
            store
                .thread_by_subject("angebot", 2_000, 9_000)
                .expect("suchen"),
            None
        );
    }

    #[test]
    fn message_id_finds_its_thread() {
        let mut store = store_with_folder();
        store
            .write_messages(&[row("1", "t1", "Angebot", 1_000)])
            .expect("schreiben");

        assert_eq!(
            store.thread_by_message_id("1@beispiel.de").expect("suchen"),
            Some("t1".to_owned())
        );
        assert_eq!(
            store.thread_by_message_id("gibtesnicht").expect("suchen"),
            None
        );
    }
}

/// Eine Nachricht mit allem, was die Anzeige braucht.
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
    /// Alle Nachrichten eines Gesprächs, älteste zuerst — so liest man einen
    /// Verlauf.
    pub fn messages_in_thread(
        &self,
        folder_id: &str,
        thread_key: &str,
    ) -> Result<Vec<MessageDetail>> {
        let mut query = self.connection().prepare(
            "SELECT n.id, n.server_kennung, n.betreff, n.von_adresse, n.gesendet_am,
                    n.gelesen, n.koerper_geholt, k.text, k.html, n.message_id
             FROM nachrichten n
             LEFT JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.ordner_id = ?1 AND n.thread_schluessel = ?2
             ORDER BY n.gesendet_am ASC",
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

    /// Legt den Textkörper ab und merkt am Kopf, dass er da ist.
    ///
    /// Die Rohfassung wandert mit in die Ablage: Sie ist die einzige Quelle,
    /// aus der sich später etwas gewinnen lässt, das heute noch niemand
    /// braucht — eine Signaturprüfung, ein fehlender Anhang, ein Kopfzeilen-
    /// Feld. Ein zweites Mal holen kann man sie nicht, wenn die Nachricht auf
    /// dem Server gelöscht wurde.
    pub fn write_body(
        &mut self,
        local_id: &str,
        text: Option<&str>,
        html: Option<&str>,
        raw: &[u8],
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "INSERT INTO koerper (nachricht_id, text, html, roh)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (nachricht_id) DO UPDATE SET
                text = excluded.text, html = excluded.html, roh = excluded.roh",
            params![local_id, text, html, raw],
        )?;
        tx.execute(
            "UPDATE nachrichten SET koerper_geholt = 1 WHERE id = ?1",
            [local_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Die abgelegte Rohfassung einer Nachricht samt ihrem Konto.
    ///
    /// `None`, wenn es die Nachricht nicht gibt; `Some((konto, None))`, wenn
    /// sie da ist, ihr Körper aber noch nicht geholt wurde. Die beiden Fälle
    /// heissen für den Aufrufer Verschiedenes: „gibt es nicht" gegen „erst
    /// öffnen".
    pub fn raw_message(&self, local_id: &str) -> Result<Option<(String, Option<Vec<u8>>)>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT n.konto_id, k.roh
                 FROM nachrichten n
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.id = ?1",
                [local_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Anhänge einer Nachricht ablegen. Ersetzt, was vorher da war — eine
    /// Nachricht ändert sich nicht, aber ein wiederholtes Zerlegen soll nicht
    /// doppelte Zeilen hinterlassen.
    ///
    /// `hat_anhang` ist der Befund aus der ganzen Mail und ersetzt, was der
    /// Server über ihren Aufbau gesagt hat (`schema/015_anhang.sql`).
    pub fn write_attachments(
        &mut self,
        local_id: &str,
        attachments: &[AttachmentRow],
        has_attachment: bool,
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute("DELETE FROM anhaenge WHERE nachricht_id = ?1", [local_id])?;
        tx.execute(
            "UPDATE nachrichten SET hat_anhang = ?2, anhang_bekannt = 1 WHERE id = ?1",
            params![local_id, has_attachment],
        )?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO anhaenge
                    (id, nachricht_id, dateiname, medientyp, groesse, content_id, inline)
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
            "SELECT id, dateiname, medientyp, groesse, content_id, inline
             FROM anhaenge WHERE nachricht_id = ?1 ORDER BY dateiname",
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

    /// Die gespeicherte UIDVALIDITY eines Ordners.
    pub fn uidvalidity(&self, folder_id: &str) -> Result<Option<u32>> {
        let value = self
            .connection()
            .query_row(
                "SELECT uidvalidity FROM ordner WHERE id = ?1",
                [folder_id],
                |row| row.get::<_, Option<u32>>(0),
            )
            .optional()?
            .flatten();
        Ok(value)
    }

    /// Wirft alles weg, was zu einem Ordner gespeichert ist, und merkt sich
    /// die neue UIDVALIDITY.
    ///
    /// Das ist die einzige richtige Antwort auf eine geänderte UIDVALIDITY:
    /// Jede gespeicherte UID zeigt danach auf eine ANDERE Nachricht — oder
    /// auf gar keine. Wer stattdessen weiterschreibt, behält alte Betreffs
    /// unter neuen Kennungen, und die Liste zeigt Nachrichten, die es so nie
    /// gab. Auslöser sind Serverumzüge, Wiederherstellungen aus einer
    /// Sicherung und bei manchen Anbietern ein Tarifwechsel.
    pub fn reset_folder(&self, folder_id: &str, uidvalidity: u32) -> Result<usize> {
        let deleted = self
            .connection()
            .execute("DELETE FROM nachrichten WHERE ordner_id = ?1", [folder_id])?;
        self.connection().execute(
            // Der Abgleichstand gehört zur alten UIDVALIDITY und geht mit:
            // Ein UIDNEXT aus dem alten Ordner liesse den neuen Abgleich
            // Nachrichten überspringen.
            "UPDATE ordner SET uidvalidity = ?2, highestmodseq = NULL, uidnext = NULL,
                    server_anzahl = NULL, zustand = NULL, vollstaendig = NULL
             WHERE id = ?1",
            params![folder_id, uidvalidity],
        )?;
        Ok(deleted)
    }

    /// Der gemerkte Abgleichstand eines Ordners — `None`, wenn es den Ordner
    /// lokal noch nicht gibt.
    pub fn folder_sync_state(&self, folder_id: &str) -> Result<Option<FolderSyncState>> {
        let version = self
            .connection()
            .query_row(
                "SELECT uidvalidity, uidnext, server_anzahl, highestmodseq, zustand
                 FROM ordner WHERE id = ?1",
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

    /// Merkt sich den Stand nach einem gelungenen Abgleich.
    ///
    /// Die UIDVALIDITY bleibt aussen vor: Über die entscheidet allein der
    /// Abgleich mit `uidvalidity_merken` und `ordner_zuruecksetzen`, damit
    /// es nur eine Stelle gibt, die einen Ordner für „neu" erklären kann.
    pub fn save_folder_sync_state(
        &self,
        folder_id: &str,
        state: &FolderSyncState,
        now_ms: i64,
    ) -> Result<()> {
        self.connection().execute(
            "UPDATE ordner SET uidnext = ?2, server_anzahl = ?3, highestmodseq = ?4,
                    zustand = ?5, abgeglichen_am = ?6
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

    /// Die Ordner eines Kontos, die schon einmal abgeglichen wurden — nur an
    /// ihnen lässt sich im Hintergrund billig nachfragen. Einen Ordner, den
    /// nie jemand geöffnet hat, lädt der Hintergrund nicht ungefragt voll.
    pub fn synced_folders(&self, account_id: &str) -> Result<Vec<String>> {
        let mut statement = self.connection().prepare(
            "SELECT id FROM ordner WHERE konto_id = ?1 AND abgeglichen_am IS NOT NULL ORDER BY id",
        )?;
        let folder = statement
            .query_map([account_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(folder)
    }

    /// Die Serverkennungen aller Nachrichten, die lokal in einem Ordner liegen.
    pub fn server_ids(&self, folder_id: &str) -> Result<Vec<String>> {
        let mut statement = self
            .connection()
            .prepare("SELECT server_kennung FROM nachrichten WHERE ordner_id = ?1")?;
        let remote_ids = statement
            .query_map([folder_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(remote_ids)
    }

    /// Die Message-ID einer Nachricht, so wie sie gespeichert ist (ohne
    /// spitze Klammern). `None`, wenn die Nachricht keine trägt oder es sie
    /// nicht gibt.
    pub fn message_id_of(&self, local_id: &str) -> Result<Option<String>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT message_id FROM nachrichten WHERE id = ?1",
                [local_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(hits.flatten())
    }

    /// Das Datum, unter dem eine Nachricht in der Liste steht: ihr `Date:`,
    /// ohne den das Eingangsdatum des Servers. `None`, wenn es die Nachricht
    /// nicht gibt oder sie keines hat.
    pub fn sent_at(&self, local_id: &str) -> Result<Option<i64>> {
        let hits = self
            .connection()
            .query_row(
                "SELECT gesendet_am FROM nachrichten WHERE id = ?1",
                [local_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        Ok(hits.filter(|at| *at > 0))
    }

    /// Ob dieselbe Nachricht (gleiche Message-ID) im selben Konto schon in
    /// einem ANDEREN Ordner liegt — etwa weil ein anderes Gerät sie aus dem
    /// Archiv zurück in den Eingang geschoben hat. Ohne Message-ID: nein.
    pub fn message_id_elsewhere(&self, local_id: &str) -> Result<bool> {
        let found = self.connection().query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM nachrichten AS neu
                 JOIN nachrichten AS alt
                   ON alt.konto_id = neu.konto_id
                  AND alt.message_id = neu.message_id
                  AND alt.ordner_id <> neu.ordner_id
                 WHERE neu.id = ?1 AND neu.message_id IS NOT NULL AND neu.message_id <> ''
             )",
            [local_id],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(found)
    }

    /// Entfernt Nachrichten, die der Server in diesem Ordner nicht mehr hat.
    /// Kennungen, die lokal gar nicht vorkommen, werden still übergangen.
    /// Körper und Anhänge gehen über die Fremdschlüssel mit.
    pub fn remove_messages(&mut self, folder_id: &str, server_ids: &[String]) -> Result<usize> {
        let tx = self.connection.transaction()?;
        let mut removed = 0;
        {
            let mut statement =
                tx.prepare("DELETE FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2")?;
            for remote_id in server_ids {
                removed += statement.execute(params![folder_id, remote_id])?;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Schreibt den Flaggenstand bekannter Nachrichten — und nur den. Betreff,
    /// Gespräch und Körper bleiben, wie sie sind.
    pub fn update_flags(&mut self, folder_id: &str, flag_states: &[FlagState]) -> Result<usize> {
        let tx = self.connection.transaction()?;
        let mut changed = 0;
        {
            // Nur schreiben, was sich unterscheidet: Eine Zeile, die sich
            // nicht ändert, soll auch nicht als geändert zählen.
            let mut statement = tx.prepare(
                "UPDATE nachrichten SET flaggen = ?3, gelesen = ?4, markiert = ?5
                 WHERE ordner_id = ?1 AND server_kennung = ?2
                   AND (flaggen IS NOT ?3 OR gelesen IS NOT ?4 OR markiert IS NOT ?5)",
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
            "UPDATE ordner SET uidvalidity = ?2 WHERE id = ?1",
            params![folder_id, uidvalidity],
        )?;
        Ok(())
    }

    /// Setzt die Gelesen-Flagge lokal. Der Server erfährt es über die
    /// Warteschlange — die Oberfläche darf nicht darauf warten.
    pub fn save_seen(&self, local_id: &str, seen: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE nachrichten SET gelesen = ?2 WHERE id = ?1",
            params![local_id, seen as i32],
        )?;
        Ok(())
    }

    /// Entfernt eine Nachricht aus dem lokalen Bestand.
    ///
    /// Beim Verschieben: Im Zielordner bekommt sie eine neue Serverkennung,
    /// und eine ausgedachte wäre beim nächsten Abgleich eine Nachricht, die
    /// es nicht gibt. Körper und Anhänge gehen über die Fremdschlüssel mit.
    pub fn forget_message(&self, local_id: &str) -> Result<()> {
        self.connection()
            .execute("DELETE FROM nachrichten WHERE id = ?1", [local_id])?;
        Ok(())
    }

    pub fn save_flagged(&self, local_id: &str, flagged: bool) -> Result<()> {
        self.connection().execute(
            "UPDATE nachrichten SET markiert = ?2 WHERE id = ?1",
            params![local_id, flagged as i32],
        )?;
        Ok(())
    }
}

/// Der Abgleichstand eines Ordners, wie er in `ordner` steht.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderSyncState {
    pub uidvalidity: Option<u32>,
    pub uidnext: Option<u32>,
    pub count: Option<u32>,
    pub highestmodseq: Option<u64>,
    pub state: Option<String>,
}

/// Der jetzige Flaggenstand einer bekannten Nachricht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagState {
    pub server_id: String,
    /// Alle Flaggen als Textliste, wie in `nachrichten.flaggen`.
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
