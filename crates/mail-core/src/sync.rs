//! Kopfzeilen holen, zu Gesprächen zuordnen, speichern.
//!
//! Die Trennung, auf die es ankommt: **Hier** redet jemand mit dem Server,
//! und **nur hier**. Die Gesprächsliste liest ausschliesslich aus der
//! Datenbank. Eine Liste, die selbst ins Netz greift, hat nichts zu zeigen,
//! wenn das Netz fehlt — und sie zeigt beim Blättern Lücken, sobald jemand
//! anderes im Postfach etwas verschiebt.

use std::collections::HashSet;

use mail_proto::{Changes, Flag, Headers, SyncState};
use mail_store::{FlagState, FolderSyncState, MessageRow, References, Store, StoreError};
use mail_sync::threading::{self, KnownThreads, ThreadInput};

use crate::correspondents;
use crate::event::NewMessage;

/// Wie weit der Betreff-Rückfall schauen darf: vier Wochen vor und nach der
/// Nachricht.
///
/// Ohne Grenze hängt eine Antwort mit dem Betreff „Angebot" an dem Vorgang,
/// der zufällig als Erstes so hiess — auch wenn der zwei Jahre alt ist.
const SUBJECT_WINDOW_MS: i64 = 28 * 24 * 60 * 60 * 1000;

/// Was die Datenbank schon weiss. Der eigene Stapel muss hier NICHT
/// nachgehalten werden — `gruppieren` rechnet den Stapel als Ganzes und
/// kennt seine Mitglieder selbst.
struct Memory<'a> {
    store: &'a Store,
    now_ms: i64,
}

impl KnownThreads for Memory<'_> {
    fn by_message_id(&self, message_id: &str) -> Option<String> {
        self.store.thread_by_message_id(message_id).ok().flatten()
    }

    fn by_subject(&self, normalized_subject: &str, sent_at: i64) -> Option<String> {
        self.store
            .thread_by_subject(
                normalized_subject,
                // Eine Uhr, die vorgeht, macht die Nachricht nicht jünger.
                sent_at.min(self.now_ms) - SUBJECT_WINDOW_MS,
                sent_at + SUBJECT_WINDOW_MS,
            )
            .ok()
            .flatten()
    }

    fn replying_to(&self, message_id: &str) -> Vec<String> {
        self.store
            .threads_referencing(message_id)
            .unwrap_or_default()
    }
}

/// Was der Abgleich verändert hat. Noch liest es niemand — der Rückgabewert
/// steht hier, damit der Aufrufer es melden KANN, sobald die Oberfläche eine
/// Stelle dafür hat.
#[allow(dead_code)]
pub struct SyncOutcome {
    pub written: usize,
    pub merged: usize,
    /// Was vor diesem Stapel nicht im Ordner lag und ungelesen ist —
    /// ohne Entwürfe. Ob daraus eine Benachrichtigung wird, entscheidet
    /// der Kern (Eingang? erster Abgleich?).
    pub new_unread: Vec<NewMessage>,
}

/// Ordnet einen ganzen Stapel Kopfzeilen zu und schreibt ihn.
///
/// Der Stapel wird als Ganzes gerechnet, nicht Nachricht für Nachricht. Der
/// Unterschied ist nicht akademisch: Eine Antwort und ihre Ausgangsmail
/// tragen oft dieselbe Sekunde, und wer einzeln verarbeitet, hängt vom Zufall
/// der Reihenfolge ab. Genau daran ist die erste Fassung gescheitert — aus
/// drei Nachrichten wurden drei Gespräche statt zwei.
pub fn file(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    headers: Vec<Headers>,
    now_ms: i64,
) -> Result<SyncOutcome, mail_store::StoreError> {
    let batch: Vec<ThreadInput> = headers
        .iter()
        .map(|header| ThreadInput {
            message_id: header.message_id.clone(),
            in_reply_to: header.in_reply_to.clone(),
            references: header.references.clone(),
            subject: header.subject.clone(),
            sent_at: header.sent_at,
        })
        .collect();

    // VOR dem Schreiben: Danach kennt der Bestand alles, und JMAP liefert
    // auch geänderte Nachrichten mit, die nicht neu sind.
    let known: HashSet<String> = store.server_ids(folder_id)?.into_iter().collect();

    let grouping = {
        let memory = Memory { store, now_ms };
        threading::group(&batch, &memory)
    };

    let rows: Vec<MessageRow> = headers
        .iter()
        .zip(&grouping.key)
        .map(|(header, key)| MessageRow {
            // Die Kennung muss stabil sein: Derselbe Abgleich darf dieselbe
            // Nachricht nicht zweimal anlegen, und nach einem Neustart muss
            // sie wieder genauso heissen.
            id: format!("{folder_id}/{}", header.id),
            account_id: account_id.to_owned(),
            folder_id: folder_id.to_owned(),
            server_id: header.id.clone(),
            message_id: header.message_id.as_deref().map(threading::clean_id),
            thread_key: key.clone(),
            subject: header.subject.clone(),
            subject_normalized: threading::normalize_subject(&header.subject),
            from_name: header.from_name.clone(),
            from_address: header.from.clone(),
            sent_at: header.sent_at,
            size: header.size,
            flags: flags_as_text(&header.flags),
            seen: header.flags.contains(&Flag::Seen),
            flagged: header.flags.contains(&Flag::Flagged),
            // Stellt danach `Kern::anhaenge_erkennen` fest.
            has_attachment: false,
            recipients: Some(correspondents::as_json(
                &correspondents::addresses(&header.to),
                &correspondents::addresses(&header.cc),
            )),
        })
        .collect();

    store.write_messages(&rows)?;
    save_references(store, folder_id, &headers)?;

    let mut merged = 0;
    for (from, to) in &grouping.merges {
        merged += store.merge_threads(&[from.clone()], to)?;
    }

    // Das Gespräch, wie es nach dem Zusammenlegen heisst — sonst öffnete
    // ein Klick auf die Benachrichtigung einen Schlüssel, den es nicht mehr
    // gibt.
    let is_final = |key: &str| {
        grouping
            .merges
            .iter()
            .find(|(from, _)| from == key)
            .map_or_else(|| key.to_owned(), |(_, to)| to.clone())
    };
    let new_unread = headers
        .iter()
        .zip(&rows)
        .filter(|(header, _)| {
            !known.contains(&header.id)
                && !header.flags.contains(&Flag::Seen)
                && !header.flags.contains(&Flag::Draft)
        })
        .map(|(header, row)| NewMessage {
            local_id: row.id.clone(),
            thread_id: is_final(&row.thread_key),
            from: header.from.clone(),
            subject: header.subject.clone(),
            sent_at: header.sent_at,
        })
        .collect();

    Ok(SyncOutcome {
        written: rows.len(),
        merged,
        new_unread,
    })
}

/// Merkt, worauf diese Nachrichten antworten — für den Fall, dass ihre
/// Ausgangsmail erst später nachgeholt wird.
pub fn save_references(
    store: &mut Store,
    folder_id: &str,
    headers: &[Headers],
) -> Result<(), StoreError> {
    let references: Vec<References> = headers
        .iter()
        .map(|header| References {
            server_id: header.id.clone(),
            message_ids: header
                .in_reply_to
                .iter()
                .chain(&header.references)
                .map(|value| threading::clean_id(value))
                .filter(|value| !value.is_empty())
                .collect(),
        })
        .collect();
    store.write_references(folder_id, &references)
}

/// Was ein Abgleich am lokalen Bestand verändert hat.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// Wie viele Kopfzeilen der Server geliefert hat — das, was übers Netz
    /// ging, nicht bloss was neu war.
    pub headers: usize,
    /// Bekannte Nachrichten, deren Flaggen sich geändert haben.
    pub flags: usize,
    /// Lokal entfernte Nachrichten (beim Server gelöscht oder verschoben).
    pub removed: usize,
    /// Vorher unbekannt und ungelesen (siehe [`Ergebnis::neu_ungelesen`]).
    pub new_unread: Vec<NewMessage>,
}

/// Prüft die UIDVALIDITY, die der Server gerade meldet, gegen die gemerkte.
///
/// Gibt `Some((alt, geloescht))` zurück, wenn der Ordner verworfen wurde:
/// Jede gespeicherte UID zeigt dann auf eine andere Nachricht — oder auf
/// keine. Mit dem Ordner geht auch der Abgleichstand (siehe
/// `ordner_zuruecksetzen`), sonst überspränge der nächste Abgleich alles
/// unter einem UIDNEXT, das zu einem anderen Ordner gehört.
pub fn check_uidvalidity(
    store: &Store,
    folder_id: &str,
    from_server: u32,
) -> Result<Option<(u32, usize)>, StoreError> {
    match store.uidvalidity(folder_id)? {
        Some(old) if old != from_server => {
            let deleted = store.reset_folder(folder_id, from_server)?;
            Ok(Some((old, deleted)))
        }
        Some(_) => Ok(None),
        None => {
            store.save_uidvalidity(folder_id, from_server)?;
            Ok(None)
        }
    }
}

/// Der volle Weg: eine Seite Kopfzeilen einordnen und den Stand merken.
///
/// `vollstaendig` heisst: Die Seite enthält ALLES, was im Ordner liegt (es
/// gibt keine weitere). Nur dann lässt sich aus ihr schliessen, dass eine
/// lokal bekannte Nachricht beim Server fehlt. Bei einer Teilseite liegt
/// das Fehlende vielleicht nur weiter hinten. Und ob der Ordner ganz auf dem
/// Gerät liegt, steht danach nur bei der vollen Seite fest: Hinter einer
/// Teilseite kann nach langer Abwesenheit eine Lücke klaffen.
pub fn apply_page(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    headers: Vec<Headers>,
    complete: bool,
    state: Option<&SyncState>,
    now_ms: i64,
) -> Result<Synced, StoreError> {
    let delivered = headers.len();
    let mut removed = 0;
    if complete {
        let on_server: HashSet<&str> = headers.iter().map(|header| header.id.as_str()).collect();
        let missing: Vec<String> = store
            .server_ids(folder_id)?
            .into_iter()
            .filter(|id| !on_server.contains(id.as_str()))
            .collect();
        removed = store.remove_messages(folder_id, &missing)?;
    }

    let filed = file(store, account_id, folder_id, headers, now_ms)?;

    if let Some(state) = state {
        store.save_folder_sync_state(folder_id, &as_folder_sync_state(state), now_ms)?;
        store.save_complete(folder_id, complete)?;
    }

    Ok(Synced {
        headers: delivered,
        flags: 0,
        removed,
        new_unread: filed.new_unread,
    })
}

/// Der kurze Weg: nur das, was sich seit dem gemerkten Stand getan hat.
///
/// Reihenfolge: erst entfernen, dann Flaggen, dann Neues. Eine Kennung, die
/// verschwunden UND neu ist, gibt es nicht (UIDs werden nicht wiederverwendet,
/// JMAP-Ids auch nicht) — aber falls ein Server es doch tut, gewinnt das
/// Neue, weil es zuletzt geschrieben wird.
pub fn apply_changes(
    store: &mut Store,
    account_id: &str,
    folder_id: &str,
    changes: Changes,
    now_ms: i64,
) -> Result<Synced, StoreError> {
    let removed = store.remove_messages(folder_id, &changes.removed)?;

    let states: Vec<FlagState> = changes
        .flags
        .iter()
        .map(|(id, flags)| FlagState {
            server_id: id.clone(),
            flags: flags_as_text(flags),
            seen: flags.contains(&Flag::Seen),
            flagged: flags.contains(&Flag::Flagged),
        })
        .collect();
    let flags = store.update_flags(folder_id, &states)?;

    let delivered = changes.headers.len();
    let mut new_unread = Vec::new();
    if delivered > 0 {
        new_unread = file(store, account_id, folder_id, changes.headers, now_ms)?.new_unread;
    }

    store.save_folder_sync_state(
        folder_id,
        &as_folder_sync_state(&changes.sync_state),
        now_ms,
    )?;

    Ok(Synced {
        headers: delivered,
        flags,
        removed,
        new_unread,
    })
}

pub fn as_folder_sync_state(state: &SyncState) -> FolderSyncState {
    FolderSyncState {
        uidvalidity: state.uidvalidity,
        uidnext: state.uidnext,
        count: state.count,
        highestmodseq: state.highestmodseq,
        state: state.state.clone(),
    }
}

pub fn as_sync_state(state: &FolderSyncState) -> SyncState {
    SyncState {
        uidvalidity: state.uidvalidity,
        uidnext: state.uidnext,
        count: state.count,
        highestmodseq: state.highestmodseq,
        state: state.state.clone(),
    }
}

/// Ob ein gemerkter Stand überhaupt einen Änderungsweg trägt. Ohne UIDNEXT
/// (IMAP) und ohne `state` (JMAP) gibt es nichts, wogegen sich fragen liesse.
pub fn state_supports_changes(state: &FolderSyncState) -> bool {
    state.uidnext.is_some() || state.state.is_some()
}

fn flags_as_text(flags: &[Flag]) -> String {
    flags.iter().map(flag_as_text).collect::<Vec<_>>().join(",")
}

fn flag_as_text(flag: &Flag) -> String {
    match flag {
        Flag::Seen => "gelesen".to_owned(),
        Flag::Flagged => "markiert".to_owned(),
        Flag::Answered => "beantwortet".to_owned(),
        Flag::Forwarded => "weitergeleitet".to_owned(),
        Flag::Draft => "entwurf".to_owned(),
        Flag::Deleted => "geloescht".to_owned(),
        Flag::Keyword(name) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_store::AccountRow;

    const FOLDER: &str = "k1/INBOX";
    const NOW: i64 = 1_765_706_400_000;

    fn store() -> Store {
        let store = Store::in_memory().expect("Datenbank");
        store
            .write_account(&AccountRow {
                id: "k1".into(),
                label: "Test".into(),
                address: "test@beispiel.de".into(),
                protocol: "imap".into(),
                server_access_json: None,
                keyring_id: None,
                last_checked_at: None,
                health: None,
                sender_name: None,
            })
            .expect("Konto");
        store
            .save_folder(FOLDER, "k1", "INBOX", '/')
            .expect("Ordner");
        store
    }

    fn header(id: &str, flags: Vec<Flag>) -> Headers {
        Headers {
            id: id.into(),
            message_id: Some(format!("<{id}@beispiel.de>")),
            in_reply_to: None,
            references: Vec::new(),
            subject: format!("Nachricht {id}"),
            from_name: Some("Lena Sommer".into()),
            from: "a@beispiel.de".into(),
            to: vec![mail_proto::Address {
                name: Some("Eva Klein".into()),
                address: "eva@beispiel.de".into(),
            }],
            cc: Vec::new(),
            sent_at: NOW,
            size: 100,
            flags,
        }
    }

    fn imap_sync_state(uidnext: u32, count: u32) -> SyncState {
        SyncState {
            uidvalidity: Some(7),
            uidnext: Some(uidnext),
            count: Some(count),
            highestmodseq: None,
            state: None,
        }
    }

    /// (Kennung, gelesen, markiert), nach Kennung sortiert.
    fn contents(store: &Store) -> Vec<(String, bool, bool)> {
        let mut command = store
            .connection()
            .prepare(
                "SELECT server_kennung, gelesen, markiert FROM nachrichten
                 WHERE ordner_id = ?1 ORDER BY CAST(server_kennung AS INTEGER)",
            )
            .expect("Abfrage");
        command
            .query_map([FOLDER], |z| Ok((z.get(0)?, z.get(1)?, z.get(2)?)))
            .expect("Zeilen")
            .collect::<Result<_, _>>()
            .expect("Zeilen")
    }

    /// Ein Ordner mit 1, 2, 3 — so, wie ihn der erste volle Abgleich legt.
    fn read_in() -> Store {
        let mut store = store();
        assert_eq!(check_uidvalidity(&store, FOLDER, 7).expect("prüfen"), None);
        apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![
                header("3", vec![]),
                header("2", vec![]),
                header("1", vec![]),
            ],
            true,
            Some(&imap_sync_state(4, 3)),
            NOW,
        )
        .expect("einlesen");
        store
    }

    #[test]
    fn sync_stores_the_sender_name() {
        let store = read_in();
        let thread = &store.threads(FOLDER, None, 1).expect("Liste")[0].thread_key;
        let sender = store
            .other_senders("k1", Some(FOLDER), thread, "test@beispiel.de")
            .expect("lesen")
            .remove(0);
        assert_eq!(sender.name.as_deref(), Some("Lena Sommer"));
        assert_eq!(sender.address, "a@beispiel.de");
        let to = store.recipients_of_newest(FOLDER, thread).expect("lesen");
        assert_eq!(
            to.recipients.as_deref(),
            Some(r#"[[["Eva Klein","eva@beispiel.de"]],[]]"#)
        );
    }

    #[test]
    fn without_a_sync_state_no_change_path_works_and_the_full_one_saves_it() {
        let store = store();
        let state = store
            .folder_sync_state(FOLDER)
            .expect("lesen")
            .expect("Ordner");
        assert!(
            !state_supports_changes(&state),
            "ein frischer Ordner hat keinen Stand"
        );

        let store = read_in();
        let state = store
            .folder_sync_state(FOLDER)
            .expect("lesen")
            .expect("Ordner");
        assert!(state_supports_changes(&state));
        assert_eq!(state.uidnext, Some(4));
        assert_eq!(state.count, Some(3));
        assert_eq!(state.uidvalidity, Some(7));
        assert_eq!(contents(&store).len(), 3);
    }

    #[test]
    fn a_new_message_arrives_and_the_sync_state_advances() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                headers: vec![header("4", vec![])],
                sync_state: imap_sync_state(5, 4),
                ..Changes::default()
            },
            NOW,
        )
        .expect("anwenden");

        let thread_id = result
            .new_unread
            .first()
            .map(|new| new.thread_id.clone())
            .unwrap_or_default();
        assert_eq!(
            result,
            Synced {
                headers: 1,
                flags: 0,
                removed: 0,
                new_unread: vec![NewMessage {
                    local_id: format!("{FOLDER}/4"),
                    thread_id,
                    from: "a@beispiel.de".into(),
                    subject: "Nachricht 4".into(),
                    sent_at: NOW,
                }],
            }
        );
        assert_eq!(contents(&store).len(), 4);
        let state = store
            .folder_sync_state(FOLDER)
            .expect("lesen")
            .expect("Ordner");
        assert_eq!(state.uidnext, Some(5));
        assert_eq!(state.count, Some(4));
    }

    #[test]
    fn changed_flags_are_applied_and_unchanged_ones_not_counted() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                flags: vec![
                    ("1".into(), vec![]),
                    ("2".into(), vec![Flag::Seen, Flag::Flagged]),
                    ("3".into(), vec![]),
                ],
                sync_state: imap_sync_state(4, 3),
                ..Changes::default()
            },
            NOW,
        )
        .expect("anwenden");

        assert_eq!(result.flags, 1, "nur Nummer 2 hat sich geändert");
        assert_eq!(result.headers, 0, "Flaggen kosten keine Kopfzeilen");
        assert_eq!(
            contents(&store),
            vec![
                ("1".into(), false, false),
                ("2".into(), true, true),
                ("3".into(), false, false)
            ]
        );
        let flags: String = store
            .connection()
            .query_row(
                "SELECT flaggen FROM nachrichten WHERE id = 'k1/INBOX/2'",
                [],
                |z| z.get(0),
            )
            .expect("Flaggen");
        assert_eq!(flags, "gelesen,markiert");
    }

    #[test]
    fn deleted_message_disappears_locally_and_foreign_ids_do_no_harm() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                // „99" gab es hier nie — bei JMAP meldet `Email/changes` das
                // ganze Konto, nicht nur diesen Ordner.
                removed: vec!["2".into(), "99".into()],
                sync_state: imap_sync_state(4, 2),
                ..Changes::default()
            },
            NOW,
        )
        .expect("anwenden");

        assert_eq!(result.removed, 1);
        assert_eq!(
            contents(&store),
            vec![("1".into(), false, false), ("3".into(), false, false)]
        );
    }

    #[test]
    fn changed_uidvalidity_discards_messages_and_sync_state() {
        let store = read_in();
        let discarded = check_uidvalidity(&store, FOLDER, 8).expect("prüfen");
        assert_eq!(discarded, Some((7, 3)));

        assert!(contents(&store).is_empty());
        let state = store
            .folder_sync_state(FOLDER)
            .expect("lesen")
            .expect("Ordner");
        assert_eq!(state.uidvalidity, Some(8));
        // Ein UIDNEXT aus dem alten Ordner liesse den Änderungsweg alles
        // darunter überspringen.
        assert!(
            !state_supports_changes(&state),
            "der alte Stand überlebt: {state:?}"
        );
    }

    #[test]
    fn full_page_cleans_up_partial_page_does_not() {
        // Teilseite: Was fehlt, liegt vielleicht nur weiter hinten.
        let mut store = read_in();
        let result = apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![header("3", vec![])],
            false,
            Some(&imap_sync_state(4, 3)),
            NOW,
        )
        .expect("Teilseite");
        assert_eq!(result.removed, 0);
        assert_eq!(contents(&store).len(), 3);

        // Vollständig: Was fehlt, gibt es beim Server nicht mehr.
        let result = apply_page(
            &mut store,
            "k1",
            FOLDER,
            vec![header("3", vec![])],
            true,
            Some(&imap_sync_state(4, 1)),
            NOW,
        )
        .expect("volle Seite");
        assert_eq!(result.removed, 2);
        assert_eq!(contents(&store), vec![("3".into(), false, false)]);
    }

    /// JMAP liefert geänderte Nachrichten mit ihren Kopfzeilen mit. Die sind
    /// nicht neu — sonst klingelte es bei jedem „gelesen“ vom Telefon.
    #[test]
    fn a_delivered_known_message_is_not_new() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                // 2 ist bekannt und kommt (ungelesen) noch einmal mit.
                headers: vec![header("2", vec![]), header("4", vec![])],
                sync_state: imap_sync_state(5, 4),
                ..Changes::default()
            },
            NOW,
        )
        .expect("anwenden");

        let new: Vec<&str> = result
            .new_unread
            .iter()
            .map(|new| new.local_id.as_str())
            .collect();
        assert_eq!(new, [format!("{FOLDER}/4")]);
    }

    /// Neu, aber schon gelesen (am Telefon, bevor dieser Abgleich lief) oder
    /// ein Entwurf: nichts, wofür es klingeln sollte.
    #[test]
    fn new_but_seen_or_draft_does_not_count() {
        let mut store = read_in();
        let result = apply_changes(
            &mut store,
            "k1",
            FOLDER,
            Changes {
                headers: vec![
                    header("4", vec![Flag::Seen]),
                    header("5", vec![Flag::Draft]),
                    header("6", vec![Flag::Flagged]),
                ],
                sync_state: imap_sync_state(7, 6),
                ..Changes::default()
            },
            NOW,
        )
        .expect("anwenden");

        let new: Vec<&str> = result
            .new_unread
            .iter()
            .map(|new| new.local_id.as_str())
            .collect();
        assert_eq!(new, [format!("{FOLDER}/6")]);
        assert_eq!(contents(&store).len(), 6, "geschrieben wird trotzdem alles");
    }
}
