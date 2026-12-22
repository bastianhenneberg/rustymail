//! Einstellung und Einwilligungen des Postfachassistenten (siehe
//! `schema/016_assistent.sql`). Was die Werte bedeuten, legt der Kern fest.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// Die gespeicherte Einstellung, roh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assistentzeile {
    pub quelle: String,
    pub modell: Option<String>,
    pub ollama_adresse: Option<String>,
}

impl Speicher {
    /// `None`: nie eingestellt.
    pub fn assistent(&self) -> Ergebnis<Option<Assistentzeile>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT quelle, modell, ollama_adresse FROM assistent WHERE id = 1",
                [],
                |zeile| {
                    Ok(Assistentzeile {
                        quelle: zeile.get(0)?,
                        modell: zeile.get(1)?,
                        ollama_adresse: zeile.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn assistent_sichern(&self, zeile: &Assistentzeile) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO assistent (id, quelle, modell, ollama_adresse) VALUES (1, ?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET
                 quelle = excluded.quelle,
                 modell = excluded.modell,
                 ollama_adresse = excluded.ollama_adresse",
            params![zeile.quelle, zeile.modell, zeile.ollama_adresse],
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
    fn einstellung_fehlt_bis_sie_gesichert_ist() {
        let speicher = mit_konto();
        assert_eq!(speicher.assistent().expect("lesen"), None);
        let zeile = Assistentzeile {
            quelle: "ollama".into(),
            modell: Some("llama3.1:8b".into()),
            ollama_adresse: Some("http://127.0.0.1:11434".into()),
        };
        speicher.assistent_sichern(&zeile).expect("sichern");
        assert_eq!(speicher.assistent().expect("lesen"), Some(zeile));
        // Ein Name, den diese Fassung nicht kennt, geht trotzdem hinein.
        let neu = Assistentzeile {
            quelle: "programm".into(),
            modell: None,
            ollama_adresse: Some("http://127.0.0.1:11434".into()),
        };
        speicher.assistent_sichern(&neu).expect("sichern");
        assert_eq!(speicher.assistent().expect("lesen"), Some(neu));
        let zeilen: i64 = speicher
            .verbindung()
            .query_row("SELECT count(*) FROM assistent", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(zeilen, 1);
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
