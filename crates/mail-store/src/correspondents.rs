//! Mit wem ein Gespräch geführt wird — für das Absenderbild der Mailliste.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// So viel vom Anfang einer Mail reicht für ihre Kopfzeilen. Der Rest sind
/// Anhänge, und die würde SQLite sonst je Listenzeile ganz lesen.
const MAX_HEADER_BYTES: u32 = 64 * 1024;

/// Wer eine Nachricht geschickt hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderRow {
    pub name: Option<String>,
    pub address: String,
    /// Der Anfang der Rohfassung — nur bei Bestand von vor Fassung 11, der
    /// noch nicht nachgetragen ist. Damals hat der Abgleich keine Namen
    /// abgelegt.
    pub header: Option<Vec<u8>>,
}

/// An wen eine Nachricht ging, als JSON — oder, wo das noch nicht abgelegt
/// ist, der Anfang ihrer Rohfassung. Beides `None`: nicht bekannt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipientRow {
    pub recipients: Option<String>,
    pub header: Option<Vec<u8>>,
}

impl Store {
    /// Die Absender eines Gesprächs ausser `eigene_adresse`, jeder einmal,
    /// der letzte zuerst. Mit `ordner_id` nur aus diesem Ordner, sonst aus
    /// dem ganzen Konto. Höchstens zehn: Mehr Namen fasst keine Zeile.
    pub fn other_senders(
        &self,
        account_id: &str,
        folder_id: Option<&str>,
        thread_key: &str,
        own_address: &str,
    ) -> Result<Vec<SenderRow>> {
        // `+`: Über das Gespräch sind es eine Handvoll Zeilen, über den
        // Ordner liefe SQLite ihn ganz ab (wie in `suche.rs`). Die
        // Rohfassungen kommen erst nach dem Gruppieren dazu, sonst läse es
        // auch die der älteren Mails. `id` ist neben `max()` die der neuesten.
        let sender = self
            .connection()
            .prepare_cached(
                "SELECT n.von_name, n.von_adresse,
                        CASE WHEN n.von_name IS NULL AND n.empfaenger IS NULL
                             THEN substr(k.roh, 1, ?5) END
                 FROM (SELECT id, max(gesendet_am) AS am FROM nachrichten
                       WHERE thread_schluessel = ?1 AND +konto_id = ?2
                         AND (?3 IS NULL OR +ordner_id = ?3)
                         AND trim(von_adresse) <> ''
                         AND lower(trim(von_adresse)) <> lower(trim(?4))
                       GROUP BY lower(trim(von_adresse))
                       ORDER BY am DESC LIMIT 10) letzte
                 JOIN nachrichten n ON n.id = letzte.id
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 ORDER BY letzte.am DESC",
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

    /// An wen die neueste Nachricht eines Gesprächs in einem Ordner ging.
    pub fn recipients_of_newest(&self, folder_id: &str, thread_key: &str) -> Result<RecipientRow> {
        let row = self
            .connection()
            .prepare_cached(
                "SELECT n.empfaenger,
                        CASE WHEN n.empfaenger IS NULL THEN substr(k.roh, 1, ?3) END
                 FROM nachrichten n
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.thread_schluessel = ?1 AND +n.ordner_id = ?2
                 ORDER BY n.gesendet_am DESC LIMIT 1",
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

    /// Bestand von vor Fassung 11, dessen Rohfassung da ist: Kennung,
    /// Absenderadresse und der Anfang der Mail, neueste zuerst.
    pub fn without_recipients(&self, count: u32) -> Result<Vec<(String, String, Vec<u8>)>> {
        let rows = self
            .connection()
            .prepare(
                "SELECT n.id, n.von_adresse, substr(k.roh, 1, ?2) FROM nachrichten n
                 JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.empfaenger IS NULL AND k.roh IS NOT NULL
                 ORDER BY n.gesendet_am DESC LIMIT ?1",
            )?
            .query_map(params![count, MAX_HEADER_BYTES], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Trägt Empfänger und Absendernamen nach, wo sie fehlen. Was der
    /// Abgleich abgelegt hat, bleibt.
    pub fn fill_in_recipients(
        &self,
        local_id: &str,
        recipients: &str,
        from_name: Option<&str>,
    ) -> Result<()> {
        self.connection()
            .prepare_cached(
                "UPDATE nachrichten SET empfaenger = ?2, von_name = coalesce(von_name, ?3)
                 WHERE id = ?1 AND empfaenger IS NULL",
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
          VALUES ('k', 'Ich', 'ich@beispiel.de', 'imap');
        INSERT INTO ordner (id, konto_id, pfad) VALUES ('k/Sent', 'k', 'Sent');
        INSERT INTO nachrichten (id, konto_id, ordner_id, server_kennung, thread_schluessel,
                                 betreff, von_adresse, gesendet_am, koerper_geholt)
          VALUES ('geholt', 'k', 'k/Sent', '1', 't1', 'Eins', 'ich@beispiel.de', 1, 1),
                 ('offen', 'k', 'k/Sent', '2', 't2', 'Zwei', 'ich@beispiel.de', 2, 0);
        INSERT INTO koerper (nachricht_id, text, roh)
          VALUES ('geholt', 'Hallo', CAST('To: eva@beispiel.de' AS BLOB));";

    /// Eine Datenbank im Stand vor Fassung 11: Alles bleibt, die Empfänger
    /// sind erst unbekannt, und nachgetragen wird nur, was sich lesen lässt.
    /// Ein zweites Öffnen wandert nicht noch einmal.
    #[test]
    fn migration_011_keeps_existing_data() {
        let dir = std::env::temp_dir().join(format!("rm-wanderung-011-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("Verzeichnis");
        let path = dir.join("alt.sqlite");
        {
            let connection = rusqlite::Connection::open(&path).expect("öffnen");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "011_empfaenger")
            {
                connection.execute_batch(sql).expect(name);
                connection
                    .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            connection.execute_batch(EXISTING_DATA).expect("Bestand");
        }

        let s = Store::open(&path).expect("wandern");
        let list = s.threads("k/Sent", None, 10).expect("Liste");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].subject, "Zwei");
        assert_eq!(
            s.recipients_of_newest("k/Sent", "t2").expect("lesen"),
            RecipientRow::default()
        );
        let pending = s.without_recipients(10).expect("offen");
        assert_eq!(pending.len(), 1, "ohne Rohfassung ist nichts nachzutragen");
        assert_eq!(pending[0].0, "geholt");
        assert_eq!(pending[0].2, b"To: eva@beispiel.de");

        s.fill_in_recipients("geholt", "[[],[]]", Some("Ich"))
            .expect("nachtragen");
        s.fill_in_recipients("geholt", "anders", Some("Anders"))
            .expect("zweiter Versuch");
        assert!(s.without_recipients(10).expect("offen").is_empty());
        drop(s);

        let s = Store::open(&path).expect("noch einmal öffnen");
        let row = s.recipients_of_newest("k/Sent", "t1").expect("lesen");
        assert_eq!(row.recipients.as_deref(), Some("[[],[]]"), "der erste gilt");
        assert_eq!(row.header, None, "die Rohfassung wird nicht mehr gelesen");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
