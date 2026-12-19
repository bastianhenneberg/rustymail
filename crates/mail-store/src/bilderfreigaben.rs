//! Absender, deren externe Bilder ohne Nachfrage laden (siehe
//! `schema/012_bilderfreigaben.sql`). Die Schreibweise der Adresse legt der
//! Kern fest; hier wird sie nur verglichen.

use rusqlite::params;

use crate::{Ergebnis, Speicher};

impl Speicher {
    /// Zweimal freigeben ist einmal freigeben.
    pub fn bilderfreigabe_setzen(&self, absender: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO bilderfreigaben (absender, seit) VALUES (?1, unixepoch() * 1000)
             ON CONFLICT (absender) DO NOTHING",
            params![absender],
        )?;
        Ok(())
    }

    pub fn bilderfreigabe_entfernen(&self, absender: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "DELETE FROM bilderfreigaben WHERE absender = ?1",
            params![absender],
        )?;
        Ok(())
    }

    /// Alle freigegebenen Absender, nach dem Alphabet.
    pub fn bilderfreigaben(&self) -> Ergebnis<Vec<String>> {
        let mut abfrage = self
            .verbindung()
            .prepare("SELECT absender FROM bilderfreigaben ORDER BY absender")?;
        let zeilen = abfrage
            .query_map([], |zeile| zeile.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(zeilen)
    }
}
