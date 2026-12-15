//! Die HTML-Signatur eines Kontos und ihre Bilder (`009_html_signatur.sql`).
//!
//! Die Klartext-Signatur liegt weiter in `konten.signatur` und wird über
//! `signatur` / `signatur_schreiben` (entwuerfe.rs) gelesen und geschrieben.
//! Hier steht, welche von beiden gilt, und alles zur HTML-Fassung.
//!
//! Bereinigt wird im Kern, nicht hier: Diese Schicht schreibt, was sie
//! bekommt.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// Was zur Signatur eines Kontos gespeichert ist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signaturzeile {
    /// `text` oder `html`.
    pub art: String,
    pub text: Option<String>,
    pub html: Option<String>,
}

/// Ein Bild der HTML-Signatur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signaturbildzeile {
    /// Ohne spitze Klammern.
    pub content_id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

impl Speicher {
    /// `None`, wenn es das Konto nicht gibt.
    pub fn signaturzeile(&self, konto_id: &str) -> Ergebnis<Option<Signaturzeile>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT signatur_art, signatur, signatur_html FROM konten WHERE id = ?1",
                [konto_id],
                |zeile| {
                    Ok(Signaturzeile {
                        art: zeile.get(0)?,
                        text: zeile.get(1)?,
                        html: zeile.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Wie neue Mails des Kontos beginnen: formatiert oder als Klartext
    /// (`010_formatiert.sql`). `None`, wenn es das Konto nicht gibt.
    pub fn formatiert(&self, konto_id: &str) -> Ergebnis<Option<bool>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT formatiert FROM konten WHERE id = ?1",
                [konto_id],
                |zeile| zeile.get(0),
            )
            .optional()?)
    }

    /// `false`, wenn es das Konto nicht gibt.
    pub fn formatiert_schreiben(&self, konto_id: &str, formatiert: bool) -> Ergebnis<bool> {
        Ok(self.verbindung().execute(
            "UPDATE konten SET formatiert = ?2 WHERE id = ?1",
            params![konto_id, formatiert],
        )? > 0)
    }

    /// Welche Signatur gilt: `text` oder `html`. `false`, wenn es das Konto
    /// nicht gibt.
    pub fn signatur_art_schreiben(&self, konto_id: &str, art: &str) -> Ergebnis<bool> {
        Ok(self.verbindung().execute(
            "UPDATE konten SET signatur_art = ?2 WHERE id = ?1",
            params![konto_id, art],
        )? > 0)
    }

    /// Ersetzt die HTML-Signatur samt allen Bildern in einem Zug und stellt
    /// das Konto auf `html`. Bilder, die nicht mehr mitkommen, sind danach
    /// weg. `false`, wenn es das Konto nicht gibt.
    pub fn signatur_html_schreiben(
        &mut self,
        konto_id: &str,
        html: Option<&str>,
        bilder: &[Signaturbildzeile],
    ) -> Ergebnis<bool> {
        let zweig = self.verbindung.transaction()?;
        let da = zweig.execute(
            "UPDATE konten SET signatur_html = ?2, signatur_art = 'html' WHERE id = ?1",
            params![konto_id, html],
        )? > 0;
        if da {
            zweig.execute(
                "DELETE FROM signatur_bilder WHERE konto_id = ?1",
                [konto_id],
            )?;
            for (stelle, bild) in bilder.iter().enumerate() {
                zweig.execute(
                    "INSERT INTO signatur_bilder
                        (konto_id, content_id, stelle, dateiname, medientyp, inhalt)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        konto_id,
                        bild.content_id,
                        stelle as i64,
                        bild.dateiname,
                        bild.medientyp,
                        bild.inhalt,
                    ],
                )?;
            }
        }
        zweig.commit()?;
        Ok(da)
    }

    pub fn signatur_bilder(&self, konto_id: &str) -> Ergebnis<Vec<Signaturbildzeile>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT content_id, dateiname, medientyp, inhalt
             FROM signatur_bilder WHERE konto_id = ?1 ORDER BY stelle",
        )?;
        Ok(abfrage
            .query_map([konto_id], |zeile| {
                Ok(Signaturbildzeile {
                    content_id: zeile.get(0)?,
                    dateiname: zeile.get(1)?,
                    medientyp: zeile.get(2)?,
                    inhalt: zeile.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KontoZeile;

    fn speicher_mit_konto() -> Speicher {
        let s = Speicher::fluechtig().expect("Datenbank");
        s.konto_schreiben(&KontoZeile {
            id: "k1".into(),
            beschriftung: "Arbeit".into(),
            adresse: "ich@beispiel.de".into(),
            protokoll: "imap".into(),
            zugang_json: None,
            tresor_kennung: None,
            zuletzt_geprueft_am: None,
            gesundheit: None,
            absendername: None,
        })
        .expect("Konto");
        s
    }

    fn bild(cid: &str) -> Signaturbildzeile {
        Signaturbildzeile {
            content_id: cid.into(),
            dateiname: "logo.png".into(),
            medientyp: "image/png".into(),
            inhalt: vec![1, 2, 3],
        }
    }

    #[test]
    fn ein_neues_konto_hat_eine_textsignatur() {
        let s = speicher_mit_konto();
        let zeile = s.signaturzeile("k1").expect("lesen").expect("da");
        assert_eq!(zeile.art, "text");
        assert_eq!(zeile.html, None);
        assert_eq!(s.signaturzeile("gibtesnicht").expect("lesen"), None);
    }

    #[test]
    fn html_ersetzt_die_bilder_und_laesst_den_text_stehen() {
        let mut s = speicher_mit_konto();
        s.signatur_schreiben("k1", Some("Gruss")).expect("Text");
        assert!(
            s.signatur_html_schreiben("k1", Some("<p>a</p>"), &[bild("a"), bild("b")])
                .expect("html")
        );
        assert!(
            s.signatur_html_schreiben("k1", Some("<p>b</p>"), &[bild("b")])
                .expect("html")
        );
        let zeile = s.signaturzeile("k1").expect("lesen").expect("da");
        assert_eq!(zeile.art, "html");
        assert_eq!(zeile.html.as_deref(), Some("<p>b</p>"));
        assert_eq!(zeile.text.as_deref(), Some("Gruss"), "Text bleibt");
        let bilder = s.signatur_bilder("k1").expect("Bilder");
        assert_eq!(bilder.len(), 1);
        assert_eq!(bilder[0].content_id, "b");

        assert!(s.signatur_art_schreiben("k1", "text").expect("Art"));
        assert_eq!(
            s.signaturzeile("k1").expect("lesen").expect("da").art,
            "text"
        );
        assert!(
            s.signatur_art_schreiben("k1", "bunt").is_err(),
            "nur text oder html"
        );
    }

    #[test]
    fn die_bilder_gehen_mit_dem_konto() {
        let mut s = speicher_mit_konto();
        s.signatur_html_schreiben("k1", Some("<p>a</p>"), &[bild("a")])
            .expect("html");
        assert!(s.konto_loeschen("k1").expect("löschen"));
        let rest: i64 = s
            .verbindung()
            .query_row("SELECT count(*) FROM signatur_bilder", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(rest, 0);
    }

    /// Eine Datenbank, die vor Fassung 9 eine Klartext-Signatur hatte, hat
    /// sie danach unverändert — und gilt weiter als Text.
    #[test]
    fn die_wanderung_laesst_eine_klartext_signatur_stehen() {
        let verzeichnis = std::env::temp_dir().join(format!(
            "rm-wanderung-009-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&verzeichnis).expect("Verzeichnis");
        let pfad = verzeichnis.join("alt.sqlite");
        {
            // Der Stand vor Fassung 9, gebaut aus den Wanderungen selbst.
            let mut verbindung = rusqlite::Connection::open(&pfad).expect("öffnen");
            verbindung
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            let zweig = verbindung.transaction().expect("Zweig");
            for (name, sql) in crate::WANDERUNGEN
                .iter()
                .take_while(|(name, _)| *name != "009_html_signatur")
            {
                zweig.execute_batch(sql).expect(name);
                zweig
                    .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            zweig
                .execute(
                    "INSERT INTO konten (id, beschriftung, adresse, protokoll, signatur)
                     VALUES ('alt', 'Alt', 'alt@beispiel.de', 'imap', 'Viele Grüße\nBastian')",
                    [],
                )
                .expect("Konto");
            zweig
                .execute(
                    "INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am)
                     VALUES ('e', 'alt', 'neu', 'Hallo\n\n-- \nViele Grüße', 1)",
                    [],
                )
                .expect("Entwurf");
            zweig.commit().expect("fertig");
        }

        let s = Speicher::oeffnen(&pfad).expect("wandern");
        let zeile = s.signaturzeile("alt").expect("lesen").expect("da");
        assert_eq!(zeile.art, "text");
        assert_eq!(zeile.text.as_deref(), Some("Viele Grüße\nBastian"));
        assert_eq!(zeile.html, None);
        assert!(s.signatur_bilder("alt").expect("Bilder").is_empty());
        let entwurf = s.entwurf("e").expect("lesen").expect("da");
        assert!(
            !entwurf.felder.mit_signatur,
            "alte Entwürfe tragen sie im Text"
        );
        assert_eq!(entwurf.felder.text, "Hallo\n\n-- \nViele Grüße");
        drop(s);
        let _ = std::fs::remove_dir_all(&verzeichnis);
    }

    /// Eine Datenbank im Stand vor Fassung 10 (a5d072d): Ihr Klartext-Entwurf
    /// bleibt Klartext, seine Anhänge bleiben Anhänge, und das Konto schreibt
    /// danach formatiert.
    #[test]
    fn die_wanderung_010_laesst_alte_entwuerfe_klartext() {
        let verzeichnis = std::env::temp_dir().join(format!(
            "rm-wanderung-010-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&verzeichnis).expect("Verzeichnis");
        let pfad = verzeichnis.join("alt.sqlite");
        {
            let mut verbindung = rusqlite::Connection::open(&pfad).expect("öffnen");
            verbindung
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            let zweig = verbindung.transaction().expect("Zweig");
            for (name, sql) in crate::WANDERUNGEN
                .iter()
                .take_while(|(name, _)| *name != "010_formatiert")
            {
                zweig.execute_batch(sql).expect(name);
                zweig
                    .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            zweig
                .execute_batch(
                    "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                       VALUES ('alt', 'Alt', 'alt@beispiel.de', 'imap');
                     INSERT INTO entwuerfe (id, konto_id, art, text, geaendert_am, mit_signatur)
                       VALUES ('e', 'alt', 'neu', 'Hallo', 1, 1);
                     INSERT INTO entwurf_dateien (id, entwurf_id, stelle, dateiname, medientyp, inhalt)
                       VALUES ('d1', 'e', 1, 'a.pdf', 'application/pdf', x'25504446');",
                )
                .expect("Bestand");
            zweig.commit().expect("fertig");
        }

        let mut s = Speicher::oeffnen(&pfad).expect("wandern");
        let entwurf = s.entwurf("e").expect("lesen").expect("da");
        assert_eq!(entwurf.felder.html, None, "alte Entwürfe bleiben Klartext");
        assert_eq!(entwurf.felder.text, "Hallo");
        assert!(entwurf.felder.mit_signatur);
        assert!(entwurf.hat_anhang);
        assert_eq!(s.entwurf_dateien("e").expect("Dateien").len(), 1);
        assert!(s.entwurf_bilder("e").expect("Bilder").is_empty());
        assert_eq!(s.formatiert("alt").expect("lesen"), Some(true));
        assert!(s.formatiert_schreiben("alt", false).expect("schreiben"));
        assert_eq!(s.formatiert("alt").expect("lesen"), Some(false));
        assert_eq!(s.formatiert("weg").expect("lesen"), None);

        // Ein Bild im Text ist kein Anhang, und doppelt abgelegt bleibt es eines.
        let bild = crate::Entwurfsbild {
            content_id: "bild.1@rustymail".into(),
            dateiname: "a.png".into(),
            medientyp: "image/png".into(),
            inhalt: vec![1, 2, 3],
        };
        assert!(
            s.entwurf_bilder_dazu("e", &[bild.clone(), bild.clone()])
                .expect("ablegen")
        );
        assert!(
            s.entwurf_bilder_dazu("e", std::slice::from_ref(&bild))
                .expect("nochmal")
        );
        assert_eq!(s.entwurf_bilder("e").expect("Bilder"), vec![bild]);
        assert_eq!(s.entwurf_dateien("e").expect("Dateien").len(), 1);
        assert_eq!(s.entwurf_dateiinhalte("e").expect("Inhalte").len(), 1);
        assert!(
            !s.entwurf_bilder_dazu("gibt-es-nicht", &[])
                .expect("ablegen")
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&verzeichnis);
    }
}
