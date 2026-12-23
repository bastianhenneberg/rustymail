//! Einstellung und Einwilligungen des Postfachassistenten (siehe
//! `schema/016_assistent.sql`). Was die Werte bedeuten, legt der Kern fest.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// Eine eingerichtete Quelle, roh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRow {
    pub id: String,
    pub kind: String,
    pub address: Option<String>,
    pub model: Option<String>,
}

fn source_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SourceRow> {
    Ok(SourceRow {
        id: row.get(0)?,
        kind: row.get(1)?,
        address: row.get(2)?,
        model: row.get(3)?,
    })
}

impl Store {
    /// Die gewählte Quelle; `None`: aus (oder nie eingestellt).
    pub fn selected_assistant(&self) -> Result<Option<SourceRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT q.kennung, q.art, q.adresse, q.modell
                 FROM assistent a JOIN assistent_quellen q ON q.kennung = a.gewaehlt
                 WHERE a.id = 1",
                [],
                source_row,
            )
            .optional()?)
    }

    pub fn assistant_source(&self, id: &str) -> Result<Option<SourceRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT kennung, art, adresse, modell FROM assistent_quellen WHERE kennung = ?1",
                params![id],
                source_row,
            )
            .optional()?)
    }

    pub fn save_assistant_source(&self, row: &SourceRow) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistent_quellen (kennung, art, adresse, modell) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (kennung) DO UPDATE SET
                 art = excluded.art, adresse = excluded.adresse, modell = excluded.modell",
            params![row.id, row.kind, row.address, row.model],
        )?;
        Ok(())
    }

    /// Wählt eine eingerichtete Quelle; `None` schaltet aus.
    pub fn select_assistant(&self, id: Option<&str>) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistent (id, gewaehlt) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET gewaehlt = excluded.gewaehlt",
            params![id],
        )?;
        Ok(())
    }

    /// Seit wann (ms seit 1970) das Konto eingewilligt hat; `None`: nicht.
    pub fn assistant_consent(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT seit FROM assistent_konten WHERE konto_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Einwilligen. Zweimal einwilligen behält den ersten Zeitpunkt.
    pub fn grant_assistant_consent(&self, account_id: &str, since_ms: i64) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistent_konten (konto_id, seit) VALUES (?1, ?2)
             ON CONFLICT (konto_id) DO NOTHING",
            params![account_id, since_ms],
        )?;
        Ok(())
    }

    pub fn revoke_assistant_consent(&self, account_id: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM assistent_konten WHERE konto_id = ?1",
            params![account_id],
        )?;
        Ok(())
    }

    /// Entzieht allen Konten die Einwilligung (das Ziel der Mails wechselt).
    pub fn revoke_all_assistant_consents(&self) -> Result<()> {
        self.connection()
            .execute("DELETE FROM assistent_konten", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_account() -> Store {
        let store = Store::in_memory().expect("Datenbank");
        store
            .connection()
            .execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
                [],
            )
            .expect("Konto");
        store
    }

    #[test]
    fn sources_stay_and_one_is_selected() {
        let store = with_account();
        assert_eq!(store.selected_assistant().expect("lesen"), None);
        let ollama = SourceRow {
            id: "ollama".into(),
            kind: "ollama".into(),
            address: Some("http://127.0.0.1:11434".into()),
            model: Some("llama3.1:8b".into()),
        };
        store.save_assistant_source(&ollama).expect("sichern");
        assert_eq!(store.selected_assistant().expect("lesen"), None);
        store.select_assistant(Some("ollama")).expect("wählen");
        assert_eq!(
            store.selected_assistant().expect("lesen"),
            Some(ollama.clone())
        );

        // Mehrere Einträge einer späteren Art, je mit eigener Kennung, ohne
        // neue Wanderung.
        for (id, address) in [
            ("or", "https://openrouter.ai/api/v1"),
            (
                "gem",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
        ] {
            store
                .save_assistant_source(&SourceRow {
                    id: id.into(),
                    kind: "openai_kompatibel".into(),
                    address: Some(address.into()),
                    model: Some("m".into()),
                })
                .expect("sichern");
        }
        store.select_assistant(Some("gem")).expect("wählen");
        assert_eq!(
            store.selected_assistant().expect("lesen").map(|z| z.kind),
            Some("openai_kompatibel".into())
        );
        // Die Ollama-Angaben bleiben, auch wenn anderes gewählt ist.
        assert_eq!(
            store.assistant_source("ollama").expect("lesen"),
            Some(ollama)
        );

        store.select_assistant(None).expect("aus");
        assert_eq!(store.selected_assistant().expect("lesen"), None);
        // Nur eingerichtete Quellen sind wählbar.
        assert!(store.select_assistant(Some("gibt-es-nicht")).is_err());
        // Wird die gewählte Quelle entfernt, ist der Assistent aus.
        store.select_assistant(Some("or")).expect("wählen");
        store
            .connection()
            .execute("DELETE FROM assistent_quellen WHERE kennung = 'or'", [])
            .expect("weg");
        assert_eq!(store.selected_assistant().expect("lesen"), None);
    }

    #[test]
    fn consent_per_account_and_gone_with_the_account() {
        let store = with_account();
        assert_eq!(store.assistant_consent("k1").expect("lesen"), None);
        store.grant_assistant_consent("k1", 1_000).expect("ja");
        store.grant_assistant_consent("k1", 2_000).expect("nochmal");
        assert_eq!(store.assistant_consent("k1").expect("lesen"), Some(1_000));
        store.revoke_assistant_consent("k1").expect("nein");
        assert_eq!(store.assistant_consent("k1").expect("lesen"), None);

        store.grant_assistant_consent("k1", 3_000).expect("ja");
        store
            .connection()
            .execute("DELETE FROM konten WHERE id = 'k1'", [])
            .expect("Konto weg");
        let leftover: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM assistent_konten", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(leftover, 0);
        // Für ein Konto, das es nicht gibt, keine Einwilligung.
        assert!(store.grant_assistant_consent("gibt-es-nicht", 1).is_err());
    }
}
