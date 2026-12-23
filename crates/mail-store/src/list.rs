//! Die Gesprächsliste eines Ordners: filtern, ordnen, blättern (#11664).
//!
//! Gefiltert wird das **Gespräch**, nicht die Nachricht: „Ungelesen" zeigt
//! jedes mit mindestens einer ungelesenen, mit seiner vollen Anzahl. Und
//! gefiltert wird vor dem `LIMIT` — sonst käme eine halbe Seite heraus, oder
//! eine leere, obwohl weiter hinten noch etwas liegt.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store, ThreadRow};

/// Welche Gespräche die Liste zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListFilter {
    #[default]
    All,
    Unread,
    Flagged,
    HasAttachment,
}

/// Nach der Zeit der jüngsten Nachricht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeOrder {
    #[default]
    NewestFirst,
    OldestFirst,
}

/// Die letzte Zeile der vorigen Seite. Das Gespräch gehört dazu: Zwei mit
/// derselben Sekunde an der Seitengrenze, und das zweite käme sonst nie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListCursor {
    pub last_message_at: i64,
    pub thread_key: String,
}

/// Was die Reihenfolge nach Absender braucht, je Nachricht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderInfo {
    pub thread_key: String,
    pub from_name: Option<String>,
    pub from_address: String,
    /// An und Kopie als JSON (siehe `schema/011_empfaenger.sql`).
    pub recipients: Option<String>,
}

impl Store {
    /// Eine Seite der Gesprächsliste nach der Zeit.
    ///
    /// Kein OFFSET — zwischen zwei Seiten kann Post eintreffen, und dann
    /// überspringt OFFSET genau so viele Zeilen, wie dazugekommen sind.
    ///
    /// `behalten` ist ein Gespräch, das auch dann dabei ist, wenn es dem
    /// Filter nicht mehr entspricht: das offene. Es wird beim Öffnen gelesen
    /// und verschwände sonst aus „Ungelesen", während man es liest.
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

    /// Wie viele Nachrichten das Gespräch in der Leseansicht hat: die des
    /// Ordners und die eigenen Antworten aus `gesendet` (#11760). Dieselbe
    /// Nachricht in beiden (Kopie an sich selbst) zählt einmal, wie in
    /// `Kern::gespraech`. Ohne das stünde in der Liste „3“, und geöffnet
    /// wären es sechs.
    pub fn thread_message_count(
        &self,
        folder_id: &str,
        sent: Option<&str>,
        thread_key: &str,
    ) -> Result<u32> {
        let mut query = self.connection().prepare_cached(
            "SELECT count(DISTINCT coalesce(message_id, id))
             FROM nachrichten
             WHERE thread_schluessel = ?1 AND (ordner_id = ?2 OR ordner_id = ?3)",
        )?;
        let count = query.query_row(params![thread_key, folder_id, sent], |row| row.get(0))?;
        Ok(count)
    }

    /// Alle Gespräche eines Ordners, neueste zuerst, noch ohne Betreff. Für
    /// eine Reihenfolge, die SQL nicht kennt: Den Betreff braucht nur die
    /// Seite, die am Ende gezeigt wird (`betreffe_eintragen`).
    pub fn threads_without_subject(
        &self,
        folder_id: &str,
        filter: ListFilter,
        keep: Option<&str>,
    ) -> Result<Vec<ThreadRow>> {
        // -1: ohne Grenze.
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
            ListFilter::Unread => "ungelesen = 1",
            ListFilter::Flagged => "markiert_gesamt = 1",
            ListFilter::HasAttachment => "anhang_gesamt = 1",
        };
        let (comparison, direction) = match order {
            TimeOrder::NewestFirst => ("<", "DESC"),
            TimeOrder::OldestFirst => (">", "ASC"),
        };
        let mut query = self.connection().prepare_cached(&format!(
            // `letzte` ist das Spätere von jüngster Mail und Wiederkehr aus
            // dem Schlummern: Ein Umzug behält das Datum der Mail, und ein
            // geweckter Vorgang soll oben stehen, nicht auf dem Platz von
            // vor drei Wochen. Die Blättermarke rechnet mit demselben Wert.
            "SELECT n.thread_schluessel,
                    max(max(n.gesendet_am), coalesce(max(s.geweckt_am), 0)) AS letzte,
                    count(*)                                        AS anzahl,
                    max(CASE WHEN n.gelesen = 0 THEN 1 ELSE 0 END)  AS ungelesen,
                    max(n.markiert)                                 AS markiert_gesamt,
                    max(n.hat_anhang)                               AS anhang_gesamt,
                    group_concat(DISTINCT n.von_adresse)            AS beteiligte,
                    max(CASE WHEN s.geweckt_am IS NULL THEN s.bis END) AS schlummert_bis
             FROM nachrichten n
             LEFT JOIN schlummernd s
                    ON s.konto_id = n.konto_id AND s.message_id = n.message_id
             WHERE n.ordner_id = ?1
             GROUP BY n.thread_schluessel
             HAVING ({filter_sql} OR n.thread_schluessel = ?2)
                AND (?3 IS NULL OR (letzte, n.thread_schluessel) {comparison} (?3, ?4))
             ORDER BY letzte {direction}, n.thread_schluessel {direction}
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

    /// Der Betreff kommt aus der NEUESTEN Nachricht des Gesprächs, nicht aus
    /// der ältesten: Wird ein Vorgang umbenannt („Re: Angebot" → „Auftrag
    /// 1147"), soll die Liste den neuen Namen zeigen.
    pub fn fill_in_subjects(&self, folder_id: &str, rows: &mut [ThreadRow]) -> Result<()> {
        // `+`: Über das Gespräch sind es eine Handvoll Zeilen. Sonst nimmt
        // SQLite den Ordner nach Zeit und läuft ihn von der neuesten Mail her
        // ab — bei „Älteste zuerst" je Zeile fast ganz (20 000 Mails: 163 ms
        // statt der Zeit der Liste selbst).
        let mut query = self.connection().prepare_cached(
            "SELECT betreff FROM nachrichten
             WHERE +ordner_id = ?1 AND thread_schluessel = ?2
             ORDER BY gesendet_am DESC LIMIT 1",
        )?;
        for row in rows {
            row.subject = query
                .query_row(params![folder_id, row.thread_key], |row| row.get(0))
                .optional()?
                .unwrap_or_default();
        }
        Ok(())
    }

    /// Absender und Empfänger aller Nachrichten eines Ordners, neueste
    /// zuerst. In einem Zug statt je Gespräch: Für die Reihenfolge nach
    /// Absender braucht es jedes.
    pub fn sender_infos(&self, folder_id: &str) -> Result<Vec<SenderInfo>> {
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT thread_schluessel, von_name, von_adresse, empfaenger
                 FROM nachrichten WHERE ordner_id = ?1 ORDER BY gesendet_am DESC",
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

    /// Ob beim Server ältere Mails liegen können, die nicht im Bestand sind:
    /// Der erste Abgleich holt nur die neuesten `fenster`. Hat ein Abgleich
    /// oder das Nachholen das Ende erreicht, steht es fest (`vollstaendig`).
    /// Sonst nennt IMAP die Anzahl beim Server; wo sie fehlt (JMAP), gilt ein
    /// volles Fenster als Zeichen dafür.
    pub fn may_have_older(&self, folder_id: &str, window: u32) -> Result<bool> {
        let (complete, server, here): (Option<bool>, Option<u32>, u32) =
            self.connection().query_row(
                "SELECT (SELECT vollstaendig FROM ordner WHERE id = ?1),
                        (SELECT server_anzahl FROM ordner WHERE id = ?1),
                        (SELECT count(*) FROM nachrichten WHERE ordner_id = ?1)",
                [folder_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
        Ok(match (complete, server) {
            (Some(true), _) => false,
            (_, Some(server)) => server > here,
            (Some(false), None) => true,
            (None, None) => here >= window,
        })
    }

    /// Die gemerkte Sortierung eines Ordners (`schema/013_sortierung.sql`).
    pub fn sort_order(&self, folder_id: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT sortierung FROM ordner WHERE id = ?1",
                [folder_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Merkt sie. Der Ordner muss angelegt sein (`ordner_sichern`).
    pub fn save_sort_order(&self, folder_id: &str, sort_order: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE ordner SET sortierung = ?2 WHERE id = ?1",
            params![folder_id, sort_order],
        )?;
        Ok(())
    }
}
