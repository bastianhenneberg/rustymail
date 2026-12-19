//! Mit wem ein Gespräch geführt wird — für das Absenderbild der Mailliste.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// So viel vom Anfang einer Mail reicht für ihre Kopfzeilen. Der Rest sind
/// Anhänge, und die würde SQLite sonst je Listenzeile ganz lesen.
const KOPF_HOECHSTENS: u32 = 64 * 1024;

/// Wer eine Nachricht geschickt hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absenderzeile {
    pub name: Option<String>,
    pub adresse: String,
    /// Der Anfang der Rohfassung — nur bei Bestand von vor Fassung 11, der
    /// noch nicht nachgetragen ist. Damals hat der Abgleich keine Namen
    /// abgelegt.
    pub kopf: Option<Vec<u8>>,
}

/// An wen eine Nachricht ging, als JSON — oder, wo das noch nicht abgelegt
/// ist, der Anfang ihrer Rohfassung. Beides `None`: nicht bekannt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Empfaengerzeile {
    pub empfaenger: Option<String>,
    pub kopf: Option<Vec<u8>>,
}

impl Speicher {
    /// Die Absender eines Gesprächs ausser `eigene_adresse`, jeder einmal,
    /// der letzte zuerst. Mit `ordner_id` nur aus diesem Ordner, sonst aus
    /// dem ganzen Konto. Höchstens zehn: Mehr Namen fasst keine Zeile.
    pub fn fremde_absender(
        &self,
        konto_id: &str,
        ordner_id: Option<&str>,
        thread_schluessel: &str,
        eigene_adresse: &str,
    ) -> Ergebnis<Vec<Absenderzeile>> {
        // `+`: Über das Gespräch sind es eine Handvoll Zeilen, über den
        // Ordner liefe SQLite ihn ganz ab (wie in `suche.rs`). Die
        // Rohfassungen kommen erst nach dem Gruppieren dazu, sonst läse es
        // auch die der älteren Mails. `id` ist neben `max()` die der neuesten.
        let absender = self
            .verbindung()
            .prepare_cached(
                "SELECT n.von_name, n.von_adresse,
                        CASE WHEN n.von_name IS NULL AND n.empfaenger IS NULL
                             THEN substr(k.roh, 1, ?5) END
                 FROM (SELECT id, max(gesendet_am) AS am FROM nachrichten
                       WHERE thread_schluessel = ?1 AND +konto_id = ?2
                         AND (?3 IS NULL OR +ordner_id = ?3)
                         AND trim(von_adresse) <> ''
                         AND lower(trim(von_adresse)) <> lower(trim(?4))
                       GROUP BY lower(trim(von_adresse))
                       ORDER BY am DESC LIMIT 10) letzte
                 JOIN nachrichten n ON n.id = letzte.id
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 ORDER BY letzte.am DESC",
            )?
            .query_map(
                params![
                    thread_schluessel,
                    konto_id,
                    ordner_id,
                    eigene_adresse,
                    KOPF_HOECHSTENS
                ],
                |zeile| {
                    Ok(Absenderzeile {
                        name: zeile.get(0)?,
                        adresse: zeile.get(1)?,
                        kopf: zeile.get(2)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(absender)
    }

    /// An wen die neueste Nachricht eines Gesprächs in einem Ordner ging.
    pub fn empfaenger_der_neuesten(
        &self,
        ordner_id: &str,
        thread_schluessel: &str,
    ) -> Ergebnis<Empfaengerzeile> {
        let zeile = self
            .verbindung()
            .prepare_cached(
                "SELECT n.empfaenger,
                        CASE WHEN n.empfaenger IS NULL THEN substr(k.roh, 1, ?3) END
                 FROM nachrichten n
                 LEFT JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.thread_schluessel = ?1 AND +n.ordner_id = ?2
                 ORDER BY n.gesendet_am DESC LIMIT 1",
            )?
            .query_row(
                params![thread_schluessel, ordner_id, KOPF_HOECHSTENS],
                |zeile| {
                    Ok(Empfaengerzeile {
                        empfaenger: zeile.get(0)?,
                        kopf: zeile.get(1)?,
                    })
                },
            )
            .optional()?;
        Ok(zeile.unwrap_or_default())
    }

    /// Bestand von vor Fassung 11, dessen Rohfassung da ist: Kennung,
    /// Absenderadresse und der Anfang der Mail, neueste zuerst.
    pub fn ohne_empfaenger(&self, anzahl: u32) -> Ergebnis<Vec<(String, String, Vec<u8>)>> {
        let zeilen = self
            .verbindung()
            .prepare(
                "SELECT n.id, n.von_adresse, substr(k.roh, 1, ?2) FROM nachrichten n
                 JOIN koerper k ON k.nachricht_id = n.id
                 WHERE n.empfaenger IS NULL AND k.roh IS NOT NULL
                 ORDER BY n.gesendet_am DESC LIMIT ?1",
            )?
            .query_map(params![anzahl, KOPF_HOECHSTENS], |zeile| {
                Ok((zeile.get(0)?, zeile.get(1)?, zeile.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(zeilen)
    }

    /// Trägt Empfänger und Absendernamen nach, wo sie fehlen. Was der
    /// Abgleich abgelegt hat, bleibt.
    pub fn empfaenger_nachtragen(
        &self,
        nachricht_id: &str,
        empfaenger: &str,
        von_name: Option<&str>,
    ) -> Ergebnis<()> {
        self.verbindung()
            .prepare_cached(
                "UPDATE nachrichten SET empfaenger = ?2, von_name = coalesce(von_name, ?3)
                 WHERE id = ?1 AND empfaenger IS NULL",
            )?
            .execute(params![nachricht_id, empfaenger, von_name])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BESTAND: &str = "
        INSERT INTO konten (id, beschriftung, adresse, protokoll)
          VALUES ('k', 'Ich', 'ich@beispiel.de', 'imap');
        INSERT INTO ordner (id, konto_id, pfad) VALUES ('k/Sent', 'k', 'Sent');
        INSERT INTO nachrichten (id, konto_id, ordner_id, server_kennung, thread_schluessel,
                                 betreff, von_adresse, gesendet_am, koerper_geholt)
          VALUES ('geholt', 'k', 'k/Sent', '1', 't1', 'Eins', 'ich@beispiel.de', 1, 1),
                 ('offen', 'k', 'k/Sent', '2', 't2', 'Zwei', 'ich@beispiel.de', 2, 0);
        INSERT INTO koerper (nachricht_id, text, roh)
          VALUES ('geholt', 'Hallo', CAST('To: eva@beispiel.de' AS BLOB));";

    /// Eine Datenbank im Stand vor Fassung 11: Alles bleibt, die Empfänger
    /// sind erst unbekannt, und nachgetragen wird nur, was sich lesen lässt.
    /// Ein zweites Öffnen wandert nicht noch einmal.
    #[test]
    fn die_wanderung_011_laesst_den_bestand_stehen() {
        let verzeichnis =
            std::env::temp_dir().join(format!("rm-wanderung-011-{}", std::process::id()));
        std::fs::create_dir_all(&verzeichnis).expect("Verzeichnis");
        let pfad = verzeichnis.join("alt.sqlite");
        {
            let verbindung = rusqlite::Connection::open(&pfad).expect("öffnen");
            verbindung
                .execute_batch(
                    "CREATE TABLE wanderungen (name TEXT PRIMARY KEY,
                                               gelaufen_am INTEGER NOT NULL) STRICT;",
                )
                .expect("Tabelle");
            for (name, sql) in crate::WANDERUNGEN
                .iter()
                .take_while(|(name, _)| *name != "011_empfaenger")
            {
                verbindung.execute_batch(sql).expect(name);
                verbindung
                    .execute("INSERT INTO wanderungen VALUES (?1, 0)", [name])
                    .expect("vermerken");
            }
            verbindung.execute_batch(BESTAND).expect("Bestand");
        }

        let s = Speicher::oeffnen(&pfad).expect("wandern");
        let liste = s.threads("k/Sent", None, 10).expect("Liste");
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0].betreff, "Zwei");
        assert_eq!(
            s.empfaenger_der_neuesten("k/Sent", "t2").expect("lesen"),
            Empfaengerzeile::default()
        );
        let offen = s.ohne_empfaenger(10).expect("offen");
        assert_eq!(offen.len(), 1, "ohne Rohfassung ist nichts nachzutragen");
        assert_eq!(offen[0].0, "geholt");
        assert_eq!(offen[0].2, b"To: eva@beispiel.de");

        s.empfaenger_nachtragen("geholt", "[[],[]]", Some("Ich"))
            .expect("nachtragen");
        s.empfaenger_nachtragen("geholt", "anders", Some("Anders"))
            .expect("zweiter Versuch");
        assert!(s.ohne_empfaenger(10).expect("offen").is_empty());
        drop(s);

        let s = Speicher::oeffnen(&pfad).expect("noch einmal öffnen");
        let zeile = s.empfaenger_der_neuesten("k/Sent", "t1").expect("lesen");
        assert_eq!(
            zeile.empfaenger.as_deref(),
            Some("[[],[]]"),
            "der erste gilt"
        );
        assert_eq!(zeile.kopf, None, "die Rohfassung wird nicht mehr gelesen");
        drop(s);
        let _ = std::fs::remove_dir_all(&verzeichnis);
    }
}
