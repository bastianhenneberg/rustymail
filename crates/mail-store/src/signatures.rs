//! The HTML signature of an account and its images (`009_html_signatur.sql`).
//!
//! The plain-text signature still lives in `accounts.signature` and is read and
//! written via `signature` / `write_signature` (drafts.rs). This file holds
//! which of the two applies, and everything about the HTML version.
//!
//! Sanitizing happens in the core, not here: this layer writes what it
//! receives.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// What is stored about an account's signature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureRow {
    /// `text` or `html`.
    pub kind: String,
    pub text: Option<String>,
    pub html: Option<String>,
}

/// An image of the HTML signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureImageRow {
    /// Without angle brackets.
    pub content_id: String,
    pub filename: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

impl Store {
    /// `None` if the account does not exist.
    pub fn signature_row(&self, account_id: &str) -> Result<Option<SignatureRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT signature_kind, signature, signature_html FROM accounts WHERE id = ?1",
                [account_id],
                |row| {
                    Ok(SignatureRow {
                        kind: row.get(0)?,
                        text: row.get(1)?,
                        html: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// How new mails of the account start: formatted or as plain text
    /// (`010_formatiert.sql`). `None` if the account does not exist.
    pub fn formatted(&self, account_id: &str) -> Result<Option<bool>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT formatted FROM accounts WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// `false` if the account does not exist.
    pub fn write_formatted(&self, account_id: &str, formatted: bool) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE accounts SET formatted = ?2 WHERE id = ?1",
            params![account_id, formatted],
        )? > 0)
    }

    /// Which signature applies: `text` or `html`. `false` if the account does
    /// not exist.
    pub fn write_signature_kind(&self, account_id: &str, kind: &str) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE accounts SET signature_kind = ?2 WHERE id = ?1",
            params![account_id, kind],
        )? > 0)
    }

    /// Replaces the HTML signature with all its images in one go and switches
    /// the account to `html`. Images that no longer come along are gone
    /// afterwards. `false` if the account does not exist.
    pub fn write_signature_html(
        &mut self,
        account_id: &str,
        html: Option<&str>,
        images: &[SignatureImageRow],
    ) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let existing = tx.execute(
            "UPDATE accounts SET signature_html = ?2, signature_kind = 'html' WHERE id = ?1",
            params![account_id, html],
        )? > 0;
        if existing {
            tx.execute(
                "DELETE FROM signature_images WHERE account_id = ?1",
                [account_id],
            )?;
            for (position, image) in images.iter().enumerate() {
                tx.execute(
                    "INSERT INTO signature_images
                        (account_id, content_id, position, filename, media_type, content)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        account_id,
                        image.content_id,
                        position as i64,
                        image.filename,
                        image.media_type,
                        image.content,
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(existing)
    }

    pub fn signature_images(&self, account_id: &str) -> Result<Vec<SignatureImageRow>> {
        let mut query = self.connection().prepare(
            "SELECT content_id, filename, media_type, content
             FROM signature_images WHERE account_id = ?1 ORDER BY position",
        )?;
        Ok(query
            .query_map([account_id], |row| {
                Ok(SignatureImageRow {
                    content_id: row.get(0)?,
                    filename: row.get(1)?,
                    media_type: row.get(2)?,
                    content: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountRow;

    fn store_with_account() -> Store {
        let s = Store::in_memory().expect("database");
        s.write_account(&AccountRow {
            id: "k1".into(),
            label: "Arbeit".into(),
            address: "ich@beispiel.example".into(),
            protocol: "imap".into(),
            server_access_json: None,
            keyring_id: None,
            last_checked_at: None,
            health: None,
            sender_name: None,
        })
        .expect("account");
        s
    }

    fn image(cid: &str) -> SignatureImageRow {
        SignatureImageRow {
            content_id: cid.into(),
            filename: "logo.png".into(),
            media_type: "image/png".into(),
            content: vec![1, 2, 3],
        }
    }

    #[test]
    fn a_new_account_has_a_text_signature() {
        let s = store_with_account();
        let row = s.signature_row("k1").expect("read").expect("present");
        assert_eq!(row.kind, "text");
        assert_eq!(row.html, None);
        assert_eq!(s.signature_row("gibtesnicht").expect("read"), None);
    }

    #[test]
    fn html_replaces_the_images_and_keeps_the_text() {
        let mut s = store_with_account();
        s.write_signature("k1", Some("Gruss")).expect("text");
        assert!(
            s.write_signature_html("k1", Some("<p>a</p>"), &[image("a"), image("b")])
                .expect("html")
        );
        assert!(
            s.write_signature_html("k1", Some("<p>b</p>"), &[image("b")])
                .expect("html")
        );
        let row = s.signature_row("k1").expect("read").expect("present");
        assert_eq!(row.kind, "html");
        assert_eq!(row.html.as_deref(), Some("<p>b</p>"));
        assert_eq!(row.text.as_deref(), Some("Gruss"), "text stays");
        let images = s.signature_images("k1").expect("images");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].content_id, "b");

        assert!(s.write_signature_kind("k1", "text").expect("kind"));
        assert_eq!(
            s.signature_row("k1").expect("read").expect("present").kind,
            "text"
        );
        assert!(
            s.write_signature_kind("k1", "bunt").is_err(),
            "only text or html"
        );
    }

    #[test]
    fn the_images_go_with_the_account() {
        let mut s = store_with_account();
        s.write_signature_html("k1", Some("<p>a</p>"), &[image("a")])
            .expect("html");
        assert!(s.delete_account("k1").expect("delete"));
        let remaining: i64 = s
            .connection()
            .query_row("SELECT count(*) FROM signature_images", [], |z| z.get(0))
            .expect("count");
        assert_eq!(remaining, 0);
    }

    /// A database that had a plain-text signature before version 9 still has it
    /// unchanged afterwards, and it still counts as text.
    #[test]
    fn the_migration_keeps_a_plain_text_signature() {
        let dir = std::env::temp_dir().join(format!(
            "rm-wanderung-009-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("alt.sqlite");
        {
            // The state before version 9, built from the migrations themselves.
            let mut connection = rusqlite::Connection::open(&path).expect("open");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("table");
            let tx = connection.transaction().expect("transaction");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "009_html_signatur")
            {
                tx.execute_batch(sql).expect(name);
                tx.execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("record");
            }
            tx.execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll, signatur)
                     VALUES ('alt', 'Alt', 'alt@beispiel.example', 'imap', 'Viele Grüße\nBastian')",
                [],
            )
            .expect("account");
            tx.execute(
                "INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am)
                     VALUES ('e', 'alt', 'neu', 'Hallo\n\n-- \nViele Grüße', 1)",
                [],
            )
            .expect("draft");
            tx.commit().expect("commit");
        }

        let s = Store::open(&path).expect("migrate");
        let row = s.signature_row("alt").expect("read").expect("present");
        assert_eq!(row.kind, "text");
        assert_eq!(row.text.as_deref(), Some("Viele Grüße\nBastian"));
        assert_eq!(row.html, None);
        assert!(s.signature_images("alt").expect("images").is_empty());
        let draft = s.draft("e").expect("read").expect("present");
        assert!(
            !draft.fields.with_signature,
            "old drafts carry it in the text"
        );
        assert_eq!(draft.fields.text, "Hallo\n\n-- \nViele Grüße");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A database as it was before version 10 (a5d072d): its plain-text draft
    /// stays plain text, its attachments stay attachments, and the account
    /// writes formatted afterwards.
    #[test]
    fn migration_010_keeps_old_drafts_plain_text() {
        let dir = std::env::temp_dir().join(format!(
            "rm-wanderung-010-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("alt.sqlite");
        {
            let mut connection = rusqlite::Connection::open(&path).expect("open");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("table");
            let tx = connection.transaction().expect("transaction");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "010_formatiert")
            {
                tx.execute_batch(sql).expect(name);
                tx.execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("record");
            }
            tx
                .execute_batch(
                    "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                       VALUES ('alt', 'Alt', 'alt@beispiel.example', 'imap');
                     INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am, mit_signatur)
                       VALUES ('e', 'alt', 'neu', 'Hallo', 1, 1);
                     INSERT INTO entwurf_dateien (id, entwurf_id, stelle, dateiname, medientyp, inhalt)
                       VALUES ('d1', 'e', 1, 'a.pdf', 'application/pdf', x'25504446');",
                )
                .expect("existing data");
            tx.commit().expect("commit");
        }

        let mut s = Store::open(&path).expect("migrate");
        let draft = s.draft("e").expect("read").expect("present");
        assert_eq!(draft.fields.html, None, "old drafts stay plain text");
        assert_eq!(draft.fields.text, "Hallo");
        assert!(draft.fields.with_signature);
        assert!(draft.has_attachment);
        assert_eq!(s.draft_files("e").expect("files").len(), 1);
        assert!(s.draft_images("e").expect("images").is_empty());
        assert_eq!(s.formatted("alt").expect("read"), Some(true));
        assert!(s.write_formatted("alt", false).expect("write"));
        assert_eq!(s.formatted("alt").expect("read"), Some(false));
        assert_eq!(s.formatted("weg").expect("read"), None);

        // An image in the text is not an attachment, and stored twice it stays one.
        let image = crate::DraftImage {
            content_id: "bild.1@rustymail".into(),
            filename: "a.png".into(),
            media_type: "image/png".into(),
            content: vec![1, 2, 3],
        };
        assert!(
            s.add_draft_images("e", &[image.clone(), image.clone()])
                .expect("store")
        );
        assert!(
            s.add_draft_images("e", std::slice::from_ref(&image))
                .expect("again")
        );
        assert_eq!(s.draft_images("e").expect("images"), vec![image]);
        assert_eq!(s.draft_files("e").expect("files").len(), 1);
        assert_eq!(s.draft_file_contents("e").expect("contents").len(), 1);
        assert!(!s.add_draft_images("gibt-es-nicht", &[]).expect("store"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
