//! Die Volltextsuche über den eigenen Bestand.
//!
//! Zwei Regeln bestimmen alles hier:
//!
//! 1. **Index und Eingabe gehen durch dieselbe Funktion** ([`suchform`]).
//!    Auf dem Handy tippt kaum jemand Umlaute, und in den Mails stehen beide
//!    Schreibweisen: „Grüße", „Gruesse", „Grusse" müssen einander finden.
//!    Wer nur eine Seite normalisiert, verschiebt das Problem.
//! 2. **Die Eingabe erreicht `MATCH` nie roh.** FTS5 hat eine eigene
//!    Abfragesprache — `"`, `-`, `*`, `NEAR`, `OR`, Spaltenfilter. Ein
//!    Anführungszeichen im Suchfeld wäre sonst ein Syntaxfehler, ein
//!    `betreff:` ein Filter, den niemand wollte. Die Eingabe wird in Wörter
//!    zerlegt, und jedes Wort geht als Zeichenkette mit Präfix-Stern hinein.

use rusqlite::{OptionalExtension, params};

use crate::{Ergebnis, Speicher};

/// Höchstens so viele Wörter aus einer Eingabe. Wer einen ganzen Absatz ins
/// Suchfeld kopiert, sucht nicht, und jedes Wort ist ein eigener Indexlauf.
const WOERTER_MAX: usize = 8;

/// Die Suchform eines Textes: kleingeschrieben, deutsche Ersatzschreibung
/// und Umlaut auf denselben Vokal gefaltet, Akzente weg.
///
/// - „ä", „ae" → „a"; „ö", „oe" → „o"; „ü", „ue" → „u"; „ß" → „ss".
///   So finden sich „Grüße", „Gruesse" und „Grusse" gegenseitig — die
///   Faltung auf den nackten Vokal ist die einzige, die alle drei trifft.
///   „ä" → „ae" (die übliche Richtung) fände „grusse" nicht.
/// - Zerlegte Zeichen (a + U+0308, aus macOS-Dateinamen und PDFs) verlieren
///   ihr Zeichen hier und nicht erst im Tokenizer: Sonst bliebe „u" + U+0308
///   + „e" ein „ue", das die Faltung nicht mehr sieht.
/// - Übrige Akzente (é, ç, ñ) im vorzerlegten Zustand nimmt danach der
///   Tokenizer (`remove_diacritics 2`).
///
/// Der Preis: Wörter mit einem echten „ae/oe/ue" falten mit („Michael" →
/// „michal", „Poet" → „pot"). Das trifft Index und Eingabe gleich und kostet
/// höchstens einen überzähligen Treffer — eine Suche, die „grusse" nicht
/// findet, kostet die gesuchte Mail.
pub fn suchform(text: &str) -> String {
    let mut zwischen = String::with_capacity(text.len());
    for zeichen in text.chars() {
        if ('\u{0300}'..='\u{036F}').contains(&zeichen) {
            continue;
        }
        for klein in zeichen.to_lowercase() {
            match klein {
                'ä' => zwischen.push('a'),
                'ö' => zwischen.push('o'),
                'ü' => zwischen.push('u'),
                'ß' => zwischen.push_str("ss"),
                anderes => zwischen.push(anderes),
            }
        }
    }

    let mut ergebnis = String::with_capacity(zwischen.len());
    let mut zeichen = zwischen.chars().peekable();
    while let Some(aktuell) = zeichen.next() {
        ergebnis.push(aktuell);
        if matches!(aktuell, 'a' | 'o' | 'u') && zeichen.peek() == Some(&'e') {
            zeichen.next();
        }
    }
    ergebnis
}

/// Die Wörter einer Eingabe in Suchform, in Reihenfolge, ohne Doppelte.
///
/// Ein Wort ist, was der Tokenizer `unicode61` auch als Wort sieht:
/// Buchstaben und Ziffern. Alles andere trennt — und fällt damit weg, auch
/// jedes Zeichen mit Bedeutung in der FTS5-Abfragesprache.
pub fn suchwoerter(eingabe: &str) -> Vec<String> {
    let mut woerter: Vec<String> = Vec::new();
    for wort in suchform(eingabe).split(|zeichen: char| !zeichen.is_alphanumeric()) {
        if wort.is_empty() || woerter.iter().any(|da| da == wort) {
            continue;
        }
        woerter.push(wort.to_owned());
        if woerter.len() == WOERTER_MAX {
            break;
        }
    }
    woerter
}

/// Der FTS5-Ausdruck für eine Eingabe: jedes Wort als Präfix, alle müssen
/// vorkommen, gleich in welcher Spalte und Reihenfolge. `None`, wenn kein
/// Wort übrig bleibt — dann gibt es nichts zu suchen, und eine leere
/// Abfrage an FTS5 wäre ein Fehler.
pub fn ausdruck(eingabe: &str) -> Option<String> {
    let woerter = suchwoerter(eingabe);
    if woerter.is_empty() {
        return None;
    }
    // In Anführungszeichen ist ein Wort eine Zeichenkette und nie ein
    // Schlüsselwort (`OR`, `NOT`, `NEAR`). Ein `"` kann nach `suchwoerter`
    // nicht mehr darin stehen; verdoppelt wird trotzdem, damit diese Zeile
    // nicht von der Zerlegung oben abhängt.
    Some(
        woerter
            .iter()
            .map(|wort| format!("\"{}\"*", wort.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Ein Treffer: ein Gespräch in einem Ordner, mit der neuesten passenden
/// Nachricht darin. Liegt dasselbe Gespräch in zwei Ordnern (Eingang und
/// Gesendet), sind das zwei Treffer — geöffnet wird ein Gespräch immer in
/// einem Ordner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suchzeile {
    pub ordner_id: String,
    pub ordner_pfad: String,
    pub thread_schluessel: String,
    /// Die neueste Nachricht des Gesprächs, auf die die Suche passt.
    pub nachricht_id: String,
    /// Betreff dieser Nachricht — nicht der neueste des Gesprächs: Er soll
    /// zeigen, WARUM das Gespräch gefunden wurde.
    pub betreff: String,
    /// Ihr Text, wie er abgelegt ist; `None` ohne geholten Körper.
    pub text: Option<String>,
    /// Ihr HTML, falls es keinen Textteil gibt.
    pub html: Option<String>,
    pub beteiligte: Vec<String>,
    pub letzte_nachricht_am: i64,
    pub anzahl: u32,
    pub ungelesen: bool,
    pub markiert: bool,
    pub hat_anhang: bool,
}

impl Speicher {
    /// Trägt die Kopfzeilen von höchstens `anzahl` Nachrichten ohne
    /// Suchzeile ein, neueste zuerst, und sagt, wie viele es waren.
    ///
    /// Für den Bestand von vor Fassung 5, in der es die Suchzeilen nicht gab,
    /// und für alles, was an `nachrichten_schreiben` vorbei hineingekommen
    /// ist. In Stapeln, jeder für sich festgeschrieben: Wird die App
    /// mittendrin beendet, fehlt beim nächsten Mal nur der Rest.
    pub fn suche_kopfzeilen_nachtragen(&mut self, anzahl: u32) -> Ergebnis<usize> {
        let fehlende: Vec<(String, String, Option<String>, String)> = {
            let mut abfrage = self.verbindung().prepare(
                "SELECT n.id, n.betreff, n.von_name, n.von_adresse FROM nachrichten n
                 WHERE NOT EXISTS (SELECT 1 FROM suchtext s WHERE s.nachricht_id = n.id)
                 ORDER BY n.gesendet_am DESC
                 LIMIT ?1",
            )?;
            abfrage
                .query_map([anzahl], |zeile| {
                    Ok((zeile.get(0)?, zeile.get(1)?, zeile.get(2)?, zeile.get(3)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if fehlende.is_empty() {
            return Ok(0);
        }

        let zweig = self.verbindung.transaction()?;
        {
            let mut befehl = zweig
                .prepare("INSERT INTO suchtext (nachricht_id, betreff, von) VALUES (?1, ?2, ?3)")?;
            for (id, betreff, von_name, von_adresse) in &fehlende {
                befehl.execute(params![
                    id,
                    suchform(betreff),
                    suchform_von(von_name.as_deref(), von_adresse)
                ])?;
            }
        }
        zweig.commit()?;
        tracing::info!(anzahl = fehlende.len(), "Suche: Kopfzeilen nachgetragen");
        Ok(fehlende.len())
    }

    /// Empfänger und Text einer Nachricht in den Index. `an` und `text` im
    /// Klartext — die Suchform rechnet diese Funktion selbst.
    ///
    /// Fehlt die Suchzeile (die Nachricht ist inzwischen weg), passiert
    /// nichts: Ein Körper, der nach dem Löschen eintrifft, ist kein Fehler.
    pub fn suchtext_koerper(&self, nachricht_id: &str, an: &str, text: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE suchtext SET an = ?2, text = ?3 WHERE nachricht_id = ?1",
            params![nachricht_id, suchform(an), suchform(text)],
        )?;
        Ok(())
    }

    /// Nachrichten, deren Körper geholt ist, deren Text aber noch nicht im
    /// Index steht — mit ihrer Rohfassung, aus der der Kern ihn gewinnt.
    /// Für den einmaligen Nachbau auf Geräten mit Bestand von vor Fassung 5,
    /// und als Netz für einen Absturz zwischen Körper und Index.
    pub fn suche_offene_koerper(&self, anzahl: u32) -> Ergebnis<Vec<(String, Vec<u8>)>> {
        let mut abfrage = self.verbindung().prepare(
            "SELECT n.id, k.roh FROM nachrichten n
             JOIN suchtext s ON s.nachricht_id = n.id
             JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.koerper_geholt = 1 AND s.text IS NULL AND k.roh IS NOT NULL
             ORDER BY n.gesendet_am DESC
             LIMIT ?1",
        )?;
        let zeilen = abfrage
            .query_map([anzahl], |zeile| Ok((zeile.get(0)?, zeile.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(zeilen)
    }

    /// Markiert eine Nachricht als „Körper im Index", ohne Text — für eine
    /// Rohfassung, die sich nicht zerlegen lässt. Sonst stünde sie bei jedem
    /// Nachbau wieder vorne an.
    pub fn suchtext_ohne_koerper(&self, nachricht_id: &str) -> Ergebnis<()> {
        self.verbindung().execute(
            "UPDATE suchtext SET an = coalesce(an, ''), text = '' WHERE nachricht_id = ?1",
            [nachricht_id],
        )?;
        Ok(())
    }

    /// Sucht in allen Ordnern eines Kontos. Neueste Treffer zuerst.
    ///
    /// Eine leere oder wortlose Eingabe liefert nichts, keinen Fehler.
    pub fn suchen(&self, konto_id: &str, eingabe: &str, anzahl: u32) -> Ergebnis<Vec<Suchzeile>> {
        self.suchen_mit(konto_id, eingabe, anzahl, &[])
    }

    /// Wie [`Speicher::suchen`], und dazu die Gespräche der Nachrichten
    /// `dazu` — die Funde einer Suche beim Server. Die erscheinen auch dann,
    /// wenn der eigene Index sie nicht trifft: Ihr Körper ist vielleicht nicht
    /// geholt, und der Server sucht Teilzeichenketten, wo der Index Wortanfänge
    /// sucht. So gibt es EINE Trefferliste, gleich woher der Treffer kommt.
    ///
    /// `anzahl` begrenzt nur die Treffer des Index; die Funde kommen alle
    /// dazu — sonst fielen ältere Funde hinter neuere lokale Treffer zurück,
    /// und die Suche beim Server hätte scheinbar nichts gebracht.
    pub fn suchen_mit(
        &self,
        konto_id: &str,
        eingabe: &str,
        anzahl: u32,
        dazu: &[String],
    ) -> Ergebnis<Vec<Suchzeile>> {
        let mut gruppen = match ausdruck(eingabe) {
            Some(ausdruck) => self.gruppen_im_index(konto_id, &ausdruck, anzahl)?,
            None => Vec::new(),
        };
        if !dazu.is_empty() {
            let mut fund = self.verbindung().prepare_cached(
                "SELECT n.ordner_id, o.pfad, n.thread_schluessel, n.id, n.gesendet_am
                 FROM nachrichten n JOIN ordner o ON o.id = n.ordner_id
                 WHERE n.id = ?1 AND n.konto_id = ?2",
            )?;
            for nachricht_id in dazu {
                let Some(gruppe) = fund
                    .query_row(params![nachricht_id, konto_id], Gruppe::aus_zeile)
                    .optional()?
                else {
                    continue;
                };
                // Je Ordner und Gespräch eine Zeile; den Betreff trägt die
                // neueste passende Nachricht.
                match gruppen.iter_mut().find(|da| {
                    da.ordner_id == gruppe.ordner_id
                        && da.thread_schluessel == gruppe.thread_schluessel
                }) {
                    Some(da) if da.juengster >= gruppe.juengster => {}
                    Some(da) => *da = gruppe,
                    None => gruppen.push(gruppe),
                }
            }
            gruppen.sort_by_key(|gruppe| std::cmp::Reverse(gruppe.juengster));
        }
        self.zeilen_zu(gruppen)
    }

    /// Die Gespräche, die der Index für `ausdruck` trifft, neueste zuerst.
    fn gruppen_im_index(
        &self,
        konto_id: &str,
        ausdruck: &str,
        anzahl: u32,
    ) -> Ergebnis<Vec<Gruppe>> {
        // Erst die Gespräche, dann ihre Kennzahlen. Gruppiert wird je Ordner
        // UND Gespräch; die neueste passende Nachricht trägt den Betreff.
        // Die Verbindung mit `nachrichten` ist zugleich der Riegel gegen
        // Geistertreffer: Was dort fehlt, erscheint nicht.
        let mut abfrage = self.verbindung().prepare(
            // `id` neben `max(gesendet_am)`: SQLite nimmt eine nackte Spalte
            // aus der Zeile, die das max() liefert — die neueste passende
            // Nachricht, ohne die Treffer je Gruppe ein zweites Mal zu
            // suchen. (Eine Unterabfrage auf die CTE an dieser Stelle hat
            // den FTS-Lauf je Gruppe wiederholt: 400 ms statt 10.)
            "WITH passend AS MATERIALIZED (SELECT rowid AS zeile FROM suche WHERE suche MATCH ?1)
             SELECT n.ordner_id, o.pfad, n.thread_schluessel, n.id, max(n.gesendet_am) AS juengster
             FROM passend p
             JOIN suchtext s INDEXED BY suchtext_zur_nachricht ON s.zeile = p.zeile
             JOIN nachrichten n ON n.id = s.nachricht_id
             JOIN ordner o ON o.id = n.ordner_id
             WHERE n.konto_id = ?2
             GROUP BY n.ordner_id, n.thread_schluessel
             ORDER BY juengster DESC
             LIMIT ?3",
        )?;
        let gruppen = abfrage
            .query_map(
                params![ausdruck, konto_id, anzahl.max(1)],
                Gruppe::aus_zeile,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(gruppen)
    }

    /// Die Kennzahlen und die passende Nachricht je Gespräch.
    fn zeilen_zu(&self, gruppen: Vec<Gruppe>) -> Ergebnis<Vec<Suchzeile>> {
        // `+ordner_id`: Ohne das wählt SQLite den Index über Ordner und Zeit
        // und läuft den ganzen Ordner ab — bei 50 Treffern 50-mal. Über das
        // Gespräch sind es eine Handvoll Zeilen.
        let mut kennzahlen = self.verbindung().prepare_cached(
            "SELECT max(gesendet_am),
                    count(*),
                    max(CASE WHEN gelesen = 0 THEN 1 ELSE 0 END),
                    max(markiert),
                    max(hat_anhang),
                    group_concat(DISTINCT von_adresse)
             FROM nachrichten
             WHERE +ordner_id = ?1 AND thread_schluessel = ?2",
        )?;
        let mut nachricht = self.verbindung().prepare_cached(
            "SELECT n.betreff, k.text, k.html FROM nachrichten n
             LEFT JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.id = ?1",
        )?;

        let mut liste = Vec::with_capacity(gruppen.len());
        for Gruppe {
            ordner_id,
            ordner_pfad,
            thread_schluessel,
            nachricht_id,
            ..
        } in gruppen
        {
            let (letzte, anzahl, ungelesen, markiert, hat_anhang, beteiligte) = kennzahlen
                .query_row(params![&ordner_id, &thread_schluessel], |zeile| {
                    Ok((
                        zeile.get::<_, i64>(0)?,
                        zeile.get::<_, u32>(1)?,
                        zeile.get::<_, i32>(2)? == 1,
                        zeile.get::<_, i32>(3)? == 1,
                        zeile.get::<_, i32>(4)? == 1,
                        zeile.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    ))
                })?;
            let Some((betreff, text, html)) = nachricht
                .query_row([&nachricht_id], |zeile| {
                    Ok((zeile.get(0)?, zeile.get(1)?, zeile.get(2)?))
                })
                .optional()?
            else {
                continue;
            };

            liste.push(Suchzeile {
                ordner_id,
                ordner_pfad,
                thread_schluessel,
                nachricht_id,
                betreff,
                text,
                html,
                beteiligte: beteiligte
                    .split(',')
                    .filter(|wert| !wert.is_empty())
                    .map(str::to_owned)
                    .collect(),
                letzte_nachricht_am: letzte,
                anzahl,
                ungelesen,
                markiert,
                hat_anhang,
            });
        }
        Ok(liste)
    }
}

/// Ein getroffenes Gespräch in einem Ordner, vor den Kennzahlen.
struct Gruppe {
    ordner_id: String,
    ordner_pfad: String,
    thread_schluessel: String,
    /// Die neueste passende Nachricht.
    nachricht_id: String,
    juengster: i64,
}

impl Gruppe {
    fn aus_zeile(zeile: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            ordner_id: zeile.get(0)?,
            ordner_pfad: zeile.get(1)?,
            thread_schluessel: zeile.get(2)?,
            nachricht_id: zeile.get(3)?,
            juengster: zeile.get(4)?,
        })
    }
}

/// Die Suchform des Absenders: Name und Adresse, damit beide finden.
pub(crate) fn suchform_von(name: Option<&str>, adresse: &str) -> String {
    match name {
        Some(name) if !name.trim().is_empty() => suchform(&format!("{name} {adresse}")),
        _ => suchform(adresse),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KontoZeile, Nachrichtenzeile};

    #[test]
    fn suchform_faltet_umlaut_und_ersatzschreibung_gleich() {
        assert_eq!(suchform("Grüße"), "grusse");
        assert_eq!(suchform("Gruesse"), "grusse");
        assert_eq!(suchform("grusse"), "grusse");
        assert_eq!(suchform("MÜLLER"), "muller");
        assert_eq!(suchform("Göttingen"), suchform("goettingen"));
        assert_eq!(suchform("Bäckerei"), suchform("baeckerei"));
        // Zerlegt: u + U+0308.
        assert_eq!(suchform("Gru\u{0308}sse"), "grusse");
        assert_eq!(suchform("Gru\u{0308}e"), suchform("grü"));
    }

    #[test]
    fn eingabe_wird_zu_woertern_ohne_abfragesprache() {
        assert_eq!(ausdruck("  "), None);
        assert_eq!(ausdruck("\"*-:()"), None);
        assert_eq!(
            ausdruck("Angebot \"Müller\" -NOT betreff:x*").as_deref(),
            Some("\"angebot\"* \"muller\"* \"not\"* \"betreff\"* \"x\"*")
        );
        assert_eq!(suchwoerter("a a b A").len(), 2, "Doppelte fallen weg");
        assert_eq!(
            suchwoerter(
                &"wort "
                    .repeat(3)
                    .chars()
                    .chain("a b c d e f g h i j".chars())
                    .collect::<String>()
            )
            .len(),
            WOERTER_MAX
        );
    }

    fn speicher() -> Speicher {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        for konto in ["k1", "k2"] {
            speicher
                .konto_schreiben(&KontoZeile {
                    id: konto.into(),
                    beschriftung: "Test".into(),
                    adresse: format!("{konto}@beispiel.de"),
                    protokoll: "imap".into(),
                    zugang_json: None,
                    tresor_kennung: None,
                    zuletzt_geprueft_am: None,
                    gesundheit: None,
                    absendername: None,
                })
                .expect("Konto");
            for pfad in ["INBOX", "Archiv"] {
                speicher
                    .ordner_sichern(&format!("{konto}/{pfad}"), konto, pfad, '/')
                    .expect("Ordner");
            }
        }
        speicher
    }

    fn zeile(
        ordner: &str,
        kennung: &str,
        thread: &str,
        betreff: &str,
        am: i64,
    ) -> Nachrichtenzeile {
        let konto = ordner.split('/').next().expect("Konto").to_owned();
        Nachrichtenzeile {
            id: format!("{ordner}/{kennung}"),
            konto_id: konto,
            ordner_id: ordner.into(),
            server_kennung: kennung.into(),
            message_id: None,
            thread_schluessel: thread.into(),
            betreff: betreff.into(),
            betreff_normalisiert: betreff.to_lowercase(),
            von_name: Some("Jürgen Weiß".into()),
            von_adresse: format!("absender{kennung}@beispiel.de"),
            gesendet_am: am,
            groesse: 1,
            flaggen: String::new(),
            gelesen: true,
            markiert: false,
            hat_anhang: false,
            empfaenger: None,
        }
    }

    fn treffer(speicher: &Speicher, konto: &str, eingabe: &str) -> Vec<String> {
        speicher
            .suchen(konto, eingabe, 50)
            .expect("suchen")
            .into_iter()
            .map(|zeile| zeile.nachricht_id)
            .collect()
    }

    #[test]
    fn funde_vom_server_erscheinen_auch_ohne_treffer_im_index() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[
                // Lokal gefunden, neu.
                zeile("k1/INBOX", "1", "t1", "Rechnung Dezember", 9_000),
                // Der Server hat „rechnung" mitten im Wort gefunden — der
                // Index sucht Wortanfänge und trifft es nicht.
                zeile("k1/Archiv", "7", "t7", "Sammelrechnung 2019", 1_000),
                // Im selben Gespräch wie 1, älter: keine zweite Zeile.
                zeile("k1/INBOX", "2", "t1", "Rechnung Dezember", 5_000),
                // Fremdes Konto: auch als „Fund" nie dabei.
                zeile("k2/INBOX", "9", "t9", "Sammelrechnung", 3_000),
            ])
            .expect("schreiben");

        let lokal = treffer(&speicher, "k1", "rechnung");
        assert_eq!(lokal, ["k1/INBOX/1"]);

        let zusammen: Vec<String> = speicher
            .suchen_mit(
                "k1",
                "rechnung",
                1,
                &[
                    "k1/Archiv/7".into(),
                    "k1/INBOX/2".into(),
                    "k2/INBOX/9".into(),
                    "k1/INBOX/gibtsnicht".into(),
                ],
            )
            .expect("suchen")
            .into_iter()
            .map(|zeile| zeile.nachricht_id)
            .collect();
        // Neueste zuerst; das Gespräch t1 einmal, mit seiner neuesten
        // passenden Nachricht; der Fund aus dem Archiv dazu, obwohl `anzahl`
        // schon vom Index ausgeschöpft ist.
        assert_eq!(zusammen, ["k1/INBOX/1", "k1/Archiv/7"]);

        // Ohne Wort für den Index (nur Satzzeichen) zählen allein die Funde.
        let nur_funde = speicher
            .suchen_mit("k1", "„…“", 10, &["k1/Archiv/7".into()])
            .expect("suchen");
        assert_eq!(nur_funde.len(), 1);
        assert_eq!(nur_funde[0].betreff, "Sammelrechnung 2019");
        assert_eq!(nur_funde[0].ordner_pfad, "Archiv");
    }

    #[test]
    fn kopfzeilen_und_koerper_werden_gefunden() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[
                zeile("k1/INBOX", "1", "t1", "Angebot Dachsanierung", 1_000),
                zeile("k1/INBOX", "2", "t2", "Rechnung März", 2_000),
            ])
            .expect("schreiben");

        assert_eq!(
            treffer(&speicher, "k1", "dachsan"),
            ["k1/INBOX/1"],
            "Präfix"
        );
        assert_eq!(treffer(&speicher, "k1", "Marz"), ["k1/INBOX/2"]);
        assert_eq!(
            treffer(&speicher, "k1", "juergen weiss").len(),
            2,
            "Absendername"
        );
        assert_eq!(
            treffer(&speicher, "k1", "absender2"),
            ["k1/INBOX/2"],
            "Adresse"
        );
        assert!(treffer(&speicher, "k1", "Ziegel").is_empty());

        speicher
            .koerper_schreiben(
                "k1/INBOX/1",
                Some("Die Ziegel kommen Montag."),
                None,
                b"roh",
            )
            .expect("Körper");
        speicher
            .suchtext_koerper(
                "k1/INBOX/1",
                "Bauleitung <bau@firma.de>",
                "Die Ziegel kommen Montag.\nViele Grüße",
            )
            .expect("Index");
        assert_eq!(treffer(&speicher, "k1", "ziegel"), ["k1/INBOX/1"], "Text");
        assert_eq!(
            treffer(&speicher, "k1", "bauleitung"),
            ["k1/INBOX/1"],
            "Empfänger"
        );
        assert_eq!(
            treffer(&speicher, "k1", "grusse"),
            ["k1/INBOX/1"],
            "Grüße ↔ grusse"
        );
        assert_eq!(treffer(&speicher, "k1", "Gruesse"), ["k1/INBOX/1"]);
        assert_eq!(
            treffer(&speicher, "k1", "ziegel angebot"),
            ["k1/INBOX/1"],
            "UND über Spalten"
        );
        assert!(treffer(&speicher, "k1", "ziegel rechnung").is_empty());
    }

    #[test]
    fn sonderzeichen_sind_kein_fehler() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[zeile(
                "k1/INBOX",
                "1",
                "t1",
                "Re: \"Angebot\" (v2) -- AND/OR",
                1,
            )])
            .expect("schreiben");
        for eingabe in [
            "\"",
            "\"angebot",
            "angebot\"",
            "-",
            "*",
            "a*b",
            "NOT",
            "OR",
            "AND",
            "NEAR(",
            "betreff:",
            "^",
            "(",
            ")",
            "{}",
            "'",
            "\\",
            "%",
            "_",
            "\0",
            "v2)",
        ] {
            speicher
                .suchen("k1", eingabe, 10)
                .unwrap_or_else(|fehler| panic!("„{eingabe}“ führte zu {fehler}"));
        }
        assert_eq!(treffer(&speicher, "k1", "\"angebot\""), ["k1/INBOX/1"]);
        assert_eq!(
            treffer(&speicher, "k1", "or"),
            ["k1/INBOX/1"],
            "OR ist ein Wort"
        );
        assert!(treffer(&speicher, "k1", "  ").is_empty());
    }

    #[test]
    fn geloeschte_und_verschobene_verschwinden_aus_der_suche() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[
                zeile("k1/INBOX", "1", "t1", "Kündigung", 1),
                zeile("k1/INBOX", "2", "t2", "Kündigung Nachtrag", 2),
                zeile("k1/Archiv", "3", "t3", "Kündigung alt", 3),
            ])
            .expect("schreiben");
        assert_eq!(treffer(&speicher, "k1", "kundigung").len(), 3);

        // Der Abgleich entfernt, was der Server nicht mehr hat.
        speicher
            .nachrichten_entfernen("k1/INBOX", &["1".to_owned()])
            .expect("entfernen");
        // Verschieben: lokal vergessen, im Ziel neu.
        speicher
            .nachricht_vergessen("k1/INBOX/2")
            .expect("vergessen");
        speicher
            .nachrichten_schreiben(&[zeile("k1/Archiv", "9", "t2", "Kündigung Nachtrag", 2)])
            .expect("schreiben");
        assert_eq!(
            treffer(&speicher, "k1", "kundigung"),
            ["k1/Archiv/3", "k1/Archiv/9"]
        );

        // UIDVALIDITY geändert: Ordner leer.
        speicher
            .ordner_zuruecksetzen("k1/Archiv", 7)
            .expect("zurücksetzen");
        assert!(treffer(&speicher, "k1", "kundigung").is_empty());

        // Und im Index selbst ist auch nichts übrig — nicht nur durch den Join verdeckt.
        let im_index: i64 = speicher
            .verbindung()
            .query_row(
                "SELECT count(*) FROM suche WHERE suche MATCH '\"kundigung\"'",
                [],
                |z| z.get(0),
            )
            .expect("zählen");
        assert_eq!(im_index, 0);
    }

    #[test]
    fn konto_leeren_und_loeschen_nehmen_den_index_mit() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[
                zeile("k1/INBOX", "1", "t1", "Vertrag", 1),
                zeile("k2/INBOX", "1", "t1", "Vertrag", 1),
            ])
            .expect("schreiben");
        assert_eq!(
            treffer(&speicher, "k1", "vertrag"),
            ["k1/INBOX/1"],
            "nur das eigene Konto"
        );

        speicher.konto_bestand_leeren("k1").expect("leeren");
        assert!(treffer(&speicher, "k1", "vertrag").is_empty());
        assert_eq!(treffer(&speicher, "k2", "vertrag"), ["k2/INBOX/1"]);

        speicher.konto_loeschen("k2").expect("löschen");
        let zeilen: i64 = speicher
            .verbindung()
            .query_row("SELECT count(*) FROM suchtext", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(zeilen, 0);
    }

    #[test]
    fn erneuter_abgleich_aendert_den_betreff_im_index() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[zeile("k1/INBOX", "1", "t1", "Entwurf", 1)])
            .expect("schreiben");
        speicher
            .nachrichten_schreiben(&[zeile("k1/INBOX", "1", "t1", "Endfassung", 1)])
            .expect("schreiben");
        assert!(treffer(&speicher, "k1", "entwurf").is_empty());
        assert_eq!(treffer(&speicher, "k1", "endfassung"), ["k1/INBOX/1"]);
    }

    #[test]
    fn gespraech_mit_mehreren_treffern_ist_eine_zeile_je_ordner() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[
                zeile("k1/INBOX", "1", "t1", "Angebot", 1),
                zeile("k1/INBOX", "2", "t1", "Re: Angebot", 5),
                zeile("k1/INBOX", "3", "t1", "Re: Termin", 9),
                zeile("k1/Archiv", "4", "t1", "Re: Angebot", 3),
            ])
            .expect("schreiben");
        let zeilen = speicher.suchen("k1", "angebot", 10).expect("suchen");
        assert_eq!(zeilen.len(), 2);
        assert_eq!(zeilen[0].ordner_pfad, "INBOX");
        assert_eq!(
            zeilen[0].nachricht_id, "k1/INBOX/2",
            "neueste PASSENDE, nicht neueste"
        );
        assert_eq!(zeilen[0].anzahl, 3);
        assert_eq!(zeilen[0].letzte_nachricht_am, 9);
        assert_eq!(zeilen[1].ordner_pfad, "Archiv");
    }

    #[test]
    fn bestand_von_vor_fassung_5_wird_nachgetragen() {
        let mut speicher = speicher();
        speicher
            .nachrichten_schreiben(&[zeile("k1/INBOX", "1", "t1", "Altbestand", 1)])
            .expect("schreiben");
        speicher
            .koerper_schreiben(
                "k1/INBOX/1",
                Some("x"),
                None,
                b"Subject: Altbestand\r\n\r\nx",
            )
            .expect("Körper");
        // So sieht ein Gerät aus, das Fassung 5 gerade erst bekommt.
        speicher
            .verbindung()
            .execute("DELETE FROM suchtext", [])
            .expect("leeren");
        assert!(treffer(&speicher, "k1", "altbestand").is_empty());

        assert_eq!(
            speicher
                .suche_kopfzeilen_nachtragen(100)
                .expect("nachtragen"),
            1
        );
        assert_eq!(
            speicher
                .suche_kopfzeilen_nachtragen(100)
                .expect("nachtragen"),
            0,
            "nur einmal"
        );
        assert_eq!(treffer(&speicher, "k1", "altbestand"), ["k1/INBOX/1"]);

        let offen = speicher.suche_offene_koerper(10).expect("offene");
        assert_eq!(offen.len(), 1);
        speicher
            .suchtext_ohne_koerper("k1/INBOX/1")
            .expect("markieren");
        assert!(
            speicher
                .suche_offene_koerper(10)
                .expect("offene")
                .is_empty()
        );
    }

    /// Die Faltung von ae/oe/ue trifft auch Wörter, in denen die Buchstaben
    /// keine Ersatzschreibung sind. Hier steht, was das praktisch heisst:
    /// Jedes Wort findet sich selbst und seine Anfänge, aber keines der
    /// Nachbarwörter, mit denen es sich verwechseln liesse.
    #[test]
    fn faltung_erzeugt_keine_absurden_treffer() {
        let mut speicher = speicher();
        let woerter = [
            "Feuer", "Michael", "Israel", "Mauer", "Poet", "Queue", "Fuer", "Muesli", "Steuer",
            "Boeing",
        ];
        let zeilen: Vec<_> = woerter
            .iter()
            .enumerate()
            .map(|(stelle, wort)| {
                zeile(
                    "k1/INBOX",
                    &stelle.to_string(),
                    &format!("t{stelle}"),
                    wort,
                    stelle as i64,
                )
            })
            .collect();
        speicher.nachrichten_schreiben(&zeilen).expect("schreiben");
        let betreffe = |eingabe: &str| -> Vec<String> {
            let mut liste: Vec<String> = speicher
                .suchen("k1", eingabe, 50)
                .expect("suchen")
                .into_iter()
                .map(|zeile| zeile.betreff)
                .collect();
            liste.sort();
            liste
        };

        for wort in woerter {
            assert_eq!(
                betreffe(wort),
                [wort],
                "{wort} findet sich selbst und nur sich"
            );
        }
        // Erwartete Nebenwirkung: „für" und „Fuer" sind dasselbe Wort.
        assert_eq!(betreffe("für"), ["Fuer"]);
        assert_eq!(betreffe("Müsli"), ["Muesli"]);
        // Kein Übergriff auf ähnliche, aber andere Wörter.
        for (eingabe, nicht) in [
            ("feuerwehr", "Feuer"),
            ("Mauser", "Mauer"),
            ("Pott", "Poet"),
            ("Israelit", "Israel"),
            ("Micha", ""),
            ("Fur", ""),
            ("Stur", "Steuer"),
            ("Mus", ""),
            ("Bong", "Boeing"),
        ] {
            let gefunden = betreffe(eingabe);
            if !nicht.is_empty() {
                assert!(
                    !gefunden.contains(&nicht.to_owned()),
                    "„{eingabe}“ fand {gefunden:?}"
                );
            }
        }
        // Die bekannten Grenzfälle der Faltung, ausdrücklich: Präfixe, die
        // in der Suchform übereinstimmen.
        assert_eq!(betreffe("Micha"), ["Michael"], "wie ohne Faltung auch");
        assert_eq!(betreffe("Fur"), ["Fuer"], "„fur“ ist „für“");
        assert_eq!(
            betreffe("Mus"),
            ["Muesli"],
            "„mus“ ist der Anfang von „müsli“"
        );
        assert_eq!(
            betreffe("Pot"),
            ["Poet"],
            "Poet faltet auf „pot“ — ein falscher Treffer"
        );
    }
}
