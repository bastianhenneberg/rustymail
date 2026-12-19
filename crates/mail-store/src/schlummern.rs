//! Geschlummerte Nachrichten — die Kopie auf dem Gerät von dem, was beim
//! Server im Ordner „Schlummern" liegt (siehe `schema/007_schlummern.sql`).

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// Das Präfix des Schlüsselworts, das die Weckzeit beim Server trägt.
pub const SCHLUMMER_PRAEFIX: &str = "$schlummer-";

/// Wie lange ein geweckter Eintrag die Sortierung noch hebt. Danach rutscht
/// das Gespräch auf den Platz seines Datums zurück, und die Zeile wird
/// aufgeräumt — nach einem Monat ist „wieder oben" keine Nachricht mehr.
pub const GEWECKT_HALTEN_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schlummerzeile {
    pub konto_id: String,
    pub message_id: String,
    pub thread_schluessel: String,
    pub bis: i64,
    /// Das Schlüsselwort beim Server. Leer, wenn der Server keine eigenen
    /// behält: Dann kennt nur dieses Gerät die Weckzeit — und nur dieses
    /// weckt. Ein anderes lässt das Gespräch liegen, statt zu raten.
    pub schluesselwort: String,
    pub geweckt_am: Option<i64>,
}

/// Das Schlüsselwort für eine Weckzeit in Millisekunden. Sekunden, nicht
/// Millisekunden: kürzer, und genauer weckt ohnehin niemand.
pub fn schluesselwort_fuer(bis_ms: i64) -> String {
    format!("{SCHLUMMER_PRAEFIX}{}", bis_ms.div_euclid(1000))
}

/// Liest die Weckzeit (Millisekunden) aus einer Flaggenliste, wie sie in
/// `nachrichten.flaggen` steht (durch Kommas getrennt). Groß- und
/// Kleinschreibung zählt nicht: IMAP-Schlüsselwörter sind davon unabhängig,
/// und mancher Server gibt sie anders zurück, als sie gesetzt wurden.
pub fn weckzeit_aus_flaggen(flaggen: &str) -> Option<(i64, String)> {
    flaggen.split(',').map(str::trim).find_map(|flagge| {
        let klein = flagge.to_ascii_lowercase();
        let zahl = klein.strip_prefix(SCHLUMMER_PRAEFIX)?;
        let sekunden: i64 = zahl.parse().ok()?;
        Some((sekunden.checked_mul(1000)?, flagge.to_owned()))
    })
}

impl Speicher {
    /// Merkt eine Nachricht als geschlummert. Schlummert sie schon, gilt die
    /// neue Zeit — wer ein Gespräch noch einmal verschiebt, meint die neue.
    pub fn schlummern_merken(&self, zeile: &Schlummerzeile) -> Ergebnis<()> {
        self.verbindung().execute(
            "INSERT INTO schlummernd
                 (konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (konto_id, message_id) DO UPDATE SET
                 thread_schluessel = excluded.thread_schluessel,
                 bis = excluded.bis,
                 schluesselwort = excluded.schluesselwort,
                 geweckt_am = excluded.geweckt_am",
            params![
                zeile.konto_id,
                zeile.message_id,
                zeile.thread_schluessel,
                zeile.bis,
                zeile.schluesselwort,
                zeile.geweckt_am,
            ],
        )?;
        Ok(())
    }

    /// Übernimmt, was ein anderes Gerät geschlummert hat: Nachrichten im
    /// Schlummern-Ordner, deren Schlüsselwort hier noch keiner kennt. Gibt
    /// zurück, wie viele dazukamen.
    pub fn schlummer_aus_ordner_uebernehmen(
        &self,
        konto_id: &str,
        ordner_id: &str,
    ) -> Ergebnis<u32> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT message_id, thread_schluessel, flaggen FROM nachrichten
             WHERE ordner_id = ?1 AND message_id IS NOT NULL
               AND lower(flaggen) LIKE '%$schlummer-%'",
        )?;
        let zeilen = abfrage
            .query_map([ordner_id], |zeile| {
                Ok((
                    zeile.get::<_, String>(0)?,
                    zeile.get::<_, String>(1)?,
                    zeile.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut neu = 0;
        for (message_id, thread_schluessel, flaggen) in zeilen {
            let Some((bis, schluesselwort)) = weckzeit_aus_flaggen(&flaggen) else {
                continue;
            };
            // Nur, was hier noch nicht schläft. Ein geweckter Eintrag mit
            // derselben Zeit heißt: hier schon geweckt, beim Server noch
            // nicht angekommen — nicht wieder einschläfern.
            neu += self.verbindung().execute(
                "INSERT INTO schlummernd
                     (konto_id, message_id, thread_schluessel, bis, schluesselwort)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (konto_id, message_id) DO UPDATE SET
                     thread_schluessel = excluded.thread_schluessel,
                     bis = excluded.bis,
                     schluesselwort = excluded.schluesselwort,
                     geweckt_am = NULL
                 WHERE schlummernd.bis <> excluded.bis",
                params![konto_id, message_id, thread_schluessel, bis, schluesselwort],
            )? as u32;
        }
        Ok(neu)
    }

    /// Der Eintrag einer Nachricht, falls sie schläft oder geschlafen hat.
    pub fn schlummer_eintrag(
        &self,
        konto_id: &str,
        message_id: &str,
    ) -> Ergebnis<Option<Schlummerzeile>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am
                 FROM schlummernd WHERE konto_id = ?1 AND message_id = ?2",
                params![konto_id, message_id],
                schlummerzeile,
            )
            .optional()?)
    }

    /// Je Gespräch die Message-ID der neuesten Nachricht unter `eintraege`,
    /// soweit sie im Ordner abgeglichen ist. Was dort nicht steht, fehlt in
    /// der Antwort.
    pub fn neueste_je_thread(
        &self,
        ordner_id: &str,
        eintraege: &[Schlummerzeile],
    ) -> Ergebnis<std::collections::HashMap<String, String>> {
        let mut neueste: std::collections::HashMap<String, (i64, String)> =
            std::collections::HashMap::new();
        let mut abfrage = self.verbindung().prepare(
            "SELECT max(gesendet_am) FROM nachrichten WHERE ordner_id = ?1 AND message_id = ?2",
        )?;
        for eintrag in eintraege {
            let gesendet: Option<i64> = abfrage
                .query_row(params![ordner_id, eintrag.message_id], |zeile| zeile.get(0))
                .optional()?
                .flatten();
            let Some(gesendet) = gesendet else { continue };
            let bisher = neueste.get(&eintrag.thread_schluessel);
            if bisher.is_none_or(|(zeit, _)| gesendet > *zeit) {
                neueste.insert(
                    eintrag.thread_schluessel.clone(),
                    (gesendet, eintrag.message_id.clone()),
                );
            }
        }
        Ok(neueste
            .into_iter()
            .map(|(thread, (_, message_id))| (thread, message_id))
            .collect())
    }

    /// Was bis `jetzt` fällig und noch nicht geweckt ist.
    pub fn schlummer_faellig(&self, konto_id: &str, jetzt: i64) -> Ergebnis<Vec<Schlummerzeile>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT konto_id, message_id, thread_schluessel, bis, schluesselwort, geweckt_am
             FROM schlummernd
             WHERE konto_id = ?1 AND geweckt_am IS NULL AND bis <= ?2
             ORDER BY bis ASC",
        )?;
        let zeilen = abfrage
            .query_map(params![konto_id, jetzt], schlummerzeile)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(zeilen)
    }

    /// Die nächste Weckzeit eines Kontos, falls etwas schläft.
    pub fn naechste_weckzeit(&self, konto_id: &str) -> Ergebnis<Option<i64>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT min(bis) FROM schlummernd WHERE konto_id = ?1 AND geweckt_am IS NULL",
                [konto_id],
                |zeile| zeile.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Als geweckt merken. Die Zeile bleibt, damit das Gespräch oben steht.
    pub fn schlummer_geweckt(&self, konto_id: &str, message_id: &str, jetzt: i64) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE schlummernd SET geweckt_am = ?3 WHERE konto_id = ?1 AND message_id = ?2",
            params![konto_id, message_id, jetzt],
        )?;
        Ok(())
    }

    /// Ganz vergessen — für „Rückgängig" direkt nach dem Schlummern.
    pub fn schlummer_vergessen(&self, konto_id: &str, message_id: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "DELETE FROM schlummernd WHERE konto_id = ?1 AND message_id = ?2",
            params![konto_id, message_id],
        )?;
        Ok(())
    }

    /// Räumt geweckte Einträge auf, die älter als `GEWECKT_HALTEN_MS` sind.
    pub fn schlummer_aufraeumen(&self, jetzt: i64) -> Ergebnis<usize> {
        Ok(self.verbindung().execute(
            "DELETE FROM schlummernd WHERE geweckt_am IS NOT NULL AND geweckt_am < ?1",
            [jetzt - GEWECKT_HALTEN_MS],
        )?)
    }

    /// Lokale Zeilen mit dieser Message-ID in einem Ordner vergessen — nach
    /// dem Wecken liegen sie nicht mehr in „Schlummern".
    pub fn nachrichten_mit_message_id_vergessen(
        &self,
        ordner_id: &str,
        message_id: &str,
    ) -> Ergebnis<usize> {
        Ok(self.verbindung().execute(
            "DELETE FROM nachrichten WHERE ordner_id = ?1 AND message_id = ?2",
            params![ordner_id, message_id],
        )?)
    }
}

fn schlummerzeile(zeile: &rusqlite::Row<'_>) -> rusqlite::Result<Schlummerzeile> {
    Ok(Schlummerzeile {
        konto_id: zeile.get(0)?,
        message_id: zeile.get(1)?,
        thread_schluessel: zeile.get(2)?,
        bis: zeile.get(3)?,
        schluesselwort: zeile.get(4)?,
        geweckt_am: zeile.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KontoZeile, Nachrichtenzeile};

    fn speicher_mit_konto() -> Speicher {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        speicher
            .konto_schreiben(&KontoZeile {
                id: "k".into(),
                beschriftung: "Test".into(),
                adresse: "a@b".into(),
                protokoll: "imap".into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        speicher
            .ordner_sichern("k/Schlummern", "k", "Schlummern", '/')
            .expect("Ordner");
        speicher
    }

    fn nachricht(flaggen: &str) -> Nachrichtenzeile {
        Nachrichtenzeile {
            id: "k/Schlummern/7".into(),
            konto_id: "k".into(),
            ordner_id: "k/Schlummern".into(),
            server_kennung: "7".into(),
            message_id: Some("<x@y>".into()),
            thread_schluessel: "t1".into(),
            betreff: "Hallo".into(),
            betreff_normalisiert: "hallo".into(),
            von_name: None,
            von_adresse: "x@y".into(),
            gesendet_am: 1_000,
            groesse: 1,
            flaggen: flaggen.into(),
            gelesen: true,
            markiert: false,
            hat_anhang: false,
            empfaenger: None,
        }
    }

    fn zeile(message_id: &str, bis: i64) -> Schlummerzeile {
        Schlummerzeile {
            konto_id: "k".into(),
            message_id: message_id.into(),
            thread_schluessel: format!("t-{message_id}"),
            bis,
            schluesselwort: schluesselwort_fuer(bis),
            geweckt_am: None,
        }
    }

    #[test]
    fn schluesselwort_traegt_die_zeit_hin_und_zurueck() {
        let wort = schluesselwort_fuer(1_765_843_200_123);
        assert_eq!(wort, "$schlummer-1765843200");
        assert_eq!(
            weckzeit_aus_flaggen(&format!("gelesen,{wort},markiert")),
            Some((1_765_843_200_000, wort.clone()))
        );
        // Mancher Server gibt Schlüsselwörter in anderer Schreibung zurück.
        assert_eq!(
            weckzeit_aus_flaggen("$Schlummer-10").map(|(bis, _)| bis),
            Some(10_000)
        );
        assert_eq!(weckzeit_aus_flaggen("gelesen,$schlummer-abc"), None);
        assert_eq!(weckzeit_aus_flaggen(""), None);
    }

    #[test]
    fn faellig_ist_nur_was_abgelaufen_und_nicht_geweckt_ist() {
        let speicher = speicher_mit_konto();
        speicher.schlummern_merken(&zeile("a", 100)).unwrap();
        speicher.schlummern_merken(&zeile("b", 200)).unwrap();
        speicher.schlummern_merken(&zeile("c", 300)).unwrap();

        let faellig = speicher.schlummer_faellig("k", 200).unwrap();
        assert_eq!(
            faellig
                .iter()
                .map(|z| z.message_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(speicher.naechste_weckzeit("k").unwrap(), Some(100));

        speicher.schlummer_geweckt("k", "a", 250).unwrap();
        assert_eq!(speicher.schlummer_faellig("k", 200).unwrap().len(), 1);
        assert_eq!(speicher.naechste_weckzeit("k").unwrap(), Some(200));

        // Aufgeräumt wird erst nach der Haltezeit.
        assert_eq!(speicher.schlummer_aufraeumen(250).unwrap(), 0);
        assert_eq!(
            speicher
                .schlummer_aufraeumen(250 + GEWECKT_HALTEN_MS + 1)
                .unwrap(),
            1
        );
    }

    #[test]
    fn fremd_geschlummertes_wird_uebernommen_aber_nicht_wieder_eingeschlaefert() {
        let mut speicher = speicher_mit_konto();
        let ordner = "k/Schlummern";
        speicher
            .nachrichten_schreiben(&[nachricht("gelesen,$schlummer-5")])
            .unwrap();

        assert_eq!(
            speicher
                .schlummer_aus_ordner_uebernehmen("k", ordner)
                .unwrap(),
            1
        );
        let faellig = speicher.schlummer_faellig("k", 5_000).unwrap();
        assert_eq!(faellig.len(), 1);
        assert_eq!(faellig[0].thread_schluessel, "t1");

        // Hier geweckt, beim Server noch nicht angekommen: bleibt wach.
        speicher.schlummer_geweckt("k", "<x@y>", 6_000).unwrap();
        assert_eq!(
            speicher
                .schlummer_aus_ordner_uebernehmen("k", ordner)
                .unwrap(),
            0
        );
        assert!(speicher.schlummer_faellig("k", 9_000).unwrap().is_empty());

        // Ein anderes Gerät schlummert es neu: gilt wieder.
        speicher
            .nachrichten_schreiben(&[nachricht("$schlummer-20")])
            .unwrap();
        assert_eq!(
            speicher
                .schlummer_aus_ordner_uebernehmen("k", ordner)
                .unwrap(),
            1
        );
        assert_eq!(speicher.naechste_weckzeit("k").unwrap(), Some(20_000));
    }

    #[test]
    fn geweckt_steht_oben_und_schlafend_zeigt_seine_zeit() {
        let mut speicher = speicher_mit_konto();
        let alt = Nachrichtenzeile {
            id: "k/Schlummern/1".into(),
            server_kennung: "1".into(),
            message_id: Some("<alt@y>".into()),
            thread_schluessel: "alt".into(),
            gesendet_am: 1_000,
            ..nachricht("")
        };
        let neu = Nachrichtenzeile {
            id: "k/Schlummern/2".into(),
            server_kennung: "2".into(),
            message_id: Some("<neu@y>".into()),
            thread_schluessel: "neu".into(),
            gesendet_am: 5_000,
            ..nachricht("")
        };
        speicher.nachrichten_schreiben(&[alt, neu]).unwrap();

        let reihe = |speicher: &Speicher| {
            speicher
                .threads("k/Schlummern", None, 10)
                .unwrap()
                .into_iter()
                .map(|z| (z.thread_schluessel, z.letzte_nachricht_am, z.schlummert_bis))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            reihe(&speicher),
            [("neu".into(), 5_000, None), ("alt".into(), 1_000, None)]
        );

        speicher
            .schlummern_merken(&zeile("<alt@y>", 9_000))
            .unwrap();
        assert_eq!(reihe(&speicher)[1], ("alt".into(), 1_000, Some(9_000)));

        speicher.schlummer_geweckt("k", "<alt@y>", 9_500).unwrap();
        assert_eq!(
            reihe(&speicher),
            [("alt".into(), 9_500, None), ("neu".into(), 5_000, None)]
        );
        // Die Blättermarke rechnet mit demselben Wert.
        assert_eq!(
            speicher
                .threads("k/Schlummern", Some(9_500), 10)
                .unwrap()
                .len(),
            1
        );
    }
}
