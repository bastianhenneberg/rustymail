//! Die HTML-Signatur eines Kontos und ihre Bilder (`009_html_signatur.sql`).
//!
//! Die Klartext-Signatur liegt weiter in `konten.signatur` und wird über
//! `signatur` / `signatur_schreiben` (entwuerfe.rs) gelesen und geschrieben.
//! Hier steht, welche von beiden gilt, und alles zur HTML-Fassung.
//!
//! Bereinigt wird im Kern, nicht hier: Diese Schicht schreibt, was sie
//! bekommt.

use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// Was zur Signatur eines Kontos gespeichert ist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureRow {
    /// `text` oder `html`.
    pub kind: String,
    pub text: Option<String>,
    pub html: Option<String>,
}

/// Ein Bild der HTML-Signatur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureImageRow {
    /// Ohne spitze Klammern.
    pub content_id: String,
    pub filename: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

impl Store {
    /// `None`, wenn es das Konto nicht gibt.
    pub fn signature_row(&self, account_id: &str) -> Result<Option<SignatureRow>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT signatur_art, signatur, signatur_html FROM konten WHERE id = ?1",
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

    /// Wie neue Mails des Kontos beginnen: formatiert oder als Klartext
    /// (`010_formatiert.sql`). `None`, wenn es das Konto nicht gibt.
    pub fn formatted(&self, account_id: &str) -> Result<Option<bool>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT formatiert FROM konten WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// `false`, wenn es das Konto nicht gibt.
    pub fn write_formatted(&self, account_id: &str, formatted: bool) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE konten SET formatiert = ?2 WHERE id = ?1",
            params![account_id, formatted],
        )? > 0)
    }

    /// Welche Signatur gilt: `text` oder `html`. `false`, wenn es das Konto
    /// nicht gibt.
    pub fn write_signature_kind(&self, account_id: &str, kind: &str) -> Result<bool> {
        Ok(self.connection().execute(
            "UPDATE konten SET signatur_art = ?2 WHERE id = ?1",
            params![account_id, kind],
        )? > 0)
    }

    /// Ersetzt die HTML-Signatur samt allen Bildern in einem Zug und stellt
    /// das Konto auf `html`. Bilder, die nicht mehr mitkommen, sind danach
    /// weg. `false`, wenn es das Konto nicht gibt.
    pub fn write_signature_html(
        &mut self,
        account_id: &str,
        html: Option<&str>,
        images: &[SignatureImageRow],
    ) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let existing = tx.execute(
            "UPDATE konten SET signatur_html = ?2, signatur_art = 'html' WHERE id = ?1",
            params![account_id, html],
        )? > 0;
        if existing {
            tx.execute(
                "DELETE FROM signatur_bilder WHERE konto_id = ?1",
                [account_id],
            )?;
            for (stelle, image) in images.iter().enumerate() {
                tx.execute(
                    "INSERT INTO signatur_bilder
                        (konto_id, content_id, stelle, dateiname, medientyp, inhalt)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        account_id,
                        image.content_id,
                        stelle as i64,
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
            "SELECT content_id, dateiname, medientyp, inhalt
             FROM signatur_bilder WHERE konto_id = ?1 ORDER BY stelle",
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
        let s = Store::in_memory().expect("Datenbank");
        s.write_account(&AccountRow {
            id: "k1".into(),
            label: "Arbeit".into(),
            address: "ich@beispiel.de".into(),
            protocol: "imap".into(),
            server_access_json: None,
            keyring_id: None,
            last_checked_at: None,
            health: None,
            sender_name: None,
        })
        .expect("Konto");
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
        let row = s.signature_row("k1").expect("lesen").expect("da");
        assert_eq!(row.kind, "text");
        assert_eq!(row.html, None);
        assert_eq!(s.signature_row("gibtesnicht").expect("lesen"), None);
    }

    #[test]
    fn html_replaces_the_images_and_keeps_the_text() {
        let mut s = store_with_account();
        s.write_signature("k1", Some("Gruss")).expect("Text");
        assert!(
            s.write_signature_html("k1", Some("<p>a</p>"), &[image("a"), image("b")])
                .expect("html")
        );
        assert!(
            s.write_signature_html("k1", Some("<p>b</p>"), &[image("b")])
                .expect("html")
        );
        let row = s.signature_row("k1").expect("lesen").expect("da");
        assert_eq!(row.kind, "html");
        assert_eq!(row.html.as_deref(), Some("<p>b</p>"));
        assert_eq!(row.text.as_deref(), Some("Gruss"), "Text bleibt");
        let images = s.signature_images("k1").expect("Bilder");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].content_id, "b");

        assert!(s.write_signature_kind("k1", "text").expect("Art"));
        assert_eq!(
            s.signature_row("k1").expect("lesen").expect("da").kind,
            "text"
        );
        assert!(
            s.write_signature_kind("k1", "bunt").is_err(),
            "nur text oder html"
        );
    }

    #[test]
    fn the_images_go_with_the_account() {
        let mut s = store_with_account();
        s.write_signature_html("k1", Some("<p>a</p>"), &[image("a")])
            .expect("html");
        assert!(s.delete_account("k1").expect("löschen"));
        let remaining: i64 = s
            .connection()
            .query_row("SELECT count(*) FROM signatur_bilder", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(remaining, 0);
    }

    /// Eine Datenbank, die vor Fassung 9 eine Klartext-Signatur hatte, hat
    /// sie danach unverändert — und gilt weiter als Text.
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
        std::fs::create_dir_all(&dir).expect("Verzeichnis");
        let path = dir.join("alt.sqlite");
        {
            // Der Stand vor Fassung 9, gebaut aus den Wanderungen selbst.
            let mut connection = rusqlite::Connection::open(&path).expect("öffnen");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            let tx = connection.transaction().expect("Zweig");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "009_html_signatur")
            {
                tx.execute_batch(sql).expect(name);
                tx.execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            tx.execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll, signatur)
                     VALUES ('alt', 'Alt', 'alt@beispiel.de', 'imap', 'Viele Grüße\nBastian')",
                [],
            )
            .expect("Konto");
            tx.execute(
                "INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am)
                     VALUES ('e', 'alt', 'neu', 'Hallo\n\n-- \nViele Grüße', 1)",
                [],
            )
            .expect("Entwurf");
            tx.commit().expect("fertig");
        }

        let s = Store::open(&path).expect("wandern");
        let row = s.signature_row("alt").expect("lesen").expect("da");
        assert_eq!(row.kind, "text");
        assert_eq!(row.text.as_deref(), Some("Viele Grüße\nBastian"));
        assert_eq!(row.html, None);
        assert!(s.signature_images("alt").expect("Bilder").is_empty());
        let draft = s.draft("e").expect("lesen").expect("da");
        assert!(
            !draft.fields.with_signature,
            "alte Entwürfe tragen sie im Text"
        );
        assert_eq!(draft.fields.text, "Hallo\n\n-- \nViele Grüße");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Eine Datenbank im Stand vor Fassung 10 (a5d072d): Ihr Klartext-Entwurf
    /// bleibt Klartext, seine Anhänge bleiben Anhänge, und das Konto schreibt
    /// danach formatiert.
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
        std::fs::create_dir_all(&dir).expect("Verzeichnis");
        let path = dir.join("alt.sqlite");
        {
            let mut connection = rusqlite::Connection::open(&path).expect("öffnen");
            connection
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            let tx = connection.transaction().expect("Zweig");
            for (name, sql) in crate::MIGRATIONS
                .iter()
                .take_while(|(name, _)| *name != "010_formatiert")
            {
                tx.execute_batch(sql).expect(name);
                tx.execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            tx
                .execute_batch(
                    "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                       VALUES ('alt', 'Alt', 'alt@beispiel.de', 'imap');
                     INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am, mit_signatur)
                       VALUES ('e', 'alt', 'neu', 'Hallo', 1, 1);
                     INSERT INTO entwurf_dateien (id, entwurf_id, stelle, dateiname, medientyp, inhalt)
                       VALUES ('d1', 'e', 1, 'a.pdf', 'application/pdf', x'25504446');",
                )
                .expect("Bestand");
            tx.commit().expect("fertig");
        }

        let mut s = Store::open(&path).expect("wandern");
        let draft = s.draft("e").expect("lesen").expect("da");
        assert_eq!(draft.fields.html, None, "alte Entwürfe bleiben Klartext");
        assert_eq!(draft.fields.text, "Hallo");
        assert!(draft.fields.with_signature);
        assert!(draft.has_attachment);
        assert_eq!(s.draft_files("e").expect("Dateien").len(), 1);
        assert!(s.draft_images("e").expect("Bilder").is_empty());
        assert_eq!(s.formatted("alt").expect("lesen"), Some(true));
        assert!(s.write_formatted("alt", false).expect("schreiben"));
        assert_eq!(s.formatted("alt").expect("lesen"), Some(false));
        assert_eq!(s.formatted("weg").expect("lesen"), None);

        // Ein Bild im Text ist kein Anhang, und doppelt abgelegt bleibt es eines.
        let image = crate::DraftImage {
            content_id: "bild.1@rustymail".into(),
            filename: "a.png".into(),
            media_type: "image/png".into(),
            content: vec![1, 2, 3],
        };
        assert!(
            s.add_draft_images("e", &[image.clone(), image.clone()])
                .expect("ablegen")
        );
        assert!(
            s.add_draft_images("e", std::slice::from_ref(&image))
                .expect("nochmal")
        );
        assert_eq!(s.draft_images("e").expect("Bilder"), vec![image]);
        assert_eq!(s.draft_files("e").expect("Dateien").len(), 1);
        assert_eq!(s.draft_file_contents("e").expect("Inhalte").len(), 1);
        assert!(!s.add_draft_images("gibt-es-nicht", &[]).expect("ablegen"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
