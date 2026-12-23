//! Senders whose remote images load without asking (see
//! `schema/012_bilderfreigaben.sql`). The core decides how the address is
//! spelled; here it is only compared.

use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Allowing twice is allowing once.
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

    /// All allowed senders, in alphabetical order.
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
