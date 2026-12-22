//! Die Gesprächsliste eines Ordners: filtern, ordnen, blättern (#11664).
//!
//! Gefiltert wird das **Gespräch**, nicht die Nachricht: „Ungelesen" zeigt
//! jedes mit mindestens einer ungelesenen, mit seiner vollen Anzahl. Und
//! gefiltert wird vor dem `LIMIT` — sonst käme eine halbe Seite heraus, oder
//! eine leere, obwohl weiter hinten noch etwas liegt.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher, Threadzeile};

/// Welche Gespräche die Liste zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Listenfilter {
    #[default]
    Alle,
    Ungelesen,
    Markiert,
    MitAnhang,
}

/// Nach der Zeit der jüngsten Nachricht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Zeitfolge {
    #[default]
    NeuesteZuerst,
    AeltesteZuerst,
}

/// Die letzte Zeile der vorigen Seite. Das Gespräch gehört dazu: Zwei mit
/// derselben Sekunde an der Seitengrenze, und das zweite käme sonst nie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listenmarke {
    pub letzte_nachricht_am: i64,
    pub thread_schluessel: String,
}

/// Was die Reihenfolge nach Absender braucht, je Nachricht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absenderangabe {
    pub thread_schluessel: String,
    pub von_name: Option<String>,
    pub von_adresse: String,
    /// An und Kopie als JSON (siehe `schema/011_empfaenger.sql`).
    pub empfaenger: Option<String>,
}

impl Speicher {
    /// Eine Seite der Gesprächsliste nach der Zeit.
    ///
    /// Kein OFFSET — zwischen zwei Seiten kann Post eintreffen, und dann
    /// überspringt OFFSET genau so viele Zeilen, wie dazugekommen sind.
    ///
    /// `behalten` ist ein Gespräch, das auch dann dabei ist, wenn es dem
    /// Filter nicht mehr entspricht: das offene. Es wird beim Öffnen gelesen
    /// und verschwände sonst aus „Ungelesen", während man es liest.
    pub fn gespraeche(
        &self,
        ordner_id: &str,
        filter: Listenfilter,
        folge: Zeitfolge,
        nach: Option<&Listenmarke>,
        behalten: Option<&str>,
        anzahl: u32,
    ) -> Ergebnis<Vec<Threadzeile>> {
        let mut zeilen =
            self.gruppen(ordner_id, filter, folge, nach, behalten, i64::from(anzahl))?;
        self.betreffe_eintragen(ordner_id, &mut zeilen)?;
        Ok(zeilen)
    }

    /// Wie viele Nachrichten das Gespräch in der Leseansicht hat: die des
    /// Ordners und die eigenen Antworten aus `gesendet` (#11760). Dieselbe
    /// Nachricht in beiden (Kopie an sich selbst) zählt einmal, wie in
    /// `Kern::gespraech`. Ohne das stünde in der Liste „3“, und geöffnet
    /// wären es sechs.
    pub fn gespraech_anzahl(
        &self,
        ordner_id: &str,
        gesendet: Option<&str>,
        thread_schluessel: &str,
    ) -> Ergebnis<u32> {
        let mut abfrage = self.verbindung().prepare_cached(
            "SELECT count(DISTINCT coalesce(message_id, id))
             FROM nachrichten
             WHERE thread_schluessel = ?1 AND (ordner_id = ?2 OR ordner_id = ?3)",
        )?;
        let anzahl = abfrage
            .query_row(params![thread_schluessel, ordner_id, gesendet], |zeile| {
                zeile.get(0)
            })?;
        Ok(anzahl)
    }

    /// Alle Gespräche eines Ordners, neueste zuerst, noch ohne Betreff. Für
    /// eine Reihenfolge, die SQL nicht kennt: Den Betreff braucht nur die
    /// Seite, die am Ende gezeigt wird (`betreffe_eintragen`).
    pub fn gespraeche_ohne_betreff(
        &self,
        ordner_id: &str,
        filter: Listenfilter,
        behalten: Option<&str>,
    ) -> Ergebnis<Vec<Threadzeile>> {
        // -1: ohne Grenze.
        self.gruppen(
            ordner_id,
            filter,
            Zeitfolge::NeuesteZuerst,
            None,
            behalten,
            -1,
        )
    }

    fn gruppen(
        &self,
        ordner_id: &str,
        filter: Listenfilter,
        folge: Zeitfolge,
        nach: Option<&Listenmarke>,
        behalten: Option<&str>,
        grenze: i64,
    ) -> Ergebnis<Vec<Threadzeile>> {
        let passt = match filter {
            Listenfilter::Alle => "1",
            Listenfilter::Ungelesen => "ungelesen = 1",
            Listenfilter::Markiert => "markiert_gesamt = 1",
            Listenfilter::MitAnhang => "anhang_gesamt = 1",
        };
        let (vergleich, richtung) = match folge {
            Zeitfolge::NeuesteZuerst => ("<", "DESC"),
            Zeitfolge::AeltesteZuerst => (">", "ASC"),
        };
        let mut abfrage = self.verbindung().prepare_cached(&format!(
            // `letzte` ist das Spätere von jüngster Mail und Wiederkehr aus
            // dem Schlummern: Ein Umzug behält das Datum der Mail, und ein
            // geweckter Vorgang soll oben stehen, nicht auf dem Platz von
            // vor drei Wochen. Die Blättermarke rechnet mit demselben Wert.
            "SELECT n.thread_schluessel,
                    max(max(n.gesendet_am), coalesce(max(s.geweckt_am), 0)) AS letzte,
                    count(*)                                        AS anzahl,
                    max(CASE WHEN n.gelesen = 0 THEN 1 ELSE 0 END)  AS ungelesen,
                    max(n.markiert)                                 AS markiert_gesamt,
                    max(n.hat_anhang)                               AS anhang_gesamt,
                    group_concat(DISTINCT n.von_adresse)            AS beteiligte,
                    max(CASE WHEN s.geweckt_am IS NULL THEN s.bis END) AS schlummert_bis
             FROM nachrichten n
             LEFT JOIN schlummernd s
                    ON s.konto_id = n.konto_id AND s.message_id = n.message_id
             WHERE n.ordner_id = ?1
             GROUP BY n.thread_schluessel
             HAVING ({passt} OR n.thread_schluessel = ?2)
                AND (?3 IS NULL OR (letzte, n.thread_schluessel) {vergleich} (?3, ?4))
             ORDER BY letzte {richtung}, n.thread_schluessel {richtung}
             LIMIT ?5",
        ))?;
        let zeilen = abfrage
            .query_map(
                params![
                    ordner_id,
                    behalten,
                    nach.map(|marke| marke.letzte_nachricht_am),
                    nach.map(|marke| marke.thread_schluessel.as_str()),
                    grenze,
                ],
                |zeile| {
                    Ok(Threadzeile {
                        thread_schluessel: zeile.get(0)?,
                        betreff: String::new(),
                        letzte_nachricht_am: zeile.get(1)?,
                        anzahl: zeile.get(2)?,
                        ungelesen: zeile.get::<_, i32>(3)? == 1,
                        markiert: zeile.get::<_, i32>(4)? == 1,
                        hat_anhang: zeile.get::<_, i32>(5)? == 1,
                        beteiligte: zeile
                            .get::<_, Option<String>>(6)?
                            .unwrap_or_default()
                            .split(',')
                            .filter(|wert| !wert.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        schlummert_bis: zeile.get(7)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(zeilen)
    }

    /// Der Betreff kommt aus der NEUESTEN Nachricht des Gesprächs, nicht aus
    /// der ältesten: Wird ein Vorgang umbenannt („Re: Angebot" → „Auftrag
    /// 1147"), soll die Liste den neuen Namen zeigen.
    pub fn betreffe_eintragen(&self, ordner_id: &str, zeilen: &mut [Threadzeile]) -> Ergebnis<()> {
        // `+`: Über das Gespräch sind es eine Handvoll Zeilen. Sonst nimmt
        // SQLite den Ordner nach Zeit und läuft ihn von der neuesten Mail her
        // ab — bei „Älteste zuerst" je Zeile fast ganz (20 000 Mails: 163 ms
        // statt der Zeit der Liste selbst).
        let mut abfrage = self.verbindung().prepare_cached(
            "SELECT betreff FROM nachrichten
             WHERE +ordner_id = ?1 AND thread_schluessel = ?2
             ORDER BY gesendet_am DESC LIMIT 1",
        )?;
        for zeile in zeilen {
            zeile.betreff = abfrage
                .query_row(params![ordner_id, zeile.thread_schluessel], |zeile| {
                    zeile.get(0)
                })
                .optional()?
                .unwrap_or_default();
        }
        Ok(())
    }

    /// Absender und Empfänger aller Nachrichten eines Ordners, neueste
    /// zuerst. In einem Zug statt je Gespräch: Für die Reihenfolge nach
    /// Absender braucht es jedes.
    pub fn absenderangaben(&self, ordner_id: &str) -> Ergebnis<Vec<Absenderangabe>> {
        let zeilen = self
            .verbindung()
            .prepare_cached(
                "SELECT thread_schluessel, von_name, von_adresse, empfaenger
                 FROM nachrichten WHERE ordner_id = ?1 ORDER BY gesendet_am DESC",
            )?
            .query_map([ordner_id], |zeile| {
                Ok(Absenderangabe {
                    thread_schluessel: zeile.get(0)?,
                    von_name: zeile.get(1)?,
                    von_adresse: zeile.get(2)?,
                    empfaenger: zeile.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(zeilen)
    }

    /// Ob beim Server ältere Mails liegen können, die nicht im Bestand sind:
    /// Der erste Abgleich holt nur die neuesten `fenster`. Hat ein Abgleich
    /// oder das Nachholen das Ende erreicht, steht es fest (`vollstaendig`).
    /// Sonst nennt IMAP die Anzahl beim Server; wo sie fehlt (JMAP), gilt ein
    /// volles Fenster als Zeichen dafür.
    pub fn aeltere_moeglich(&self, ordner_id: &str, fenster: u32) -> Ergebnis<bool> {
        let (vollstaendig, server, hier): (Option<bool>, Option<u32>, u32) =
            self.verbindung().query_row(
                "SELECT (SELECT vollstaendig FROM ordner WHERE id = ?1),
                        (SELECT server_anzahl FROM ordner WHERE id = ?1),
                        (SELECT count(*) FROM nachrichten WHERE ordner_id = ?1)",
                [ordner_id],
                |zeile| Ok((zeile.get(0)?, zeile.get(1)?, zeile.get(2)?)),
            )?;
        Ok(match (vollstaendig, server) {
            (Some(true), _) => false,
            (_, Some(server)) => server > hier,
            (Some(false), None) => true,
            (None, None) => hier >= fenster,
        })
    }

    /// Die gemerkte Sortierung eines Ordners (`schema/013_sortierung.sql`).
    pub fn sortierung(&self, ordner_id: &str) -> Ergebnis<Option<String>> {
        Ok(self
            .verbindung()
            .query_row(
                "SELECT sortierung FROM ordner WHERE id = ?1",
                [ordner_id],
                |zeile| zeile.get(0),
            )
            .optional()?
            .flatten())
    }

    /// Merkt sie. Der Ordner muss angelegt sein (`ordner_sichern`).
    pub fn sortierung_merken(&self, ordner_id: &str, sortierung: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE ordner SET sortierung = ?2 WHERE id = ?1",
            params![ordner_id, sortierung],
        )?;
        Ok(())
    }
}
