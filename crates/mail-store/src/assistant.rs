//! Setting and consents of the mailbox assistant (see
//! `schema/016_assistent.sql`). The core decides what the values mean.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// A configured source, raw.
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
    /// The selected source; `None`: off (or never set).
    pub fn selected_assistant(&self) -> Result<Option<SourceRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT q.id, q.kind, q.address, q.model
                 FROM assistant a JOIN assistant_sources q ON q.id = a.selected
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
                "SELECT id, kind, address, model FROM assistant_sources WHERE id = ?1",
                params![id],
                source_row,
            )
            .optional()?)
    }

    pub fn save_assistant_source(&self, row: &SourceRow) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistant_sources (id, kind, address, model) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET
                 kind = excluded.kind, address = excluded.address, model = excluded.model",
            params![row.id, row.kind, row.address, row.model],
        )?;
        Ok(())
    }

    /// Selects a configured source; `None` switches off.
    pub fn select_assistant(&self, id: Option<&str>) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistant (id, selected) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET selected = excluded.selected",
            params![id],
        )?;
        Ok(())
    }

    /// Since when (ms since 1970) the account has consented; `None`: not.
    pub fn assistant_consent(&self, account_id: &str) -> Result<Option<i64>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT since FROM assistant_accounts WHERE account_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Grants consent. Consenting twice keeps the first timestamp.
    pub fn grant_assistant_consent(&self, account_id: &str, since_ms: i64) -> Result<()> {
        self.connection().execute(
            "INSERT INTO assistant_accounts (account_id, since) VALUES (?1, ?2)
             ON CONFLICT (account_id) DO NOTHING",
            params![account_id, since_ms],
        )?;
        Ok(())
    }

    pub fn revoke_assistant_consent(&self, account_id: &str) -> Result<()> {
        self.connection().execute(
            "DELETE FROM assistant_accounts WHERE account_id = ?1",
            params![account_id],
        )?;
        Ok(())
    }

    /// Revokes consent for all accounts (the destination of the mails changes).
    pub fn revoke_all_assistant_consents(&self) -> Result<()> {
        self.connection()
            .execute("DELETE FROM assistant_accounts", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_account() -> Store {
        let store = Store::in_memory().expect("database");
        store
            .connection()
            .execute(
                "INSERT INTO accounts (id, label, address, protocol)
                 VALUES ('k1', 'Ich', 'ich@beispiel.example', 'imap')",
                [],
            )
            .expect("account");
        store
    }

    #[test]
    fn sources_stay_and_one_is_selected() {
        let store = with_account();
        assert_eq!(store.selected_assistant().expect("read"), None);
        let ollama = SourceRow {
            id: "ollama".into(),
            kind: "ollama".into(),
            address: Some("http://127.0.0.1:11434".into()),
            model: Some("llama3.1:8b".into()),
        };
        store.save_assistant_source(&ollama).expect("save");
        assert_eq!(store.selected_assistant().expect("read"), None);
        store.select_assistant(Some("ollama")).expect("select");
        assert_eq!(
            store.selected_assistant().expect("read"),
            Some(ollama.clone())
        );

        // Several entries of a later kind, each with its own id, without a
        // new migration.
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
                .expect("save");
        }
        store.select_assistant(Some("gem")).expect("select");
        assert_eq!(
            store.selected_assistant().expect("read").map(|z| z.kind),
            Some("openai_kompatibel".into())
        );
        // The Ollama settings stay, even when something else is selected.
        assert_eq!(
            store.assistant_source("ollama").expect("read"),
            Some(ollama)
        );

        store.select_assistant(None).expect("off");
        assert_eq!(store.selected_assistant().expect("read"), None);
        // Only configured sources can be selected.
        assert!(store.select_assistant(Some("gibt-es-nicht")).is_err());
        // If the selected source is removed, the assistant is off.
        store.select_assistant(Some("or")).expect("select");
        store
            .connection()
            .execute("DELETE FROM assistant_sources WHERE id = 'or'", [])
            .expect("gone");
        assert_eq!(store.selected_assistant().expect("read"), None);
    }

    #[test]
    fn consent_per_account_and_gone_with_the_account() {
        let store = with_account();
        assert_eq!(store.assistant_consent("k1").expect("read"), None);
        store.grant_assistant_consent("k1", 1_000).expect("yes");
        store.grant_assistant_consent("k1", 2_000).expect("again");
        assert_eq!(store.assistant_consent("k1").expect("read"), Some(1_000));
        store.revoke_assistant_consent("k1").expect("no");
        assert_eq!(store.assistant_consent("k1").expect("read"), None);

        store.grant_assistant_consent("k1", 3_000).expect("yes");
        store
            .connection()
            .execute("DELETE FROM accounts WHERE id = 'k1'", [])
            .expect("account gone");
        let leftover: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM assistant_accounts", [], |z| z.get(0))
            .expect("count");
        assert_eq!(leftover, 0);
        // No consent for an account that does not exist.
        assert!(store.grant_assistant_consent("gibt-es-nicht", 1).is_err());
    }
}
