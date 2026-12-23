//! Die Fassade. Alles, was die Oberflächen aufrufen, steht hier.
//!
//! Regeln für diese Datei:
//!
//! 1. **Befehle rein, Ansichten raus.** Keine Zugriffsfunktionen auf einzelne
//!    Felder, keine Handles auf innere Objekte. Ein Kern, der `betreff(id)`
//!    einzeln anbietet, wird von der Liste pro Zeile mehrfach gerufen.
//! 2. **Nichts Blockierendes.** Jede Methode, die Netz oder Platte berührt,
//!    ist `async`; UniFFI macht daraus Swift-`async` und Kotlin-`suspend`.
//! 3. **Keine Panik.** Fehler werden zurückgegeben. Eine Panik über die
//!    FFI-Grenze ist undefiniertes Verhalten, über JNI bringt sie die
//!    Laufzeitumgebung um — auf dem Gerät sieht beides aus wie ein Absturz
//!    ohne Ursache.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

pub(crate) use mail_proto::role::folder_with_role;
use mail_proto::{AccountBackend, ServerAccess};
use mail_store::{AccountRow, Store};
use mail_sync::threading;

use crate::account::{
    AccountChange, AccountSettings, ConnectionSettings, MailProtocol, NewAccount, keyring_id,
    name_or_none,
};
use crate::attachment::{self, AttachmentContent};
use crate::attachment_check;
use crate::body;
use crate::compose::{self, ComposeKind, ComposeTemplate, OutgoingMail};
use crate::error::{CoreError, Result};
use crate::event::EventListener;
use crate::info::Address;
use crate::info::{
    AccountInfo, FolderInfo, FolderRole, Health, MessageInfo, SearchHit, SearchResult, ThreadPage,
    ThreadSummary,
};
use crate::keyring::Keyring;
use crate::login::{LOGIN_REQUIRED, LOGIN_REQUIRED_TEXT, Logins};
use crate::search;
use crate::sort_order::{ListFilter, SortOrder};
use crate::sync;
use crate::watcher::{self, Watch};

/// So viele Kopfzeilen holt der erste Abgleich eines Ordners, die neuesten.
/// Ältere kommen bisher nicht nach (#11666).
pub(crate) const FIRST_WINDOW: u32 = 200;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreConfig {
    /// Wohin die lokale Datenbank gehört. Auf Mobile das von der Plattform
    /// zugewiesene Verzeichnis — der Kern darf sich keines aussuchen.
    pub data_dir: String,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Core {
    store: Mutex<Store>,
    /// Ein Backend je Konto, wiederverwendet. Beide Protokolle sind darauf
    /// gebaut: IMAP hält seine angemeldete Verbindung, JMAP seine Sitzung
    /// und seine offenen HTTPS-Verbindungen. Wer für jede Anfrage ein neues
    /// baut, bezahlt jedes Mal Verbindungsaufbau, Verschlüsselung und
    /// Anmeldung — gemessen am 14.12.2026 rund 100 ms je Schritt, auch für
    /// Anfragen, die selbst nur einen Bruchteil davon brauchen.
    backends: Mutex<HashMap<String, Arc<dyn AccountBackend>>>,
    pub(crate) keyring: Arc<dyn Keyring>,
    pub(crate) listener: Arc<dyn EventListener>,
    /// Laufende Browser-Anmeldungen und die Zugriffstoken danach.
    pub(crate) logins: Logins,
    /// Für die Tokenquelle in den Backends, die zum Kern zurück muss.
    pub(crate) self_ref: Weak<Core>,
    /// Eine Sperre je Ordner für `abgleichen`. Der Beobachter gleicht im
    /// Hintergrund ab, die Oberfläche beim Ordnerwechsel — gleichzeitig auf
    /// demselben Ordner rechneten beide vom selben alten Stand aus.
    sync_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Wann je Konto zuletzt beim Server nach fremd Geschlummertem gesehen
    /// wurde (`schlummer_wecken`).
    pub(crate) snooze_check: Mutex<HashMap<String, i64>>,
    /// Wann aus einem Abgleich `NeuePost` wird (siehe `neue_post`).
    pub(crate) new_mail_ledger: crate::new_mail::NewMailLedger,
    /// Was der Postfachassistent je Gespräch gerade tut oder vorliegen hat,
    /// nur im Arbeitsspeicher.
    pub(crate) assistant_ledger: crate::assistant::AssistantLedger,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(
        config: CoreConfig,
        keyring: Arc<dyn Keyring>,
        listener: Arc<dyn EventListener>,
    ) -> Result<Arc<Self>> {
        let dir = PathBuf::from(&config.data_dir);
        std::fs::create_dir_all(&dir).map_err(|error| CoreError::Store {
            reason: format!("{} ist nicht anlegbar: {error}", dir.display()),
        })?;

        let store =
            Store::open(&dir.join("postfach.sqlite3")).map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;

        if let Err(error) = store.clean_up_drafts(now_ms() - crate::draft::TOMBSTONE_KEEP_MS) {
            tracing::warn!(%error, "Alte Entwürfe nicht aufgeräumt");
        }

        let core = Arc::new_cyclic(|self_ref| Self {
            store: Mutex::new(store),
            backends: Mutex::new(HashMap::new()),
            keyring,
            listener,
            logins: Logins::default(),
            self_ref: self_ref.clone(),
            sync_locks: Mutex::new(HashMap::new()),
            snooze_check: Mutex::new(HashMap::new()),
            new_mail_ledger: Default::default(),
            assistant_ledger: crate::assistant::AssistantLedger::new(&dir),
        });
        #[cfg(feature = "test-support")]
        core.load_test_provider(&dir);
        Ok(core)
    }

    pub async fn accounts(&self) -> Result<Vec<AccountInfo>> {
        let rows = self.store()?.accounts().map_err(|error| CoreError::Store {
            reason: error.to_string(),
        })?;

        Ok(rows.into_iter().map(as_info).collect())
    }

    /// Legt ein Konto an und gibt seine Kennung zurück.
    ///
    /// Die Reihenfolge ist Absicht: **erst der Tresor, dann die Zeile.**
    /// Scheitert der Tresor, gibt es kein Konto, das auf ein Geheimnis zeigt,
    /// welches nicht existiert — die Oberfläche zeigte sonst ein Postfach,
    /// das sich bei jedem Verbindungsversuch wortlos weigert. Scheitert
    /// umgekehrt die Zeile, wird der Tresoreintrag wieder entfernt; bleibt er
    /// liegen, sammelt sich im Schlüsselbund des Benutzers Müll an, den
    /// niemand mehr zuordnen kann.
    pub async fn create_account(&self, draft: NewAccount) -> Result<String> {
        if draft.address.trim().is_empty() {
            return Err(CoreError::NotFound {
                what: "eine Adresse".into(),
            });
        }

        let id = uuid::Uuid::new_v4().to_string();
        let keyring_key = keyring_id(&id);

        self.keyring
            .write(keyring_key.clone(), draft.secret.clone())?;

        let server_access_json =
            serde_json::to_string(&draft.connection).map_err(|error| CoreError::Store {
                reason: format!("Verbindungsdaten nicht schreibbar: {error}"),
            })?;

        let row = AccountRow {
            id: id.clone(),
            label: if draft.label.trim().is_empty() {
                draft.address.clone()
            } else {
                draft.label.clone()
            },
            address: draft.address.clone(),
            protocol: draft.protocol.as_text().to_owned(),
            server_access_json: Some(server_access_json),
            keyring_id: Some(keyring_key.clone()),
            last_checked_at: None,
            health: None,
            sender_name: name_or_none(draft.sender_name.clone()),
        };

        let written = self.store().and_then(|store| {
            store.write_account(&row).map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })
        });

        if let Err(error) = written {
            let _ = self.keyring.delete(keyring_key);
            return Err(error);
        }

        Ok(id)
    }

    /// Die Einstellungen eines Kontos, ohne Geheimnis.
    pub async fn account_settings(&self, account_id: String) -> Result<AccountSettings> {
        let row = self.account_row(&account_id)?;
        let connection = read_connection_settings(&row)?;
        Ok(AccountSettings {
            id: row.id,
            label: row.label,
            address: row.address,
            sender_name: row.sender_name,
            protocol: MailProtocol::from_text(&row.protocol),
            connection,
            signature: self.store()?.signature(&account_id).map_err(store_error)?,
        })
    }

    /// Ändert ein Konto.
    ///
    /// Zeigt das Konto danach auf einen anderen Server (anderes Protokoll,
    /// anderer Rechner, anderer Benutzer), wird der lokale Bestand geleert:
    /// Die gespeicherten Kennungen gelten dort nicht.
    ///
    /// Das Geheimnis wird wie beim Anlegen ZUERST geschrieben und bei einem
    /// Fehlschlag der Zeile wiederhergestellt — sonst stünde ein Konto mit
    /// alten Verbindungsdaten und neuem Passwort da, das zu keinem Server
    /// passt.
    pub async fn edit_account(&self, account_id: String, mut change: AccountChange) -> Result<()> {
        self.forget_backend(&account_id);
        let address = change.address.trim().to_owned();
        if address.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: "Das Konto braucht eine Adresse.".into(),
            });
        }
        if change.connection.host.trim().is_empty() {
            return Err(CoreError::InvalidInput {
                reason: "Das Konto braucht einen Server.".into(),
            });
        }

        let old = self.account_row(&account_id)?;
        let old_connection = read_connection_settings(&old).ok();
        // Server und Zugang eines im Browser angemeldeten Kontos gehören der
        // Anmeldung. Ein hier eingetipptes Passwort überschriebe das
        // Refresh-Token, und das Konto wäre ausgesperrt.
        if let Some(before) = old_connection.as_ref().filter(|v| v.provider.is_some()) {
            change.connection = before.clone();
            change.secret = None;
        }
        let new_protocol = change.protocol.as_text();
        let server_changed = old.protocol != new_protocol
            || old_connection.as_ref().is_none_or(|before| {
                before.host != change.connection.host
                    || before.port != change.connection.port
                    || before.username != change.connection.username
                    || before.jmap_session != change.connection.jmap_session
            });

        let keyring_key = old
            .keyring_id
            .clone()
            .unwrap_or_else(|| keyring_id(&account_id));
        let new_secret = change.secret.clone().filter(|secret| !secret.is_empty());
        let old_secret = match &new_secret {
            Some(secret) => {
                let before = self.keyring.read(keyring_key.clone())?;
                self.keyring.write(keyring_key.clone(), secret.clone())?;
                Some(before)
            }
            None => None,
        };

        let server_access_json =
            serde_json::to_string(&change.connection).map_err(|error| CoreError::Store {
                reason: format!("Verbindungsdaten nicht schreibbar: {error}"),
            })?;
        let row = AccountRow {
            id: account_id.clone(),
            label: if change.label.trim().is_empty() {
                address.clone()
            } else {
                change.label.trim().to_owned()
            },
            address,
            protocol: new_protocol.to_owned(),
            server_access_json: Some(server_access_json),
            keyring_id: Some(keyring_key.clone()),
            // Nach einer Änderung weiss niemand, ob es noch geht.
            last_checked_at: None,
            health: None,
            sender_name: name_or_none(change.sender_name),
        };

        let written = self.store().and_then(|store| {
            let store_error = |error: mail_store::StoreError| CoreError::Store {
                reason: error.to_string(),
            };
            store.write_account(&row).map_err(store_error)?;
            if server_changed {
                store
                    .clear_account_contents(&account_id)
                    .map_err(store_error)?;
            }
            Ok(())
        });

        if let Err(error) = written {
            match old_secret {
                Some(Some(before)) => {
                    let _ = self.keyring.write(keyring_key, before);
                }
                Some(None) => {
                    let _ = self.keyring.delete(keyring_key);
                }
                None => {}
            }
            return Err(error);
        }

        if server_changed {
            tracing::info!(%account_id, "Konto zeigt auf einen anderen Server — Bestand geleert");
        }
        Ok(())
    }

    /// Meldet sich bei einem gespeicherten Konto an, liest und sendet nichts,
    /// und merkt sich das Ergebnis. Ein Fehlschlag ist hier kein Fehler,
    /// sondern das Ergebnis: `Gesundheit::Kaputt` mit dem Grund.
    pub async fn check_connection(&self, account_id: String) -> Result<Health> {
        // Ein eigenes Backend, nicht das gemerkte: Eine Prüfung soll sich
        // wirklich anmelden, nicht eine Verbindung von vor einer Stunde
        // bestätigen.
        let result = match self.new_backend(&account_id) {
            Ok(backend) => backend.check_connection().await.map_err(CoreError::from),
            Err(error) => Err(error),
        };
        let (health, save) = match result {
            Ok(()) => (Health::Good, "gut".to_owned()),
            Err(_) if self.refused(&account_id).await => (
                Health::LoginRequired {
                    reason: LOGIN_REQUIRED_TEXT.to_owned(),
                },
                LOGIN_REQUIRED.to_owned(),
            ),
            Err(error) => {
                let reason = error.to_string();
                (
                    Health::Broken {
                        reason: reason.clone(),
                    },
                    reason,
                )
            }
        };
        self.store()?
            .save_health(&account_id, &save, now_ms())
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        Ok(health)
    }

    /// Prüft Verbindungsdaten, BEVOR sie gespeichert werden. Mit `konto_id`
    /// und leerem Geheimnis gilt das gespeicherte Passwort dieses Kontos —
    /// beim Bearbeiten muss niemand es neu eintippen, um zu prüfen.
    pub async fn check_draft(
        &self,
        draft: NewAccount,
        account_id: Option<String>,
    ) -> Result<Health> {
        let backend = match (draft.secret.is_empty(), account_id) {
            // Im Browser angemeldet: Geprüft wird der gespeicherte Zugang,
            // denn einen anderen kann das Formular nicht eingeben.
            (_, Some(account_id)) if draft.connection.provider.is_some() => {
                self.new_backend(&account_id)?
            }
            (true, Some(account_id)) => build_backend(
                draft.protocol,
                &draft.connection,
                self.server_access(&account_id)?.1,
                None,
            ),
            _ => build_backend(
                draft.protocol,
                &draft.connection,
                draft.secret.clone(),
                None,
            ),
        };
        Ok(match backend.check_connection().await {
            Ok(()) => Health::Good,
            Err(error) => Health::Broken {
                reason: CoreError::from(error).to_string(),
            },
        })
    }

    /// Entfernt das Konto, alles daran Hängende und den Tresoreintrag.
    pub async fn remove_account(&self, account_id: String) -> Result<()> {
        self.forget_backend(&account_id);
        let keyring_key = self
            .store()?
            .account(&account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .and_then(|row| row.keyring_id)
            .unwrap_or_else(|| keyring_id(&account_id));

        let deleted =
            self.store()?
                .delete_account(&account_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

        if !deleted {
            return Err(CoreError::NotFound {
                what: format!("Konto {account_id}"),
            });
        }
        self.forget_token(&account_id);

        // Der Tresoreintrag wird NACH der Zeile entfernt und sein Fehlschlag
        // nicht weitergegeben: Das Konto ist weg, und ein Geheimnis ohne
        // Konto ist unschön, aber nicht gefährlich. Die andere Reihenfolge
        // könnte ein Konto zurücklassen, dessen Geheimnis fehlt.
        if let Err(error) = self.keyring.delete(keyring_key) {
            tracing::warn!(%account_id, %error, "Tresoreintrag blieb liegen");
        }

        Ok(())
    }

    pub async fn folders(&self, account_id: String) -> Result<Vec<FolderInfo>> {
        let backend = self.backend(&account_id)?;
        let folders = backend.folders().await?;
        // Nennt der Server keinen Entwürfe-Ordner, gilt der mit dem üblichen
        // Namen — derselbe, in den der Kern die Entwürfe legt.
        let drafts = folder_with_role(&folders, "drafts");
        // Ebenso „Gesendet“: Aus ihm kommen die eigenen Antworten eines
        // Gesprächs, und der Hintergrund gleicht ihn deshalb mit ab.
        if let Some(sent) = folder_with_role(&folders, "sent") {
            self.new_mail_ledger
                .save_sent(&account_id, &format!("{account_id}/{sent}"));
        }
        let local = self
            .store()?
            .unread_per_folder(&account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        // Before the folders are used up: a parent is always one in this
        // list (#11775).
        let parent_ids: HashMap<String, String> = folders
            .iter()
            .filter_map(|folder| {
                let parent = listed_parent(folder, &folders)?;
                Some((folder.path.clone(), format!("{account_id}/{parent}")))
            })
            .collect();

        Ok(folders
            .into_iter()
            .map(|folders| {
                let id = format!("{account_id}/{}", folders.path);
                // Was der Server zählt, gilt (JMAP liefert es mit, und es
                // umfasst auch, was hier noch nicht abgeglichen ist). Meldet
                // er nichts — IMAP fragt nicht eigens nach —, zählt der
                // eigene Bestand.
                let unread = if folders.unread > 0 {
                    folders.unread
                } else {
                    local.get(&id).copied().unwrap_or(0)
                };
                (id, folders, unread)
            })
            .map(|(id, folders, unread)| FolderInfo {
                // Die Kennung trägt das Konto mit: Zwei Konten haben beide
                // eine INBOX, und die Oberfläche hält nur diese Zeichenkette
                // in der Hand.
                id,
                server_role: folders.role.clone(),
                label: folders.name.clone(),
                role: if drafts.as_ref() == Some(&folders.path) {
                    FolderRole::Drafts
                } else if crate::snooze::is_snooze_folder(&folders) {
                    FolderRole::Snoozed
                } else {
                    role(&folders)
                },
                parent_id: parent_ids.get(&folders.path).cloned(),
                path: folders.path,
                total: folders.total,
                unread,
            })
            .inspect(|info| {
                if info.role == FolderRole::Inbox {
                    self.new_mail_ledger.remember_inbox(&account_id, &info.id);
                }
            })
            .collect())
    }

    /// Lädt die Körper der neuesten Nachrichten eines Ordners vor, damit
    /// das Öffnen nicht auf den Server wartet. Gibt zurück, wie viele geholt
    /// wurden. Gedacht für den Hintergrund nach einem Abgleich: Ein Fehler
    /// hier ist kein Fehler fürs Lesen — beim Öffnen wird ohnehin nachgeholt.
    pub async fn preload(&self, folder_id: String, count: u32) -> Result<u32> {
        let (account_id, path) = parse(&folder_id)?;
        let missing = self
            .store()?
            .without_body(&folder_id, count)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        if missing.is_empty() {
            return Ok(0);
        }
        let count = missing.len() as u32;
        // Eigene Verbindung: Bei IMAP liefe sonst das Öffnen einer Mail
        // hinter 25 vorzuladenden an.
        let backend = self.new_backend(&account_id)?;
        self.fetch_body(backend.as_ref(), &path, missing).await?;
        Ok(count)
    }

    /// Ungelesene Nachrichten je Ordner, nur aus dem eigenen Bestand — ohne
    /// Netz. Für die Zahlen an den Ordnern, nachdem etwas gelesen oder
    /// abgeglichen wurde: Dafür die Ordnerliste neu vom Server zu holen,
    /// hiesse jedes Mal eine neue Anmeldung, und die bremst alles, was
    /// gleichzeitig läuft.
    pub async fn count_unread(
        &self,
        account_id: String,
    ) -> Result<std::collections::HashMap<String, u32>> {
        self.store()?
            .unread_per_folder(&account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })
    }

    /// Eine Seite Gesprächszeilen, neueste zuerst und ungefiltert — **nur aus
    /// der Datenbank**. Wer frische Post will, ruft vorher `abgleichen`; wer
    /// filtern oder sortieren will, nimmt `gespraechsliste`.
    ///
    /// `marke` ist `None` für die erste Seite und sonst die `weitere_marke`
    /// der vorigen. Keine Seitenzahlen: Ein IMAP-Ordner verändert sich unter
    /// der Hand, eine Marke überlebt das.
    pub async fn threads(
        &self,
        folder_id: String,
        marker: Option<String>,
        count: u32,
    ) -> Result<ThreadPage> {
        self.read_list(
            &folder_id,
            ListFilter::All,
            SortOrder::NewestFirst,
            marker.as_deref(),
            count,
            None,
        )
    }

    /// Alle Nachrichten eines Gesprächs, älteste zuerst.
    ///
    /// Fehlende Textkörper werden einmal geholt und abgelegt. Das zweite
    /// Öffnen geht damit ohne Netz — und ohne die Wartezeit, die eine Mail
    /// über eine Mobilverbindung sonst jedes Mal kostet.
    pub async fn thread(&self, folder_id: String, thread_id: String) -> Result<Vec<MessageInfo>> {
        let (account_id, path) = parse(&folder_id)?;
        tracing::debug!(%folder_id, %thread_id, "Gespräch wird geholt");

        // Die eigenen Antworten liegen in „Gesendet“, nicht im geöffneten
        // Ordner. Ohne sie fehlt in jedem Gespräch die Hälfte, und Antworten
        // anderer zitieren Nachrichten, die nirgends stehen. Der Schlüssel
        // eines Gesprächs gilt über Ordner hinweg (`threading::gruppieren`).
        let mut sources = vec![(folder_id.clone(), path)];
        if let Some(sent) = self.new_mail_ledger.sent(&account_id)
            && sent != folder_id
        {
            let (_, sent_path) = parse(&sent)?;
            sources.push((sent, sent_path));
        }

        let mut rows = Vec::new();
        for (position, (source, source_path)) in sources.iter().enumerate() {
            let found = self
                .store()?
                .messages_in_thread(source, &thread_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

            // Erst sammeln, WAS fehlt, dann holen. Die Sperre auf dem
            // Speicher darf nicht über einen Netzzugriff gehalten werden —
            // sonst steht die ganze Oberfläche, solange ein Server trödelt.
            let missing: Vec<(String, String)> = found
                .iter()
                .filter(|row| !row.body_fetched)
                .map(|row| (row.id.clone(), row.server_id.clone()))
                .collect();

            if !missing.is_empty() {
                let backend = self.backend(&account_id)?;
                let fetched = self
                    .fetch_body(backend.as_ref(), source_path, missing)
                    .await;
                match fetched {
                    Ok(()) => {}
                    // Der geöffnete Ordner muss gehen; „Gesendet“ ist eine
                    // Zugabe und darf das Gespräch nicht verhindern.
                    Err(error) if position > 0 => {
                        tracing::warn!(%error, "Eigene Antworten nicht geholt");
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }

            // Noch einmal lesen — jetzt mit Körpern.
            rows.extend(
                self.store()?
                    .messages_in_thread(source, &thread_id)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?
                    .into_iter()
                    .filter(|row| position == 0 || row.body_fetched),
            );
        }

        // Dieselbe Nachricht in beiden Ordnern (eine Kopie an sich selbst):
        // Die aus dem geöffneten Ordner bleibt, sie steht vorn.
        let mut seen = std::collections::HashSet::new();
        rows.retain(|row| {
            row.message_id
                .as_ref()
                .is_none_or(|id| seen.insert(id.clone()))
        });
        rows.sort_by_key(|row| row.sent_at);

        let store = self.store()?;
        let own_address = store
            .account(&account_id)
            .ok()
            .flatten()
            .map(|account| account.address.trim().to_lowercase());
        let by_message_id: std::collections::HashMap<String, String> = rows
            .iter()
            .filter_map(|row| {
                let id = row.message_id.as_deref()?;
                Some((threading::clean_id(id), row.id.clone()))
            })
            .collect();

        let mut infos = Vec::with_capacity(rows.len());
        for row in rows {
            let attachments = store
                .attachments(&row.id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

            // Empfänger stehen nicht in eigenen Spalten, aber in der
            // Rohfassung, die mit dem Körper abgelegt wurde. Fehlt sie, bleibt
            // es beim Absender aus den Kopfzeilen des Abgleichs.
            let raw_data = store
                .raw_message(&row.id)
                .ok()
                .flatten()
                .and_then(|(_, raw_data)| raw_data);
            let (from, to, cc) = raw_data
                .as_deref()
                .and_then(compose::participants)
                .unwrap_or_default();
            let reply_to_id = raw_data
                .as_deref()
                .and_then(|raw_data| mail_parser::MessageParser::default().parse(raw_data))
                .and_then(|message| {
                    message
                        .in_reply_to()
                        .and_then(|list| list.iter().next().map(|id| id.to_string()))
                })
                .and_then(|id| by_message_id.get(&threading::clean_id(&id)))
                .filter(|reference| **reference != row.id)
                .cloned();
            // Das HTML frisch aus der Rohfassung: Abgelegt ist es so, wie der
            // Bereiniger es beim Abholen hinterliess. Behebt eine neuere
            // Fassung einen Fehler darin (#11523: Kommentare verschluckten
            // Teile der Mail), gilt das sonst nur für neue Post.
            let html = raw_data
                .as_deref()
                .and_then(|raw_data| body::parse(raw_data, &row.id))
                .and_then(|parsed| parsed.html)
                .or(row.html);
            let from = from
                .filter(|address| !address.address.is_empty())
                .unwrap_or(Address {
                    name: None,
                    address: row.from_address,
                });
            let from_me = own_address
                .as_deref()
                .is_some_and(|own| from.address.trim().eq_ignore_ascii_case(own));

            infos.push(MessageInfo {
                id: row.id,
                thread_id: thread_id.clone(),
                subject: row.subject,
                from,
                to,
                cc,
                bcc: Vec::new(),
                sent_at: row.sent_at,
                unread: !row.seen,
                body: body::as_body(row.text, html),
                attachments: attachments
                    .into_iter()
                    // Inline-Bilder stehen im Text, nicht in der Liste
                    // darunter.
                    .filter(|attachment| !attachment.inline)
                    .map(|attachment| crate::info::AttachmentInfo {
                        id: attachment.id,
                        file_name: attachment.filename,
                        media_type: attachment.media_type,
                        size: attachment.size as u64,
                        inline: attachment.inline,
                        content_id: attachment.content_id,
                    })
                    .collect(),
                from_me,
                reply_to_id,
                quote_fold: None,
            });
        }

        // Verlauf und wiederholte Signaturen — erst, wenn alle da sind: Was
        // ausgeblendet wird, muss im Gespräch nachweislich vorkommen.
        let folds = crate::thread::fold(&infos);
        for (info, quote_fold) in infos.iter_mut().zip(folds) {
            info.quote_fold = Some(quote_fold);
        }

        Ok(infos)
    }

    /// Belegt eine Schreibmaske vor: Empfänger, Betreff, Zitat, Anhänge.
    ///
    /// Meist antwortet man auf etwas, das man gerade liest; dann liegt die
    /// Rohfassung lokal und es geht nichts ins Netz. Wurde die Nachricht nie
    /// geöffnet, holt der Kern sie hier.
    pub async fn compose_template(
        &self,
        account_id: String,
        kind: ComposeKind,
        reference_local_id: Option<String>,
    ) -> Result<ComposeTemplate> {
        let account = self.account_row(&account_id)?;
        let formatted = self.read_compose_format(&account_id)?;
        // Eine HTML-Signatur steht nicht im Text; dann keine Klartext-
        // Signatur zum Einsetzen. Wer „Nur Text“ schreibt, bekommt ihre
        // Textfassung in den Text — die Mail geht dann als reiner Text.
        let html_part = self.signature_part(&account_id, true)?;
        let html_signature = html_part.is_some() && formatted;
        let signature = match html_part {
            Some(part) if !formatted => compose::signature_block(&part.text_version),
            Some(_) => None,
            None => self
                .store()?
                .signature(&account_id)
                .map_err(store_error)?
                .and_then(|text| compose::signature_block(&text)),
        };
        let Some(local_id) = reference_local_id.filter(|_| kind != ComposeKind::New) else {
            return Ok(ComposeTemplate {
                signature,
                html_signature,
                formatted,
                ..compose::template(kind, &account_id, &account.address, None)
            });
        };
        let header = self.read_reference(&account_id, &local_id).await?;
        Ok(ComposeTemplate {
            signature,
            html_signature,
            formatted,
            ..compose::template(
                kind,
                &account_id,
                &account.address,
                Some((&local_id, &header)),
            )
        })
    }

    /// Schickt eine Mail ab und legt die Kopie in „Gesendet".
    ///
    /// Reihenfolge mit Bedacht: **erst senden, dann die Kopie ablegen.**
    /// Scheitert die Kopie, ist die Mail trotzdem unterwegs — und genau das
    /// wird gemeldet, statt den ganzen Vorgang als Fehler auszugeben. Ein
    /// Client, der einen geglückten Versand als Fehlschlag meldet, bringt
    /// Leute dazu, ein zweites Mal zu senden.
    pub async fn send(&self, action: OutgoingMail) -> Result<()> {
        let to = compose::read_addresses(&action.to)?;
        let cc = compose::read_addresses(&action.cc)?;
        let bcc = compose::read_addresses(&action.bcc)?;
        if to.is_empty() && cc.is_empty() && bcc.is_empty() {
            return Err(CoreError::InvalidInput {
                reason: "Die Mail hat noch keinen Empfänger.".into(),
            });
        }

        let account = self.account_row(&action.account_id)?;

        // Was vom Bezug gebraucht wird: bei Antworten die Kette, beim
        // Weiterleiten die Anhänge. Eine neue Mail hat keinen Bezug.
        let mut reference_id = None;
        let mut chain = Vec::new();
        let mut attachments = Vec::new();
        if let Some(local_id) = action.reference_local_id.as_deref() {
            match action.kind {
                ComposeKind::Reply | ComposeKind::ReplyAll => {
                    let header = self.read_reference(&action.account_id, local_id).await?;
                    reference_id = header.message_id;
                    chain = header.references;
                }
                ComposeKind::Forward => {
                    attachments = compose::attachments(
                        &self.read_raw_message(&action.account_id, local_id).await?,
                    );
                }
                ComposeKind::New => {}
            }
        }
        // Die eigenen Dateien hinter die weitergeleiteten, und die Grenze
        // über alle zusammen: Der Server zählt die ganze Mail, nicht die
        // Herkunft ihrer Anhänge.
        attachments.extend(compose::attachments_from_files(action.files));
        compose::check_size(&attachments)?;

        let signature = self.signature_part(&action.account_id, true)?;
        let outgoing = compose::Outcome {
            from_name: account.sender_name.as_deref(),
            from_address: &account.address,
            to: &to,
            cc: &cc,
            bcc: &bcc,
            subject: &action.subject,
            text: &action.text,
            reference: reference_id.as_deref(),
            references: &chain,
            attachments: &attachments,
            sent_at: now_ms(),
            // Ohne Entwurf gibt es keinen Schalter je Mail: Eine HTML-Signatur
            // des Kontos geht mit, wie jede neue Mail sie trägt. Den Text
            // ergänzt die Vorlage dann nicht (`schreibvorlage`) — doppelt
            // steht sie nie.
            signature: signature.as_ref(),
            document: None,
            images: &[],
        };
        self.submit(&account, &outgoing).await
    }
}

impl Core {
    /// Der zweite Teil von `senden`: die fertige Mail abschicken und die
    /// Kopie ablegen. Auch `entwurf_senden` geht hier durch.
    pub(crate) async fn submit(
        &self,
        account: &AccountRow,
        outgoing: &compose::Outcome<'_>,
    ) -> Result<()> {
        let (_, id) = compose::build(outgoing, false);
        self.submit_as(account, outgoing, &id).await
    }

    /// Wie `einliefern`, unter einer vorher vergebenen Message-Id — damit
    /// sich die Mail nach einem Absturz in „Gesendet" wiederfinden lässt
    /// (siehe `versand.rs`).
    pub(crate) async fn submit_as(
        &self,
        account: &AccountRow,
        outgoing: &compose::Outcome<'_>,
        id: &str,
    ) -> Result<()> {
        let now = outgoing.sent_at;
        let sending = compose::build_with_id(outgoing, false, id);
        let sent_copy = compose::build_with_id(outgoing, true, id);

        // Der Umschlag trägt alle — auch die Blindkopie, die im Kopf fehlt.
        let recipients: Vec<String> = outgoing
            .to
            .iter()
            .chain(outgoing.cc.iter())
            .chain(outgoing.bcc.iter())
            .map(|address| address.address.clone())
            .collect();

        let backend = self.backend(&account.id)?;
        backend
            .send(&sending, &account.address, &recipients)
            .await?;
        crate::sending::checkpoint(id, crate::sending::SendStage::Submitted)?;

        // Gmail und Microsoft legen selbst ab, was über ihren Postausgang
        // geht. Eine zweite Kopie stünde doppelt in „Gesendet".
        if read_connection_settings(account)?.provider.is_some() {
            return Ok(());
        }

        // Ab hier ist die Mail weg. Was jetzt noch schiefgeht, darf den
        // Versand nicht nachträglich zum Fehler machen.
        match self
            .file_sent(backend.as_ref(), &account.id, &sent_copy, now)
            .await
        {
            Ok(folders) => tracing::debug!(%folders, "Kopie abgelegt"),
            Err(error) => {
                tracing::warn!(%error, "Kopie in Gesendet fehlgeschlagen");
                self.listener.on_event(crate::event::Event::Failure {
                    text: format!(
                        "Die Mail ist unterwegs, aber die Kopie in „Gesendet“ \
                         konnte nicht abgelegt werden: {error}"
                    ),
                });
            }
        }

        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Antwortet dem Absender der neuesten Nachricht eines Gesprächs — die
    /// kurze Form von `schreibvorlage` + `senden`.
    pub async fn reply(&self, folder_id: String, thread_id: String, text: String) -> Result<()> {
        let (account_id, _path) = parse(&folder_id)?;
        let newest = self
            .store()?
            .messages_in_thread(&folder_id, &thread_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .pop()
            .ok_or_else(|| CoreError::NotFound {
                what: format!("Gespräch {thread_id}"),
            })?;

        let template = self
            .compose_template(account_id.clone(), ComposeKind::Reply, Some(newest.id))
            .await?;
        let list = |addresses: &[Address]| {
            addresses
                .iter()
                .map(|address| address.address.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.send(OutgoingMail {
            account_id,
            kind: ComposeKind::Reply,
            reference_local_id: template.reference_local_id,
            to: list(&template.to),
            cc: String::new(),
            bcc: String::new(),
            subject: template.subject,
            text,
            files: Vec::new(),
        })
        .await
    }

    /// Der Inhalt eines Anhangs, zum Öffnen oder Speichern.
    pub async fn attachment(&self, attachment_id: String) -> Result<AttachmentContent> {
        let absent = || CoreError::NotFound {
            what: format!("Anhang {attachment_id}"),
        };
        let (local_id, position) = attachment::split_id(&attachment_id).ok_or_else(absent)?;
        let raw_data = self.raw_message_without_account(local_id).await?;
        attachment::at_position(&raw_data, position).ok_or_else(absent)
    }

    /// Ein Inline-Bild (`cid:…`) einer Nachricht. Es steckt in der Mail
    /// selbst; es zu zeigen verrät niemandem etwas.
    pub async fn inline_image(
        &self,
        local_id: String,
        content_id: String,
    ) -> Result<AttachmentContent> {
        let raw_data = self.raw_message_without_account(&local_id).await?;
        attachment::by_content_id(&raw_data, &content_id).ok_or_else(|| CoreError::NotFound {
            what: format!("Bild {content_id}"),
        })
    }

    /// Ein externes Bild. NUR auf ausdrücklichen Wunsch der Person aufrufen
    /// — der Abruf ist eine Lesebestätigung an den Absender. Der Wunsch kann
    /// auch für alle Mails eines Absenders gelten: `Kern::bilderstand`.
    pub async fn remote_image(&self, address: String) -> Result<AttachmentContent> {
        let (content, media_type) = mail_proto::image::fetch(&address).await?;
        let file_name =
            attachment::safe_file_name(address.split(['?', '#']).next().unwrap_or_default());
        Ok(AttachmentContent {
            file_name,
            media_type,
            content,
        })
    }

    pub async fn message(&self, _local_id: String) -> Result<MessageInfo> {
        Err(CoreError::pending(
            "Einzelne Nachricht — die Oberfläche holt das Gespräch",
        ))
    }

    /// Setzt ein ganzes Gespräch auf gelesen oder ungelesen.
    pub async fn set_seen(&self, folder_id: String, thread_id: String, read: bool) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, None, "gelesen", read)
            .await
    }

    /// Setzt einzelne Nachrichten eines Gesprächs auf gelesen oder
    /// ungelesen; die übrigen bleiben, wie sie sind. Für ein offenes
    /// Gespräch, in das gerade Post kommt: Gelesen ist, was auf dem Schirm
    /// stand — nicht, was inzwischen dazukam.
    pub async fn set_messages_seen(
        &self,
        folder_id: String,
        thread_id: String,
        local_ids: Vec<String>,
        read: bool,
    ) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, Some(&local_ids), "gelesen", read)
            .await
    }

    pub async fn set_flagged(
        &self,
        folder_id: String,
        thread_id: String,
        flagged: bool,
    ) -> Result<()> {
        self.set_flag(&folder_id, &thread_id, None, "markiert", flagged)
            .await
    }

    /// Wie viele lokale Änderungen noch auf den Server warten.
    ///
    /// Die Oberfläche kann das anzeigen — „3 Änderungen noch nicht
    /// übertragen" ist ehrlicher als ein Haken, der so tut, als wäre alles
    /// erledigt.
    pub async fn pending_jobs(&self, account_id: String) -> Result<u32> {
        let pending = self
            .store()?
            .jobs(&account_id, 1000)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;
        Ok(pending.len() as u32)
    }

    /// Arbeitet ab, was lokal passiert ist und noch nicht beim Server ist.
    ///
    /// Scheitert ein Auftrag, wird er gezählt und bleibt liegen — der
    /// nächste Abgleich nimmt ihn wieder mit. Nach `VERSUCHE_MAX`
    /// Fehlversuchen bleibt er endgültig liegen, statt jeden weiteren
    /// Abgleich zu blockieren.
    pub async fn process_queue(&self, account_id: String) -> Result<u32> {
        let jobs = self
            .store()?
            .jobs(&account_id, 100)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;

        if jobs.is_empty() {
            return Ok(0);
        }

        let backend = self.backend(&account_id)?;
        let mut done = 0;

        for action in jobs {
            match self.run_job(backend.as_ref(), &action).await {
                Ok(()) => {
                    self.store()?
                        .job_done(action.id)
                        .map_err(|error| CoreError::Store {
                            reason: error.to_string(),
                        })?;
                    done += 1;
                }
                Err(error) => {
                    tracing::warn!(action = action.id, %error, "Auftrag gescheitert");
                    self.store()?
                        .job_failed(action.id, &error.to_string())
                        .map_err(|error| CoreError::Store {
                            reason: error.to_string(),
                        })?;
                }
            }
        }

        Ok(done)
    }

    /// Legt ein Gespräch ins Archiv.
    pub async fn archive(&self, folder_id: String, thread_id: String) -> Result<()> {
        self.move_messages(&folder_id, &thread_id, "archive").await
    }

    /// Wirft ein Gespräch in den Papierkorb.
    ///
    /// Nicht löschen, sondern verschieben: `\Deleted` plus EXPUNGE wäre
    /// endgültig, und ein versehentlicher Griff daneben wäre nicht mehr
    /// zurückzunehmen. Den Papierkorb leert der Benutzer selbst.
    pub async fn delete(&self, folder_id: String, thread_id: String) -> Result<()> {
        self.move_messages(&folder_id, &thread_id, "trash").await
    }

    /// Sucht im eigenen Bestand eines Kontos — Betreff, Absender,
    /// Empfänger, Text —, über alle Ordner. Neueste Treffer zuerst, je
    /// Ordner und Gespräch eine Zeile.
    ///
    /// Ohne Netz und schnell genug für jeden Tastendruck. Was nie
    /// abgeglichen wurde, findet sie nicht (`Suchergebnis::nur_lokal`).
    /// Eine leere Eingabe ist kein Fehler, sondern kein Treffer.
    pub async fn search(
        &self,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let rows = self
            .store()?
            .search_messages(&account_id, &query, count.max(1))
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?;

        // Ausschnitte rechnen ohne die Sperre: Das ist Textarbeit, und die
        // Gesprächsliste soll derweil lesen können.
        Ok(SearchResult {
            hits: self.with_correspondents(search_hits(rows, &query))?,
            query,
            local_only: true,
            not_searched_folders: Vec::new(),
        })
    }

    /// Sucht auch beim Server — für Mails, die hier nicht liegen: ältere als
    /// der Abgleich holt, und Ordner, die nie geöffnet wurden. Gedacht für
    /// einen ausdrücklichen Griff („Auch auf dem Server suchen“, Enter), nicht
    /// für jeden Tastendruck: Bei IMAP ist das ein Befehl je Ordner.
    ///
    /// Was der Server findet und hier fehlt, wird als Kopfzeilen abgelegt
    /// (wie beim Abgleich, ins Gespräch eingeordnet) und von den ersten zehn
    /// auch der Körper geholt, damit Ausschnitt und Hervorhebung stimmen.
    /// Gezeigt wird alles über die lokale Suche — EINE Trefferliste, in der
    /// die Funde vom Server stehen, auch wo der eigene Index sie nicht trifft.
    ///
    /// `nur_lokal` ist danach `false`. Ordner, die den Suchbefehl abgelehnt
    /// haben (oder deren Bestand sich beim Server geändert hat), stehen in
    /// `nicht_durchsucht`; die übrigen sind trotzdem durchsucht.
    pub async fn search_on_server(
        &self,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let count = count.max(1);
        if query.trim().is_empty() {
            return Ok(SearchResult {
                query,
                hits: Vec::new(),
                local_only: false,
                not_searched_folders: Vec::new(),
            });
        }

        // Eigene Verbindung: Eine Suche über alle Ordner dauert, und das
        // Öffnen einer Mail soll nicht hinter ihr anstehen.
        let backend = self.new_backend(&account_id)?;
        self.search_at(backend.as_ref(), account_id, query, count)
            .await
    }

    /// Trägt höchstens `anzahl` Nachrichten in den Suchindex nach, die dort
    /// fehlen, und sagt, wie viele es waren — 0 heisst: fertig.
    ///
    /// Vorweg Empfänger und Absendernamen für die Liste, wo sie aus der Zeit
    /// vor Fassung 11 fehlen — derselbe Anlass, dieselbe Schleife, und so
    /// muss keine Oberfläche davon wissen.
    ///
    /// Für Bestand von vor dem Index: erst Kopfzeilen, dann Empfänger und
    /// Text schon geholter Körper, aus der abgelegten Rohfassung, ohne Netz.
    /// Gedacht für den Hintergrund, in einer Schleife bis 0. Jeder Aufruf
    /// schreibt fest, was er geschafft hat; wird die App mittendrin beendet,
    /// macht der nächste Start beim Rest weiter. Die Sperre auf dem Speicher
    /// wird nur zum Lesen und Schreiben genommen, nicht fürs Zerlegen.
    pub async fn fill_in_search(&self, count: u32) -> Result<u32> {
        let count = count.max(1);
        let store_error = |error: mail_store::StoreError| CoreError::Store {
            reason: error.to_string(),
        };

        let recipients = self.fill_in_recipients(count)?;
        if recipients > 0 {
            return Ok(recipients);
        }

        let headers = self
            .store()?
            .fill_in_search_headers(count)
            .map_err(store_error)?;
        if headers > 0 {
            return Ok(headers as u32);
        }

        let pending = self
            .store()?
            .bodies_pending_search(count)
            .map_err(store_error)?;
        let mut done = Vec::with_capacity(pending.len());
        for (local_id, raw_data) in &pending {
            done.push((
                local_id,
                body::parse(raw_data, local_id).map(|parsed| search::index_text(&parsed)),
            ));
        }

        let store = self.store()?;
        for (local_id, index_text) in &done {
            match index_text {
                Some((to, text)) => store.set_search_body(local_id, to, text),
                None => store.set_search_without_body(local_id),
            }
            .map_err(store_error)?;
        }
        Ok(done.len() as u32)
    }

    /// Hält das Konto frisch, ohne dass jemand klickt: hört auf die Klingel
    /// des Servers (IMAP IDLE, JMAP-Push) und fragt im Takt nach, wo keine
    /// läutet. Was ankommt, meldet `AbgleichFertig`. Läuft, bis die
    /// `Beobachtung` beendet wird oder fällt — die Plattform entscheidet,
    /// wann (siehe `beobachter`).
    pub async fn watch(self: Arc<Self>, account_id: String) -> Result<Arc<Watch>> {
        self.account_row(&account_id)?;
        Ok(Arc::new(watcher::start(
            Arc::new(CorePostOffice {
                core: Arc::downgrade(&self),
                account_id,
            }),
            watcher::Intervals::default(),
        )))
    }

    /// Holt die neuesten Kopfzeilen eines Ordners und schreibt sie.
    ///
    /// Noch ohne CONDSTORE und ohne Warteschlange — das ist Aufgabe #9864.
    /// Was hier schon richtig ist: Es wird einmal geholt, einmal zugeordnet,
    /// einmal geschrieben, und die Oberfläche erfährt es über ein Ereignis.
    pub async fn sync(&self, folder_id: String) -> Result<()> {
        let (account_id, path) = parse(&folder_id)?;
        let lock = self.sync_lock(&folder_id)?;
        let _locked = lock.lock().await;

        self.listener.on_event(crate::event::Event::SyncRunning {
            account_id: account_id.clone(),
            folder_id: folder_id.clone(),
        });

        // ZUERST die Warteschlange, DANN lesen. Andersherum überschreibt
        // der Stand vom Server die lokale Änderung, die noch gar nicht dort
        // angekommen ist — und die als gelesen markierte Mail ist wieder
        // ungelesen.
        if let Err(error) = self.process_queue(account_id.clone()).await {
            tracing::warn!(%error, "Warteschlange vor dem Abgleich nicht leer");
        }
        if let Err(error) = self.upload_drafts(&account_id, false).await {
            tracing::warn!(%error, "Entwürfe vor dem Abgleich nicht übertragen");
        }

        let backend = self.backend(&account_id)?;

        // Erst fragen, was sich geändert hat. Das kostet bei einem ruhigen
        // Ordner eine kleine Anfrage statt 200 Kopfzeilen. Geht das nicht —
        // kein Stand, anderer Ordner, Server kann es nicht —, dann wie
        // bisher vollständig.
        let (state, known) = {
            let store = self.store()?;
            let state = store.folder_sync_state(&folder_id).map_err(store_error)?;
            let known = store.server_ids(&folder_id).map_err(store_error)?;
            (state, known)
        };
        let changes = match state.filter(sync::state_supports_changes) {
            Some(state) if !known.is_empty() => {
                backend
                    .changes(&path, &sync::as_sync_state(&state), &known)
                    .await?
            }
            _ => None,
        };

        let synced = match changes {
            Some(changes) => {
                let mut store = self.store()?;
                sync::apply_changes(&mut store, &account_id, &folder_id, changes, now_ms())
                    .map_err(store_error)?
            }
            None => {
                self.full_sync(&*backend, &account_id, &folder_id, &path)
                    .await?
            }
        };
        tracing::debug!(%folder_id, ?synced, "abgeglichen");
        // Was jetzt neu ist, hat seine Büroklammer, bevor die Liste es zeigt.
        let detected = self
            .detect_attachments(&*backend, &folder_id, &path, 1)
            .await;
        let vanished = self
            .store()?
            .catch_up_drafts(&folder_id)
            .map_err(store_error)?;
        let count = synced.headers as u32;
        let changed = synced.headers > 0
            || synced.flags > 0
            || synced.removed > 0
            || vanished > 0
            || detected.with_attachment > 0;

        self.listener.on_event(crate::event::Event::SyncFinished {
            account_id: account_id.clone(),
            folder_id: folder_id.clone(),
            new_ones: count,
            changed,
        });
        self.report_new_mail(&account_id, &folder_id, synced.new_unread);

        // Der Altbestand, einmal nach dem Update: Darauf wartet keine neue
        // Post.
        if detected.more {
            let rest = self
                .detect_attachments(&*backend, &folder_id, &path, usize::MAX)
                .await;
            if rest.with_attachment > 0 {
                self.listener.on_event(crate::event::Event::SyncFinished {
                    account_id,
                    folder_id,
                    new_ones: 0,
                    changed: true,
                });
            }
        }

        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Gleicht „Gesendet“ ab, sofern die Ordnerliste (`ordner`) ihn genannt
    /// hat — daraus kommen die eigenen Antworten eines Gesprächs. Ein
    /// Ordner, den nie jemand öffnet, würde sonst nie abgeglichen.
    /// `false`: Es ist (noch) keiner bekannt.
    ///
    /// Auch für die Apps: Nur der Kern kennt den Ordner, wenn der Server
    /// keine Rolle nennt und er sich allein am Namen erkennen lässt.
    pub async fn sync_sent(&self, account_id: String) -> Result<bool> {
        let Some(sent) = self.new_mail_ledger.sent(&account_id) else {
            return Ok(false);
        };
        self.sync(sent).await?;
        Ok(true)
    }
}

impl Core {
    /// Der Weg von `suchen_auf_server` mit einem gegebenen Backend.
    async fn search_at(
        &self,
        backend: &dyn AccountBackend,
        account_id: String,
        query: String,
        count: u32,
    ) -> Result<SearchResult> {
        let folders = backend.folders().await?;
        let paths: Vec<String> = folders.iter().map(|folders| folders.path.clone()).collect();
        let wanted = backend.search(&paths, &query, count).await?;
        tracing::debug!(
            hits = wanted.hits.len(),
            rejected = wanted.rejected.len(),
            "Suche beim Server"
        );

        let mut not_searched_folders: Vec<String> = wanted
            .rejected
            .iter()
            .map(|path| format!("{account_id}/{path}"))
            .collect();
        let mut per_folder: std::collections::BTreeMap<String, Vec<mail_proto::ServerHit>> =
            std::collections::BTreeMap::new();
        for hit in wanted.hits {
            per_folder.entry(hit.path.clone()).or_default().push(hit);
        }

        let mut found: Vec<String> = Vec::new();
        let mut without_body: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for (path, hits) in per_folder {
            let folder_id = format!("{account_id}/{path}");
            let delimiter = folders
                .iter()
                .find(|folders| folders.path == path)
                .map_or('/', |folders| folders.delimiter);
            // Nicht gleichzeitig mit einem Abgleich desselben Ordners
            // schreiben: Beide ordnen ins Gespräch ein.
            let lock = self.sync_lock(&folder_id)?;
            let _locked = lock.lock().await;
            let mut store = self.store()?;
            store
                .save_folder(&folder_id, &account_id, &path, delimiter)
                .map_err(store_error)?;

            // Eine UID gilt nur zu ihrer UIDVALIDITY. Weicht die gemerkte ab,
            // zeigt jede gespeicherte UID auf etwas anderes — das räumt der
            // nächste Abgleich auf, nicht die Suche. Bis dahin bleibt der
            // Ordner aussen vor.
            if let Some(from_server) = hits.first().and_then(|hit| hit.uidvalidity) {
                match store.uidvalidity(&folder_id).map_err(store_error)? {
                    Some(saved) if saved != from_server => {
                        tracing::warn!(%folder_id, saved, from_server, "Suche: Ordner erst abgleichen");
                        not_searched_folders.push(folder_id);
                        continue;
                    }
                    Some(_) => {}
                    None => store
                        .save_uidvalidity(&folder_id, from_server)
                        .map_err(store_error)?,
                }
            }

            let known: std::collections::HashSet<String> = store
                .server_ids(&folder_id)
                .map_err(store_error)?
                .into_iter()
                .collect();
            let mut new = Vec::new();
            for hit in hits {
                let id = hit.headers.id.clone();
                found.push(format!("{folder_id}/{id}"));
                if !known.contains(&id) {
                    new.push(hit.headers);
                }
            }
            if new.is_empty() {
                continue;
            }
            let new_ids: Vec<(String, String)> = new
                .iter()
                .map(|header| (format!("{folder_id}/{}", header.id), header.id.clone()))
                .collect();
            sync::file(&mut store, &account_id, &folder_id, new, now_ms()).map_err(store_error)?;
            without_body.push((path, new_ids));
        }

        for (path, _) in &without_body {
            let folder_id = format!("{account_id}/{path}");
            self.detect_attachments(backend, &folder_id, path, 1).await;
        }

        // Körper der ersten zehn neuen Funde: ohne ihn kein Ausschnitt, und
        // die Mail stünde ohne Grund in der Liste. Ein Fehler hier kostet
        // nur den Ausschnitt.
        let mut rest = SERVER_HITS_WITH_BODY;
        for (path, ids) in without_body {
            if rest == 0 {
                break;
            }
            let ids: Vec<(String, String)> = ids.into_iter().take(rest).collect();
            rest -= ids.len();
            if let Err(error) = self.fetch_body(backend, &path, ids).await {
                tracing::warn!(%path, %error, "Suche: Körper der Funde nicht geholt");
            }
        }

        let rows = self
            .store()?
            .search_messages_with(&account_id, &query, count, &found)
            .map_err(store_error)?;
        Ok(SearchResult {
            hits: self.with_correspondents(search_hits(rows, &query))?,
            query,
            local_only: false,
            not_searched_folders,
        })
    }
}

impl Core {
    /// Der volle Abgleich: die neuesten 200 Kopfzeilen holen und einordnen.
    ///
    /// Läuft beim ersten Mal, nach einer geänderten UIDVALIDITY und wenn der
    /// Server keine Änderungen nennen kann. Er merkt sich danach den Stand,
    /// damit der nächste Abgleich den kurzen Weg nehmen kann.
    async fn full_sync(
        &self,
        backend: &dyn mail_proto::AccountBackend,
        account_id: &str,
        folder_id: &str,
        path: &str,
    ) -> Result<sync::Synced> {
        let page = backend.headers(path, None, FIRST_WINDOW).await?;

        let mut store = self.store()?;
        store
            .save_folder(folder_id, account_id, path, '/')
            .map_err(store_error)?;

        // Die UIDVALIDITY ZUERST prüfen, vor dem Schreiben.
        //
        // Ändert sie sich, zeigt jede gespeicherte UID auf eine andere
        // Nachricht. Wer dann einfach weiterschreibt, behält alte Betreffs
        // unter neuen Kennungen — die Liste zeigt Nachrichten, die es so nie
        // gab, und die echten fehlen. Genau das ist am 12.11.2026 passiert,
        // nachdem der Testserver neu gestartet wurde.
        let mut rebuilt = false;
        if let Some(from_server) = page.uidvalidity
            && let Some((old, deleted)) =
                sync::check_uidvalidity(&store, folder_id, from_server).map_err(store_error)?
        {
            tracing::warn!(
                %folder_id, old, new = from_server, deleted,
                "UIDVALIDITY hat sich geändert — Ordner neu gelesen"
            );
            rebuilt = true;
            self.listener.on_event(crate::event::Event::Failure {
                text: format!(
                    "Der Ordner {path} wurde auf dem Server neu aufgebaut und \
                     deshalb vollständig neu geladen."
                ),
            });
        }

        // Aufgeräumt wird nur bei einer Seite, die beweisbar vom Server kommt:
        // mit UIDVALIDITY (IMAP) oder `state` (JMAP). Eine leere Antwort aus
        // einer stillschweigend geschlossenen Verbindung hat keines von
        // beiden — und würde sonst den ganzen Ordner lokal leeren.
        let real = page
            .sync_state
            .as_ref()
            .is_some_and(|state| state.uidvalidity.is_some() || state.state.is_some());
        let complete = page.next_cursor.is_none() && real;
        let mut synced = sync::apply_page(
            &mut store,
            account_id,
            folder_id,
            page.headers,
            complete,
            page.sync_state.as_ref(),
            now_ms(),
        )
        .map_err(store_error)?;
        // Neu gelesen heisst nicht neu angekommen: Nach einer neuen
        // UIDVALIDITY ist jede Nachricht unbekannt.
        if rebuilt {
            synced.new_unread.clear();
        }
        Ok(synced)
    }
}

impl Core {
    /// Lokal sofort, beim Server irgendwann.
    ///
    /// Die Reihenfolge ist der Kern der Sache: **erst lokal, dann in die
    /// Warteschlange, dann versuchen.** Die Oberfläche zeigt die Änderung
    /// sofort, und ob der Server gerade erreichbar ist, spielt keine Rolle.
    /// Umgekehrt — erst zum Server, dann lokal — hängt jede Änderung an der
    /// Netzverbindung, und im Zug tut sich nichts.
    ///
    /// `nur`: auf diese Nachrichten des Gesprächs beschränkt; `None` meint
    /// das ganze.
    async fn set_flag(
        &self,
        folder_id: &str,
        thread_id: &str,
        only: Option<&[String]>,
        flag: &str,
        set_to: bool,
    ) -> Result<()> {
        let (account_id, _path) = parse(folder_id)?;

        let messages = {
            let store = self.store()?;
            let mut messages = store
                .messages_in_thread(folder_id, thread_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            if let Some(only) = only {
                messages.retain(|message| only.contains(&message.id));
            }

            for message in &messages {
                match flag {
                    "gelesen" => {
                        store
                            .save_seen(&message.id, set_to)
                            .map_err(|error| CoreError::Store {
                                reason: error.to_string(),
                            })?
                    }
                    "markiert" => store.save_flagged(&message.id, set_to).map_err(|error| {
                        CoreError::Store {
                            reason: error.to_string(),
                        }
                    })?,
                    other => {
                        return Err(CoreError::NotFound {
                            what: format!("Flagge {other}"),
                        });
                    }
                }

                let action = mail_sync::PendingOperation::SetFlag {
                    local_id: message.id.clone(),
                    flag: flag.to_owned(),
                    set: set_to,
                };
                let payload = serde_json::to_string(&action).map_err(|error| CoreError::Store {
                    reason: format!("Auftrag nicht schreibbar: {error}"),
                })?;
                store
                    .create_job(&account_id, "flagge", &payload)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?;
            }

            messages
        };

        if messages.is_empty() {
            return Err(CoreError::NotFound {
                what: format!("Gespräch {thread_id}"),
            });
        }

        // Der Versuch, es gleich loszuwerden. Scheitert er, ist das KEIN
        // Fehler für den Aufrufer: Lokal stimmt alles, und der nächste
        // Abgleich nimmt den Auftrag mit.
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }

        Ok(())
    }

    /// Verschiebt ein Gespräch in den Ordner mit dieser Rolle.
    ///
    /// Lokal verschwinden die Zeilen sofort — und zwar durch **Löschen**,
    /// nicht durch Umhängen: Im Zielordner bekommt die Nachricht beim Server
    /// eine neue Kennung, und eine selbst ausgedachte wäre beim nächsten
    /// Abgleich eine Nachricht, die es nicht gibt. Der Abgleich des
    /// Zielordners holt sie ordentlich wieder.
    async fn move_messages(&self, folder_id: &str, thread_id: &str, role: &str) -> Result<()> {
        let (account_id, _path) = parse(folder_id)?;

        // Das Ziel steht beim Server, nicht in der Datenbank — und es muss
        // VOR dem lokalen Löschen feststehen. Sonst sind die Zeilen weg und
        // der Auftrag hat kein Ziel.
        let backend = self.backend(&account_id)?;
        let folders = backend.folders().await?;
        let target = folder_with_role(&folders, role).ok_or_else(|| CoreError::NotFound {
            what: format!("Ordner mit der Rolle „{role}“"),
        })?;
        let target_id = format!("{account_id}/{target}");

        let affected = {
            let store = self.store()?;
            let messages = store
                .messages_in_thread(folder_id, thread_id)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;

            for message in &messages {
                let action = mail_sync::PendingOperation::Move {
                    local_id: message.id.clone(),
                    to_folder_id: target_id.clone(),
                };
                let payload = serde_json::to_string(&action).map_err(|error| CoreError::Store {
                    reason: format!("Auftrag nicht schreibbar: {error}"),
                })?;
                store
                    .create_job(&account_id, "verschieben", &payload)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?;
                store
                    .forget_message(&message.id)
                    .map_err(|error| CoreError::Store {
                        reason: error.to_string(),
                    })?;
            }

            messages.len()
        };

        if affected == 0 {
            return Err(CoreError::NotFound {
                what: format!("Gespräch {thread_id}"),
            });
        }

        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }

        Ok(())
    }

    async fn run_job(&self, backend: &dyn AccountBackend, action: &mail_store::Job) -> Result<()> {
        let operation: mail_sync::PendingOperation = serde_json::from_str(&action.payload_json)
            .map_err(|error| CoreError::Store {
                reason: format!("Auftrag unlesbar: {error}"),
            })?;

        match operation {
            mail_sync::PendingOperation::SetFlag {
                local_id,
                flag,
                set: set_to,
            } => {
                let (folder_id, id) = split_id(&local_id)?;
                let (_account, path) = parse(&folder_id)?;
                let flag = match flag.as_str() {
                    "gelesen" => mail_proto::Flag::Seen,
                    "markiert" => mail_proto::Flag::Flagged,
                    other => mail_proto::Flag::Keyword(other.to_owned()),
                };

                let (set, delete): (&[mail_proto::Flag], &[mail_proto::Flag]) = if set_to {
                    (std::slice::from_ref(&flag), &[])
                } else {
                    (&[], std::slice::from_ref(&flag))
                };

                backend.set_flags(&path, &id, set, delete).await?;
                Ok(())
            }
            mail_sync::PendingOperation::Move {
                local_id,
                to_folder_id,
            } => {
                let (folder_id, id) = split_id(&local_id)?;
                let (_account, from) = parse(&folder_id)?;
                let (_account, to) = parse(&to_folder_id)?;
                backend.move_message(&from, &id, &to).await?;
                Ok(())
            }
            mail_sync::PendingOperation::MoveBack {
                message_id,
                from_folder_id,
                to_folder_id,
                unread,
                remove_keyword: keyword_removed,
            } => {
                crate::drag::move_back(
                    backend,
                    &message_id,
                    &from_folder_id,
                    &to_folder_id,
                    unread,
                    keyword_removed.as_deref(),
                )
                .await
            }
            other => Err(CoreError::NotYetBuilt {
                what: format!("Auftragsart {other:?}"),
            }),
        }
    }

    /// Legt die Kopie in den Gesendet-Ordner.
    ///
    /// Der Ordner wird über seine ROLLE gesucht, nicht über den Namen: Er
    /// heisst je nach Anbieter und Spracheinstellung „Sent", „Gesendet",
    /// „Sent Items" oder „[Gmail]/Gesendet".
    async fn file_sent(
        &self,
        backend: &dyn AccountBackend,
        account_id: &str,
        raw_data: &[u8],
        now: i64,
    ) -> Result<String> {
        let folders = backend.folders().await?;
        let target = match find_sent(&folders) {
            Some(target) => target,
            // Ohne Kopie beim Server wüsste nach einem Absturz niemand, ob
            // die Mail draussen ist (Bug #1851, `versand.rs`).
            None => {
                let target = backend.create_sent_folder().await.map_err(|error| {
                    tracing::warn!(%error, "Gesendet-Ordner nicht anlegbar");
                    CoreError::NotFound {
                        what: format!("Gesendet-Ordner in Konto {account_id}"),
                    }
                })?;
                tracing::info!(path = %target, "Gesendet-Ordner angelegt");
                target
            }
        };

        // Mit dem Zeitpunkt des Sendens, nicht dem des Ablegens — und als
        // gelesen, denn man hat sie ja selbst geschrieben.
        backend
            .append(&target, raw_data, now, &[mail_proto::Flag::Seen])
            .await?;

        Ok(target)
    }
}

/// Was NICHT über die Grenze geht. Eigener Block ohne `uniffi::export`:
/// Das Attribut nimmt jede Methode seines Blocks mit, unabhängig von der
/// Sichtbarkeit, und scheitert dann an Rückgabetypen, die es in Swift und
/// Kotlin nicht gibt.
impl Core {
    /// Die Verbindungsdaten eines Kontos, Geheimnis inklusive. Nur für den
    /// Kern selbst — über die FFI-Grenze geht das nicht hinaus.
    ///
    /// Noch ruft es nur der Test; der erste Aufrufer im Betrieb ist die
    /// IMAP-Anbindung (Aufgabe #9863).
    #[allow(dead_code)]
    pub(crate) fn server_access(&self, account_id: &str) -> Result<(ConnectionSettings, String)> {
        let row = self
            .store()?
            .account(account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: format!("Konto {account_id}"),
            })?;

        let raw_data = row.server_access_json.ok_or_else(|| CoreError::NotFound {
            what: format!("Verbindungsdaten für {account_id}"),
        })?;
        let connection: ConnectionSettings =
            serde_json::from_str(&raw_data).map_err(|error| CoreError::Store {
                reason: format!("Verbindungsdaten unlesbar: {error}"),
            })?;

        let id = row.keyring_id.unwrap_or_else(|| keyring_id(account_id));
        let secret = self.keyring.read(id)?.ok_or(CoreError::LoginRejected {
            reason: "kein Geheimnis im Tresor — Konto neu anmelden".into(),
        })?;

        Ok((connection, secret))
    }

    /// Baut das Protokoll-Backend für ein Konto. Jeder Aufruf baut ein
    /// neues — die Wiederverwendung der Verbindung steckt im Backend selbst,
    /// und eine Verbindungsverwaltung über Kontogrenzen hinweg gehört in den
    /// Abgleich (#9864), nicht hierher.
    /// Holt Rohfassungen vom Server und legt Körper und Anhänge ab.
    ///
    /// Die Sperre auf dem Speicher wird nur fürs Schreiben genommen, nie über
    /// einen Netzzugriff gehalten — sonst steht die ganze Oberfläche, solange
    /// ein Server trödelt. Zweimal dieselbe Nachricht zu holen (Öffnen und
    /// Vorladen gleichzeitig) schadet nicht: Beide Schreibvorgänge ersetzen.
    pub(crate) async fn fetch_body(
        &self,
        backend: &dyn AccountBackend,
        path: &str,
        missing: Vec<(String, String)>,
    ) -> Result<()> {
        tracing::debug!(count = missing.len(), "Körper fehlen");
        for (local_id, id) in missing {
            tracing::debug!(%id, "Rohfassung wird geholt");
            let raw_data = backend.raw_message(path, &id).await?;
            tracing::debug!(%id, bytes = raw_data.len(), "Rohfassung da");
            let Some(parsed) = body::parse(&raw_data, &local_id) else {
                tracing::warn!(%local_id, "Rohfassung nicht zerlegbar");
                continue;
            };

            let mut store = self.store()?;
            store
                .write_body(
                    &local_id,
                    parsed.text.as_deref(),
                    parsed.html.as_deref(),
                    &raw_data,
                )
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            let (to, text) = search::index_text(&parsed);
            store
                .set_search_body(&local_id, &to, &text)
                .map_err(|error| CoreError::Store {
                    reason: error.to_string(),
                })?;
            attachment_check::save(&mut store, &local_id, &parsed)?;
        }
        Ok(())
    }

    /// Das gemerkte Backend des Kontos, beim ersten Mal gebaut.
    pub(crate) fn backend(&self, account_id: &str) -> Result<Arc<dyn AccountBackend>> {
        if let Some(backend) = self.saved_backends()?.get(account_id) {
            return Ok(backend.clone());
        }
        // Außerhalb der Sperre bauen: Das liest den Tresor, und der kann
        // dauern. Bauen zwei gleichzeitig, gewinnt das erste; das zweite ist
        // nur eine überzählige Verbindung, kein Fehler.
        let new: Arc<dyn AccountBackend> = Arc::from(self.new_backend(account_id)?);
        Ok(self
            .saved_backends()?
            .entry(account_id.to_owned())
            .or_insert(new)
            .clone())
    }

    /// Ein frisches Backend mit eigener Verbindung, nicht gemerkt. Für
    /// Prüfungen und für lange Arbeit im Hintergrund, die das gemerkte nicht
    /// blockieren soll (IMAP arbeitet auf einer Verbindung eins nach dem
    /// anderen ab).
    pub(crate) fn new_backend(&self, account_id: &str) -> Result<Box<dyn AccountBackend>> {
        let row = self.account_row(account_id)?;
        let protocol = MailProtocol::from_text(&row.protocol);
        let connection = read_connection_settings(&row)?;
        if connection.provider.is_some() {
            // Kein Geheimnis mitgeben: Im Tresor steht das Refresh-Token, und
            // das hat beim Mailserver nichts verloren.
            let source = self.token_source(account_id);
            return Ok(build_backend(
                protocol,
                &connection,
                String::new(),
                Some(source),
            ));
        }
        let (connection, secret) = self.server_access(account_id)?;
        Ok(build_backend(protocol, &connection, secret, None))
    }

    /// Das gemerkte Backend verwerfen — nach jeder Änderung an Server,
    /// Anmeldung oder Passwort, sonst arbeitet es mit dem alten Zugang weiter.
    pub(crate) fn forget_backend(&self, account_id: &str) {
        if let Ok(mut backends) = self.saved_backends() {
            backends.remove(account_id);
        }
    }

    pub(crate) fn sync_lock(&self, folder_id: &str) -> Result<Arc<tokio::sync::Mutex<()>>> {
        let mut lock = self.sync_locks.lock().map_err(|_| CoreError::Store {
            reason: "Sperre der Abgleiche vergiftet".into(),
        })?;
        Ok(lock.entry(folder_id.to_owned()).or_default().clone())
    }

    pub(crate) fn saved_backends(
        &self,
    ) -> Result<MutexGuard<'_, HashMap<String, Arc<dyn AccountBackend>>>> {
        self.backends.lock().map_err(|_| CoreError::Store {
            reason: "Sperre der Verbindungen vergiftet".into(),
        })
    }

    pub(crate) fn store(&self) -> Result<MutexGuard<'_, Store>> {
        // Eine vergiftete Sperre heisst: ein anderer Thread ist WÄHREND eines
        // Schreibvorgangs gestorben. Weiterarbeiten wäre Arbeiten auf einem
        // Stand, von dem niemand weiss, wie halb er ist.
        self.store.lock().map_err(|_| CoreError::Store {
            reason: "Sperre vergiftet — ein voriger Zugriff ist abgebrochen".into(),
        })
    }

    pub(crate) fn account_row(&self, account_id: &str) -> Result<AccountRow> {
        self.store()?
            .account(account_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: format!("Konto {account_id}"),
            })
    }

    /// Die Rohfassung einer Nachricht DIESES Kontos. Eine Nachricht aus
    /// einem anderen Konto gilt als nicht gefunden: Sonst ginge eine
    /// Weiterleitung mit fremden Anhängen von der falschen Adresse raus.
    pub(crate) async fn read_raw_message(
        &self,
        account_id: &str,
        local_id: &str,
    ) -> Result<Vec<u8>> {
        self.save_raw_message(Some(account_id), local_id).await
    }

    /// Die Rohfassung einer Nachricht, gleich aus welchem Konto. Nur zum
    /// Lesen — beim Senden gilt `rohfassung_lesen` mit Kontoprüfung.
    async fn raw_message_without_account(&self, local_id: &str) -> Result<Vec<u8>> {
        self.save_raw_message(None, local_id).await
    }

    /// Aus dem Bestand, und wenn sie dort fehlt, vom Server — samt Ablage,
    /// wie beim Öffnen. Wer aus der Liste heraus antwortet, hat die Mail
    /// nie geöffnet; das ist kein Fehler der Person.
    async fn save_raw_message(
        &self,
        only_account: Option<&str>,
        local_id: &str,
    ) -> Result<Vec<u8>> {
        let (owner, raw_data) = self.raw_message_in_store(local_id)?;
        // Vor dem Holen prüfen: Für eine fremde Nachricht geht nichts ins Netz.
        if only_account.is_some_and(|account_id| account_id != owner) {
            return Err(CoreError::NotFound {
                what: format!("Nachricht {local_id}"),
            });
        }
        if let Some(raw_data) = raw_data {
            return Ok(raw_data);
        }

        let (folder_id, id) = split_id(local_id)?;
        let (_, path) = parse(&folder_id)?;
        let backend = self.backend(&owner)?;
        self.fetch_body(backend.as_ref(), &path, vec![(local_id.to_owned(), id)])
            .await?;
        self.raw_message_in_store(local_id)?
            .1
            .ok_or_else(|| CoreError::NotFound {
                what: format!("Inhalt von {local_id}"),
            })
    }

    /// Konto und, falls schon geholt, Rohfassung einer Nachricht.
    fn raw_message_in_store(&self, local_id: &str) -> Result<(String, Option<Vec<u8>>)> {
        self.store()?
            .raw_message(local_id)
            .map_err(|error| CoreError::Store {
                reason: error.to_string(),
            })?
            .ok_or_else(|| CoreError::NotFound {
                what: format!("Nachricht {local_id}"),
            })
    }

    pub(crate) async fn read_reference(
        &self,
        account_id: &str,
        local_id: &str,
    ) -> Result<compose::Header> {
        let raw_data = self.read_raw_message(account_id, local_id).await?;
        let mut header =
            compose::read_header(&raw_data, local_id).ok_or_else(|| CoreError::Store {
                reason: format!("Nachricht {local_id} ist nicht zerlegbar"),
            })?;
        // Ohne `Date:` stünde im Zitat „Am 01.01.1970“. Dann das Datum, das
        // auch die Liste und die Leseansicht zeigen: der Eingang beim
        // Server (#11537).
        if header.sent_at <= 0
            && let Some(at) = self.store()?.sent_at(local_id).map_err(store_error)?
        {
            header.sent_at = at;
        }
        Ok(header)
    }
}

/// So viele neue Funde der Serversuche bekommen ihren Körper gleich mit.
const SERVER_HITS_WITH_BODY: usize = 10;

/// Suchzeilen des Speichers als Treffer der Oberfläche: Betreff und
/// Ausschnitt mit Hervorhebung der gesuchten Wörter.
fn search_hits(rows: Vec<mail_store::SearchRow>, query: &str) -> Vec<SearchHit> {
    let words = search::words(query);
    rows.into_iter()
        .map(|row| {
            let text = match (row.text, row.html) {
                (Some(text), _) if !text.trim().is_empty() => Some(text),
                (_, Some(html)) => Some(body::text_from_html(&html)),
                (text, None) => text,
            };
            let snippet = text
                .map(|text| search::snippet(&text, &words))
                .unwrap_or_default();
            let subject = if row.subject.trim().is_empty() {
                "(ohne Betreff)".to_owned()
            } else {
                row.subject
            };
            SearchHit {
                folder_id: row.folder_id,
                folder_path: row.folder_path,
                subject: search::pieces(&subject, &words),
                row: ThreadSummary {
                    thread_id: row.thread_key,
                    subject,
                    // Beides setzt `Kern::mit_gegenueber`.
                    participants: Vec::new(),
                    sender_avatar: None,
                    preview: snippet.iter().map(|piece| piece.text.as_str()).collect(),
                    last_message_at: row.last_message_at,
                    count: row.count,
                    unread: row.unread,
                    flagged: row.flagged,
                    has_attachment: row.has_attachment,
                    snoozed_until: None,
                },
                snippet,
            }
        })
        .collect()
}

pub(crate) fn store_error(error: mail_store::StoreError) -> CoreError {
    CoreError::Store {
        reason: error.to_string(),
    }
}

/// Baut das Protokoll-Backend aus Verbindungsdaten und Geheimnis. Jeder
/// Aufruf baut ein neues — die Wiederverwendung der Verbindung steckt im
/// Backend selbst.
fn build_backend(
    protocol: MailProtocol,
    connection: &ConnectionSettings,
    secret: String,
    source: Option<Arc<dyn mail_proto::TokenSource>>,
) -> Box<dyn AccountBackend> {
    let tls_mode = match connection.tls_mode {
        crate::account::TlsMode::Tls => mail_proto::TlsMode::Tls,
        crate::account::TlsMode::Starttls => mail_proto::TlsMode::Starttls,
    };

    let smtp_port = connection.smtp_port.unwrap_or(465);
    let server_access = ServerAccess {
        host: connection.host.clone(),
        port: connection.port,
        username: connection.username.clone(),
        secret,
        tls_mode,
        auth_method: match connection.auth_method {
            crate::account::AuthMethod::Password => mail_proto::AuthMethod::Password,
            crate::account::AuthMethod::XOauth2 => mail_proto::AuthMethod::XOauth2,
        },
        send: Some(mail_proto::OutgoingServer {
            host: connection
                .smtp_host
                .clone()
                .unwrap_or_else(|| connection.host.clone()),
            port: smtp_port,
            // 465 ist implizites TLS, 587 STARTTLS (RFC 8314). Bietet der
            // Server auf 587 kein STARTTLS an, ist das ein Fehler — einen
            // Rückfall auf Klartext gibt es nicht.
            tls_mode: if smtp_port == 587 {
                mail_proto::TlsMode::Starttls
            } else {
                mail_proto::TlsMode::Tls
            },
        }),
    };

    match protocol {
        MailProtocol::Imap => {
            // Der ungeprüfte Weg existiert nur mit `test-support` und
            // steht deshalb hier als cfg, nicht als Feld am Konto: Ein
            // Feld landete irgendwann als Haken in der Oberfläche.
            #[cfg(feature = "test-support")]
            let backend = mail_proto::imap::ImapBackend::new_unverified(server_access);
            #[cfg(not(feature = "test-support"))]
            let backend = mail_proto::imap::ImapBackend::new(server_access);
            Box::new(match source {
                Some(source) => backend.with_token_source(source),
                None => backend,
            })
        }
        MailProtocol::Jmap => Box::new(mail_proto::jmap::JmapBackend::new(
            // Ohne eigene Sitzungsadresse der Host selbst — JMAP findet
            // den Rest über `/.well-known/jmap`.
            connection
                .jmap_session
                .clone()
                .unwrap_or_else(|| jmap_base(&connection.host, connection.port)),
            connection.username.clone(),
            server_access.secret,
        )),
    }
}

/// Ohne eigene Sitzungsadresse: der Server selbst, mit Port nur, wenn er
/// nicht der übliche ist. Ein Port 0 (alte Konten ohne Angabe) zählt als 443.
fn jmap_base(host: &str, port: u16) -> String {
    match port {
        0 | 443 => format!("https://{host}"),
        port => format!("https://{host}:{port}"),
    }
}

pub(crate) fn read_connection_settings(row: &AccountRow) -> Result<ConnectionSettings> {
    let raw_data = row
        .server_access_json
        .as_deref()
        .ok_or_else(|| CoreError::NotFound {
            what: format!("Verbindungsdaten für {}", row.id),
        })?;
    serde_json::from_str(raw_data).map_err(|error| CoreError::Store {
        reason: format!("Verbindungsdaten unlesbar: {error}"),
    })
}

fn as_info(row: AccountRow) -> AccountInfo {
    AccountInfo {
        id: row.id,
        label: row.label,
        address: row.address,
        sender_name: row.sender_name,
        health: match row.health.as_deref() {
            Some("gut") => Health::Good,
            Some(LOGIN_REQUIRED) => Health::LoginRequired {
                reason: LOGIN_REQUIRED_TEXT.to_owned(),
            },
            Some(reason) => Health::Broken {
                reason: reason.to_owned(),
            },
            // Noch nie verbunden — das ist kein Fehler, und die Oberfläche
            // soll dafür kein rotes Zeichen setzen.
            None => Health::Unknown,
        },
        // Kommt aus dem Abgleich, Aufgabe #9864.
        unread: 0,
    }
}

/// `<konto-id>/<pfad>` wieder auseinandernehmen.
///
/// Die Kontokennung ist eine UUID und enthält keinen Schrägstrich; ein
/// Ordnerpfad darf einen enthalten. Deshalb wird beim ERSTEN getrennt und
/// nicht beim letzten.
pub(crate) fn parse(folder_id: &str) -> Result<(String, String)> {
    folder_id
        .split_once('/')
        .map(|(account, path)| (account.to_owned(), path.to_owned()))
        .ok_or_else(|| CoreError::NotFound {
            what: format!("Ordnerkennung „{folder_id}“ ohne Konto"),
        })
}

/// `<konto>/<pfad>/<kennung>` → (`<konto>/<pfad>`, kennung).
///
/// Von RECHTS trennen: Der Ordnerpfad darf Schrägstriche enthalten, die
/// Serverkennung nicht — weder eine IMAP-UID noch eine JMAP-Id.
pub(crate) fn split_id(local_id: &str) -> Result<(String, String)> {
    local_id
        .rsplit_once('/')
        .map(|(folder_id, id)| (folder_id.to_owned(), id.to_owned()))
        .ok_or_else(|| CoreError::NotFound {
            what: format!("Nachrichtenkennung „{local_id}“"),
        })
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn find_sent(folders: &[mail_proto::Folder]) -> Option<String> {
    folder_with_role(folders, "sent")
}

/// The path of the nearest ancestor of `folder` that is in `listed`, or
/// `None`. IMAP lists no `\Noselect` folder, so the direct parent can be
/// missing (`[Gmail]` above `[Gmail]/Sent Mail`); then the next one up
/// counts. A JMAP id holds no delimiter, so a missing `parentId` ends here.
fn listed_parent(folder: &mail_proto::Folder, listed: &[mail_proto::Folder]) -> Option<String> {
    let mut candidate = folder.parent.as_deref();
    while let Some(path) = candidate {
        if path != folder.path && listed.iter().any(|other| other.path == path) {
            return Some(path.to_owned());
        }
        candidate = path
            .rsplit_once(folder.delimiter)
            .map(|(parent, _)| parent)
            .filter(|parent| !parent.is_empty());
    }
    None
}

/// Die Rolle kommt aus SPECIAL-USE, nicht aus dem Namen — mit INBOX als
/// einziger Ausnahme, denn die ist in RFC 3501 namentlich festgelegt.
pub(crate) fn role(folders: &mail_proto::Folder) -> FolderRole {
    if folders.path.eq_ignore_ascii_case("INBOX") {
        return FolderRole::Inbox;
    }

    match folders.role.as_deref() {
        // Bei JMAP ist der Pfad eine Mailbox-Id; der Eingang erkennt sich
        // dort nur an der Rolle.
        Some("inbox") => FolderRole::Inbox,
        Some("sent") => FolderRole::Sent,
        Some("drafts") => FolderRole::Drafts,
        Some("trash") => FolderRole::Trash,
        Some("junk") => FolderRole::Spam,
        Some("archive") => FolderRole::Archive,
        _ => FolderRole::Other,
    }
}

/// Der Weg des Beobachters in den Kern. Hält den Kern nur schwach: Ist er
/// weg, endet der Beobachter, statt ihn am Leben zu halten.
struct CorePostOffice {
    core: std::sync::Weak<Core>,
    account_id: String,
}

impl CorePostOffice {
    fn core(&self) -> Result<Arc<Core>> {
        self.core.upgrade().ok_or_else(|| CoreError::NotFound {
            what: "Kern".into(),
        })
    }
}

#[async_trait::async_trait]
impl watcher::PostOffice for CorePostOffice {
    fn is_alive(&self) -> bool {
        self.core.strong_count() > 0
    }

    async fn inbox(&self) -> Result<(String, String)> {
        let folders = self.core()?.folders(self.account_id.clone()).await?;
        folders
            .iter()
            .find(|o| o.role == FolderRole::Inbox)
            .or_else(|| {
                folders
                    .iter()
                    .find(|o| o.path.eq_ignore_ascii_case("INBOX"))
            })
            .map(|o| (o.id.clone(), o.path.clone()))
            .ok_or_else(|| CoreError::NotFound {
                what: "Eingang".into(),
            })
    }

    async fn notifier(&self, path: &str) -> Result<Option<Box<dyn mail_proto::Notifier>>> {
        let backend = self.core()?.backend(&self.account_id)?;
        Ok(backend.notifier(path).await?)
    }

    async fn sync(&self, folder_id: &str) -> Result<()> {
        let core = self.core()?;
        // Bei jedem Takt auch der Wecker: ohne Netz, solange nichts fällig
        // ist. Scheitert er, darf das den Abgleich nicht aufhalten.
        if let Err(error) = core.wake_snoozed(self.account_id.clone()).await {
            tracing::debug!(%error, "Schlummer-Wecker");
        }
        core.sync(folder_id.to_owned()).await
    }

    fn synced_folders(&self) -> Result<Vec<String>> {
        let core = self.core()?;
        let mut folders = core
            .store()?
            .synced_folders(&self.account_id)
            .map_err(store_error)?;
        // „Gesendet“ gehört dazu, auch wenn ihn nie jemand geöffnet hat:
        // Sonst fehlen in jedem Gespräch die eigenen Antworten.
        if let Some(sent) = core.new_mail_ledger.sent(&self.account_id)
            && !folders.contains(&sent)
        {
            folders.push(sent);
        }
        Ok(folders)
    }
}

#[cfg(feature = "test-support")]
impl Core {
    /// Wie `beobachten`, mit eigenen Takten — für Tests, die nicht Minuten
    /// warten wollen oder den Weg ohne Klingel prüfen.
    pub async fn watch_with(
        self: Arc<Self>,
        account_id: String,
        interval: std::time::Duration,
        push: bool,
    ) -> Result<Arc<Watch>> {
        self.account_row(&account_id)?;
        Ok(Arc::new(watcher::start(
            Arc::new(CorePostOffice {
                core: Arc::downgrade(&self),
                account_id,
            }),
            watcher::Intervals {
                shown: interval,
                others: interval * 5,
                push,
                ..watcher::Intervals::default()
            },
        )))
    }
}

/// Der Protokoll-Begriff der Datenbank ist eine Zeichenkette; hier wird sie
/// wieder zum Typ. Steht hier und nicht in der Oberfläche, damit nicht jede
/// der drei Plattformen ihre eigene Lesart erfindet.
pub fn protocol_from_text(text: &str) -> MailProtocol {
    MailProtocol::from_text(text)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;

    use super::*;
    use crate::account::TlsMode;
    use crate::event::Event;

    /// Tresor für Tests. Nicht der echte Schlüsselbund: Ein Test, der in den
    /// Schlüsselbund des Benutzers schreibt, hinterlässt dort Einträge und
    /// scheitert auf jedem Rechner ohne laufenden Dienst.
    #[derive(Default)]
    struct PocketKeyring {
        content: StdMutex<HashMap<String, String>>,
    }

    impl Keyring for PocketKeyring {
        fn read(&self, id: String) -> Result<Option<String>> {
            Ok(self.content.lock().unwrap().get(&id).cloned())
        }

        fn write(&self, id: String, secret: String) -> Result<()> {
            self.content.lock().unwrap().insert(id, secret);
            Ok(())
        }

        fn delete(&self, id: String) -> Result<()> {
            self.content.lock().unwrap().remove(&id);
            Ok(())
        }
    }

    /// Ein Tresor, der sich weigert — für den Fall, der im Betrieb wirklich
    /// vorkommt: kein Schlüsselbund-Dienst, oder der Benutzer bricht die
    /// Freigabe ab.
    struct StubbornKeyring;

    impl Keyring for StubbornKeyring {
        fn read(&self, _id: String) -> Result<Option<String>> {
            Ok(None)
        }

        fn write(&self, _id: String, _secret: String) -> Result<()> {
            Err(CoreError::Store {
                reason: "kein Tresor".into(),
            })
        }

        fn delete(&self, _id: String) -> Result<()> {
            Ok(())
        }
    }

    struct Deaf;

    impl EventListener for Deaf {
        fn on_event(&self, _event: Event) {}
    }

    fn draft() -> NewAccount {
        NewAccount {
            sender_name: None,
            label: "Arbeit".into(),
            address: "post@beispiel.de".into(),
            protocol: MailProtocol::Imap,
            connection: ConnectionSettings {
                host: "mail.beispiel.de".into(),
                port: 993,
                username: "post@beispiel.de".into(),
                tls_mode: TlsMode::Tls,
                auth_method: crate::account::AuthMethod::Password,
                provider: None,
                jmap_session: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            secret: "Streng-geheim-42".into(),
        }
    }

    fn core(keyring: Arc<dyn Keyring>) -> (Arc<Core>, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("Verzeichnis");
        let core = Core::new(
            CoreConfig {
                data_dir: dir.path().to_string_lossy().into_owned(),
            },
            keyring,
            Arc::new(Deaf),
        )
        .expect("Kern");
        (core, dir)
    }

    #[tokio::test]
    async fn create_list_remove() {
        let keyring = Arc::new(PocketKeyring::default());
        let (core, _dir) = core(keyring.clone());

        assert!(core.accounts().await.expect("leer").is_empty());

        let id = core.create_account(draft()).await.expect("anlegen");

        let accounts = core.accounts().await.expect("auflisten");
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].address, "post@beispiel.de");
        // Noch nie verbunden ist kein Fehler.
        assert_eq!(accounts[0].health, Health::Unknown);

        // Beide Hälften finden wieder zusammen.
        let (connection, secret) = core.server_access(&id).expect("Zugang");
        assert_eq!(connection.host, "mail.beispiel.de");
        assert_eq!(connection.port, 993);
        assert_eq!(secret, "Streng-geheim-42");

        core.remove_account(id.clone()).await.expect("entfernen");
        assert!(core.accounts().await.expect("leer").is_empty());
        assert!(
            keyring.read(keyring_id(&id)).expect("lesen").is_none(),
            "Tresoreintrag blieb liegen"
        );
    }

    fn change_from(settings: AccountSettings) -> AccountChange {
        AccountChange {
            label: settings.label,
            address: settings.address,
            sender_name: settings.sender_name,
            protocol: settings.protocol,
            connection: settings.connection,
            secret: None,
        }
    }

    #[tokio::test]
    async fn edit_without_password_keeps_the_stored_one() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("anlegen");

        let mut change = change_from(core.account_settings(id.clone()).await.expect("lesen"));
        change.label = "Büro".into();
        change.sender_name = Some("  Bastian Henneberg ".into());
        change.secret = Some(String::new());
        core.edit_account(id.clone(), change)
            .await
            .expect("bearbeiten");

        let after = core.account_settings(id.clone()).await.expect("lesen");
        assert_eq!(after.label, "Büro");
        assert_eq!(after.sender_name.as_deref(), Some("Bastian Henneberg"));
        assert_eq!(
            core.server_access(&id).expect("Zugang").1,
            "Streng-geheim-42"
        );
    }

    #[tokio::test]
    async fn edit_with_password_replaces_it() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("anlegen");
        let mut change = change_from(core.account_settings(id.clone()).await.expect("lesen"));
        change.secret = Some("Neu-99".into());
        core.edit_account(id.clone(), change)
            .await
            .expect("bearbeiten");
        assert_eq!(core.server_access(&id).expect("Zugang").1, "Neu-99");
    }

    #[tokio::test]
    async fn another_server_clears_the_contents_a_new_name_does_not() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("anlegen");
        let create_folder = || {
            core.store()
                .expect("speicher")
                .save_folder(&format!("{id}/INBOX"), &id, "INBOX", '/')
                .expect("ordner");
        };
        let folder_count = || -> i64 {
            core.store()
                .expect("speicher")
                .connection()
                .query_row(
                    "SELECT count(*) FROM ordner WHERE konto_id = ?1",
                    [&id],
                    |z| z.get(0),
                )
                .expect("zaehlen")
        };

        create_folder();
        let mut change = change_from(core.account_settings(id.clone()).await.expect("lesen"));
        change.label = "Umbenannt".into();
        core.edit_account(id.clone(), change)
            .await
            .expect("bearbeiten");
        assert_eq!(folder_count(), 1, "eine neue Beschriftung wirft nichts weg");

        let mut change = change_from(core.account_settings(id.clone()).await.expect("lesen"));
        change.protocol = MailProtocol::Jmap;
        core.edit_account(id.clone(), change)
            .await
            .expect("bearbeiten");
        assert_eq!(folder_count(), 0, "IMAP-Kennungen gelten bei JMAP nicht");
    }

    #[tokio::test]
    async fn edit_without_address_is_rejected() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("anlegen");
        let mut change = change_from(core.account_settings(id.clone()).await.expect("lesen"));
        change.address = "  ".into();
        assert!(matches!(
            core.edit_account(id, change).await,
            Err(CoreError::InvalidInput { .. })
        ));
    }

    #[tokio::test]
    async fn too_large_attachments_never_reach_the_network() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let id = core.create_account(draft()).await.expect("anlegen");
        // Kein Server antwortet für dieses Konto. Käme die Prüfung erst
        // nach dem Verbinden, wäre der Fehler einer des Netzes oder der
        // Anmeldung — nicht der Eingabe.
        let result = core
            .send(OutgoingMail {
                account_id: id,
                kind: ComposeKind::New,
                reference_local_id: None,
                to: "kunde@beispiel.de".into(),
                cc: String::new(),
                bcc: String::new(),
                subject: "Zu groß".into(),
                text: "Anbei".into(),
                files: vec![crate::compose::DraftFile {
                    file_name: "gross.bin".into(),
                    media_type: None,
                    content: vec![0; crate::compose::MAX_ATTACHMENTS as usize + 1],
                }],
            })
            .await;
        assert!(
            matches!(result, Err(CoreError::InvalidInput { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn the_secret_is_not_in_the_database_file() {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        core.create_account(draft()).await.expect("anlegen");

        // WAL abschliessen, sonst steckt der Inhalt noch im Begleitjournal
        // und der Test prüft eine halbe Datei.
        drop(core);

        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir.path()).expect("lesen") {
            let path = entry.expect("Eintrag").path();
            let raw_data = std::fs::read(&path).unwrap_or_default();
            if raw_data
                .windows(b"Streng-geheim-42".len())
                .any(|window| window == b"Streng-geheim-42")
            {
                found.push(path);
            }
        }

        assert!(
            found.is_empty(),
            "Das Passwort steht im Klartext auf der Platte: {found:?}"
        );
    }

    #[tokio::test]
    async fn without_a_keyring_no_half_account_is_created() {
        let (core, _dir) = core(Arc::new(StubbornKeyring));

        let error = core.create_account(draft()).await;
        assert!(error.is_err(), "Anlegen muss scheitern");

        assert!(
            core.accounts().await.expect("auflisten").is_empty(),
            "Es bleibt ein Konto zurück, dessen Geheimnis nirgends liegt"
        );
    }

    #[tokio::test]
    async fn an_account_without_address_is_rejected() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));

        let mut without = draft();
        without.address = "   ".into();
        assert!(core.create_account(without).await.is_err());
    }

    #[tokio::test]
    async fn without_a_label_the_account_carries_its_address() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));

        let mut without = draft();
        without.label = String::new();
        core.create_account(without).await.expect("anlegen");

        let accounts = core.accounts().await.expect("auflisten");
        assert_eq!(accounts[0].label, "post@beispiel.de");
    }

    /// #11523: Abgelegtes HTML stammt vom Bereiniger zur Zeit des Abholens.
    /// Hatte der einen Fehler, heilt das Öffnen die Mail aus der Rohfassung.
    #[tokio::test]
    async fn thread_sanitizes_html_fresh_from_the_raw_message() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let mut without_network = draft();
        without_network.connection.host = "127.0.0.1".into();
        without_network.connection.port = 1;
        let account = core.create_account(without_network).await.expect("anlegen");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("Speicher");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("Ordner");
            let row = mail_store::MessageRow {
                id: format!("{folders}/1"),
                account_id: account.clone(),
                folder_id: folders.clone(),
                server_id: "1".into(),
                message_id: None,
                thread_key: "t".into(),
                subject: "Versand".into(),
                subject_normalized: "versand".into(),
                from_name: None,
                from_address: "a@beispiel.de".into(),
                sent_at: 1,
                size: 1,
                flags: String::new(),
                seen: false,
                flagged: false,
                has_attachment: false,
                recipients: None,
            };
            store.write_messages(&[row]).expect("schreiben");
            let raw = "From: a@beispiel.de\r\nTo: b@beispiel.de\r\nSubject: Versand\r\n\
                       Content-Type: text/html; charset=utf-8\r\n\r\n\
                       <p>Davor</p><!-- chokes on web fonts --><p>Zustellung morgen</p>\r\n";
            // So hat es der alte Bereiniger abgelegt: Kommentar ohne Ende.
            let old = "<p>Davor</p><!-- chokes><p>Zustellung morgen</p>";
            store
                .write_body(&format!("{folders}/1"), None, Some(old), raw.as_bytes())
                .expect("Körper");
        }
        let thread = core
            .thread(folders.clone(), "t".into())
            .await
            .expect("Gespräch");
        let crate::info::Body::Html { html, .. } = &thread[0].body else {
            panic!("HTML erwartet");
        };
        assert_eq!(html.trim(), "<p>Davor</p><p>Zustellung morgen</p>");
    }

    /// Ohne Netz: Nur die genannte Nachricht wird gelesen, und genau ein
    /// Auftrag wartet auf den Server.
    #[tokio::test]
    async fn one_message_seen_leaves_the_others_unread() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let mut without_network = draft();
        without_network.connection.host = "127.0.0.1".into();
        without_network.connection.port = 1;
        let account = core.create_account(without_network).await.expect("anlegen");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("Speicher");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("Ordner");
            let rows: Vec<_> = (0..3)
                .map(|position| mail_store::MessageRow {
                    id: format!("{folders}/{position}"),
                    account_id: account.clone(),
                    folder_id: folders.clone(),
                    server_id: position.to_string(),
                    message_id: None,
                    thread_key: "t".into(),
                    subject: "Angebot".into(),
                    subject_normalized: "angebot".into(),
                    from_name: None,
                    from_address: "a@beispiel.de".into(),
                    sent_at: position,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                })
                .collect();
            store.write_messages(&rows).expect("schreiben");
            for row in &rows {
                store
                    .write_body(&row.id, Some("Text"), None, b"")
                    .expect("Körper");
            }
        }

        let set = |number: &str| {
            core.set_messages_seen(
                folders.clone(),
                "t".into(),
                vec![format!("{folders}/{number}")],
                true,
            )
        };
        set("1").await.expect("lokal gilt es auch ohne Netz");

        let unread: Vec<bool> = core
            .thread(folders.clone(), "t".into())
            .await
            .expect("Gespräch")
            .iter()
            .map(|message| message.unread)
            .collect();
        assert_eq!(unread, [true, false, true]);
        assert_eq!(core.pending_jobs(account.clone()).await.expect("offen"), 1);
        assert!(set("9").await.is_err(), "die gibt es in dem Gespräch nicht");
    }

    /// Ein Postfach mit genau einer Mail. Zählt, wie oft sie geholt wurde,
    /// und merkt sich, was verschickt wurde.
    #[derive(Default)]
    struct OneMailServer {
        fetched: StdMutex<Vec<(String, String)>>,
        sent: StdMutex<Vec<Vec<u8>>>,
    }

    #[async_trait::async_trait]
    impl AccountBackend for OneMailServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(Vec::new())
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, path: &str, id: &str) -> mail_proto::Result<Vec<u8>> {
            self.fetched
                .lock()
                .unwrap()
                .push((path.to_owned(), id.to_owned()));
            Ok(
                b"From: Kunde <kunde@beispiel.de>\r\nTo: post@beispiel.de\r\n\
                Subject: Ziegel\r\nMessage-ID: <ziegel@beispiel.de>\r\nMIME-Version: 1.0\r\n\
                Content-Type: multipart/mixed; boundary=g\r\n\r\n\
                --g\r\nContent-Type: text/plain\r\n\r\nWann kommen sie?\r\n\
                --g\r\nContent-Type: application/pdf; name=plan.pdf\r\n\
                Content-Disposition: attachment; filename=plan.pdf\r\n\r\nPLAN\r\n--g--\r\n"
                    .to_vec(),
            )
        }
        async fn set_flags(
            &self,
            _path: &str,
            _id: &str,
            _set: &[mail_proto::Flag],
            _delete: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(
            &self,
            _path: &str,
            _raw: &[u8],
            _received_at: i64,
            _flags: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(
            &self,
            raw: &[u8],
            _sender: &str,
            _recipients: &[String],
        ) -> mail_proto::Result<()> {
            self.sent.lock().unwrap().push(raw.to_vec());
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _path: &str,
            _message_id: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
        }
        async fn delete_permanently(
            &self,
            _path: &str,
            _location: &mail_proto::Location,
        ) -> mail_proto::Result<bool> {
            Ok(true)
        }
        async fn create_drafts_folder(&self) -> mail_proto::Result<String> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
    }

    /// Ein Kern, der eine Mail nur aus den Kopfzeilen kennt — abgeglichen,
    /// nie geöffnet. Der Ordnerpfad trägt absichtlich einen Schrägstrich.
    async fn unopened() -> (Arc<Core>, Arc<OneMailServer>, String, tempfile::TempDir) {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("anlegen");
        let folders = format!("{account}/Kunden/Nord");
        {
            let mut store = core.store().expect("Speicher");
            store
                .save_folder(&folders, &account, "Kunden/Nord", '/')
                .expect("Ordner");
            store
                .write_messages(&[mail_store::MessageRow {
                    id: format!("{folders}/7"),
                    account_id: account.clone(),
                    folder_id: folders,
                    server_id: "7".into(),
                    message_id: Some("ziegel@beispiel.de".into()),
                    thread_key: "t".into(),
                    subject: "Ziegel".into(),
                    subject_normalized: "ziegel".into(),
                    from_name: None,
                    from_address: "kunde@beispiel.de".into(),
                    sent_at: 1,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: true,
                    recipients: None,
                }])
                .expect("schreiben");
        }
        let server = Arc::new(OneMailServer::default());
        core.saved_backends()
            .expect("Verbindungen")
            .insert(account.clone(), server.clone());
        (core, server, account, dir)
    }

    #[tokio::test]
    async fn reply_fetches_the_body_itself() {
        let (core, server, account, _dir) = unopened().await;

        core.reply(
            format!("{account}/Kunden/Nord"),
            "t".into(),
            "Am Montag.".into(),
        )
        .await
        .expect("antworten, ohne vorher zu öffnen");

        assert_eq!(
            *server.fetched.lock().unwrap(),
            [("Kunden/Nord".to_owned(), "7".to_owned())],
            "genau einmal geholt — danach liegt sie im Bestand"
        );
        let mail = String::from_utf8_lossy(&server.sent.lock().unwrap()[0]).into_owned();
        assert!(mail.contains("In-Reply-To: <ziegel@beispiel.de>"), "{mail}");
        // Antworten ist nicht Öffnen: Gelesen setzt der Kern dabei nichts.
        let page = core
            .threads(format!("{account}/Kunden/Nord"), None, 10)
            .await
            .expect("Liste");
        assert!(page.rows[0].unread);
    }

    #[tokio::test]
    async fn forward_and_attachment_fetch_the_body_themselves() {
        let (core, server, account, _dir) = unopened().await;
        core.send(OutgoingMail {
            account_id: account.clone(),
            kind: ComposeKind::Forward,
            reference_local_id: Some(format!("{account}/Kunden/Nord/7")),
            to: "bau@beispiel.de".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "Fwd: Ziegel".into(),
            text: "Zur Kenntnis".into(),
            files: Vec::new(),
        })
        .await
        .expect("weiterleiten");
        let mail = String::from_utf8_lossy(&server.sent.lock().unwrap()[0]).into_owned();
        assert!(mail.contains("plan.pdf"), "der Anhang fehlt: {mail}");

        let (core, _server, account, _dir) = unopened().await;
        let attachment = core
            .attachment(format!("{account}/Kunden/Nord/7/anhang/0"))
            .await
            .expect("Anhang");
        assert_eq!(attachment.content, b"PLAN");
    }

    #[tokio::test]
    async fn a_foreign_message_is_still_not_fetched() {
        let (core, server, account, _dir) = unopened().await;
        let other = core.create_account(draft()).await.expect("anlegen");
        let result = core
            .compose_template(
                other,
                ComposeKind::Forward,
                Some(format!("{account}/Kunden/Nord/7")),
            )
            .await;
        assert!(
            matches!(result, Err(CoreError::NotFound { .. })),
            "{result:?}"
        );
        assert!(server.fetched.lock().unwrap().is_empty());
    }

    /// Eine Nachricht im Eingang, mit Körper; `gesendet_am` wie beim
    /// Abgleich (ohne `Date:` das Eingangsdatum des Servers).
    async fn one_message(
        raw: &str,
        sent_at: i64,
    ) -> (Arc<Core>, String, String, tempfile::TempDir) {
        let (core, dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("anlegen");
        let folders = format!("{account}/INBOX");
        let id = format!("{folders}/1");
        let mut store = core.store().expect("Speicher");
        store
            .save_folder(&folders, &account, "INBOX", '/')
            .expect("Ordner");
        store
            .write_messages(&[mail_store::MessageRow {
                id: id.clone(),
                account_id: account.clone(),
                folder_id: folders.clone(),
                server_id: "1".into(),
                message_id: None,
                thread_key: "t1".into(),
                subject: "Angebot".into(),
                subject_normalized: "angebot".into(),
                from_name: None,
                from_address: "kunde@beispiel.de".into(),
                sent_at,
                size: 1,
                flags: String::new(),
                seen: true,
                flagged: false,
                has_attachment: false,
                recipients: None,
            }])
            .expect("schreiben");
        store
            .write_body(&id, None, None, raw.as_bytes())
            .expect("Körper");
        drop(store);
        (core, account, id, dir)
    }

    /// #11537: Fehlt `Date:`, nimmt das Zitat das Eingangsdatum wie die
    /// Leseansicht — nicht den 01.01.1970. Mit `Date:` gilt weiter `Date:`.
    #[tokio::test]
    async fn quote_without_date_takes_the_received_date() {
        const INBOX: i64 = 1_765_706_400_000;
        let without = "From: kunde@beispiel.de\r\nTo: ich@beispiel.de\r\nSubject: Angebot\r\n\
                    Content-Type: text/plain; charset=utf-8\r\n\r\nHallo\r\n";
        let (core, account, id, _dir) = one_message(without, INBOX).await;
        let template = core
            .compose_template(account, ComposeKind::Reply, Some(id))
            .await
            .expect("Vorlage");
        assert_eq!(template.quote.expect("Zitat").sent_at, INBOX);

        let with = format!("Date: Tue, 14 Nov 2023 22:13:20 +0000\r\n{without}");
        let (core, account, id, _dir) = one_message(&with, INBOX).await;
        let template = core
            .compose_template(account, ComposeKind::Reply, Some(id))
            .await
            .expect("Vorlage");
        assert_eq!(template.quote.expect("Zitat").sent_at, 1_700_000_000_000);
    }

    /// #11537: Das Zitat einer Mail mit `javascript:`, `on*` und `<script>`
    /// in einer Tabelle (bewahrter Block) trägt davon nichts — weder in der
    /// Vorlage noch in der Mail, die daraus gebaut wird. Gewöhnliche
    /// Verweise bleiben.
    #[tokio::test]
    async fn quote_carries_nothing_executable() {
        let raw = "From: kunde@beispiel.de\r\nTo: ich@beispiel.de\r\nSubject: Angebot\r\n\
                   Content-Type: text/html; charset=utf-8\r\n\r\n\
                   <table><tr><td><a href=\"https://beispiel.de/web\">Web</a> \
                   <a href=\"javascript:alert(1)\" onclick=\"boese()\">J</a> \
                   <a href=\"mailto:k@beispiel.de\">Mail</a>\
                   <img src=\"cid:x\" onerror=\"boese()\"><script>boese()</script></td></tr></table>\r\n";
        let (core, account, id, _dir) = one_message(raw, 1).await;
        for kind in [
            ComposeKind::Reply,
            ComposeKind::ReplyAll,
            ComposeKind::Forward,
        ] {
            let quote = core
                .compose_template(account.clone(), kind, Some(id.clone()))
                .await
                .expect("Vorlage")
                .quote
                .expect("Zitat");
            let Some(crate::compose_document::BlockKind::Preserved { html }) =
                quote.document.blocks.first().map(|block| &block.kind)
            else {
                panic!("Tabelle nicht bewahrt: {:?}", quote.document);
            };
            let built = crate::compose_document::as_html(&quote.document);
            for html in [html.as_str(), built.as_str()] {
                let lower = html.to_ascii_lowercase();
                for evil in ["javascript:", "onclick", "onerror", "<script"] {
                    assert!(!lower.contains(evil), "{kind:?}: {evil} in {html}");
                }
                for stays in [
                    r#"href="https://beispiel.de/web""#,
                    r#"href="mailto:k@beispiel.de""#,
                ] {
                    assert!(html.contains(stays), "{kind:?}: {stays} fehlt in {html}");
                }
            }
        }
    }

    /// Der Nachbau auf einem Gerät mit Bestand von vor dem Index: in
    /// Stapeln, und ein abgebrochener Lauf (App beendet) setzt beim Rest an,
    /// statt von vorn zu beginnen oder etwas doppelt zu machen.
    #[tokio::test]
    async fn search_is_filled_in_in_batches_and_resumably() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("anlegen");
        let folders = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("Speicher");
            store
                .save_folder(&folders, &account, "INBOX", '/')
                .expect("Ordner");
            let rows: Vec<_> = (0..3)
                .map(|position| mail_store::MessageRow {
                    id: format!("{folders}/{position}"),
                    account_id: account.clone(),
                    folder_id: folders.clone(),
                    server_id: position.to_string(),
                    message_id: None,
                    thread_key: format!("t{position}"),
                    subject: format!("Mail {position}"),
                    subject_normalized: format!("mail {position}"),
                    from_name: None,
                    from_address: "a@beispiel.de".into(),
                    sent_at: position,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    // Schon bekannt: Hier geht es um den Suchindex.
                    recipients: Some("[[],[]]".into()),
                })
                .collect();
            store.write_messages(&rows).expect("schreiben");
            for position in 0..3 {
                let raw = format!(
                    "From: a@beispiel.de\r\nTo: Bauleitung <bau@firma.de>\r\n\
                     Subject: Mail {position}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDie Ziegel kommen am Montag.\r\n"
                );
                store
                    .write_body(
                        &format!("{folders}/{position}"),
                        Some("Die Ziegel kommen am Montag."),
                        None,
                        raw.as_bytes(),
                    )
                    .expect("Körper");
            }
            // So steht es auf einem Gerät, das Fassung 5 gerade bekommt.
            store
                .connection()
                .execute("DELETE FROM suchtext", [])
                .expect("leeren");
        }
        let hits = |word: &str| {
            let core = core.clone();
            let account = account.clone();
            let word = word.to_owned();
            async move {
                core.search(account, word, 10)
                    .await
                    .expect("suchen")
                    .hits
                    .len()
            }
        };
        assert_eq!(hits("mail").await, 0);

        // Zwei Stapel à 2: erst Kopfzeilen …
        assert_eq!(core.fill_in_search(2).await.expect("nachtragen"), 2);
        // … hier „beendet" die App. Der nächste Start macht weiter:
        assert_eq!(core.fill_in_search(2).await.expect("nachtragen"), 1);
        assert_eq!(hits("mail").await, 3, "alle Kopfzeilen da");
        assert_eq!(hits("ziegel").await, 0, "Texte noch nicht");

        assert_eq!(core.fill_in_search(2).await.expect("nachtragen"), 2);
        assert_eq!(hits("ziegel").await, 2);
        assert_eq!(core.fill_in_search(2).await.expect("nachtragen"), 1);
        assert_eq!(
            core.fill_in_search(2).await.expect("nachtragen"),
            0,
            "fertig"
        );
        assert_eq!(hits("ziegel").await, 3);
        assert_eq!(hits("bauleitung").await, 3, "Empfänger aus der Rohfassung");

        let result = core
            .search(account.clone(), "ziegel".into(), 10)
            .await
            .expect("suchen");
        assert!(result.local_only);
        assert_eq!(result.query, "ziegel");
        assert!(
            result.hits[0]
                .snippet
                .iter()
                .any(|piece| piece.highlighted && piece.text == "Ziegel")
        );
    }

    /// Ein Server, dessen Suche in drei Ordnern dreierlei ergibt: INBOX hat
    /// inzwischen eine andere UIDVALIDITY, „Archiv" liefert einen Fund,
    /// „Kaputt" lehnt ab.
    struct SearchServer;

    #[async_trait::async_trait]
    impl AccountBackend for SearchServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(["INBOX", "Archiv", "Kaputt"]
                .into_iter()
                .map(|path| mail_proto::Folder {
                    path: path.into(),
                    name: path.into(),
                    delimiter: '/',
                    parent: None,
                    total: 0,
                    unread: 0,
                    role: None,
                    uidvalidity: None,
                    highestmodseq: None,
                })
                .collect())
        }
        async fn search(
            &self,
            paths: &[String],
            query: &str,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::ServerSearch> {
            assert_eq!(paths, ["INBOX", "Archiv", "Kaputt"]);
            assert_eq!(query, "Kellerfund");
            let hit = |path: &str, id: &str, uidvalidity| mail_proto::ServerHit {
                path: path.into(),
                headers: mail_proto::Headers {
                    id: id.into(),
                    message_id: Some(format!("{id}@beispiel.de")),
                    in_reply_to: None,
                    references: Vec::new(),
                    subject: "Alte Unterlagen".into(),
                    from_name: None,
                    from: "archiv@beispiel.de".into(),
                    to: Vec::new(),
                    cc: Vec::new(),
                    sent_at: 1_551_686_400_000,
                    size: 1,
                    flags: vec![mail_proto::Flag::Seen],
                },
                uidvalidity: Some(uidvalidity),
            };
            Ok(mail_proto::ServerSearch {
                hits: vec![hit("INBOX", "3", 5), hit("Archiv", "8", 9)],
                rejected: vec!["Kaputt".into()],
            })
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, path: &str, id: &str) -> mail_proto::Result<Vec<u8>> {
            assert_eq!((path, id), ("Archiv", "8"), "nur der neue Fund");
            Ok(b"From: archiv@beispiel.de\r\nSubject: Alte Unterlagen\r\n\
                 Message-ID: <8@beispiel.de>\r\n\r\nIm Keller lag ein Kellerfund.\r\n"
                .to_vec())
        }
        async fn set_flags(
            &self,
            _: &str,
            _: &str,
            _: &[mail_proto::Flag],
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn move_message(&self, _: &str, _: &str, _: &str) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn append(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[mail_proto::Flag],
        ) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn send(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Result<()> {
            Ok(())
        }
        async fn find_by_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Result<mail_proto::Lookup> {
            Ok(mail_proto::Lookup::Absent)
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
    }

    #[tokio::test]
    async fn server_hits_land_in_the_local_search_except_for_a_foreign_epoch() {
        let (core, _dir) = core(Arc::new(PocketKeyring::default()));
        let account = core.create_account(draft()).await.expect("anlegen");
        let inbox = format!("{account}/INBOX");
        let archive = format!("{account}/Archiv");
        {
            // Die INBOX kennt dieses Gerät mit einer anderen UIDVALIDITY:
            // UID 3 dort ist eine andere Nachricht als die beim Server.
            let store = core.store().expect("Speicher");
            store
                .save_folder(&inbox, &account, "INBOX", '/')
                .expect("Ordner");
            store.save_uidvalidity(&inbox, 4).expect("merken");
        }

        let result = core
            .search_at(&SearchServer, account.clone(), "Kellerfund".into(), 50)
            .await
            .expect("suchen");

        assert!(!result.local_only);
        assert_eq!(result.hits.len(), 1);
        assert_eq!(result.hits[0].folder_id, archive);
        assert!(
            result.hits[0]
                .snippet
                .iter()
                .any(|piece| piece.highlighted && piece.text == "Kellerfund"),
            "Körper geholt: {:?}",
            result.hits[0].snippet
        );
        let mut not_searched = result.not_searched_folders.clone();
        not_searched.sort();
        assert_eq!(not_searched, [inbox.clone(), format!("{account}/Kaputt")]);

        let store = core.store().expect("Speicher");
        // Nichts in die INBOX geschrieben, ihre UIDVALIDITY nicht angetastet;
        // die des Archivs gemerkt, damit der nächste Abgleich sie prüft.
        assert!(store.server_ids(&inbox).expect("INBOX").is_empty());
        assert_eq!(store.uidvalidity(&inbox).expect("INBOX"), Some(4));
        assert_eq!(store.uidvalidity(&archive).expect("Archiv"), Some(9));
        assert_eq!(store.server_ids(&archive).expect("Archiv"), ["8"]);
    }
}

#[cfg(test)]
mod sent_tests {
    use super::{find_sent, folder_with_role};

    fn folders(path: &str, role: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.to_owned(),
            name: path.rsplit(['/', '.']).next().unwrap_or(path).to_owned(),
            delimiter: '.',
            parent: None,
            total: 0,
            unread: 0,
            role: role.map(str::to_owned),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn jmap_takes_the_port_only_if_it_differs_from_the_usual() {
        assert_eq!(
            crate::core::jmap_base("mail.beispiel.de", 443),
            "https://mail.beispiel.de"
        );
        assert_eq!(
            crate::core::jmap_base("mail.beispiel.de", 8443),
            "https://mail.beispiel.de:8443"
        );
    }

    #[test]
    fn the_role_beats_the_name() {
        let list = [
            folders("Gesendet", None),
            folders("Archiv/Postausgang", Some("sent")),
        ];
        assert_eq!(find_sent(&list).as_deref(), Some("Archiv/Postausgang"));
    }

    #[test]
    fn without_a_role_the_name_helps() {
        for name in [
            "Sent",
            "Gesendet",
            "Sent Items",
            "Gesendete Elemente",
            "INBOX.Gesendet",
        ] {
            let list = [folders("INBOX", None), folders(name, None)];
            assert_eq!(
                find_sent(&list).as_deref(),
                Some(name),
                "nicht gefunden: {name}"
            );
        }
    }

    #[test]
    fn a_similar_name_does_not_count() {
        // Sonst landet die Kopie im Ablageordner eines Kunden.
        let list = [
            folders("INBOX", None),
            folders("Rechnungen gesendet 2024", None),
        ];
        assert_eq!(find_sent(&list), None);
    }

    #[test]
    fn without_a_hit_no_guess() {
        let list = [folders("INBOX", None), folders("Entwürfe", None)];
        assert_eq!(find_sent(&list), None);
    }

    #[test]
    fn trash_and_archive_by_role_and_name() {
        let by_role = [folders("INBOX", None), folders("Irgendwas", Some("trash"))];
        assert_eq!(
            folder_with_role(&by_role, "trash").as_deref(),
            Some("Irgendwas")
        );

        for (name, role) in [
            ("Papierkorb", "trash"),
            ("Deleted Items", "trash"),
            ("Gelöschte Elemente", "trash"),
            ("Archiv", "archive"),
            ("Archives", "archive"),
            ("Entwürfe", "drafts"),
            ("Spam", "junk"),
        ] {
            let list = [folders("INBOX", None), folders(name, None)];
            assert_eq!(
                folder_with_role(&list, role).as_deref(),
                Some(name),
                "{name} nicht als {role} erkannt"
            );
        }
    }

    #[test]
    fn archive_at_gmail_is_all_mail() {
        let gmail = [
            folders("INBOX", None),
            folders("[Gmail]/Alle Nachrichten", Some("all")),
            folders("[Gmail]/Papierkorb", Some("trash")),
        ];
        assert_eq!(
            folder_with_role(&gmail, "archive").as_deref(),
            Some("[Gmail]/Alle Nachrichten")
        );
        // Ein echtes Archiv geht vor, und für andere Rollen gilt das nicht.
        let with_archive = [folders("Alles", Some("all")), folders("Archiv", None)];
        assert_eq!(
            folder_with_role(&with_archive, "archive").as_deref(),
            Some("Archiv")
        );
        assert_eq!(folder_with_role(&gmail, "sent"), None);
    }

    #[test]
    fn connection_settings_from_before_browser_login_stay_readable() {
        let old = r#"{"host":"h","port":993,"benutzer":"b","verschluesselung":"Tls",
            "jmap_sitzung":null,"anmeldeart":"Passwort","smtp_host":null,"smtp_port":null}"#;
        let data: crate::ConnectionSettings = serde_json::from_str(old).expect("lesbar");
        assert_eq!(data.provider, None);
    }

    #[test]
    fn a_similarly_named_folder_is_not_trash() {
        // „Papierkorb 2024" ist ein Ablageordner. Wer ihn für den
        // Papierkorb hält, wirft Post an eine Stelle, an der sie niemand
        // sucht — und löscht sie beim Leeren mit.
        let list = [folders("INBOX", None), folders("Papierkorb 2024", None)];
        assert_eq!(folder_with_role(&list, "trash"), None);
    }
}

#[cfg(test)]
mod parent_tests {
    use super::listed_parent;

    fn folder(path: &str, delimiter: char, parent: Option<&str>) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.to_owned(),
            name: path.rsplit(delimiter).next().unwrap_or(path).to_owned(),
            delimiter,
            parent: parent.map(str::to_owned),
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn the_listed_parent_is_named() {
        let list = [
            folder("Archiv", '/', None),
            folder("Archiv/2025", '/', Some("Archiv")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("Archiv"));
        assert_eq!(listed_parent(&list[0], &list), None);
    }

    /// Dovecot and Courier (and GreenMail) separate with a dot.
    #[test]
    fn a_dot_delimiter_works_the_same() {
        let list = [
            folder("INBOX", '.', None),
            folder("INBOX.Rechnungen", '.', Some("INBOX")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("INBOX"));
    }

    /// IMAP lists no `\Noselect` folder: then the next ancestor up counts,
    /// and with none listed the folder is on the top level.
    #[test]
    fn a_missing_parent_falls_back_to_the_nearest_listed_ancestor() {
        let list = [
            folder("Kunden", '/', None),
            folder("Kunden/Alt/Meier", '/', Some("Kunden/Alt")),
            folder("[Gmail]/Sent Mail", '/', Some("[Gmail]")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("Kunden"));
        assert_eq!(listed_parent(&list[2], &list), None);
    }

    /// JMAP: `parentId` is a Mailbox id. Listed, it counts; not listed, it
    /// holds no delimiter to climb, and the folder is on the top level.
    #[test]
    fn jmap_parent_ids_are_taken_as_they_are() {
        let list = [
            folder("m7", '/', None),
            folder("m9", '/', Some("m7")),
            folder("m3", '/', Some("unbekannt")),
        ];
        assert_eq!(listed_parent(&list[1], &list).as_deref(), Some("m7"));
        assert_eq!(listed_parent(&list[2], &list), None);
    }
}
