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

use crate::{Result, Store};

/// Höchstens so viele Wörter aus einer Eingabe. Wer einen ganzen Absatz ins
/// Suchfeld kopiert, sucht nicht, und jedes Wort ist ein eigener Indexlauf.
const MAX_TERMS: usize = 8;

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
pub fn search_form(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for ch in text.chars() {
        if ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }
        for lower in ch.to_lowercase() {
            match lower {
                'ä' => folded.push('a'),
                'ö' => folded.push('o'),
                'ü' => folded.push('u'),
                'ß' => folded.push_str("ss"),
                other => folded.push(other),
            }
        }
    }

    let mut result = String::with_capacity(folded.len());
    let mut ch = folded.chars().peekable();
    while let Some(current) = ch.next() {
        result.push(current);
        if matches!(current, 'a' | 'o' | 'u') && ch.peek() == Some(&'e') {
            ch.next();
        }
    }
    result
}

/// Die Wörter einer Eingabe in Suchform, in Reihenfolge, ohne Doppelte.
///
/// Ein Wort ist, was der Tokenizer `unicode61` auch als Wort sieht:
/// Buchstaben und Ziffern. Alles andere trennt — und fällt damit weg, auch
/// jedes Zeichen mit Bedeutung in der FTS5-Abfragesprache.
pub fn search_terms(input: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in search_form(input).split(|ch: char| !ch.is_alphanumeric()) {
        if term.is_empty() || terms.iter().any(|existing| existing == term) {
            continue;
        }
        terms.push(term.to_owned());
        if terms.len() == MAX_TERMS {
            break;
        }
    }
    terms
}

/// Der FTS5-Ausdruck für eine Eingabe: jedes Wort als Präfix, alle müssen
/// vorkommen, gleich in welcher Spalte und Reihenfolge. `None`, wenn kein
/// Wort übrig bleibt — dann gibt es nichts zu suchen, und eine leere
/// Abfrage an FTS5 wäre ein Fehler.
pub fn expression(input: &str) -> Option<String> {
    let terms = search_terms(input);
    if terms.is_empty() {
        return None;
    }
    // In Anführungszeichen ist ein Wort eine Zeichenkette und nie ein
    // Schlüsselwort (`OR`, `NOT`, `NEAR`). Ein `"` kann nach `suchwoerter`
    // nicht mehr darin stehen; verdoppelt wird trotzdem, damit diese Zeile
    // nicht von der Zerlegung oben abhängt.
    Some(
        terms
            .iter()
            .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Ein Treffer: ein Gespräch in einem Ordner, mit der neuesten passenden
/// Nachricht darin. Liegt dasselbe Gespräch in zwei Ordnern (Eingang und
/// Gesendet), sind das zwei Treffer — geöffnet wird ein Gespräch immer in
/// einem Ordner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    pub folder_id: String,
    pub folder_path: String,
    pub thread_key: String,
    /// Die neueste Nachricht des Gesprächs, auf die die Suche passt.
    pub local_id: String,
    /// Betreff dieser Nachricht — nicht der neueste des Gesprächs: Er soll
    /// zeigen, WARUM das Gespräch gefunden wurde.
    pub subject: String,
    /// Ihr Text, wie er abgelegt ist; `None` ohne geholten Körper.
    pub text: Option<String>,
    /// Ihr HTML, falls es keinen Textteil gibt.
    pub html: Option<String>,
    pub participants: Vec<String>,
    pub last_message_at: i64,
    pub count: u32,
    pub unread: bool,
    pub flagged: bool,
    pub has_attachment: bool,
}

impl Store {
    /// Trägt die Kopfzeilen von höchstens `anzahl` Nachrichten ohne
    /// Suchzeile ein, neueste zuerst, und sagt, wie viele es waren.
    ///
    /// Für den Bestand von vor Fassung 5, in der es die Suchzeilen nicht gab,
    /// und für alles, was an `nachrichten_schreiben` vorbei hineingekommen
    /// ist. In Stapeln, jeder für sich festgeschrieben: Wird die App
    /// mittendrin beendet, fehlt beim nächsten Mal nur der Rest.
    pub fn fill_in_search_headers(&mut self, count: u32) -> Result<usize> {
        let missing: Vec<(String, String, Option<String>, String)> = {
            let mut query = self.connection().prepare(
                "SELECT n.id, n.betreff, n.von_name, n.von_adresse FROM nachrichten n
                 WHERE NOT EXISTS (SELECT 1 FROM suchtext s WHERE s.nachricht_id = n.id)
                 ORDER BY n.gesendet_am DESC
                 LIMIT ?1",
            )?;
            query
                .query_map([count], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if missing.is_empty() {
            return Ok(0);
        }

        let tx = self.connection.transaction()?;
        {
            let mut statement = tx
                .prepare("INSERT INTO suchtext (nachricht_id, betreff, von) VALUES (?1, ?2, ?3)")?;
            for (id, subject, from_name, from_address) in &missing {
                statement.execute(params![
                    id,
                    search_form(subject),
                    search_form_of(from_name.as_deref(), from_address)
                ])?;
            }
        }
        tx.commit()?;
        tracing::info!(count = missing.len(), "Suche: Kopfzeilen nachgetragen");
        Ok(missing.len())
    }

    /// Empfänger und Text einer Nachricht in den Index. `an` und `text` im
    /// Klartext — die Suchform rechnet diese Funktion selbst.
    ///
    /// Fehlt die Suchzeile (die Nachricht ist inzwischen weg), passiert
    /// nichts: Ein Körper, der nach dem Löschen eintrifft, ist kein Fehler.
    pub fn set_search_body(&self, local_id: &str, to: &str, text: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE suchtext SET an = ?2, text = ?3 WHERE nachricht_id = ?1",
            params![local_id, search_form(to), search_form(text)],
        )?;
        Ok(())
    }

    /// Nachrichten, deren Körper geholt ist, deren Text aber noch nicht im
    /// Index steht — mit ihrer Rohfassung, aus der der Kern ihn gewinnt.
    /// Für den einmaligen Nachbau auf Geräten mit Bestand von vor Fassung 5,
    /// und als Netz für einen Absturz zwischen Körper und Index.
    pub fn bodies_pending_search(&self, count: u32) -> Result<Vec<(String, Vec<u8>)>> {
        let mut query = self.connection().prepare(
            "SELECT n.id, k.roh FROM nachrichten n
             JOIN suchtext s ON s.nachricht_id = n.id
             JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.koerper_geholt = 1 AND s.text IS NULL AND k.roh IS NOT NULL
             ORDER BY n.gesendet_am DESC
             LIMIT ?1",
        )?;
        let rows = query
            .query_map([count], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Markiert eine Nachricht als „Körper im Index", ohne Text — für eine
    /// Rohfassung, die sich nicht zerlegen lässt. Sonst stünde sie bei jedem
    /// Nachbau wieder vorne an.
    pub fn set_search_without_body(&self, local_id: &str) -> Result<()> {
        self.connection().execute(
            "UPDATE suchtext SET an = coalesce(an, ''), text = '' WHERE nachricht_id = ?1",
            [local_id],
        )?;
        Ok(())
    }

    /// Sucht in allen Ordnern eines Kontos. Neueste Treffer zuerst.
    ///
    /// Eine leere oder wortlose Eingabe liefert nichts, keinen Fehler.
    pub fn search_messages(
        &self,
        account_id: &str,
        input: &str,
        count: u32,
    ) -> Result<Vec<SearchRow>> {
        self.search_messages_with(account_id, input, count, &[])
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
    pub fn search_messages_with(
        &self,
        account_id: &str,
        input: &str,
        count: u32,
        extra: &[String],
    ) -> Result<Vec<SearchRow>> {
        let mut groups = match expression(input) {
            Some(expression) => self.groups_in_index(account_id, &expression, count)?,
            None => Vec::new(),
        };
        if !extra.is_empty() {
            let mut lookup = self.connection().prepare_cached(
                "SELECT n.ordner_id, o.pfad, n.thread_schluessel, n.id, n.gesendet_am
                 FROM nachrichten n JOIN ordner o ON o.id = n.ordner_id
                 WHERE n.id = ?1 AND n.konto_id = ?2",
            )?;
            for local_id in extra {
                let Some(group) = lookup
                    .query_row(params![local_id, account_id], Group::from_row)
                    .optional()?
                else {
                    continue;
                };
                // Je Ordner und Gespräch eine Zeile; den Betreff trägt die
                // neueste passende Nachricht.
                match groups.iter_mut().find(|existing| {
                    existing.folder_id == group.folder_id && existing.thread_key == group.thread_key
                }) {
                    Some(existing) if existing.newest_at >= group.newest_at => {}
                    Some(existing) => *existing = group,
                    None => groups.push(group),
                }
            }
            groups.sort_by_key(|group| std::cmp::Reverse(group.newest_at));
        }
        self.rows_for(groups)
    }

    /// Die Gespräche, die der Index für `ausdruck` trifft, neueste zuerst.
    fn groups_in_index(
        &self,
        account_id: &str,
        expression: &str,
        count: u32,
    ) -> Result<Vec<Group>> {
        // Erst die Gespräche, dann ihre Kennzahlen. Gruppiert wird je Ordner
        // UND Gespräch; die neueste passende Nachricht trägt den Betreff.
        // Die Verbindung mit `nachrichten` ist zugleich der Riegel gegen
        // Geistertreffer: Was dort fehlt, erscheint nicht.
        let mut query = self.connection().prepare(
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
        let groups = query
            .query_map(
                params![expression, account_id, count.max(1)],
                Group::from_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(groups)
    }

    /// Die Kennzahlen und die passende Nachricht je Gespräch.
    fn rows_for(&self, groups: Vec<Group>) -> Result<Vec<SearchRow>> {
        // `+ordner_id`: Ohne das wählt SQLite den Index über Ordner und Zeit
        // und läuft den ganzen Ordner ab — bei 50 Treffern 50-mal. Über das
        // Gespräch sind es eine Handvoll Zeilen.
        let mut stats = self.connection().prepare_cached(
            "SELECT max(gesendet_am),
                    count(*),
                    max(CASE WHEN gelesen = 0 THEN 1 ELSE 0 END),
                    max(markiert),
                    max(hat_anhang),
                    group_concat(DISTINCT von_adresse)
             FROM nachrichten
             WHERE +ordner_id = ?1 AND thread_schluessel = ?2",
        )?;
        let mut message = self.connection().prepare_cached(
            "SELECT n.betreff, k.text, k.html FROM nachrichten n
             LEFT JOIN koerper k ON k.nachricht_id = n.id
             WHERE n.id = ?1",
        )?;

        let mut list = Vec::with_capacity(groups.len());
        for Group {
            folder_id,
            folder_path,
            thread_key,
            local_id,
            ..
        } in groups
        {
            let (latest, count, unread, flagged, has_attachment, participants) =
                stats.query_row(params![&folder_id, &thread_key], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, u32>(1)?,
                        row.get::<_, i32>(2)? == 1,
                        row.get::<_, i32>(3)? == 1,
                        row.get::<_, i32>(4)? == 1,
                        row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    ))
                })?;
            let Some((subject, text, html)) = message
                .query_row([&local_id], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?
            else {
                continue;
            };

            list.push(SearchRow {
                folder_id,
                folder_path,
                thread_key,
                local_id,
                subject,
                text,
                html,
                participants: participants
                    .split(',')
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect(),
                last_message_at: latest,
                count,
                unread,
                flagged,
                has_attachment,
            });
        }
        Ok(list)
    }
}

/// Ein getroffenes Gespräch in einem Ordner, vor den Kennzahlen.
struct Group {
    folder_id: String,
    folder_path: String,
    thread_key: String,
    /// Die neueste passende Nachricht.
    local_id: String,
    newest_at: i64,
}

impl Group {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            folder_id: row.get(0)?,
            folder_path: row.get(1)?,
            thread_key: row.get(2)?,
            local_id: row.get(3)?,
            newest_at: row.get(4)?,
        })
    }
}

/// Die Suchform des Absenders: Name und Adresse, damit beide finden.
pub(crate) fn search_form_of(name: Option<&str>, address: &str) -> String {
    match name {
        Some(name) if !name.trim().is_empty() => search_form(&format!("{name} {address}")),
        _ => search_form(address),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountRow, MessageRow};

    #[test]
    fn search_form_folds_umlaut_and_transliteration_alike() {
        assert_eq!(search_form("Grüße"), "grusse");
        assert_eq!(search_form("Gruesse"), "grusse");
        assert_eq!(search_form("grusse"), "grusse");
        assert_eq!(search_form("MÜLLER"), "muller");
        assert_eq!(search_form("Göttingen"), search_form("goettingen"));
        assert_eq!(search_form("Bäckerei"), search_form("baeckerei"));
        // Zerlegt: u + U+0308.
        assert_eq!(search_form("Gru\u{0308}sse"), "grusse");
        assert_eq!(search_form("Gru\u{0308}e"), search_form("grü"));
    }

    #[test]
    fn input_becomes_terms_without_query_syntax() {
        assert_eq!(expression("  "), None);
        assert_eq!(expression("\"*-:()"), None);
        assert_eq!(
            expression("Angebot \"Müller\" -NOT betreff:x*").as_deref(),
            Some("\"angebot\"* \"muller\"* \"not\"* \"betreff\"* \"x\"*")
        );
        assert_eq!(search_terms("a a b A").len(), 2, "Doppelte fallen weg");
        assert_eq!(
            search_terms(
                &"wort "
                    .repeat(3)
                    .chars()
                    .chain("a b c d e f g h i j".chars())
                    .collect::<String>()
            )
            .len(),
            MAX_TERMS
        );
    }

    fn store() -> Store {
        let store = Store::in_memory().expect("Datenbank");
        for account in ["k1", "k2"] {
            store
                .write_account(&AccountRow {
                    id: account.into(),
                    label: "Test".into(),
                    address: format!("{account}@beispiel.de"),
                    protocol: "imap".into(),
                    server_access_json: None,
                    keyring_id: None,
                    last_checked_at: None,
                    health: None,
                    sender_name: None,
                })
                .expect("Konto");
            for path in ["INBOX", "Archiv"] {
                store
                    .save_folder(&format!("{account}/{path}"), account, path, '/')
                    .expect("Ordner");
            }
        }
        store
    }

    fn row(folder: &str, remote_id: &str, thread: &str, subject: &str, at: i64) -> MessageRow {
        let account = folder.split('/').next().expect("Konto").to_owned();
        MessageRow {
            id: format!("{folder}/{remote_id}"),
            account_id: account,
            folder_id: folder.into(),
            server_id: remote_id.into(),
            message_id: None,
            thread_key: thread.into(),
            subject: subject.into(),
            subject_normalized: subject.to_lowercase(),
            from_name: Some("Jürgen Weiß".into()),
            from_address: format!("absender{remote_id}@beispiel.de"),
            sent_at: at,
            size: 1,
            flags: String::new(),
            seen: true,
            flagged: false,
            has_attachment: false,
            recipients: None,
        }
    }

    fn hits(store: &Store, account: &str, input: &str) -> Vec<String> {
        store
            .search_messages(account, input, 50)
            .expect("suchen")
            .into_iter()
            .map(|row| row.local_id)
            .collect()
    }

    #[test]
    fn server_hits_appear_even_without_index_hits() {
        let mut store = store();
        store
            .write_messages(&[
                // Lokal gefunden, neu.
                row("k1/INBOX", "1", "t1", "Rechnung Dezember", 9_000),
                // Der Server hat „rechnung" mitten im Wort gefunden — der
                // Index sucht Wortanfänge und trifft es nicht.
                row("k1/Archiv", "7", "t7", "Sammelrechnung 2019", 1_000),
                // Im selben Gespräch wie 1, älter: keine zweite Zeile.
                row("k1/INBOX", "2", "t1", "Rechnung Dezember", 5_000),
                // Fremdes Konto: auch als „Fund" nie dabei.
                row("k2/INBOX", "9", "t9", "Sammelrechnung", 3_000),
            ])
            .expect("schreiben");

        let local = hits(&store, "k1", "rechnung");
        assert_eq!(local, ["k1/INBOX/1"]);

        let combined: Vec<String> = store
            .search_messages_with(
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
            .map(|row| row.local_id)
            .collect();
        // Neueste zuerst; das Gespräch t1 einmal, mit seiner neuesten
        // passenden Nachricht; der Fund aus dem Archiv dazu, obwohl `anzahl`
        // schon vom Index ausgeschöpft ist.
        assert_eq!(combined, ["k1/INBOX/1", "k1/Archiv/7"]);

        // Ohne Wort für den Index (nur Satzzeichen) zählen allein die Funde.
        let only_server_hits = store
            .search_messages_with("k1", "„…“", 10, &["k1/Archiv/7".into()])
            .expect("suchen");
        assert_eq!(only_server_hits.len(), 1);
        assert_eq!(only_server_hits[0].subject, "Sammelrechnung 2019");
        assert_eq!(only_server_hits[0].folder_path, "Archiv");
    }

    #[test]
    fn headers_and_body_are_found() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Angebot Dachsanierung", 1_000),
                row("k1/INBOX", "2", "t2", "Rechnung März", 2_000),
            ])
            .expect("schreiben");

        assert_eq!(hits(&store, "k1", "dachsan"), ["k1/INBOX/1"], "Präfix");
        assert_eq!(hits(&store, "k1", "Marz"), ["k1/INBOX/2"]);
        assert_eq!(hits(&store, "k1", "juergen weiss").len(), 2, "Absendername");
        assert_eq!(hits(&store, "k1", "absender2"), ["k1/INBOX/2"], "Adresse");
        assert!(hits(&store, "k1", "Ziegel").is_empty());

        store
            .write_body(
                "k1/INBOX/1",
                Some("Die Ziegel kommen Montag."),
                None,
                b"roh",
            )
            .expect("Körper");
        store
            .set_search_body(
                "k1/INBOX/1",
                "Bauleitung <bau@firma.de>",
                "Die Ziegel kommen Montag.\nViele Grüße",
            )
            .expect("Index");
        assert_eq!(hits(&store, "k1", "ziegel"), ["k1/INBOX/1"], "Text");
        assert_eq!(
            hits(&store, "k1", "bauleitung"),
            ["k1/INBOX/1"],
            "Empfänger"
        );
        assert_eq!(
            hits(&store, "k1", "grusse"),
            ["k1/INBOX/1"],
            "Grüße ↔ grusse"
        );
        assert_eq!(hits(&store, "k1", "Gruesse"), ["k1/INBOX/1"]);
        assert_eq!(
            hits(&store, "k1", "ziegel angebot"),
            ["k1/INBOX/1"],
            "UND über Spalten"
        );
        assert!(hits(&store, "k1", "ziegel rechnung").is_empty());
    }

    #[test]
    fn special_characters_are_no_error() {
        let mut store = store();
        store
            .write_messages(&[row(
                "k1/INBOX",
                "1",
                "t1",
                "Re: \"Angebot\" (v2) -- AND/OR",
                1,
            )])
            .expect("schreiben");
        for input in [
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
            store
                .search_messages("k1", input, 10)
                .unwrap_or_else(|error| panic!("„{input}“ führte zu {error}"));
        }
        assert_eq!(hits(&store, "k1", "\"angebot\""), ["k1/INBOX/1"]);
        assert_eq!(hits(&store, "k1", "or"), ["k1/INBOX/1"], "OR ist ein Wort");
        assert!(hits(&store, "k1", "  ").is_empty());
    }

    #[test]
    fn deleted_and_moved_disappear_from_search() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Kündigung", 1),
                row("k1/INBOX", "2", "t2", "Kündigung Nachtrag", 2),
                row("k1/Archiv", "3", "t3", "Kündigung alt", 3),
            ])
            .expect("schreiben");
        assert_eq!(hits(&store, "k1", "kundigung").len(), 3);

        // Der Abgleich entfernt, was der Server nicht mehr hat.
        store
            .remove_messages("k1/INBOX", &["1".to_owned()])
            .expect("entfernen");
        // Verschieben: lokal vergessen, im Ziel neu.
        store.forget_message("k1/INBOX/2").expect("vergessen");
        store
            .write_messages(&[row("k1/Archiv", "9", "t2", "Kündigung Nachtrag", 2)])
            .expect("schreiben");
        assert_eq!(
            hits(&store, "k1", "kundigung"),
            ["k1/Archiv/3", "k1/Archiv/9"]
        );

        // UIDVALIDITY geändert: Ordner leer.
        store.reset_folder("k1/Archiv", 7).expect("zurücksetzen");
        assert!(hits(&store, "k1", "kundigung").is_empty());

        // Und im Index selbst ist auch nichts übrig — nicht nur durch den Join verdeckt.
        let in_index: i64 = store
            .connection()
            .query_row(
                "SELECT count(*) FROM suche WHERE suche MATCH '\"kundigung\"'",
                [],
                |z| z.get(0),
            )
            .expect("zählen");
        assert_eq!(in_index, 0);
    }

    #[test]
    fn clearing_and_deleting_an_account_take_the_index_along() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Vertrag", 1),
                row("k2/INBOX", "1", "t1", "Vertrag", 1),
            ])
            .expect("schreiben");
        assert_eq!(
            hits(&store, "k1", "vertrag"),
            ["k1/INBOX/1"],
            "nur das eigene Konto"
        );

        store.clear_account_contents("k1").expect("leeren");
        assert!(hits(&store, "k1", "vertrag").is_empty());
        assert_eq!(hits(&store, "k2", "vertrag"), ["k2/INBOX/1"]);

        store.delete_account("k2").expect("löschen");
        let rows: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM suchtext", [], |z| z.get(0))
            .expect("zählen");
        assert_eq!(rows, 0);
    }

    #[test]
    fn another_sync_changes_the_subject_in_the_index() {
        let mut store = store();
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Entwurf", 1)])
            .expect("schreiben");
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Endfassung", 1)])
            .expect("schreiben");
        assert!(hits(&store, "k1", "entwurf").is_empty());
        assert_eq!(hits(&store, "k1", "endfassung"), ["k1/INBOX/1"]);
    }

    #[test]
    fn thread_with_several_hits_is_one_row_per_folder() {
        let mut store = store();
        store
            .write_messages(&[
                row("k1/INBOX", "1", "t1", "Angebot", 1),
                row("k1/INBOX", "2", "t1", "Re: Angebot", 5),
                row("k1/INBOX", "3", "t1", "Re: Termin", 9),
                row("k1/Archiv", "4", "t1", "Re: Angebot", 3),
            ])
            .expect("schreiben");
        let rows = store.search_messages("k1", "angebot", 10).expect("suchen");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].folder_path, "INBOX");
        assert_eq!(
            rows[0].local_id, "k1/INBOX/2",
            "neueste PASSENDE, nicht neueste"
        );
        assert_eq!(rows[0].count, 3);
        assert_eq!(rows[0].last_message_at, 9);
        assert_eq!(rows[1].folder_path, "Archiv");
    }

    #[test]
    fn data_from_before_version_5_is_filled_in() {
        let mut store = store();
        store
            .write_messages(&[row("k1/INBOX", "1", "t1", "Altbestand", 1)])
            .expect("schreiben");
        store
            .write_body(
                "k1/INBOX/1",
                Some("x"),
                None,
                b"Subject: Altbestand\r\n\r\nx",
            )
            .expect("Körper");
        // So sieht ein Gerät aus, das Fassung 5 gerade erst bekommt.
        store
            .connection()
            .execute("DELETE FROM suchtext", [])
            .expect("leeren");
        assert!(hits(&store, "k1", "altbestand").is_empty());

        assert_eq!(store.fill_in_search_headers(100).expect("nachtragen"), 1);
        assert_eq!(
            store.fill_in_search_headers(100).expect("nachtragen"),
            0,
            "nur einmal"
        );
        assert_eq!(hits(&store, "k1", "altbestand"), ["k1/INBOX/1"]);

        let pending = store.bodies_pending_search(10).expect("offene");
        assert_eq!(pending.len(), 1);
        store
            .set_search_without_body("k1/INBOX/1")
            .expect("markieren");
        assert!(store.bodies_pending_search(10).expect("offene").is_empty());
    }

    /// Die Faltung von ae/oe/ue trifft auch Wörter, in denen die Buchstaben
    /// keine Ersatzschreibung sind. Hier steht, was das praktisch heisst:
    /// Jedes Wort findet sich selbst und seine Anfänge, aber keines der
    /// Nachbarwörter, mit denen es sich verwechseln liesse.
    #[test]
    fn folding_produces_no_absurd_hits() {
        let mut store = store();
        let terms = [
            "Feuer", "Michael", "Israel", "Mauer", "Poet", "Queue", "Fuer", "Muesli", "Steuer",
            "Boeing",
        ];
        let rows: Vec<_> = terms
            .iter()
            .enumerate()
            .map(|(stelle, term)| {
                row(
                    "k1/INBOX",
                    &stelle.to_string(),
                    &format!("t{stelle}"),
                    term,
                    stelle as i64,
                )
            })
            .collect();
        store.write_messages(&rows).expect("schreiben");
        let subjects = |input: &str| -> Vec<String> {
            let mut list: Vec<String> = store
                .search_messages("k1", input, 50)
                .expect("suchen")
                .into_iter()
                .map(|row| row.subject)
                .collect();
            list.sort();
            list
        };

        for term in terms {
            assert_eq!(
                subjects(term),
                [term],
                "{term} findet sich selbst und nur sich"
            );
        }
        // Erwartete Nebenwirkung: „für" und „Fuer" sind dasselbe Wort.
        assert_eq!(subjects("für"), ["Fuer"]);
        assert_eq!(subjects("Müsli"), ["Muesli"]);
        // Kein Übergriff auf ähnliche, aber andere Wörter.
        for (input, excluded) in [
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
            let found = subjects(input);
            if !excluded.is_empty() {
                assert!(
                    !found.contains(&excluded.to_owned()),
                    "„{input}“ fand {found:?}"
                );
            }
        }
        // Die bekannten Grenzfälle der Faltung, ausdrücklich: Präfixe, die
        // in der Suchform übereinstimmen.
        assert_eq!(subjects("Micha"), ["Michael"], "wie ohne Faltung auch");
        assert_eq!(subjects("Fur"), ["Fuer"], "„fur“ ist „für“");
        assert_eq!(
            subjects("Mus"),
            ["Muesli"],
            "„mus“ ist der Anfang von „müsli“"
        );
        assert_eq!(
            subjects("Pot"),
            ["Poet"],
            "Poet faltet auf „pot“ — ein falscher Treffer"
        );
    }
}
