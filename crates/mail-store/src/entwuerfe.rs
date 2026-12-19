//! Entwürfe und die Signatur.
//!
//! Zwei Zusagen stehen hinter diesem Modul:
//!
//! - **Was gespeichert ist, ist sofort da.** Kein Netz, keine Warteschlange;
//!   der Server bekommt seine Kopie danach.
//! - **Eine Kopie beim Server wird erst gelöscht, wenn eine neuere dort
//!   liegt** (oder der Entwurf gesendet oder verworfen ist) — und nur die,
//!   von der feststeht, dass sie es ist.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher, VERSUCHE_MAX};

/// Was die Person geschrieben hat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entwurfsfelder {
    pub an: String,
    pub kopie: String,
    pub blindkopie: String,
    pub betreff: String,
    pub text: String,
    /// Die HTML-Signatur des Kontos geht mit (`009_html_signatur.sql`). Sie
    /// steht nicht in `text`.
    pub mit_signatur: bool,
    /// Das Dokument als HTML (`010_formatiert.sql`); `None` bei „Nur Text“.
    pub html: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurfszeile {
    pub id: String,
    pub konto_id: String,
    pub art: String,
    pub bezug_nachricht_id: Option<String>,
    /// Was der Entwurf vom Bezug braucht, ist noch nicht übernommen.
    pub bezug_offen: bool,
    pub antwort_auf: Option<String>,
    pub kette_json: String,
    pub felder: Entwurfsfelder,
    pub stand: i64,
    pub aenderung: i64,
    pub hochgeladen: i64,
    /// `offen`, `beendet` oder `verschwunden` — siehe `006_entwuerfe.sql`.
    pub zustand: String,
    pub geaendert_am: i64,
    pub hat_anhang: bool,
    /// Er wurde gesendet, und ob die Mail draussen ist, steht noch nicht
    /// fest: Message-Id und Zeitpunkt des Versuchs (`008_entwurf_versand.sql`).
    pub versand: Option<Versand>,
}

/// Ein Sendeversuch, der noch nicht abgeschlossen ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versand {
    /// Ohne spitze Klammern.
    pub message_id: String,
    pub am: i64,
}

/// Ein neuer Entwurf, bevor er eine Zeile hat.
#[derive(Debug, Clone)]
pub struct Entwurfskopf<'a> {
    pub id: &'a str,
    pub konto_id: &'a str,
    pub art: &'a str,
    pub bezug_nachricht_id: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurfsdatei {
    pub id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub groesse: u64,
}

/// Ein Bild im Text eines Entwurfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurfsbild {
    /// Ohne spitze Klammern.
    pub content_id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurfsdateiinhalt {
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

/// Was aus einer Speicherung geworden ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gespeichert {
    Neu,
    Geaendert,
    Unveraendert,
    /// Überholt von einer neueren Speicherung, oder der Entwurf ist schon
    /// gesendet oder verworfen. Nichts geschrieben.
    Uebergangen,
}

/// Eine Kopie beim Server, die weg muss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entwurfskopie {
    pub id: i64,
    pub ordner_id: String,
    pub eigene_message_id: Option<String>,
    pub kennung: Option<String>,
    pub uidvalidity: Option<u32>,
}

/// Ein Entwurf im Ordner des Servers, zu dem es hier keinen eigenen gibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Serverentwurf {
    pub nachricht_id: String,
    pub betreff: String,
    pub gesendet_am: i64,
    pub hat_anhang: bool,
}

const SPALTEN: &str = "e.id, e.konto_id, e.art, e.bezug_nachricht_id, e.bezug_offen,
    e.antwort_auf, e.kette_json, e.an, e.kopie, e.blindkopie, e.betreff, e.text,
    e.stand, e.aenderung, e.hochgeladen, e.zustand, e.geaendert_am,
    EXISTS (SELECT 1 FROM entwurf_dateien d WHERE d.entwurf_id = e.id AND d.content_id IS NULL),
    e.versand_message_id, e.versand_am, e.mit_signatur, e.html";

fn lese_entwurf(zeile: &rusqlite::Row<'_>) -> rusqlite::Result<Entwurfszeile> {
    Ok(Entwurfszeile {
        id: zeile.get(0)?,
        konto_id: zeile.get(1)?,
        art: zeile.get(2)?,
        bezug_nachricht_id: zeile.get(3)?,
        bezug_offen: zeile.get(4)?,
        antwort_auf: zeile.get(5)?,
        kette_json: zeile.get(6)?,
        felder: Entwurfsfelder {
            an: zeile.get(7)?,
            kopie: zeile.get(8)?,
            blindkopie: zeile.get(9)?,
            betreff: zeile.get(10)?,
            text: zeile.get(11)?,
            mit_signatur: zeile.get(20)?,
            html: zeile.get(21)?,
        },
        stand: zeile.get(12)?,
        aenderung: zeile.get(13)?,
        hochgeladen: zeile.get(14)?,
        zustand: zeile.get(15)?,
        geaendert_am: zeile.get(16)?,
        hat_anhang: zeile.get(17)?,
        versand: match (zeile.get::<_, Option<String>>(18)?, zeile.get(19)?) {
            (Some(message_id), Some(am)) => Some(Versand { message_id, am }),
            _ => None,
        },
    })
}

impl Speicher {
    pub fn signatur(&self, konto_id: &str) -> Ergebnis<Option<String>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT signatur FROM konten WHERE id = ?1",
                [konto_id],
                |zeile| zeile.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Eigener Weg neben `konto_schreiben`: Das lässt die Signatur stehen.
    /// `false`, wenn es das Konto nicht gibt.
    pub fn signatur_schreiben(&self, konto_id: &str, signatur: Option<&str>) -> Ergebnis<bool> {
        Ok(self.verbindung().execute(
            "UPDATE konten SET signatur = ?2 WHERE id = ?1",
            params![konto_id, signatur],
        )? > 0)
    }

    pub fn entwurf(&self, id: &str) -> Ergebnis<Option<Entwurfszeile>> {
        Ok(self
            .verbindung()
            .query_row(
                &format!("SELECT {SPALTEN} FROM entwuerfe e WHERE e.id = ?1"),
                [id],
                lese_entwurf,
            )
            .optional()?)
    }

    /// Alle sichtbaren Entwürfe eines Kontos, neueste zuerst.
    pub fn entwuerfe_offene(&self, konto_id: &str) -> Ergebnis<Vec<Entwurfszeile>> {
        let mut abfrage = self.verbindung().prepare(&format!(
            "SELECT {SPALTEN} FROM entwuerfe e
             WHERE e.konto_id = ?1 AND e.zustand = 'offen'
             ORDER BY e.geaendert_am DESC"
        ))?;
        Ok(abfrage
            .query_map([konto_id], lese_entwurf)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Legt einen Entwurf an oder schreibt seinen Text fort.
    pub fn entwurf_schreiben(
        &mut self,
        kopf: &Entwurfskopf<'_>,
        felder: &Entwurfsfelder,
        stand: i64,
        jetzt: i64,
    ) -> Ergebnis<Gespeichert> {
        let Some(alt) = self.entwurf(kopf.id)? else {
            self.verbindung().execute(
                "INSERT INTO entwuerfe
                    (id, konto_id, art, bezug_nachricht_id, bezug_offen,
                     an, kopie, blindkopie, betreff, text, stand, geaendert_am, mit_signatur, html)
                 VALUES (?1, ?2, ?3, ?4, ?4 IS NOT NULL, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    kopf.id,
                    kopf.konto_id,
                    kopf.art,
                    kopf.bezug_nachricht_id,
                    felder.an,
                    felder.kopie,
                    felder.blindkopie,
                    felder.betreff,
                    felder.text,
                    stand,
                    jetzt,
                    felder.mit_signatur,
                    felder.html,
                ],
            )?;
            return Ok(Gespeichert::Neu);
        };
        if alt.zustand == "beendet" || stand <= alt.stand {
            return Ok(Gespeichert::Uebergangen);
        }
        if &alt.felder == felder {
            self.verbindung().execute(
                "UPDATE entwuerfe SET stand = ?2 WHERE id = ?1",
                params![kopf.id, stand],
            )?;
            return Ok(Gespeichert::Unveraendert);
        }
        self.verbindung().execute(
            "UPDATE entwuerfe SET
                an = ?2, kopie = ?3, blindkopie = ?4, betreff = ?5, text = ?6,
                stand = ?7, geaendert_am = ?8, mit_signatur = ?9, html = ?10,
                aenderung = aenderung + 1, versuche = 0, zustand = 'offen'
             WHERE id = ?1",
            params![
                kopf.id,
                felder.an,
                felder.kopie,
                felder.blindkopie,
                felder.betreff,
                felder.text,
                stand,
                jetzt,
                felder.mit_signatur,
                felder.html,
            ],
        )?;
        Ok(Gespeichert::Geaendert)
    }

    /// Übernimmt, was der Entwurf von seinem Bezug braucht. Danach kommt er
    /// ohne das Original aus. Ist schon übernommen, geschieht nichts —
    /// sonst hingen weitergeleitete Anhänge doppelt daran.
    pub fn entwurf_bezug_schreiben(
        &mut self,
        id: &str,
        antwort_auf: Option<&str>,
        kette_json: &str,
        dateien: &[(String, Entwurfsdateiinhalt)],
    ) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        let offen = zweig.execute(
            "UPDATE entwuerfe SET antwort_auf = ?2, kette_json = ?3, bezug_offen = 0,
                    aenderung = aenderung + 1
             WHERE id = ?1 AND bezug_offen = 1",
            params![id, antwort_auf, kette_json],
        )?;
        if offen > 0 {
            dateien_anfuegen(&zweig, id, dateien)?;
        }
        zweig.commit()?;
        Ok(())
    }

    /// Hängt Dateien an. `false`, wenn es den Entwurf nicht (mehr) gibt.
    pub fn entwurf_dateien_dazu(
        &mut self,
        id: &str,
        dateien: &[(String, Entwurfsdateiinhalt)],
        jetzt: i64,
    ) -> Ergebnis<bool> {
        let zweig = self.verbindung.transaction()?;
        let da = zweig.execute(
            "UPDATE entwuerfe SET aenderung = aenderung + 1, versuche = 0,
                    zustand = 'offen', geaendert_am = ?2
             WHERE id = ?1 AND zustand <> 'beendet'",
            params![id, jetzt],
        )? > 0;
        if da {
            dateien_anfuegen(&zweig, id, dateien)?;
        }
        zweig.commit()?;
        Ok(da)
    }

    pub fn entwurf_datei_entfernen(
        &mut self,
        id: &str,
        datei_id: &str,
        jetzt: i64,
    ) -> Ergebnis<bool> {
        let zweig = self.verbindung.transaction()?;
        let weg = zweig.execute(
            "DELETE FROM entwurf_dateien
             WHERE id = ?2 AND entwurf_id = ?1 AND content_id IS NULL",
            params![id, datei_id],
        )? > 0;
        if weg {
            zweig.execute(
                "UPDATE entwuerfe SET aenderung = aenderung + 1, versuche = 0,
                        zustand = 'offen', geaendert_am = ?2
                 WHERE id = ?1",
                params![id, jetzt],
            )?;
        }
        zweig.commit()?;
        Ok(weg)
    }

    /// Die Anhänge eines Entwurfs, ohne Inhalt.
    pub fn entwurf_dateien(&self, id: &str) -> Ergebnis<Vec<Entwurfsdatei>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT id, dateiname, medientyp, length(inhalt)
             FROM entwurf_dateien WHERE entwurf_id = ?1 AND content_id IS NULL
             ORDER BY stelle",
        )?;
        Ok(abfrage
            .query_map([id], |zeile| {
                Ok(Entwurfsdatei {
                    id: zeile.get(0)?,
                    dateiname: zeile.get(1)?,
                    medientyp: zeile.get(2)?,
                    groesse: zeile.get::<_, i64>(3)?.max(0) as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn entwurf_dateiinhalte(&self, id: &str) -> Ergebnis<Vec<Entwurfsdateiinhalt>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT dateiname, medientyp, inhalt
             FROM entwurf_dateien WHERE entwurf_id = ?1 AND content_id IS NULL
             ORDER BY stelle",
        )?;
        Ok(abfrage
            .query_map([id], |zeile| {
                Ok(Entwurfsdateiinhalt {
                    dateiname: zeile.get(0)?,
                    medientyp: zeile.get(1)?,
                    inhalt: zeile.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Die Bilder im Text eines Entwurfs.
    pub fn entwurf_bilder(&self, id: &str) -> Ergebnis<Vec<Entwurfsbild>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT content_id, dateiname, medientyp, inhalt
             FROM entwurf_dateien WHERE entwurf_id = ?1 AND content_id IS NOT NULL
             ORDER BY stelle",
        )?;
        Ok(abfrage
            .query_map([id], |zeile| {
                Ok(Entwurfsbild {
                    content_id: zeile.get(0)?,
                    dateiname: zeile.get(1)?,
                    medientyp: zeile.get(2)?,
                    inhalt: zeile.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Legt Bilder für den Text ab. Eines, das es unter seiner Content-ID
    /// schon gibt, bleibt, wie es ist. Ändert den Entwurf nicht: Ein Bild
    /// zählt erst, wenn das Dokument darauf zeigt, und das kommt mit der
    /// nächsten Speicherung. `false`, wenn es den Entwurf nicht (mehr) gibt.
    pub fn entwurf_bilder_dazu(&mut self, id: &str, bilder: &[Entwurfsbild]) -> Ergebnis<bool> {
        let zweig = self.verbindung.transaction()?;
        let da: bool = zweig
            .query_row(
                "SELECT count(*) FROM entwuerfe WHERE id = ?1 AND zustand <> 'beendet'",
                [id],
                |zeile| zeile.get::<_, i64>(0),
            )
            .map(|anzahl| anzahl > 0)?;
        if da {
            bilder_anfuegen(&zweig, id, bilder)?;
        }
        zweig.commit()?;
        Ok(da)
    }

    /// Gesendet oder verworfen: Der Inhalt geht, die Zeile bleibt als Riegel
    /// gegen verspätete Speicherungen, und alles beim Server muss weg.
    pub fn entwurf_beenden(&mut self, id: &str, jetzt: i64) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        zweig.execute(
            "UPDATE entwuerfe SET zustand = 'beendet', geaendert_am = ?2,
                    an = '', kopie = '', blindkopie = '', betreff = '', text = '',
                    versand_message_id = NULL, versand_am = NULL
             WHERE id = ?1",
            params![id, jetzt],
        )?;
        zweig.execute("DELETE FROM entwurf_dateien WHERE entwurf_id = ?1", [id])?;
        zweig.execute(
            "UPDATE entwurf_kopien SET aktuell = 0, versuche = 0 WHERE entwurf_id = ?1",
            [id],
        )?;
        zweig.commit()?;
        Ok(())
    }

    /// Vor dem Einliefern: Unter dieser Message-Id geht er hinaus. Steht sie
    /// nach einem Absturz noch da, ist offen, ob die Mail draussen ist.
    /// `false`, wenn es keinen offenen Entwurf dieser Kennung gibt oder schon
    /// ein Versuch aussteht — der wird erst geklärt.
    pub fn entwurf_versand_vormerken(&self, id: &str, message_id: &str, am: i64) -> Ergebnis<bool> {
        Ok(self.verbindung().execute(
            "UPDATE entwuerfe SET versand_message_id = ?2, versand_am = ?3
             WHERE id = ?1 AND zustand <> 'beendet' AND versand_message_id IS NULL",
            params![id, message_id, am],
        )? > 0)
    }

    /// Der Versuch ist gescheitert, oder die Person sagt: nicht angekommen.
    /// Der Entwurf ist wieder ein gewöhnlicher.
    pub fn entwurf_versand_vergessen(&self, id: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE entwuerfe SET versand_message_id = NULL, versand_am = NULL WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// Entwürfe eines Kontos mit einem Sendeversuch, der nicht abgeschlossen
    /// ist: (Kennung, Versuch).
    pub fn entwuerfe_im_versand(&self, konto_id: &str) -> Ergebnis<Vec<(String, Versand)>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT id, versand_message_id, versand_am FROM entwuerfe
             WHERE konto_id = ?1 AND zustand <> 'beendet' AND versand_message_id IS NOT NULL
             ORDER BY versand_am",
        )?;
        Ok(abfrage
            .query_map([konto_id], |zeile| {
                Ok((
                    zeile.get(0)?,
                    Versand {
                        message_id: zeile.get(1)?,
                        am: zeile.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Entwürfe, deren letzte Fassung der Server nicht kennt.
    pub fn entwuerfe_hochzuladende(&self, konto_id: &str) -> Ergebnis<Vec<String>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT id FROM entwuerfe
             WHERE konto_id = ?1 AND zustand = 'offen' AND aenderung > hochgeladen
               AND versuche < ?2
             ORDER BY geaendert_am",
        )?;
        Ok(abfrage
            .query_map(params![konto_id, VERSUCHE_MAX], |zeile| zeile.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Vor dem Einlegen: Ab jetzt könnte beim Server eine Nachricht mit
    /// dieser Message-Id liegen. Zählt zugleich den Versuch.
    pub fn entwurf_kopie_vormerken(
        &mut self,
        entwurf_id: &str,
        ordner_id: &str,
        message_id: &str,
    ) -> Ergebnis<i64> {
        let zweig = self.verbindung.transaction()?;
        zweig.execute(
            "UPDATE entwuerfe SET versuche = versuche + 1 WHERE id = ?1",
            [entwurf_id],
        )?;
        zweig.execute(
            "INSERT INTO entwurf_kopien (entwurf_id, ordner_id, eigene_message_id)
             VALUES (?1, ?2, ?3)",
            params![entwurf_id, ordner_id, message_id],
        )?;
        let kopie = zweig.last_insert_rowid();
        zweig.commit()?;
        Ok(kopie)
    }

    /// Die Kopie liegt beim Server und trägt die Fassung `aenderung`. Alle
    /// früheren sind damit überholt. Wurde der Entwurf inzwischen gesendet
    /// oder verworfen, ist es auch diese.
    pub fn entwurf_kopie_liegt(
        &mut self,
        kopie: i64,
        aenderung: i64,
        kennung: Option<&str>,
        uidvalidity: Option<u32>,
    ) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        let entwurf: String = zweig.query_row(
            "SELECT entwurf_id FROM entwurf_kopien WHERE id = ?1",
            [kopie],
            |zeile| zeile.get(0),
        )?;
        zweig.execute(
            "UPDATE entwurf_kopien SET aktuell = 0, versuche = 0 WHERE entwurf_id = ?1",
            [&entwurf],
        )?;
        zweig.execute(
            "UPDATE entwurf_kopien SET kennung = ?2, uidvalidity = ?3,
                    aktuell = (SELECT zustand = 'offen' FROM entwuerfe WHERE id = ?4)
             WHERE id = ?1",
            params![kopie, kennung, uidvalidity, entwurf],
        )?;
        zweig.execute(
            "UPDATE entwuerfe SET hochgeladen = max(hochgeladen, ?2), versuche = 0 WHERE id = ?1",
            params![entwurf, aenderung],
        )?;
        zweig.commit()?;
        Ok(())
    }

    /// Ein Entwurf aus dem Ordner des Servers wird zu einem eigenen. Seine
    /// Nachricht dort gilt als dessen aktuelle Kopie.
    #[allow(clippy::too_many_arguments)]
    pub fn entwurf_uebernehmen(
        &mut self,
        kopf: &Entwurfskopf<'_>,
        felder: &Entwurfsfelder,
        antwort_auf: Option<&str>,
        kette_json: &str,
        dateien: &[(String, Entwurfsdateiinhalt)],
        bilder: &[Entwurfsbild],
        ordner_id: &str,
        kennung: &str,
        geaendert_am: i64,
    ) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        zweig.execute(
            "INSERT INTO entwuerfe
                (id, konto_id, art, antwort_auf, kette_json, an, kopie, blindkopie,
                 betreff, text, aenderung, hochgeladen, geaendert_am, mit_signatur, html)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 1, ?11, ?12, ?13)",
            params![
                kopf.id,
                kopf.konto_id,
                kopf.art,
                antwort_auf,
                kette_json,
                felder.an,
                felder.kopie,
                felder.blindkopie,
                felder.betreff,
                felder.text,
                geaendert_am,
                felder.mit_signatur,
                felder.html,
            ],
        )?;
        dateien_anfuegen(&zweig, kopf.id, dateien)?;
        bilder_anfuegen(&zweig, kopf.id, bilder)?;
        zweig.execute(
            "INSERT INTO entwurf_kopien
                (entwurf_id, ordner_id, kennung, uidvalidity, aktuell, gesehen)
             VALUES (?1, ?2, ?3, (SELECT uidvalidity FROM ordner WHERE id = ?2), 1, 1)",
            params![kopf.id, ordner_id, kennung],
        )?;
        zweig.commit()?;
        Ok(())
    }

    /// Der eigene Entwurf, dessen aktuelle Kopie diese Nachricht ist.
    pub fn entwurf_zu_kopie(&self, ordner_id: &str, kennung: &str) -> Ergebnis<Option<String>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT e.id FROM entwurf_kopien k JOIN entwuerfe e ON e.id = k.entwurf_id
                 LEFT JOIN nachrichten n ON n.ordner_id = ?1 AND n.server_kennung = ?2
                 WHERE k.ordner_id = ?1 AND k.aktuell = 1 AND e.zustand = 'offen'
                   AND (k.kennung = ?2 OR k.eigene_message_id = n.message_id)",
                params![ordner_id, kennung],
                |zeile| zeile.get(0),
            )
            .optional()?)
    }

    /// Entwürfe im Ordner des Servers, die hier noch keinen eigenen haben:
    /// von anderen Geräten, aus anderen Programmen.
    pub fn serverentwuerfe(&self, ordner_id: &str) -> Ergebnis<Vec<Serverentwurf>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT n.id, n.betreff, n.gesendet_am, n.hat_anhang
             FROM nachrichten n
             WHERE n.ordner_id = ?1
               AND ',' || n.flaggen || ',' NOT LIKE '%,geloescht,%'
               AND NOT EXISTS (
                    SELECT 1 FROM entwurf_kopien k
                    WHERE k.ordner_id = n.ordner_id
                      AND (k.eigene_message_id = n.message_id
                           OR (k.kennung = n.server_kennung
                               AND k.uidvalidity IS (SELECT o.uidvalidity FROM ordner o
                                                     WHERE o.id = n.ordner_id))))
               -- Die Kopie ist beim Server schon gelöscht, ein Abgleich von
               -- davor hat sie aber noch einmal eingetragen.
               AND NOT EXISTS (
                    SELECT 1 FROM entwuerfe e
                    WHERE e.konto_id = n.konto_id
                      AND n.message_id LIKE 'entwurf.' || e.id || '.%')
             ORDER BY n.gesendet_am DESC",
        )?;
        Ok(abfrage
            .query_map([ordner_id], |zeile| {
                Ok(Serverentwurf {
                    nachricht_id: zeile.get(0)?,
                    betreff: zeile.get(1)?,
                    gesendet_am: zeile.get(2)?,
                    hat_anhang: zeile.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Was beim Server noch gelöscht werden muss.
    pub fn entwurf_kopien_ueberholte(&self, konto_id: &str) -> Ergebnis<Vec<Entwurfskopie>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT k.id, k.ordner_id, k.eigene_message_id, k.kennung, k.uidvalidity
             FROM entwurf_kopien k JOIN entwuerfe e ON e.id = k.entwurf_id
             WHERE e.konto_id = ?1 AND k.aktuell = 0 AND k.versuche < ?2
             ORDER BY k.id",
        )?;
        Ok(abfrage
            .query_map(params![konto_id, VERSUCHE_MAX], |zeile| {
                Ok(Entwurfskopie {
                    id: zeile.get(0)?,
                    ordner_id: zeile.get(1)?,
                    eigene_message_id: zeile.get(2)?,
                    kennung: zeile.get(3)?,
                    uidvalidity: zeile.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Die Kopie ist beim Server weg — dann auch hier, samt ihrer Nachricht.
    pub fn entwurf_kopie_weg(&mut self, kopie: i64) -> Ergebnis<()> {
        let zweig = self.verbindung.transaction()?;
        zweig.execute(
            "DELETE FROM nachrichten WHERE id IN (
                SELECT n.id FROM nachrichten n JOIN entwurf_kopien k ON k.ordner_id = n.ordner_id
                WHERE k.id = ?1
                  AND (k.eigene_message_id = n.message_id
                       OR (k.kennung = n.server_kennung
                           AND k.uidvalidity IS (SELECT o.uidvalidity FROM ordner o
                                                 WHERE o.id = n.ordner_id))))",
            [kopie],
        )?;
        zweig.execute("DELETE FROM entwurf_kopien WHERE id = ?1", [kopie])?;
        zweig.commit()?;
        Ok(())
    }

    pub fn entwurf_kopie_gescheitert(&self, kopie: i64) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE entwurf_kopien SET versuche = versuche + 1 WHERE id = ?1",
            [kopie],
        )?;
        Ok(())
    }

    /// Nach einem Abgleich des Ordners: Was ist aus den Kopien geworden?
    ///
    /// Fehlt eine, die schon einmal da war, hat sie jemand anderes gelöscht,
    /// gesendet oder durch eine neue Fassung ersetzt. Der Entwurf hier
    /// verschwindet dann aus der Liste — ausser er trägt Änderungen, die der
    /// Server noch nicht kennt: Die gehen vor und werden neu abgelegt.
    /// Gibt zurück, wie viele Entwürfe verschwunden sind.
    pub fn entwuerfe_nachziehen(&mut self, ordner_id: &str) -> Ergebnis<usize> {
        let zweig = self.verbindung.transaction()?;
        zweig.execute(
            "UPDATE entwurf_kopien AS k SET gesehen = 1,
                    kennung = n.server_kennung,
                    uidvalidity = (SELECT uidvalidity FROM ordner WHERE id = ?1)
             FROM nachrichten n
             WHERE k.ordner_id = ?1 AND n.ordner_id = ?1
               AND k.eigene_message_id = n.message_id",
            [ordner_id],
        )?;
        zweig.execute(
            "CREATE TEMP TABLE IF NOT EXISTS fehlende (kopie INTEGER, entwurf TEXT)",
            [],
        )?;
        zweig.execute("DELETE FROM fehlende", [])?;
        zweig.execute(
            "INSERT INTO fehlende
             SELECT k.id, k.entwurf_id FROM entwurf_kopien k
             WHERE k.ordner_id = ?1 AND k.aktuell = 1 AND k.gesehen = 1
               AND NOT EXISTS (
                    SELECT 1 FROM nachrichten n
                    WHERE n.ordner_id = ?1 AND n.server_kennung = k.kennung
                      AND k.uidvalidity IS (SELECT uidvalidity FROM ordner WHERE id = ?1))",
            [ordner_id],
        )?;
        let verschwunden = zweig.execute(
            "UPDATE entwuerfe SET zustand = 'verschwunden'
             WHERE zustand = 'offen' AND aenderung <= hochgeladen
               AND id IN (SELECT entwurf FROM fehlende)",
            [],
        )?;
        zweig.execute(
            "DELETE FROM entwurf_kopien WHERE id IN (SELECT kopie FROM fehlende)",
            [],
        )?;
        zweig.commit()?;
        Ok(verschwunden)
    }

    /// Beim Start: Entfernt, was seit `vor` beendet oder verschwunden ist
    /// und beim Server nichts mehr liegen hat. Was zuletzt zu oft
    /// scheiterte, bekommt neue Versuche.
    pub fn entwuerfe_aufraeumen(&self, vor: i64) -> Ergebnis<usize> {
        self.verbindung()
            .execute("UPDATE entwuerfe SET versuche = 0 WHERE versuche > 0", [])?;
        self.verbindung().execute(
            "UPDATE entwurf_kopien SET versuche = 0 WHERE versuche > 0",
            [],
        )?;
        Ok(self.verbindung().execute(
            "DELETE FROM entwuerfe
             WHERE zustand <> 'offen' AND geaendert_am < ?1
               AND NOT EXISTS (SELECT 1 FROM entwurf_kopien k WHERE k.entwurf_id = entwuerfe.id)",
            [vor],
        )?)
    }

    /// Das Konto zeigt auf einen anderen Server: Die Kopien dort gibt es
    /// nicht, ihre UIDs träfen fremde Post. Die Entwürfe selbst bleiben und
    /// werden neu abgelegt.
    pub(crate) fn entwurf_kopien_vergessen(&self, konto_id: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "DELETE FROM entwurf_kopien
             WHERE entwurf_id IN (SELECT id FROM entwuerfe WHERE konto_id = ?1)",
            [konto_id],
        )?;
        self.verbindung().execute(
            "UPDATE entwuerfe SET hochgeladen = 0, versuche = 0 WHERE konto_id = ?1",
            [konto_id],
        )?;
        Ok(())
    }
}

fn dateien_anfuegen(
    zweig: &rusqlite::Transaction<'_>,
    entwurf_id: &str,
    dateien: &[(String, Entwurfsdateiinhalt)],
) -> Ergebnis<()> {
    let mut befehl = zweig.prepare(
        "INSERT INTO entwurf_dateien (id, entwurf_id, stelle, dateiname, medientyp, inhalt)
         VALUES (?1, ?2,
                 (SELECT coalesce(max(stelle), 0) + 1 FROM entwurf_dateien WHERE entwurf_id = ?2),
                 ?3, ?4, ?5)",
    )?;
    for (id, datei) in dateien {
        befehl.execute(params![
            id,
            entwurf_id,
            datei.dateiname,
            datei.medientyp,
            datei.inhalt
        ])?;
    }
    Ok(())
}

fn bilder_anfuegen(
    zweig: &rusqlite::Transaction<'_>,
    entwurf_id: &str,
    bilder: &[Entwurfsbild],
) -> Ergebnis<()> {
    let mut befehl = zweig.prepare(
        "INSERT INTO entwurf_dateien
            (id, entwurf_id, stelle, dateiname, medientyp, inhalt, content_id)
         SELECT ?1, ?2,
                (SELECT coalesce(max(stelle), 0) + 1 FROM entwurf_dateien WHERE entwurf_id = ?2),
                ?3, ?4, ?5, ?6
         WHERE NOT EXISTS (
             SELECT 1 FROM entwurf_dateien WHERE entwurf_id = ?2 AND content_id = ?6)",
    )?;
    for bild in bilder {
        befehl.execute(params![
            format!("{entwurf_id}.{}", bild.content_id),
            entwurf_id,
            bild.dateiname,
            bild.medientyp,
            bild.inhalt,
            bild.content_id,
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KontoZeile, Nachrichtenzeile};

    const ORDNER: &str = "k1/Drafts";

    fn speicher() -> Speicher {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        speicher
            .konto_schreiben(&KontoZeile {
                id: "k1".into(),
                beschriftung: "Test".into(),
                adresse: "test@beispiel.de".into(),
                protokoll: "imap".into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        speicher
            .ordner_sichern(ORDNER, "k1", "Drafts", '/')
            .expect("Ordner");
        speicher.uidvalidity_merken(ORDNER, 7).expect("UIDVALIDITY");
        speicher
    }

    fn kopf(id: &str) -> Entwurfskopf<'_> {
        Entwurfskopf {
            id,
            konto_id: "k1",
            art: "neu",
            bezug_nachricht_id: None,
        }
    }

    fn felder(text: &str) -> Entwurfsfelder {
        Entwurfsfelder {
            an: "Max".into(),
            betreff: "Angebot".into(),
            text: text.into(),
            ..Entwurfsfelder::default()
        }
    }

    fn nachricht(speicher: &mut Speicher, uid: &str, message_id: &str) {
        speicher
            .nachrichten_schreiben(&[Nachrichtenzeile {
                id: format!("{ORDNER}/{uid}"),
                konto_id: "k1".into(),
                ordner_id: ORDNER.into(),
                server_kennung: uid.into(),
                message_id: Some(message_id.into()),
                thread_schluessel: uid.into(),
                betreff: "Angebot".into(),
                betreff_normalisiert: "angebot".into(),
                von_name: None,
                von_adresse: "test@beispiel.de".into(),
                gesendet_am: 5,
                groesse: 1,
                flaggen: "entwurf,gelesen".into(),
                gelesen: true,
                markiert: false,
                hat_anhang: false,
                empfaenger: None,
            }])
            .expect("Nachricht");
    }

    /// Einlegen, wie es der Kern tut: vormerken, dann bestätigen.
    fn hochladen(speicher: &mut Speicher, id: &str, uid: &str) {
        let aenderung = speicher.entwurf(id).expect("lesen").expect("da").aenderung;
        let kopie = speicher
            .entwurf_kopie_vormerken(id, ORDNER, &format!("entwurf.{id}.{uid}@rustymail"))
            .expect("vormerken");
        speicher
            .entwurf_kopie_liegt(kopie, aenderung, Some(uid), Some(7))
            .expect("liegt");
    }

    #[test]
    fn eine_ueberholte_speicherung_ueberschreibt_die_neuere_nicht() {
        let mut s = speicher();
        assert_eq!(
            s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
                .expect("1"),
            Gespeichert::Neu
        );
        assert_eq!(
            s.entwurf_schreiben(&kopf("e"), &felder("drei"), 3, 30)
                .expect("3"),
            Gespeichert::Geaendert
        );
        assert_eq!(
            s.entwurf_schreiben(&kopf("e"), &felder("zwei"), 2, 20)
                .expect("2"),
            Gespeichert::Uebergangen
        );
        assert_eq!(
            s.entwurf("e").expect("lesen").expect("da").felder.text,
            "drei"
        );
    }

    #[test]
    fn gleicher_inhalt_geht_nicht_noch_einmal_zum_server() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        assert_eq!(s.entwuerfe_hochzuladende("k1").expect("offen"), ["e"]);
        hochladen(&mut s, "e", "11");
        assert!(s.entwuerfe_hochzuladende("k1").expect("offen").is_empty());
        assert_eq!(
            s.entwurf_schreiben(&kopf("e"), &felder("eins"), 2, 20)
                .expect("gleich"),
            Gespeichert::Unveraendert
        );
        assert!(s.entwuerfe_hochzuladende("k1").expect("offen").is_empty());
    }

    #[test]
    fn eine_neue_fassung_ueberholt_die_alte_kopie() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        hochladen(&mut s, "e", "11");
        assert!(s.entwurf_kopien_ueberholte("k1").expect("keine").is_empty());
        s.entwurf_schreiben(&kopf("e"), &felder("zwei"), 2, 20)
            .expect("neu");
        hochladen(&mut s, "e", "12");
        let weg = s.entwurf_kopien_ueberholte("k1").expect("eine");
        assert_eq!(weg.len(), 1);
        assert_eq!(weg[0].kennung.as_deref(), Some("11"));
        s.entwurf_kopie_weg(weg[0].id).expect("weg");
        assert!(s.entwurf_kopien_ueberholte("k1").expect("keine").is_empty());
    }

    #[test]
    fn nach_dem_beenden_belebt_ihn_keine_spaete_speicherung() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        // Das Hochladen läuft noch, während gesendet wird.
        let kopie = s
            .entwurf_kopie_vormerken("e", ORDNER, "entwurf.e.1@rustymail")
            .expect("vormerken");
        s.entwurf_beenden("e", 20).expect("beenden");
        s.entwurf_kopie_liegt(kopie, 1, Some("11"), Some(7))
            .expect("liegt");

        assert_eq!(
            s.entwurf_schreiben(&kopf("e"), &felder("spät"), 9, 30)
                .expect("spät"),
            Gespeichert::Uebergangen
        );
        assert!(s.entwuerfe_offene("k1").expect("offene").is_empty());
        // Die Kopie, die danach noch ankam, muss weg.
        assert_eq!(s.entwurf_kopien_ueberholte("k1").expect("eine").len(), 1);
        // Und solange sie liegt, bleibt der Riegel.
        assert_eq!(s.entwuerfe_aufraeumen(1_000).expect("aufräumen"), 0);
        s.entwurf_kopie_weg(kopie).expect("weg");
        assert_eq!(s.entwuerfe_aufraeumen(1_000).expect("aufräumen"), 1);
    }

    #[test]
    fn eigene_kopien_stehen_nicht_ein_zweites_mal_in_der_liste() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        hochladen(&mut s, "e", "11");
        nachricht(&mut s, "11", "entwurf.e.11@rustymail");
        nachricht(&mut s, "20", "fremd@woanders");
        let fremde = s.serverentwuerfe(ORDNER).expect("Liste");
        assert_eq!(fremde.len(), 1);
        assert_eq!(fremde[0].nachricht_id, format!("{ORDNER}/20"));
        assert_eq!(
            s.entwurf_zu_kopie(ORDNER, "11").expect("zu"),
            Some("e".into())
        );
    }

    #[test]
    fn anderswo_geloescht_verschwindet_er_anderswo_geloescht_und_hier_geaendert_bleibt_er() {
        let mut s = speicher();
        for id in ["sauber", "geaendert"] {
            s.entwurf_schreiben(&kopf(id), &felder("eins"), 1, 10)
                .expect("neu");
        }
        hochladen(&mut s, "sauber", "11");
        hochladen(&mut s, "geaendert", "12");
        // Noch nicht abgeglichen: Dass sie fehlen, heisst nichts.
        assert_eq!(s.entwuerfe_nachziehen(ORDNER).expect("nachziehen"), 0);
        nachricht(&mut s, "11", "entwurf.sauber.11@rustymail");
        nachricht(&mut s, "12", "entwurf.geaendert.12@rustymail");
        assert_eq!(s.entwuerfe_nachziehen(ORDNER).expect("nachziehen"), 0);

        s.entwurf_schreiben(&kopf("geaendert"), &felder("zwei"), 2, 20)
            .expect("neu");
        s.nachrichten_entfernen(ORDNER, &["11".into(), "12".into()])
            .expect("weg");
        assert_eq!(s.entwuerfe_nachziehen(ORDNER).expect("nachziehen"), 1);

        let offen: Vec<String> = s
            .entwuerfe_offene("k1")
            .expect("offene")
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(offen, ["geaendert"]);
        assert_eq!(
            s.entwuerfe_hochzuladende("k1").expect("offen"),
            ["geaendert"]
        );
        // Wer in der offenen Maske weiterschreibt, holt ihn zurück.
        s.entwurf_schreiben(&kopf("sauber"), &felder("weiter"), 2, 30)
            .expect("weiter");
        assert_eq!(s.entwuerfe_offene("k1").expect("offene").len(), 2);
    }

    #[test]
    fn ein_serverwechsel_vergisst_die_kopien_nicht_die_entwuerfe() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        hochladen(&mut s, "e", "11");
        s.konto_bestand_leeren("k1").expect("leeren");
        assert_eq!(s.entwuerfe_offene("k1").expect("offene").len(), 1);
        assert!(s.entwurf_kopien_ueberholte("k1").expect("keine").is_empty());
        assert_eq!(s.entwuerfe_hochzuladende("k1").expect("offen"), ["e"]);
    }

    #[test]
    fn ein_sendeversuch_steht_bis_er_geklaert_ist() {
        let mut s = speicher();
        s.entwurf_schreiben(&kopf("e"), &felder("eins"), 1, 10)
            .expect("neu");
        assert!(
            s.entwurf_versand_vormerken("e", "v.e.1@rustymail", 50)
                .expect("vormerken")
        );
        // Ein zweiter Versuch, solange der erste offen ist: nein.
        assert!(
            !s.entwurf_versand_vormerken("e", "v.e.2@rustymail", 60)
                .expect("zweiter")
        );
        let versand = Versand {
            message_id: "v.e.1@rustymail".into(),
            am: 50,
        };
        assert_eq!(
            s.entwurf("e").expect("lesen").expect("da").versand,
            Some(versand.clone())
        );
        assert_eq!(
            s.entwuerfe_im_versand("k1").expect("Liste"),
            [("e".to_owned(), versand)]
        );
        // Weiterschreiben löscht ihn nicht: Geklärt wird er ausdrücklich.
        s.entwurf_schreiben(&kopf("e"), &felder("zwei"), 2, 20)
            .expect("weiter");
        assert!(
            s.entwurf("e")
                .expect("lesen")
                .expect("da")
                .versand
                .is_some()
        );

        s.entwurf_versand_vergessen("e").expect("vergessen");
        assert!(s.entwuerfe_im_versand("k1").expect("Liste").is_empty());
        assert!(
            s.entwurf_versand_vormerken("e", "v.e.3@rustymail", 70)
                .expect("neu")
        );
        s.entwurf_beenden("e", 80).expect("beenden");
        assert!(s.entwuerfe_im_versand("k1").expect("Liste").is_empty());
        assert!(
            !s.entwurf_versand_vormerken("e", "v.e.4@rustymail", 90)
                .expect("beendet")
        );
    }

    #[test]
    fn die_signatur_uebersteht_eine_aenderung_am_konto() {
        let s = speicher();
        assert!(
            s.signatur_schreiben("k1", Some("Viele Grüße"))
                .expect("setzen")
        );
        assert!(
            !s.signatur_schreiben("gibtesnicht", Some("x"))
                .expect("setzen")
        );
        let mut konto = s.konto("k1").expect("lesen").expect("da");
        konto.beschriftung = "Umbenannt".into();
        s.konto_schreiben(&konto).expect("schreiben");
        assert_eq!(
            s.signatur("k1").expect("lesen").as_deref(),
            Some("Viele Grüße")
        );
    }
}
