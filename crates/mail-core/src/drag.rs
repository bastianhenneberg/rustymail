//! Gespräche in einen anderen Ordner bringen — per Ziehen, für mehrere auf
//! einmal — und das wieder zurücknehmen.
//!
//! **Warum Rückgängig über die Message-ID geht.** Nach einem IMAP-`MOVE`
//! liegt die Nachricht im Ziel unter einer neuen UID. Der Server nennt sie
//! (COPYUID), aber async-imap gibt sie nicht heraus. Was die Nachricht über
//! den Umzug hinweg erkennbar hält, ist ihre Message-ID: Der Rückweg sucht
//! sie im Ziel und schiebt sie zurück. Bei JMAP bleibt die Kennung zwar
//! dieselbe, der Weg ist trotzdem derselbe — eine Regel für beide.
//!
//! **Warum der Rückweg ein Auftrag ist.** Hin und zurück laufen beide durch
//! die Warteschlange, in der Reihenfolge, in der sie entstanden. Wer offline
//! verschiebt und sofort zurücknimmt, schickt dem Server später beides — und
//! der Rückweg findet die Nachricht, weil der Hinweg vorher lief.

use crate::core::{Core, folder_with_role, parse};
use crate::error::{CoreError, Result};
use crate::info::{FolderInfo, FolderRole};

/// Die Quittung eines Umzugs — alles, was das Zurücknehmen braucht. Die
/// Oberfläche hält sie, solange „Rückgängig" angeboten wird.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MoveReceipt {
    pub from_folder_id: String,
    pub to_folder_id: String,
    /// Wie viele Gespräche es waren.
    pub threads: u32,
    /// Die Message-IDs der verschobenen Nachrichten.
    pub message_ids: Vec<String>,
    /// Nachrichten ohne Message-ID. Sie sind verschoben, lassen sich aber
    /// nicht zurückholen — die Oberfläche sagt das, statt so zu tun.
    pub without_id: u32,
    /// Beim Schlummern das gesetzte Schlüsselwort; sonst leer — auch dann,
    /// wenn der Server keine eigenen Schlüsselwörter behält.
    pub keyword: Option<String>,
    /// Ob es ein Schlummern war. Nicht aus `schluesselwort` ablesbar: Ohne
    /// Schlüsselwort beim Server schläft das Gespräch trotzdem, nur lokal.
    pub snoozed: bool,
}

pub(crate) fn store_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::Store {
        reason: error.to_string(),
    }
}

pub(crate) fn job_text(operation: &mail_sync::PendingOperation) -> Result<String> {
    serde_json::to_string(operation).map_err(|error| CoreError::Store {
        reason: format!("Auftrag nicht schreibbar: {error}"),
    })
}

/// Der Ordner eines Kontos, in den Archivieren, Löschen oder „Spam" ein
/// Gespräch legen — nach derselben Regel, nach der `gespraeche_wegraeumen`
/// ihn sucht: erst die Rolle, die der Server nennt, dann der Name.
///
/// Für eine Oberfläche, die eine Aktion nur anbieten will, wenn das Konto
/// sie kann. `OrdnerAnsicht::rolle` allein reicht dafür nicht: Sie kommt nur
/// aus SPECIAL-USE, und ohne das (GreenMail, viele Dovecot) wäre jedes Konto
/// ohne Archiv, obwohl der Kern seins über den Namen findet.
///
/// `ordner` sind die Ordner EINES Kontos, wie `ordner` sie liefert. Nur
/// Archiv, Papierkorb, Spam, Gesendet und Entwürfe; sonst `None`. Gmails
/// „Alle Nachrichten" (`all`) gilt als Archiv — wie beim Wegräumen.
pub fn folder_info_for_role(folder: &[FolderInfo], role: FolderRole) -> Option<&FolderInfo> {
    let wanted = server_role(&role)?;
    let raw: Vec<mail_proto::Folder> = folder
        .iter()
        .map(|info| mail_proto::Folder {
            path: info.path.clone(),
            name: info.label.clone(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            // Die rohe Rolle des Servers zuerst: Nur sie kennt `all`.
            role: info
                .server_role
                .clone()
                .or_else(|| server_role(&info.role).map(str::to_owned)),
            uidvalidity: None,
            highestmodseq: None,
        })
        .collect();
    let path = folder_with_role(&raw, wanted)?;
    folder.iter().find(|info| info.path == path)
}

/// [`ordner_fuer_rolle`] for the apps: takes and returns owned values,
/// because a borrowed slice does not cross the FFI boundary.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn folder_for_role(folders: Vec<FolderInfo>, role: FolderRole) -> Option<FolderInfo> {
    folder_info_for_role(&folders, role).cloned()
}

/// Die Rolle, wie der Server sie nennt (SPECIAL-USE ohne Rückstrich).
fn server_role(role: &FolderRole) -> Option<&'static str> {
    match role {
        FolderRole::Archive => Some("archive"),
        FolderRole::Trash => Some("trash"),
        FolderRole::Spam => Some("junk"),
        FolderRole::Sent => Some("sent"),
        FolderRole::Drafts => Some("drafts"),
        FolderRole::Inbox | FolderRole::Snoozed | FolderRole::Other => None,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Verschiebt Gespräche aus `ordner_id` nach `nach_ordner_id` (eine
    /// Ordnerkennung desselben Kontos, wie `ordner` sie liefert).
    ///
    /// Lokal sind sie sofort weg, der Server bekommt es über die
    /// Warteschlange. Die Antwort ist die Quittung für
    /// `verschieben_rueckgaengig`.
    pub async fn move_threads(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        to_folder_id: String,
    ) -> Result<MoveReceipt> {
        let (account_id, _) = parse(&folder_id)?;
        let (target_account, _) = parse(&to_folder_id)?;
        if account_id != target_account {
            return Err(CoreError::InvalidInput {
                reason: "Zwischen zwei Konten lässt sich nichts verschieben.".to_owned(),
            });
        }
        if folder_id == to_folder_id {
            return Err(CoreError::InvalidInput {
                reason: "Das liegt schon in diesem Ordner.".to_owned(),
            });
        }

        let mut receipt = MoveReceipt {
            from_folder_id: folder_id.clone(),
            to_folder_id: to_folder_id.clone(),
            threads: 0,
            message_ids: Vec::new(),
            without_id: 0,
            keyword: None,
            snoozed: false,
        };

        {
            let store = self.store()?;
            for thread_id in &thread_ids {
                let messages = store
                    .messages_in_thread(&folder_id, thread_id)
                    .map_err(store_error)?;
                if messages.is_empty() {
                    continue;
                }
                receipt.threads += 1;
                for message in messages {
                    let action = mail_sync::PendingOperation::Move {
                        local_id: message.id.clone(),
                        to_folder_id: to_folder_id.clone(),
                    };
                    store
                        .create_job(&account_id, "verschieben", &job_text(&action)?)
                        .map_err(store_error)?;
                    store.forget_message(&message.id).map_err(store_error)?;
                    match message.message_id {
                        Some(message_id) if !message_id.is_empty() => {
                            receipt.message_ids.push(message_id)
                        }
                        _ => receipt.without_id += 1,
                    }
                }
            }
        }

        if receipt.threads == 0 {
            return Err(CoreError::NotFound {
                what: "Gespräche zum Verschieben".to_owned(),
            });
        }
        // Zurück in den Eingang gezogen ist keine neue Post.
        if self.new_mail_ledger.is_inbox(&to_folder_id) {
            self.new_mail_ledger.self_filed(&receipt.message_ids);
        }

        // Gleich versuchen. Scheitert es, ist das kein Fehler für den
        // Aufrufer: Lokal stimmt alles, der nächste Abgleich nimmt es mit.
        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }

        Ok(receipt)
    }

    /// Legt Gespräche ins Archiv oder in den Papierkorb — wie
    /// `archivieren` und `loeschen`, aber für mehrere auf einmal und mit
    /// Quittung für `verschieben_rueckgaengig`.
    ///
    /// Das Ziel sucht der Kern wie dort: erst über die Rolle, die der Server
    /// nennt, dann über den Namen. Eine Oberfläche, die nur `ordner` kennt,
    /// fände ohne SPECIAL-USE kein Archiv — und böte kein Rückgängig an.
    pub async fn put_threads_away(
        &self,
        folder_id: String,
        thread_ids: Vec<String>,
        target: FolderRole,
    ) -> Result<MoveReceipt> {
        let role = match target {
            FolderRole::Archive => "archive",
            FolderRole::Trash => "trash",
            _ => {
                return Err(CoreError::InvalidInput {
                    reason: "Wegräumen geht nur ins Archiv oder in den Papierkorb.".to_owned(),
                });
            }
        };
        let (account_id, _) = parse(&folder_id)?;
        let folder = self.backend(&account_id)?.folders().await?;
        let target = folder_with_role(&folder, role).ok_or_else(|| CoreError::NotFound {
            what: format!("Ordner mit der Rolle „{role}“"),
        })?;
        self.move_threads(folder_id, thread_ids, format!("{account_id}/{target}"))
            .await
    }

    /// Nimmt einen Umzug zurück: Die Nachrichten kommen in ihren alten
    /// Ordner, gefunden über ihre Message-ID. War es ein Schlummern, ist das
    /// Schlummern damit aufgehoben.
    ///
    /// Ohne Netz liegt der Rückweg in der Warteschlange; die Nachrichten
    /// erscheinen wieder, sobald der Server erreichbar ist.
    pub async fn undo_move(&self, receipt: MoveReceipt) -> Result<()> {
        let (account_id, _) = parse(&receipt.from_folder_id)?;
        // Was zurück in den Eingang kommt, ist keine neue Post.
        if self.new_mail_ledger.is_inbox(&receipt.from_folder_id) {
            self.new_mail_ledger.self_filed(&receipt.message_ids);
        }

        {
            let store = self.store()?;
            for message_id in &receipt.message_ids {
                if receipt.snoozed {
                    store
                        .forget_snooze(&account_id, message_id)
                        .map_err(store_error)?;
                }
                let action = mail_sync::PendingOperation::MoveBack {
                    message_id: message_id.clone(),
                    from_folder_id: receipt.to_folder_id.clone(),
                    to_folder_id: receipt.from_folder_id.clone(),
                    unread: false,
                    remove_keyword: receipt.keyword.clone(),
                };
                store
                    .create_job(&account_id, "zurueckholen", &job_text(&action)?)
                    .map_err(store_error)?;
                // Was davon schon im Ziel abgeglichen war, ist dort nicht
                // mehr — sonst stünde es kurz an beiden Stellen.
                store
                    .forget_messages_with_message_id(&receipt.to_folder_id, message_id)
                    .map_err(store_error)?;
            }
        }

        if let Err(error) = self.process_queue(account_id).await {
            tracing::debug!(%error, "Warteschlange noch nicht leer");
        }
        // Die Zurückgeholten tragen im alten Ordner neue Kennungen; der
        // Abgleich bringt sie in den Bestand.
        if let Err(error) = self.sync(receipt.from_folder_id.clone()).await {
            tracing::debug!(%error, "Abgleich nach Rückgängig");
        }
        Ok(())
    }
}

/// Führt einen `Zurueckholen`-Auftrag aus. Findet sich nichts, ist das ein
/// Erfolg: schon zurück, oder ein anderes Gerät war schneller.
pub(crate) async fn move_back(
    backend: &dyn mail_proto::AccountBackend,
    message_id: &str,
    from_folder_id: &str,
    to_folder_id: &str,
    unread: bool,
    keyword_removed: Option<&str>,
) -> Result<()> {
    let (_, from) = parse(from_folder_id)?;
    let (_, to) = parse(to_folder_id)?;

    for location in backend
        .find_by_message_id(&from, message_id)
        .await?
        .locations()
    {
        let mut gone = Vec::new();
        if unread {
            gone.push(mail_proto::Flag::Seen);
        }
        if let Some(word) = keyword_removed {
            gone.push(mail_proto::Flag::Keyword(word.to_owned()));
        }
        // Erst die Flaggen, dann der Umzug: Danach liegt sie unter einer
        // Kennung, die wir nicht kennen.
        if !gone.is_empty()
            && let Err(error) = backend.set_flags(&from, &location.id, &[], &gone).await
        {
            // Ein Server ohne eigene Schlüsselwörter lehnt das ab. Dann
            // kommt die Nachricht trotzdem zurück — wichtiger als die Flagge.
            tracing::warn!(%error, "Flaggen beim Zurückholen");
        }
        backend.move_message(&from, &location.id, &to).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::account::{AuthMethod, ConnectionSettings, MailProtocol, NewAccount, TlsMode};
    use crate::{CoreConfig, Event, EventListener, Keyring};

    #[derive(Default)]
    struct PocketKeyring(Mutex<HashMap<String, String>>);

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

    /// Ein Server ohne SPECIAL-USE, wie GreenMail: Archiv und Papierkorb
    /// erkennt man nur am Namen. Merkt sich, was er verschieben sollte.
    #[derive(Default)]
    struct NameOnlyServer {
        moved: Mutex<Vec<(String, String, String)>>,
    }

    fn folder(path: &str) -> mail_proto::Folder {
        mail_proto::Folder {
            path: path.into(),
            name: path.into(),
            delimiter: '/',
            parent: None,
            total: 0,
            unread: 0,
            role: None,
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[async_trait::async_trait]
    impl mail_proto::AccountBackend for NameOnlyServer {
        async fn folders(&self) -> mail_proto::Result<Vec<mail_proto::Folder>> {
            Ok(vec![folder("INBOX"), folder("Archive"), folder("Trash")])
        }
        async fn headers(
            &self,
            _path: &str,
            _marker: Option<&str>,
            _count: u32,
        ) -> mail_proto::Result<mail_proto::Page> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
        }
        async fn raw_message(&self, _: &str, _: &str) -> mail_proto::Result<Vec<u8>> {
            Err(mail_proto::ProtocolError::NotImplemented("Test"))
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
        async fn move_message(&self, from: &str, id: &str, to: &str) -> mail_proto::Result<()> {
            self.moved
                .lock()
                .unwrap()
                .push((from.into(), id.into(), to.into()));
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
    async fn file_away_finds_archive_and_trash_by_name_and_returns_a_receipt() {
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
                secret: "x".into(),
            })
            .await
            .expect("anlegen");
        let inbox = format!("{account}/INBOX");
        {
            let mut store = core.store().expect("Speicher");
            store
                .save_folder(&inbox, &account, "INBOX", '/')
                .expect("Ordner");
            let rows: Vec<_> = ["a", "b"]
                .iter()
                .enumerate()
                .map(|(number, thread)| mail_store::MessageRow {
                    id: format!("{inbox}/{}", number + 1),
                    account_id: account.clone(),
                    folder_id: inbox.clone(),
                    server_id: (number + 1).to_string(),
                    message_id: Some(format!("{thread}@beispiel.de")),
                    thread_key: (*thread).into(),
                    subject: (*thread).into(),
                    subject_normalized: (*thread).into(),
                    from_name: None,
                    from_address: "kunde@beispiel.de".into(),
                    sent_at: 1,
                    size: 1,
                    flags: String::new(),
                    seen: false,
                    flagged: false,
                    has_attachment: false,
                    recipients: None,
                })
                .collect();
            store.write_messages(&rows).expect("schreiben");
        }
        let server = Arc::new(NameOnlyServer::default());
        core.saved_backends()
            .expect("Verbindungen")
            .insert(account.clone(), server.clone());

        let receipt = core
            .put_threads_away(inbox.clone(), vec!["a".into()], FolderRole::Archive)
            .await
            .expect("archivieren");
        assert_eq!(receipt.to_folder_id, format!("{account}/Archive"));
        assert_eq!(receipt.message_ids, ["a@beispiel.de"]);
        let receipt = core
            .put_threads_away(inbox.clone(), vec!["b".into()], FolderRole::Trash)
            .await
            .expect("löschen");
        assert_eq!(receipt.to_folder_id, format!("{account}/Trash"));
        assert_eq!(
            *server.moved.lock().unwrap(),
            [
                ("INBOX".to_owned(), "1".to_owned(), "Archive".to_owned()),
                ("INBOX".to_owned(), "2".to_owned(), "Trash".to_owned()),
            ]
        );
        assert!(matches!(
            core.put_threads_away(inbox, vec!["a".into()], FolderRole::Sent)
                .await,
            Err(CoreError::InvalidInput { .. })
        ));
    }

    fn info(path: &str, role: FolderRole) -> FolderInfo {
        FolderInfo {
            id: format!("k/{path}"),
            path: path.into(),
            label: path.rsplit('/').next().unwrap_or(path).into(),
            role,
            total: 0,
            unread: 0,
            server_role: None,
            parent_id: None,
        }
    }

    /// Gmail: kein Archiv-Ordner, nur `[Gmail]/All Mail` mit `\All`. Dorthin
    /// archiviert der Kern (`ordner_mit_rolle`), also findet die Oberfläche
    /// das Archiv dort auch — Menü und Werkzeugleiste laufen nicht
    /// auseinander. Papierkorb und Spam kommen über ihre Rollen.
    #[test]
    fn folder_with_role_takes_all_mail_as_archive_at_gmail() {
        let gmail = |path: &str, role: FolderRole, server: Option<&str>| FolderInfo {
            server_role: server.map(str::to_owned),
            ..info(path, role)
        };
        let folder = [
            gmail("INBOX", FolderRole::Inbox, None),
            gmail("[Gmail]/All Mail", FolderRole::Other, Some("all")),
            gmail("[Gmail]/Trash", FolderRole::Trash, Some("trash")),
            gmail("[Gmail]/Spam", FolderRole::Spam, Some("junk")),
            gmail("[Gmail]/Sent Mail", FolderRole::Sent, Some("sent")),
        ];
        let path = |role| folder_info_for_role(&folder, role).map(|o| o.path.as_str());
        assert_eq!(path(FolderRole::Archive), Some("[Gmail]/All Mail"));
        assert_eq!(path(FolderRole::Trash), Some("[Gmail]/Trash"));
        assert_eq!(path(FolderRole::Spam), Some("[Gmail]/Spam"));

        // Ohne die rohe Rolle wäre „All Mail" ein Ordner wie jeder andere
        // — genau die Lücke, die das Menü grau zeigte.
        let without: Vec<_> = folder
            .iter()
            .cloned()
            .map(|o| FolderInfo {
                server_role: None,
                ..o
            })
            .collect();
        assert!(folder_info_for_role(&without, FolderRole::Archive).is_none());
    }

    /// Ohne SPECIAL-USE (GreenMail) heisst alles „Sonstiger" — Archiv und
    /// Spam findet die Oberfläche trotzdem, wie der Kern beim Wegräumen.
    #[test]
    fn folder_with_role_finds_by_name() {
        let folder = [
            info("INBOX", FolderRole::Inbox),
            info("Archive", FolderRole::Other),
            info("INBOX/Junk", FolderRole::Other),
            info("Rechnungen gesendet 2024", FolderRole::Other),
        ];
        let path = |role| folder_info_for_role(&folder, role).map(|o| o.path.as_str());
        assert_eq!(path(FolderRole::Archive), Some("Archive"));
        assert_eq!(path(FolderRole::Spam), Some("INBOX/Junk"));
        assert_eq!(path(FolderRole::Trash), None);
        assert_eq!(path(FolderRole::Sent), None);
        assert_eq!(path(FolderRole::Inbox), None);
    }

    /// Nennt der Server die Rolle, gilt sie vor dem Namen.
    #[test]
    fn folder_with_role_prefers_the_server_role() {
        let folder = [
            info("Archiv", FolderRole::Other),
            info("Ablage", FolderRole::Archive),
        ];
        assert_eq!(
            folder_info_for_role(&folder, FolderRole::Archive).map(|o| o.path.as_str()),
            Some("Ablage")
        );
    }

    /// The exported form finds the same folder as `ordner_fuer_rolle`.
    #[test]
    fn folder_for_role_returns_an_owned_copy() {
        let folders = vec![
            info("INBOX", FolderRole::Inbox),
            info("INBOX/Junk", FolderRole::Other),
        ];
        let found = folder_for_role(folders, FolderRole::Spam).map(|o| o.path);
        assert_eq!(found.as_deref(), Some("INBOX/Junk"));
    }
}
