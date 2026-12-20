//! Was das Nachholen älterer Kopfzeilen braucht (`schema/014_nachholen.sql`).

use rusqlite::params;

use crate::{Ergebnis, Speicher};

/// Worauf eine Nachricht antwortet. Die Message-Ids ohne spitze Klammern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bezuege {
    pub server_kennung: String,
    pub message_ids: Vec<String>,
}

impl Speicher {
    /// Ersetzt die Bezüge dieser Nachrichten. Was es im Ordner nicht (mehr)
    /// gibt, wird still übergangen.
    pub fn bezuege_schreiben(&mut self, ordner_id: &str, bezuege: &[Bezuege]) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        {
            let mut weg = zweig.prepare(
                "DELETE FROM bezuege WHERE nachricht_id =
                    (SELECT id FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2)",
            )?;
            let mut dazu = zweig.prepare(
                "INSERT OR IGNORE INTO bezuege (nachricht_id, message_id)
                 SELECT id, ?3 FROM nachrichten WHERE ordner_id = ?1 AND server_kennung = ?2",
            )?;
            let mut bekannt = zweig.prepare(
                "UPDATE nachrichten SET bezuege_bekannt = 1
                 WHERE ordner_id = ?1 AND server_kennung = ?2",
            )?;
            for eintrag in bezuege {
                weg.execute(params![ordner_id, eintrag.server_kennung])?;
                for message_id in &eintrag.message_ids {
                    dazu.execute(params![ordner_id, eintrag.server_kennung, message_id])?;
                }
                bekannt.execute(params![ordner_id, eintrag.server_kennung])?;
            }
        }
        zweig.commit()?;
        Ok(())
    }

    /// Die Gespräche, in denen jemand auf `message_id` antwortet.
    pub fn threads_mit_bezug_auf(&self, message_id: &str) -> Ergebnis<Vec<String>> {
        let threads = self
            .verbindung()
            .prepare_cached(
                "SELECT DISTINCT n.thread_schluessel
                 FROM bezuege b JOIN nachrichten n ON n.id = b.nachricht_id
                 WHERE b.message_id = ?1 ORDER BY 1",
            )?
            .query_map([message_id], |zeile| zeile.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(threads)
    }

    /// Serverkennungen der Nachrichten, deren Bezüge noch nie gelesen wurden.
    pub fn ohne_bezuege(&self, ordner_id: &str) -> Ergebnis<Vec<String>> {
        let kennungen = self
            .verbindung()
            .prepare(
                "SELECT server_kennung FROM nachrichten
                 WHERE ordner_id = ?1 AND bezuege_bekannt = 0",
            )?
            .query_map([ordner_id], |zeile| zeile.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(kennungen)
    }

    /// Hält fest, ob alles aus dem Ordner auf dem Gerät liegt.
    pub fn vollstaendig_merken(&self, ordner_id: &str, vollstaendig: bool) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE ordner SET vollstaendig = ?2 WHERE id = ?1",
            params![ordner_id, vollstaendig],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezuege_werden_ersetzt_und_gehen_mit_der_nachricht() {
        let mut speicher = Speicher::fluechtig().expect("Datenbank");
        speicher
            .verbindung()
            .execute_batch(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k', 'b', 'a', 'imap');
                 INSERT INTO ordner (id, konto_id, pfad) VALUES ('o', 'k', 'INBOX');
                 INSERT INTO nachrichten
                    (id, konto_id, ordner_id, server_kennung, thread_schluessel, gesendet_am)
                 VALUES ('o/1', 'k', 'o', '1', 't1', 0), ('o/2', 'k', 'o', '2', 't2', 0);",
            )
            .expect("Bestand");
        let bezuege = |kennung: &str, ids: &[&str]| Bezuege {
            server_kennung: kennung.into(),
            message_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        assert_eq!(speicher.ohne_bezuege("o").expect("lesen"), ["1", "2"]);

        // Doppelt genannt (In-Reply-To steht auch in References), eine ohne
        // Bezüge, eine, die es nicht mehr gibt.
        let geschrieben = [
            bezuege("1", &["a", "a", "b"]),
            bezuege("2", &[]),
            bezuege("3", &["a"]),
        ];
        speicher
            .bezuege_schreiben("o", &geschrieben)
            .expect("schreiben");
        assert!(speicher.ohne_bezuege("o").expect("lesen").is_empty());
        assert_eq!(speicher.threads_mit_bezug_auf("a").expect("a"), ["t1"]);

        speicher
            .bezuege_schreiben("o", &[bezuege("1", &["b"])])
            .expect("ersetzen");
        assert!(speicher.threads_mit_bezug_auf("a").expect("a").is_empty());
        speicher.nachricht_vergessen("o/1").expect("weg");
        assert!(speicher.threads_mit_bezug_auf("b").expect("b").is_empty());
    }
}
