//! Das Kennzeichen „hat einen Anhang" (`schema/015_anhang.sql`).

use rusqlite::params;

use crate::{Result, Store};

/// Eine Nachricht, von der niemand weiss, ob sie einen Anhang hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unchecked {
    pub local_id: String,
    pub server_id: String,
    /// Ihr Körper liegt hier — dann muss niemand den Server fragen.
    pub body_fetched: bool,
}

impl Store {
    /// Die neuesten Nachrichten eines Ordners ohne Befund.
    pub fn without_attachment_check(
        &self,
        folder_id: &str,
        count: u32,
        skip: u32,
    ) -> Result<Vec<Unchecked>> {
        let rows = self
            .connection()
            .prepare_cached(
                "SELECT id, server_kennung, koerper_geholt FROM nachrichten
                 WHERE ordner_id = ?1 AND anhang_bekannt = 0
                 ORDER BY gesendet_am DESC, id
                 LIMIT ?2 OFFSET ?3",
            )?
            .query_map(params![folder_id, count, skip], |row| {
                Ok(Unchecked {
                    local_id: row.get(0)?,
                    server_id: row.get(1)?,
                    body_fetched: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Trägt ein, was der Server über den Aufbau gesagt hat. Was inzwischen
    /// einen Befund hat (der Körper kam dazwischen), behält ihn. Gibt zurück,
    /// wie viele Nachrichten jetzt neu eine Büroklammer tragen.
    pub fn write_attachment_checks(
        &mut self,
        folder_id: &str,
        findings: &[(String, bool)],
    ) -> Result<usize> {
        let mut with_attachment = 0;
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "UPDATE nachrichten SET hat_anhang = ?3, anhang_bekannt = 1
                 WHERE ordner_id = ?1 AND server_kennung = ?2 AND anhang_bekannt = 0",
            )?;
            for (remote_id, has_attachment) in findings {
                let matched = statement.execute(params![folder_id, remote_id, has_attachment])?;
                with_attachment += matched * usize::from(*has_attachment);
            }
        }
        tx.commit()?;
        Ok(with_attachment)
    }
}
