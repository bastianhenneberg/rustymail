//! Einstellung und Einwilligungen des Postfachassistenten (siehe
//! `schema/016_assistent.sql`). Was die Werte bedeuten, legt der Kern fest.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// Eine eingerichtete Quelle, roh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quellzeile {
    pub kennung: String,
    pub art: String,
    pub adresse: Option<String>,
    pub modell: Option<String>,
}

fn quellzeile(zeile: &rusqlite::Row<'_>) -> rusqlite::Result<Quellzeile> {
    Ok(Quellzeile {
        kennung: zeile.get(0)?,
        art: zeile.get(1)?,
        adresse: zeile.get(2)?,
        modell: zeile.get(3)?,
    })
}

impl Speicher {
    /// Die gewählte Quelle; `None`: aus (oder nie eingestellt).
    pub fn assistent_gewaehlt(&self) -> Ergebnis<Option<Quellzeile>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT q.kennung, q.art, q.adresse, q.modell
                 FROM assistent a JOIN assistent_quellen q ON q.kennung = a.gewaehlt
                 WHERE a.id = 1",
                [],
                quellzeile,
            )
            .optional()?)
    }

    pub fn assistent_quelle(&self, kennung: &str) -> Ergebnis<Option<Quellzeile>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT kennung, art, adresse, modell FROM assistent_quellen WHERE kennung = ?1",
                params![kennung],
                quellzeile,
            )
            .optional()?)
    }

    pub fn assistent_quelle_sichern(&self, zeile: &Quellzeile) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO assistent_quellen (kennung, art, adresse, modell) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (kennung) DO UPDATE SET
                 art = excluded.art, adresse = excluded.adresse, modell = excluded.modell",
            params![zeile.kennung, zeile.art, zeile.adresse, zeile.modell],
        )?;
        Ok(())
    }

    /// Wählt eine eingerichtete Quelle; `None` schaltet aus.
    pub fn assistent_waehlen(&self, kennung: Option<&str>) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO assistent (id, gewaehlt) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET gewaehlt = excluded.gewaehlt",
            params![kennung],
        )?;
        Ok(())
    }

    /// Seit wann (ms seit 1970) das Konto eingewilligt hat; `None`: nicht.
    pub fn assistent_einwilligung(&self, konto_id: &str) -> Ergebnis<Option<i64>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT seit FROM assistent_konten WHERE konto_id = ?1",
                params![konto_id],
                |zeile| zeile.get(0),
            )
            .optional()?)
    }

    /// Einwilligen. Zweimal einwilligen behält den ersten Zeitpunkt.
    pub fn assistent_einwilligen(&self, konto_id: &str, seit_ms: i64) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO assistent_konten (konto_id, seit) VALUES (?1, ?2)
             ON CONFLICT (konto_id) DO NOTHING",
            params![konto_id, seit_ms],
        )?;
        Ok(())
    }

    pub fn assistent_einwilligung_entziehen(&self, konto_id: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "DELETE FROM assistent_konten WHERE konto_id = ?1",
            params![konto_id],
        )?;
        Ok(())
    }

    /// Entzieht allen Konten die Einwilligung (das Ziel der Mails wechselt).
    pub fn assistent_einwilligungen_entziehen(&self) -> Ergebnis<()> {
        self.verbindung()
            .execute("DELETE FROM assistent_konten", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mit_konto() -> Speicher {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        speicher
            .verbindung()
            .execute(
                "INSERT INTO konten (id, beschriftung, adresse, protokoll)
                 VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
                [],
            )
            .expect("Konto");
        speicher
    }

    #[test]
    fn quellen_bleiben_und_eine_ist_gewaehlt() {
        let speicher = mit_konto();
        assert_eq!(speicher.assistent_gewaehlt().expect("lesen"), None);
        let ollama = Quellzeile {
            kennung: "ollama".into(),
            art: "ollama".into(),
            adresse: Some("http://127.0.0.1:11434".into()),
            modell: Some("llama3.1:8b".into()),
        };
        speicher.assistent_quelle_sichern(&ollama).expect("sichern");
        assert_eq!(speicher.assistent_gewaehlt().expect("lesen"), None);
        speicher.assistent_waehlen(Some("ollama")).expect("wählen");
        assert_eq!(
            speicher.assistent_gewaehlt().expect("lesen"),
            Some(ollama.clone())
        );

        // Mehrere Einträge einer späteren Art, je mit eigener Kennung, ohne
        // neue Wanderung.
        for (kennung, adresse) in [
            ("or", "https://openrouter.ai/api/v1"),
            (
                "gem",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
        ] {
            speicher
                .assistent_quelle_sichern(&Quellzeile {
                    kennung: kennung.into(),
                    art: "openai_kompatibel".into(),
                    adresse: Some(adresse.into()),
                    modell: Some("m".into()),
                })
                .expect("sichern");
        }
        speicher.assistent_waehlen(Some("gem")).expect("wählen");
        assert_eq!(
            speicher.assistent_gewaehlt().expect("lesen").map(|z| z.art),
            Some("openai_kompatibel".into())
        );
        // Die Ollama-Angaben bleiben, auch wenn anderes gewählt ist.
        assert_eq!(
            speicher.assistent_quelle("ollama").expect("lesen"),
            Some(ollama)
        );

        speicher.assistent_waehlen(None).expect("aus");
        assert_eq!(speicher.assistent_gewaehlt().expect("lesen"), None);
        // Nur eingerichtete Quellen sind wählbar.
        assert!(speicher.assistent_waehlen(Some("gibt-es-nicht")).is_err());
        // Wird die gewählte Quelle entfernt, ist der Assistent aus.
        speicher.assistent_waehlen(Some("or")).expect("wählen");
        speicher
            .verbindung()
            .execute("DELETE FROM assistent_quellen WHERE kennung = 'or'", [])
            .expect("weg");
        assert_eq!(speicher.assistent_gewaehlt().expect("lesen"), None);
    }

    #[test]
    fn einwilligung_je_konto_und_weg_mit_dem_konto() {
        let speicher = mit_konto();
        assert_eq!(speicher.assistent_einwilligung("k1").expect("lesen"), None);
        speicher.assistent_einwilligen("k1", 1_000).expect("ja");
        speicher
            .assistent_einwilligen("k1", 2_000)
            .expect("nochmal");
        assert_eq!(
            speicher.assistent_einwilligung("k1").expect("lesen"),
            Some(1_000)
        );
        speicher
            .assistent_einwilligung_entziehen("k1")
            .expect("nein");
        assert_eq!(speicher.assistent_einwilligung("k1").expect("lesen"), None);

        speicher.assistent_einwilligen("k1", 3_000).expect("ja");
        speicher
            .verbindung()
            .execute("DELETE FROM konten WHERE id = 'k1'", [])
            .expect("Konto weg");
        let uebrig: i64 = speicher
            .verbindung()
            .query_row("SELECT count(*) FROM assistent_konten", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(uebrig, 0);
        // Für ein Konto, das es nicht gibt, keine Einwilligung.
        assert!(speicher.assistent_einwilligen("gibt-es-nicht", 1).is_err());
    }
}
