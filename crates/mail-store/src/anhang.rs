//! Das Kennzeichen „hat einen Anhang" (`schema/015_anhang.sql`).

use rusqlite::params;

use crate::{Ergebnis, Speicher};

/// Eine Nachricht, von der niemand weiss, ob sie einen Anhang hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OhneBefund {
    pub nachricht_id: String,
    pub server_kennung: String,
    /// Ihr Körper liegt hier — dann muss niemand den Server fragen.
    pub koerper_geholt: bool,
}

impl Speicher {
    /// Die neuesten Nachrichten eines Ordners ohne Befund.
    pub fn ohne_anhangbefund(
        &self,
        ordner_id: &str,
        anzahl: u32,
        ueberspringen: u32,
    ) -> Ergebnis<Vec<OhneBefund>> {
        let zeilen = self
            .verbindung()
            .prepare_cached(
                "SELECT id, server_kennung, koerper_geholt FROM nachrichten
                 WHERE ordner_id = ?1 AND anhang_bekannt = 0
                 ORDER BY gesendet_am DESC, id
                 LIMIT ?2 OFFSET ?3",
            )?
            .query_map(params![ordner_id, anzahl, ueberspringen], |zeile| {
                Ok(OhneBefund {
                    nachricht_id: zeile.get(0)?,
                    server_kennung: zeile.get(1)?,
                    koerper_geholt: zeile.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(zeilen)
    }

    /// Trägt ein, was der Server über den Aufbau gesagt hat. Was inzwischen
    /// einen Befund hat (der Körper kam dazwischen), behält ihn. Gibt zurück,
    /// wie viele Nachrichten jetzt neu eine Büroklammer tragen.
    pub fn anhangbefund_schreiben(
        &mut self,
        ordner_id: &str,
        befunde: &[(String, bool)],
    ) -> Ergebnis<usize> {
        let mut mit_anhang = 0;
        let zweig = self.verbindung.transaction()?;
        {
            let mut befehl = zweig.prepare(
                "UPDATE nachrichten SET hat_anhang = ?3, anhang_bekannt = 1
                 WHERE ordner_id = ?1 AND server_kennung = ?2 AND anhang_bekannt = 0",
            )?;
            for (kennung, hat_anhang) in befunde {
                let getroffen = befehl.execute(params![ordner_id, kennung, hat_anhang])?;
                mit_anhang += getroffen * usize::from(*hat_anhang);
            }
        }
        zweig.commit()?;
        Ok(mit_anhang)
    }
}
