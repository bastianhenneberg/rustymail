//! Absender, deren externe Bilder ohne Nachfrage laden (siehe
//! `schema/012_bilderfreigaben.sql`). Die Schreibweise der Adresse legt der
//! Kern fest; hier wird sie nur verglichen.

use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Zweimal freigeben ist einmal freigeben.
    pub fn set_remote_content(&self, sender: &str) -> Result<()> {
        self.connection().execute(
            "INSERT INTO bilderfreigaben (absender, seit) VALUES (?1, unixepoch() * 1000)
             ON CONFLICT (absender) DO NOTHING",
            params![sender],
        )?;
        Ok(())
    }

    pub fn remove_remote_content(&self, sender: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM bilderfreigaben WHERE absender = ?1",
            params![sender],
        )?;
        Ok(())
    }

    /// Alle freigegebenen Absender, nach dem Alphabet.
    pub fn remote_content(&self) -> Result<Vec<String>> {
        let mut query = self
            .connection()
            .prepare("SELECT absender FROM bilderfreigaben ORDER BY absender")?;
        let rows = query
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}
