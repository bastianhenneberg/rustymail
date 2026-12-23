//! Nachrichten zu Gesprächen zusammenfassen.
//!
//! Kein vollständiger JWZ-Baum: Eine Gesprächsliste braucht **Gruppen**,
//! keine Hierarchie. Wer den Baum baut, um ihn dann flachzudrücken, hat
//! Arbeit gemacht, die niemand sieht.
//!
//! Zwei Wege führen zusammen:
//!
//! 1. **References und In-Reply-To.** Der verlässliche Weg. Jede Kennung in
//!    diesen Kopfzeilen, die wir schon kennen, zieht die Nachricht in deren
//!    Gespräch.
//! 2. **Der Betreff — aber nur mit Antwortpräfix.** Manche Absender
//!    (Formular-Postfächer, alte Branchensoftware, manche Telefon-Clients)
//!    setzen gar keine References. Ohne Rückfall landet dann jede Antwort als
//!    eigenes Gespräch.
//!
//! Der Betreff-Rückfall ist absichtlich eng: **nur wenn der Betreff ein
//! `Re:`/`AW:`/`WG:`/`Fwd:` trägt.** Sonst würde jede Nachricht mit dem
//! Betreff „Rechnung" in einem einzigen Riesengespräch landen — und zwei
//! Vorgänge zu verschmelzen ist schlimmer, als einen zu zerreissen: Das
//! Zerrissene sieht man, das Verschmolzene führt dazu, dass jemand die
//! falsche Mail beantwortet.

use mail_proto::reference::prefix_len;
pub use mail_proto::reference::{clean_id, is_reply};

/// Was die Zuordnung ergeben hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    /// Der Schlüssel, unter dem die Nachricht künftig liegt.
    pub key: String,
    /// Gespräche, die durch diese Nachricht zu einem werden. Das passiert,
    /// wenn eine Antwort zwei bisher getrennte Stränge referenziert — und es
    /// passiert wirklich, etwa wenn jemand zwei Mails zusammen beantwortet.
    pub merges: Vec<String>,
}

/// Woher die bekannten Zuordnungen kommen. Als Merkmal, damit die Rechnung
/// ohne Datenbank prüfbar bleibt.
pub trait KnownThreads {
    /// Der Gesprächsschlüssel einer bekannten Message-Id.
    fn by_message_id(&self, message_id: &str) -> Option<String>;
    /// Der Gesprächsschlüssel zu einem normalisierten Betreff — nur für den
    /// Rückfall, und nur innerhalb eines sinnvollen Zeitfensters. Was
    /// „sinnvoll" heisst, entscheidet die Umsetzung; vier Wochen sind ein
    /// brauchbarer Wert. Gemessen wird ab `gesendet_am` der Nachricht, die
    /// ein Gespräch sucht: Sie kann selbst Jahre alt sein.
    fn by_subject(&self, normalized_subject: &str, sent_at: i64) -> Option<String>;
    /// Die Gespräche, in denen schon jemand auf diese Message-Id antwortet.
    /// Beim Nachholen älterer Post kommt die Ausgangsmail nach ihrer Antwort
    /// und weiss selbst nichts von ihr.
    fn replying_to(&self, _message_id: &str) -> Vec<String> {
        Vec::new()
    }
}

/// Eine Nachricht, wie sie in die Zuordnung geht.
#[derive(Debug, Clone)]
pub struct ThreadInput {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub sent_at: i64,
}

/// Das Ergebnis für einen ganzen Stapel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    /// Je Eingang, in derselben Reihenfolge, der Gesprächsschlüssel.
    pub key: Vec<String>,
    /// Bestehende Gespräche, die zusammenwandern: (von, nach).
    pub merges: Vec<(String, String)>,
}

/// Ordnet einen ganzen Stapel auf einmal zu — **reihenfolgenunabhängig**.
///
/// Das ist der Punkt, an dem der naive Weg bricht. Verarbeitet man Nachricht
/// für Nachricht, muss die Ausgangsmail vor ihrer Antwort kommen, sonst
/// eröffnet die Antwort ein eigenes Gespräch und die Ausgangsmail danach ein
/// zweites. „Dann sortiere nach Datum" klingt wie die Lösung und ist keine:
/// Zwei Mails derselben Sekunde haben keine verlässliche Ordnung, Absender
/// mit falsch gestellter Uhr sind Alltag, und beim Nachladen älterer Seiten
/// kommt die Antwort ohnehin zuerst.
///
/// Deshalb: zuerst jede Nachricht in ihre eigene Menge, dann jede bekannte
/// Referenz als Verbindung zwischen zwei Mengen, und am Ende trägt jede
/// Menge einen Schlüssel. Wer schon in der Datenbank steht, gibt seinen
/// Schlüssel vor — ein bestehendes Gespräch soll nicht umbenannt werden,
/// nur weil eine Antwort dazukommt.
pub fn group(batch: &[ThreadInput], known: &impl KnownThreads) -> Grouping {
    use std::collections::{HashMap, HashSet};

    // Minimale Union-Find-Struktur über Zeichenketten.
    struct DisjointSets {
        parents: HashMap<String, String>,
    }

    impl DisjointSets {
        fn make_set(&mut self, key: &str) {
            self.parents
                .entry(key.to_owned())
                .or_insert_with(|| key.to_owned());
        }

        fn root(&mut self, key: &str) -> String {
            let mut current = key.to_owned();
            loop {
                let parent = match self.parents.get(&current) {
                    Some(parent) => parent.clone(),
                    None => {
                        self.make_set(&current);
                        return current;
                    }
                };
                if parent == current {
                    return current;
                }
                current = parent;
            }
        }

        fn connect(&mut self, left: &str, right: &str) {
            let (a, b) = (self.root(left), self.root(right));
            if a != b {
                // Kleinere Zeichenkette wird Wurzel — allein der
                // Bestimmtheit wegen: Derselbe Stapel muss zweimal dasselbe
                // ergeben, sonst wandern Gespräche bei jedem Abgleich.
                let (winner, loser) = if a <= b { (a, b) } else { (b, a) };
                self.parents.insert(loser, winner);
            }
        }
    }

    let mut sets = DisjointSets {
        parents: HashMap::new(),
    };
    let mut from_database: HashSet<String> = HashSet::new();

    // Schritt 1: eigener Schlüssel je Nachricht.
    let own_keys: Vec<String> = batch
        .iter()
        .map(|input| {
            let normalized = normalize_subject(&input.subject);
            match input.message_id.as_deref() {
                Some(id) if !id.trim().is_empty() => clean_id(id),
                _ => format!("betreff:{normalized}"),
            }
        })
        .collect();

    for key in &own_keys {
        sets.make_set(key);
    }

    // Wer im Stapel welche Kennung trägt.
    let mut ids: HashMap<String, usize> = HashMap::new();
    for (index, input) in batch.iter().enumerate() {
        if let Some(id) = input.message_id.as_deref() {
            ids.insert(clean_id(id), index);
        }
    }

    // Schritt 2: Referenzen verbinden.
    for (index, input) in batch.iter().enumerate() {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(parents) = input.in_reply_to.as_deref() {
            candidates.push(clean_id(parents));
        }
        candidates.extend(input.references.iter().rev().map(|value| clean_id(value)));

        let mut connected = false;
        for candidate in &candidates {
            if let Some(&other) = ids.get(candidate) {
                if other != index {
                    sets.connect(&own_keys[index], &own_keys[other]);
                    connected = true;
                }
            } else if let Some(existing) = known.by_message_id(candidate) {
                sets.make_set(&existing);
                from_database.insert(existing.clone());
                sets.connect(&own_keys[index], &existing);
                connected = true;
            }
        }

        let replies = input
            .message_id
            .as_deref()
            .map(clean_id)
            .filter(|id| !id.is_empty())
            .map(|id| known.replying_to(&id))
            .unwrap_or_default();
        for existing in replies {
            sets.make_set(&existing);
            from_database.insert(existing.clone());
            sets.connect(&own_keys[index], &existing);
            connected = true;
        }

        // Schritt 3: der enge Betreff-Rückfall — nur ohne Referenztreffer
        // und nur bei einem Antwortpräfix.
        if !connected && is_reply(&input.subject) {
            let normalized = normalize_subject(&input.subject);
            if normalized.is_empty() {
                continue;
            }

            let in_batch = batch.iter().enumerate().find(|(other, candidate)| {
                *other != index && normalize_subject(&candidate.subject) == normalized
            });

            if let Some((other, _)) = in_batch {
                sets.connect(&own_keys[index], &own_keys[other]);
            } else if let Some(existing) = known.by_subject(&normalized, input.sent_at) {
                sets.make_set(&existing);
                from_database.insert(existing.clone());
                sets.connect(&own_keys[index], &existing);
            }
        }
    }

    // Schritt 4: je Menge einen Namen bestimmen. Ein Schlüssel aus der
    // Datenbank gewinnt — ein bestehendes Gespräch behält seinen Namen, auch
    // wenn eine ältere Nachricht nachträglich dazukommt.
    let mut set_names: HashMap<String, String> = HashMap::new();
    for existing in &from_database {
        let root = sets.root(existing);
        set_names
            .entry(root)
            .and_modify(|present| {
                if existing < present {
                    *present = existing.clone();
                }
            })
            .or_insert_with(|| existing.clone());
    }

    // Ohne Datenbank-Treffer: die Nachricht mit dem frühesten Zeitpunkt gibt
    // den Namen. Das ist die Wurzel des Strangs, und sie bleibt dieselbe,
    // wenn später Antworten dazukommen.
    let mut order: Vec<usize> = (0..batch.len()).collect();
    order.sort_by(|left, right| {
        batch[*left]
            .sent_at
            .cmp(&batch[*right].sent_at)
            .then_with(|| own_keys[*left].cmp(&own_keys[*right]))
    });
    for index in order {
        let root = sets.root(&own_keys[index]);
        set_names
            .entry(root)
            .or_insert_with(|| own_keys[index].clone());
    }

    let key: Vec<String> = (0..batch.len())
        .map(|index| {
            let root = sets.root(&own_keys[index]);
            set_names
                .get(&root)
                .cloned()
                .unwrap_or_else(|| own_keys[index].clone())
        })
        .collect();

    let mut merges: Vec<(String, String)> = from_database
        .iter()
        .filter_map(|existing| {
            let root = sets.root(existing);
            let name = set_names.get(&root)?;
            (name != existing).then(|| (existing.clone(), name.clone()))
        })
        .collect();
    merges.sort();

    Grouping { key, merges }
}

pub fn assign(
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: &[String],
    subject: &str,
    known: &impl KnownThreads,
) -> Assignment {
    let batch = [ThreadInput {
        message_id: message_id.map(str::to_owned),
        in_reply_to: in_reply_to.map(str::to_owned),
        references: references.to_vec(),
        subject: subject.to_owned(),
        sent_at: 0,
    }];
    let grouping = group(&batch, known);

    Assignment {
        key: grouping.key[0].clone(),
        merges: grouping
            .merges
            .into_iter()
            .map(|(from, _to)| from)
            .collect(),
    }
}

/// Betreff ohne Antwortpräfixe, kleingeschrieben, Leerraum zusammengezogen.
///
/// Mehrfach geschachtelte Präfixe sind der Normalfall, nicht die Ausnahme:
/// `AW: Re: WG: Angebot` entsteht nach drei Stationen in gemischten
/// Postfächern von selbst.
pub fn normalize_subject(subject: &str) -> String {
    let mut rest = subject.trim();
    loop {
        let length = prefix_len(rest);
        if length == 0 {
            break;
        }
        rest = rest[length..].trim_start();
    }

    rest.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Memory {
        by_id: HashMap<String, String>,
        by_subject: HashMap<String, String>,
    }

    impl KnownThreads for Memory {
        fn by_message_id(&self, message_id: &str) -> Option<String> {
            self.by_id.get(message_id).cloned()
        }

        fn by_subject(&self, subject: &str, _sent_at: i64) -> Option<String> {
            self.by_subject.get(subject).cloned()
        }
    }

    #[test]
    fn a_first_message_starts_a_thread() {
        let assignment = assign(
            Some("<erste@beispiel.de>"),
            None,
            &[],
            "Angebot",
            &Memory::default(),
        );
        assert_eq!(assignment.key, "erste@beispiel.de");
        assert!(assignment.merges.is_empty());
    }

    #[test]
    fn a_reply_lands_in_the_thread_of_the_original() {
        let mut memory = Memory::default();
        memory
            .by_id
            .insert("erste@beispiel.de".into(), "erste@beispiel.de".into());

        let assignment = assign(
            Some("<zweite@beispiel.de>"),
            Some("<erste@beispiel.de>"),
            &["<erste@beispiel.de>".into()],
            "Re: Angebot",
            &memory,
        );
        assert_eq!(assignment.key, "erste@beispiel.de");
    }

    #[test]
    fn angle_brackets_must_not_decide() {
        // Derselbe Fall wie oben, nur schreibt der eine Client die Kennung
        // mit Klammern und der andere ohne. Ohne Säuberung entstehen zwei
        // Gespräche, und die Ursache ist unsichtbar.
        let mut memory = Memory::default();
        memory.by_id.insert("erste@beispiel.de".into(), "G1".into());

        let assignment = assign(None, Some("erste@beispiel.de"), &[], "Re: X", &memory);
        assert_eq!(assignment.key, "G1");
    }

    #[test]
    fn two_threads_in_one_reply_are_merged() {
        let mut memory = Memory::default();
        memory.by_id.insert("a@x".into(), "G1".into());
        memory.by_id.insert("b@x".into(), "G2".into());

        let assignment = assign(
            Some("<c@x>"),
            Some("<b@x>"),
            &["<a@x>".into(), "<b@x>".into()],
            "Re: beides",
            &memory,
        );

        // Welcher der beiden Schlüssel überlebt, entscheidet NICHT das
        // In-Reply-To, sondern eine feste Regel (der kleinere gewinnt). Das
        // ist Absicht: „der Referenzierte gewinnt" liefert bei demselben
        // Zusammenschluss je nach Verarbeitungsreihenfolge einen anderen
        // Schlüssel — und jede gespeicherte Gesprächskennung (eine Auswahl
        // in der Oberfläche, ein Schlummer) zeigte danach ins Leere.
        assert_eq!(assignment.key, "G1");
        assert_eq!(assignment.merges, vec!["G2".to_owned()]);
    }

    #[test]
    fn order_within_the_batch_changes_nothing() {
        // Genau der Fehler, der die Gesprächsliste aufgespalten hat: Zwei
        // Mails derselben Sekunde, und die Antwort wurde zuerst verarbeitet.
        let first = ThreadInput {
            message_id: Some("<erste@x>".into()),
            in_reply_to: None,
            references: Vec::new(),
            subject: "Angebot".into(),
            sent_at: 1_000,
        };
        let reply = ThreadInput {
            message_id: Some("<zweite@x>".into()),
            in_reply_to: Some("<erste@x>".into()),
            references: vec!["<erste@x>".into()],
            subject: "Re: Angebot".into(),
            sent_at: 1_000,
        };

        let forward = group(&[first.clone(), reply.clone()], &Memory::default());
        let backward = group(&[reply, first], &Memory::default());

        assert_eq!(forward.key[0], forward.key[1], "ein Gespräch");
        assert_eq!(
            backward.key[0], backward.key[1],
            "auch rückwärts ein Gespräch"
        );
        // Und zwar DASSELBE, nicht nur irgendeines.
        assert_eq!(forward.key[0], backward.key[0]);
        assert_eq!(forward.key[0], "erste@x", "die Wurzel gibt den Namen");
    }

    #[test]
    fn an_existing_thread_keeps_its_name() {
        // Eine ältere Nachricht kommt nachträglich dazu (Seite 2 wird
        // nachgeladen). Sie darf das Gespräch nicht umbenennen, auch wenn sie
        // die eigentliche Wurzel ist — sonst wandert die Kennung unter der
        // Oberfläche weg.
        let mut memory = Memory::default();
        memory.by_id.insert("neu@x".into(), "G9".into());

        let backfilled = ThreadInput {
            message_id: Some("<alt@x>".into()),
            in_reply_to: None,
            references: Vec::new(),
            subject: "Angebot".into(),
            sent_at: 10,
        };
        let reply = ThreadInput {
            message_id: Some("<noch@x>".into()),
            in_reply_to: Some("<neu@x>".into()),
            references: vec!["<alt@x>".into(), "<neu@x>".into()],
            subject: "Re: Angebot".into(),
            sent_at: 20,
        };

        let grouping = group(&[backfilled, reply], &memory);
        assert_eq!(grouping.key[0], "G9");
        assert_eq!(grouping.key[1], "G9");
        assert!(grouping.merges.is_empty());
    }

    #[test]
    fn without_references_the_subject_only_helps_a_reply() {
        let mut memory = Memory::default();
        memory.by_subject.insert("angebot".into(), "G7".into());

        // Mit Präfix: Rückfall greift.
        let reply = assign(Some("<neu@x>"), None, &[], "AW: Angebot", &memory);
        assert_eq!(reply.key, "G7");

        // Ohne Präfix: NICHT greifen. Sonst landet jede neue Mail mit
        // demselben Betreff im selben Gespräch — bei „Rechnung" oder
        // „Anfrage" ein Riesenknäuel.
        let new_one = assign(Some("<neu2@x>"), None, &[], "Angebot", &memory);
        assert_eq!(new_one.key, "neu2@x");
    }

    #[test]
    fn german_and_nested_prefixes() {
        for (raw, expected) in [
            ("Re: Angebot", "angebot"),
            ("AW: Angebot", "angebot"),
            ("WG: AW: Re: Angebot", "angebot"),
            ("Re[2]: Angebot", "angebot"),
            ("Re(3): Angebot", "angebot"),
            ("Antwort: Angebot", "angebot"),
            ("Angebot   für   Pflege", "angebot für pflege"),
            ("", ""),
        ] {
            assert_eq!(normalize_subject(raw), expected, "bei „{raw}“");
        }
    }

    #[test]
    fn a_prefix_inside_the_text_is_no_prefix() {
        // „Rechnung" beginnt mit „Re" — wer auf Zeichen statt auf das
        // Doppelpunkt-Muster prüft, schneidet hier zwei Buchstaben ab.
        assert_eq!(
            normalize_subject("Rechnung 2026-1147"),
            "rechnung 2026-1147"
        );
        assert!(!is_reply("Rechnung 2026-1147"));
    }

    #[test]
    fn without_message_id_the_subject_carries_the_key() {
        let assignment = assign(None, None, &[], "Kontaktformular", &Memory::default());
        assert_eq!(assignment.key, "betreff:kontaktformular");
    }
}
