//! Schlummern: ein Gespräch aus dem Weg räumen, bis es wieder dran ist.
//!
//! **Wo der Zustand lebt.** Beim Server, damit jedes Gerät ihn sieht: Die
//! Nachrichten liegen im Ordner „Schlummern" und tragen das Schlüsselwort
//! `$schlummer-<unixsekunden>`. Andere Programme sehen ein Gespräch, das
//! nicht mehr im Eingang steht, und einen Ordner, der sagt, warum. Jedes
//! Gerät mit diesem Kern liest die Weckzeit aus dem Schlüsselwort — und das
//! Gerät, das gerade läuft, weckt für alle. Ein Telefon muss dafür nicht im
//! Hintergrund wach sein.
//!
//! **Server ohne eigene Schlüsselwörter** (bei IMAP fehlt `\*` in
//! PERMANENTFLAGS, Exchange meist): Das Gespräch zieht trotzdem nach
//! „Schlummern", die Zeit aber steht nur auf diesem Gerät. Ein anderes
//! Gerät sieht es dort liegen und lässt es liegen — es rät keine Zeit.
//!
//! Auf dem Gerät liegt eine Kopie (`schlummernd`, Wanderung 007): Der Wecker
//! muss ohne Netz wissen, was fällig ist, und die Gesprächsliste stellt ein
//! geweckte Gespräch nach oben, obwohl ein Umzug das Datum der Mail behält.
//!
//! **Wecken** heißt: per Message-ID im Ordner „Schlummern" finden,
//! Schlüsselwort weg, die neueste Nachricht wieder ungelesen, zurück in den
//! Eingang. Als Auftrag in der Warteschlange — ohne Netz geht nichts
//! verloren, und weckt ein anderes Gerät zuerst, findet dieses nichts mehr.
//!
//! Das ist eine eigene Fähigkeit dieser App, keine Übernahme von anderswo.

use std::collections::HashMap;

use crate::core::{Core, now_ms, parse, role};
use crate::drag::{MoveReceipt, job_text, store_error};
use crate::error::{CoreError, Result};
use crate::info::FolderRole;

/// Der Name des Ordners beim Server. ASCII, damit IMAP kein modifiziertes
/// UTF-7 braucht, und deutsch wie der Rest der App.
pub const SNOOZE_FOLDER: &str = "Schlummern";

/// Wie oft ein Gerät beim Server nachsieht, ob ein anderes etwas
/// geschlummert hat. Das eigene Wecken braucht kein Netz und läuft bei
/// jedem Abgleich.
const FOREIGN_EVERY_MS: i64 = 5 * 60 * 1000;

/// Ist das der Schlummern-Ordner? Über den Namen, denn eine Rolle dafür
/// kennt weder IMAP noch JMAP. Auch unterhalb des Eingangs
/// („INBOX.Schlummern"), wo manche Server eigene Ordner verlangen.
pub(crate) fn is_snooze_folder(folder: &mail_proto::Folder) -> bool {
    folder.name.eq_ignore_ascii_case(SNOOZE_FOLDER)
        || folder
            .path
            .rsplit(['/', '.'])
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case(SNOOZE_FOLDER))
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Nimmt Gespräche aus `ordner_id` bis `bis` (Unix-Millisekunden) aus dem
    /// Weg. Legt den Ordner „Schlummern" beim Server an, falls er fehlt.
    ///
    /// Die Antwort ist eine Quittung wie beim Verschieben:
    /// `verschieben_rueckgaengig` hebt das Schlummern wieder auf.
    pub async fn snooze(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        until: i64,
    ) -> Result<MoveReceipt> {
        let (account_id, _) = parse(&folder_id)?;
        // Auf volle Sekunden: So genau trägt das Schlüsselwort die Zeit, und
        // alle Geräte sollen dieselbe sehen.
        let until = until.div_euclid(1000) * 1000;
        if until <= now_ms() {
            return Err(CoreError::InvalidInput {
                reason: "Dieser Zeitpunkt ist schon vorbei.".to_owned(),
            });
        }

        let backend = self.backend(&account_id)?;
        let folder = backend.folders().await?;
        let path = match folder.iter().find(|o| is_snooze_folder(o)) {
            Some(found) => found.path.clone(),
            None => backend
                .ensure_folder(SNOOZE_FOLDER)
                .await
                .map_err(|error| CoreError::InvalidInput {
                    reason: format!(
                        "Der Ordner „{SNOOZE_FOLDER}“ ließ sich nicht anlegen: {error}"
                    ),
                })?,
        };
        let snooze_id = format!("{account_id}/{path}");
        let already_there = snooze_id == folder_id;

        // Das Wort muss die Quelle annehmen (dort wird es gesetzt) und
        // „Schlummern" behalten (dorthin zieht es mit). Sonst: trotzdem
        // verschieben, die Zeit aber nur hier — ein Wort, das der Server
        // still verwirft, wäre eine Weckzeit, die es nirgends gibt.
        let (_, source) = parse(&folder_id)?;
        let mut at_server = true;
        for validate in [source.as_str(), path.as_str()] {
            match backend.supports_own_keywords(validate).await {
                Ok(true) => {}
                Ok(false) => at_server = false,
                Err(error) => {
                    tracing::warn!(%error, "PERMANENTFLAGS nicht lesbar — Zeit nur lokal");
                    at_server = false;
                }
            }
            if !at_server || already_there {
                break;
            }
        }
        let word = if at_server {
            mail_store::keyword_for(until)
        } else {
            tracing::info!("der Server behält keine eigenen Schlüsselwörter — Weckzeit nur lokal");
            String::new()
        };

        let mut receipt = MoveReceipt {
            from_folder_id: folder_id.clone(),
            to_folder_id: snooze_id.clone(),
            threads: 0,
            message_ids: Vec::new(),
            without_id: 0,
            keyword: Some(word.clone()).filter(|word| !word.is_empty()),
            snoozed: true,
        };

        {
            let store = self.store()?;

            // Erst prüfen, dann ändern: Eine Nachricht ohne Message-ID
            // fände niemand wieder, sie bliebe in „Schlummern" liegen.
            let mut threads = Vec::new();
            for thread_id in &thread_ids {
                let messages = store
                    .messages_in_thread(&folder_id, thread_id)
                    .map_err(store_error)?;
                if messages
                    .iter()
                    .any(|n| n.message_id.as_deref().is_none_or(str::is_empty))
                {
                    return Err(CoreError::InvalidInput {
                        reason: "In diesem Gespräch ist eine Nachricht ohne Message-ID — \
                                sie fände nach dem Schlummern niemand wieder."
                            .to_owned(),
                    });
                }
                if !messages.is_empty() {
                    threads.push((thread_id.clone(), messages));
                }
            }

            for (thread_id, messages) in threads {
                receipt.threads += 1;
                for message in messages {
                    let message_id = message.message_id.clone().unwrap_or_default();
                    let old = store
                        .snooze_entry(&account_id, &message_id)
                        .map_err(store_error)?;

                    // Erneut geschlummert: das alte Wort muss weg, sonst
                    // trägt die Nachricht zwei Zeiten.
                    if let Some(old) =
                        old.filter(|old| !old.keyword.is_empty() && old.keyword != word)
                    {
                        let gone = mail_sync::PendingOperation::SetFlag {
                            local_id: message.id.clone(),
                            flag: old.keyword,
                            set: false,
                        };
                        store
                            .create_job(&account_id, "flagge", &job_text(&gone)?)
                            .map_err(store_error)?;
                    }
                    if !word.is_empty() {
                        let set = mail_sync::PendingOperation::SetFlag {
                            local_id: message.id.clone(),
                            flag: word.clone(),
                            set: true,
                        };
                        store
                            .create_job(&account_id, "flagge", &job_text(&set)?)
                            .map_err(store_error)?;
                    }

                    if !already_there {
                        let move_job = mail_sync::PendingOperation::Move {
                            local_id: message.id.clone(),
                            to_folder_id: snooze_id.clone(),
                        };
                        store
                            .create_job(&account_id, "verschieben", &job_text(&move_job)?)
                            .map_err(store_error)?;
                        store.forget_message(&message.id).map_err(store_error)?;
                    }

                    store
                        .save_snooze(&mail_store::SnoozeRow {
                            account_id: account_id.clone(),
                            message_id: message_id.clone(),
                            thread_key: thread_id.clone(),
                            until,
                            keyword: word.clone(),
                            woken_at: None,
                        })
                        .map_err(store_error)?;
                    receipt.message_ids.push(message_id);
                }
            }
        }

        if receipt.threads == 0 {
            return Err(CoreError::NotFound {
                what: "Gespräche zum Schlummern".to_owned(),
            });
        }

        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }
        // Damit „Schlummern" in der Seitenleiste gleich zeigt, was dort liegt.
        if let Err(error) = self.sync(snooze_id).await {
            tracing::debug!(%error, "Abgleich von Schlummern");
        }
        Ok(receipt)
    }

    /// Weckt, was fällig ist, und gibt zurück, wie viele Gespräche es waren.
    ///
    /// Billig, wenn nichts fällig ist: dann ohne Netz. Alle fünf Minuten
    /// sieht es zusätzlich beim Server nach, ob ein anderes Gerät etwas
    /// geschlummert hat. Der Beobachter ruft das bei jedem Abgleich; eine
    /// Plattform ohne Beobachter (Telefon im Hintergrund) ruft es selbst.
    pub async fn wake_snoozed(&self, account_id: String) -> Result<u32> {
        let now = now_ms();

        let check_server = {
            let mut view = self.snooze_check.lock().map_err(store_error)?;
            let due = view
                .get(&account_id)
                .is_none_or(|last| now - last >= FOREIGN_EVERY_MS);
            if due {
                view.insert(account_id.clone(), now);
            }
            due
        };

        let mut folder = None;
        if check_server {
            let list = self.backend(&account_id)?.folders().await?;
            if let Some(snooze_folder) = list.iter().find(|o| is_snooze_folder(o)) {
                let snooze_id = format!("{account_id}/{}", snooze_folder.path);
                self.sync(snooze_id.clone()).await?;
                let new = self
                    .store()?
                    .adopt_snoozes_from_folder(&account_id, &snooze_id)
                    .map_err(store_error)?;
                if new > 0 {
                    tracing::info!(new, "geschlummert von einem anderen Gerät");
                }
            }
            folder = Some(list);
        }

        let due = {
            let store = self.store()?;
            store.clean_up_snoozes(now).map_err(store_error)?;
            store.due_snoozes(&account_id, now).map_err(store_error)?
        };
        if due.is_empty() {
            return Ok(0);
        }

        let folder = match folder {
            Some(list) => list,
            None => self.backend(&account_id)?.folders().await?,
        };
        let inbox = folder
            .iter()
            .find(|o| role(o) == FolderRole::Inbox)
            .map(|o| format!("{account_id}/{}", o.path))
            .ok_or_else(|| CoreError::NotFound {
                what: "Eingang".to_owned(),
            })?;
        let snooze_id = folder
            .iter()
            .find(|o| is_snooze_folder(o))
            .map(|o| format!("{account_id}/{}", o.path));

        // Ungelesen wird nur die neueste Nachricht je Gespräch. Wären es
        // alle, bliebe das Gespräch fett, nachdem man es gelesen hat — die
        // älteren sind zugeklappt, und gelesen ist nur, was aufgeklappt wurde.
        let newest: HashMap<String, String> = match &snooze_id {
            Some(snooze_id) => self
                .store()?
                .newest_per_thread(snooze_id, &due)
                .map_err(store_error)?,
            None => HashMap::new(),
        };

        let mut threads = std::collections::HashSet::new();
        {
            let store = self.store()?;
            for entry in &due {
                threads.insert(entry.thread_key.clone());
                if let Some(snooze_id) = &snooze_id {
                    let unread = newest
                        .get(&entry.thread_key)
                        .is_none_or(|newest| *newest == entry.message_id);
                    let action = mail_sync::PendingOperation::MoveBack {
                        message_id: entry.message_id.clone(),
                        from_folder_id: snooze_id.clone(),
                        to_folder_id: inbox.clone(),
                        unread,
                        remove_keyword: Some(entry.keyword.clone()).filter(|word| !word.is_empty()),
                    };
                    store
                        .create_job(&account_id, "zurueckholen", &job_text(&action)?)
                        .map_err(store_error)?;
                    store
                        .forget_messages_with_message_id(snooze_id, &entry.message_id)
                        .map_err(store_error)?;
                }
                store
                    .snooze_woken(&account_id, &entry.message_id, now)
                    .map_err(store_error)?;
            }
        }

        let account_id_copy = account_id.clone();
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }
        if let Err(error) = self.sync(inbox).await {
            tracing::debug!(%error, "Abgleich des Eingangs nach dem Wecken");
        }
        if let Some(snooze_id) = snooze_id {
            if let Err(error) = self.sync(snooze_id.clone()).await {
                tracing::debug!(%error, "Abgleich von Schlummern nach dem Wecken");
            }
            // Die Zeilen dort sind lokal schon weg, bevor der Abgleich läuft —
            // der meldet deshalb „nichts geändert". Wer den Ordner gerade
            // ansieht, muss es trotzdem erfahren.
            self.listener.on_event(crate::event::Event::SyncFinished {
                account_id: account_id_copy.clone(),
                folder_id: snooze_id,
                new_ones: 0,
                changed: true,
            });
        }

        tracing::info!(threads = threads.len(), "geweckt");
        Ok(threads.len() as u32)
    }

    /// Wann das nächste Gespräch dieses Kontos wiederkommt — für eine
    /// Plattform, die sich einen Wecker stellen will.
    pub async fn next_wake_at(&self, account_id: String) -> Result<Option<i64>> {
        self.store()?.next_wake_at(&account_id).map_err(store_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str, name: &str) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: name.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn the_snooze_folder_is_recognised_by_name() {
        assert!(is_snooze_folder(&folder("Schlummern", "Schlummern")));
        assert!(is_snooze_folder(&folder("INBOX.Schlummern", "Schlummern")));
        // JMAP: der Pfad ist eine Id, der Name entscheidet.
        assert!(is_snooze_folder(&folder("b7", "Schlummern")));
        assert!(!is_snooze_folder(&folder(
            "Archiv/Schlummernd",
            "Schlummernd"
        )));
        assert!(!is_snooze_folder(&folder("INBOX", "INBOX")));
    }

    use std::sync::{Arc, Mutex as StdMutex};

    use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
    use crate::core::CoreConfig;
    use crate::event::{Event, EventListener};
    use crate::keyring::Keyring;
    use mail_proto::{AccountBackend, Flag};

    /// Ein Postfach im Speicher, geteilt von zwei „Geräten". `eigene` sagt,
    /// ob es eigene Schlüsselwörter behält — wenn nicht, verwirft es sie
    /// still, wie ein Server ohne `\*` in PERMANENTFLAGS.
    /// Eine Nachricht beim Server: (Pfad, Kennung, Message-ID, Flaggen).
    type ServerCopy = (String, String, String, Vec<Flag>);

    struct FakeServer {
        own: bool,
        contents: StdMutex<Vec<ServerCopy>>,
        next: StdMutex<u32>,
        set_to: StdMutex<Vec<String>>,
    }

    impl FakeServer {
        fn new(own: bool) -> Arc<Self> {
            Arc::new(Self {
                own,
                contents: StdMutex::new(vec![(
                    "INBOX".into(),
                    "1".into(),
                    "angebot@beispiel.de".into(),
                    Vec::new(),
                )]),
                next: StdMutex::new(2),
                set_to: StdMutex::new(Vec::new()),
            })
        }

        fn position(&self) -> Vec<(String, Vec<Flag>)> {
            self.contents
                .lock()
                .unwrap()
                .iter()
                .map(|(path, _, _, flags)| (path.clone(), flags.clone()))
                .collect()
        }
    }

    #[async_trait::async_trait]
    impl AccountBackend for FakeServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![
                folder("INBOX", "INBOX"),
                folder("Schlummern", "Schlummern"),
            ])
        }
        async fn headers(
            &self,
            path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            let headers = self
                .contents
                .lock()
                .unwrap()
                .iter()
                .filter(|(location, ..)| location == path)
                .map(|(_, id, message_id, flags)| mail_proto::Headers {
                    id: id.clone(),
                    message_id: Some(message_id.clone()),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: "Angebot".into(),
                    from_name: None,
                    from: "Kunde <kunde@beispiel.de>".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_000,
                    size: 1,
                    flags: flags.clone(),
                })
                .collect();
            Ok(mail_proto::Page {
                headers,
                next_cursor: None,
                uidvalidity: Some(1),
                sync_state: None,
            })
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn set_flags(
            &self,
            path: &str,
            id: &str,
            set: &[Flag],
            delete: &[Flag],
        ) -> mail_proto::Result<()> {
            let mut contents = self.contents.lock().unwrap();
            let Some((_, _, _, flags)) = contents
                .iter_mut()
                .find(|(location, number, ..)| location == path && number == id)
            else {
                return Ok(());
            };
            for flag in set {
                if let Flag::Keyword(word) = flag {
                    self.set_to.lock().unwrap().push(word.clone());
                    if !self.own {
                        continue;
                    }
                }
                flags.push(flag.clone());
            }
            flags.retain(|flag| !delete.contains(flag));
            Ok(())
        }
        async fn move_message(&self, from: &str, id: &str, to: &str) -> mail_proto::Result<()> {
            let mut next = self.next.lock().unwrap();
            for (location, number, ..) in self.contents.lock().unwrap().iter_mut() {
                if location == from && number == id {
                    // Wie IMAP MOVE: eine neue Kennung im Ziel.
                    *location = to.to_owned();
                    *number = next.to_string();
                    *next += 1;
                }
            }
            Ok(())
        }
        async fn append(&self, _: &str, _: &[u8], _: i64, _: &[Flag]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            path: &str,
            message_id: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::from_locations(
                self.contents
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(location, _, mid, _)| location == path && mid == message_id)
                    .map(|(_, id, ..)| mail_proto::Location {
                        id: id.clone(),
                        uidvalidity: Some(1),
                    })
                    .collect(),
            ))
        }
        async fn delete_permanently(
            &self,
            _: &str,
            _: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn supports_own_keywords(&self, _path: &str) -> mail_proto::Result<bool> {
            Ok(self.own)
        }
    }

    #[derive(Default)]
    struct PocketKeyring(StdMutex<HashMap<String, String>>);

    impl Keyring for PocketKeyring {
        fn read(&self, id: String) -> Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(&id).cloned())
        }
        fn write(&self, id: String, secret: String) -> Result<()> {
            self.0.lock().unwrap().insert(id, secret);
            Ok(())
        }
        fn delete(&self, id: String) -> Result<()> {
            self.0.lock().unwrap().remove(&id);
            Ok(())
        }
    }

    struct Deaf;

    impl EventListener for Deaf {
        fn on_event(&self, _event: Event) {}
    }

    /// Ein Gerät: eigener Kern, eigenes Verzeichnis, derselbe Server.
    async fn device(server: &Arc<FakeServer>) -> (Arc<Core>, String, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            Arc::new(PocketKeyring::default()),
            Arc::new(Deaf),
        )
        .expect("Kern");
        let account = core
            .create_account(NewAccount {
                sender_name: None,
                label: "Arbeit".into(),
                address: "post@beispiel.de".into(),
                protocol: MailProtocol::Imap,
                connection: ConnectionSettings {
                    host: "mail.beispiel.de".into(),
                    port: 993,
                    username: "post@beispiel.de".into(),
                    tls_mode: TlsMode::Tls,
                    auth_method: AuthMethod::Password,
                    provider: None,
                    jmap_session: None,
                    smtp_host: None,
                    smtp_port: None,
                },
                secret: "Streng-geheim-42".into(),
            })
            .await
            .expect("Konto");
        core.saved_backends()
            .expect("Verbindungen")
            .insert(account.clone(), server.clone());
        (core, account, dir)
    }

    /// Schlummert das eine Gespräch bis in gut einer Sekunde. Nicht die
    /// gemerkte Zeit verbiegen: Der Server ist die Quelle, ein Abgleich
    /// schriebe sie zurück — zu Recht.
    async fn snooze_soon(core: &Core, account: &str) -> MoveReceipt {
        let inbox = format!("{account}/INBOX");
        core.sync(inbox.clone()).await.expect("Abgleich");
        let thread = core
            .threads(inbox.clone(), None, 10)
            .await
            .expect("Liste")
            .rows[0]
            .thread_id
            .clone();
        core.snooze(inbox, vec![thread], now_ms() + 1_100)
            .await
            .expect("schlummern")
    }

    async fn until_it_is_due() {
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    }

    #[tokio::test]
    async fn without_own_keywords_it_only_snoozes_here() {
        let server = FakeServer::new(false);
        let (a, account_a, _va) = device(&server).await;
        let (b, account_b, _vb) = device(&server).await;

        let receipt = snooze_soon(&a, &account_a).await;
        assert!(receipt.snoozed);
        assert_eq!(receipt.keyword, None, "kein Wort, das es nicht gibt");
        assert!(
            server.set_to.lock().unwrap().is_empty(),
            "nicht einmal versucht: {:?}",
            server.set_to.lock().unwrap()
        );
        assert_eq!(server.position(), [("Schlummern".to_owned(), Vec::new())]);
        let entry = a
            .store()
            .unwrap()
            .snooze_entry(&account_a, "angebot@beispiel.de")
            .unwrap()
            .expect("die Zeit liegt hier");
        assert_eq!(entry.keyword, "");

        // Gerät B sieht ein Gespräch in „Schlummern", aber keine Zeit — es
        // lässt es liegen, statt zu raten.
        until_it_is_due().await;
        assert_eq!(b.wake_snoozed(account_b.clone()).await.expect("B"), 0);
        assert_eq!(server.position()[0].0, "Schlummern");

        // Gerät A kennt die Zeit und weckt: zurück, ungelesen.
        assert_eq!(a.wake_snoozed(account_a.clone()).await.expect("A"), 1);
        assert_eq!(server.position(), [("INBOX".to_owned(), Vec::new())]);
        let page = a
            .threads(format!("{account_a}/INBOX"), None, 10)
            .await
            .expect("Liste");
        assert!(page.rows[0].unread);
        assert_eq!(page.rows[0].snoozed_until, None);

        // Und B weckt danach nichts doppelt.
        assert_eq!(b.wake_snoozed(account_b).await.expect("B"), 0);
    }

    #[tokio::test]
    async fn with_own_keywords_the_other_device_reads_the_time() {
        let server = FakeServer::new(true);
        let (a, account_a, _va) = device(&server).await;
        let (b, account_b, _vb) = device(&server).await;

        let receipt = snooze_soon(&a, &account_a).await;
        let word = receipt.keyword.clone().expect("Wort gesetzt");
        assert!(word.starts_with(mail_store::SNOOZE_PREFIX));
        assert_eq!(
            server.position(),
            [("Schlummern".to_owned(), vec![Flag::Keyword(word.clone())])]
        );

        // B liest die Zeit vom Server, noch bevor sie fällig ist.
        assert_eq!(b.wake_snoozed(account_b.clone()).await.expect("B"), 0);
        let at_b = b
            .store()
            .unwrap()
            .snooze_entry(&account_b, "angebot@beispiel.de")
            .unwrap()
            .expect("B kennt die Zeit");
        assert_eq!(at_b.keyword, word);

        // A weckt — das Wort kommt dabei weg.
        until_it_is_due().await;
        assert_eq!(a.wake_snoozed(account_a).await.expect("A"), 1);
        assert_eq!(server.position(), [("INBOX".to_owned(), Vec::new())]);
    }
}
