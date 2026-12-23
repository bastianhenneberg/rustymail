//! Auf- und Zuklappen der Konten in der Seitenleiste (#11696).
//!
//! Jedes Konto klappt über den Pfeil an seinem Kopf, gleich welches gewählt
//! ist; mehrere können zugleich offen sein. Ein Klick auf den Kopf wählt das
//! Konto und klappt es auf, zu geht es nur über den Pfeil.
//!
//! Der Zustand ist Sache des Geräts und der Oberfläche und steht deshalb wie
//! Hell/Dunkel in einer Datei neben der Datenbank ([`CollapseState::file`]),
//! je Konto eine Zeile `auf <Kennung>` oder `closed <Kennung>`. Beides steht da,
//! nicht nur das Offene: Wählt die App ein Konto von selbst (beim Start das
//! einzige), klappt sie eines auf, das noch nie angefasst wurde, aber keines,
//! das jemand zugeklappt hat.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::*;
use mail_core::{AccountInfo, FolderInfo, FolderRole};

use crate::{Mailbox, Symbol, data_dir};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CollapseState {
    per_account: BTreeMap<String, bool>,
}

impl CollapseState {
    pub(crate) fn file(dir: &str) -> PathBuf {
        Path::new(dir).join("seitenleiste")
    }

    /// Keine Datei heisst: noch nichts geklappt. Zeilen, die keiner versteht,
    /// werden übergangen.
    pub(crate) fn read_from(target: &Path) -> Self {
        let content = std::fs::read_to_string(target).unwrap_or_default();
        let per_account = content
            .lines()
            .filter_map(|line| {
                let (word, account_id) = line.trim().split_once(' ')?;
                let is_open = match word {
                    "auf" => true,
                    "zu" => false,
                    _ => return None,
                };
                Some((account_id.trim().to_owned(), is_open))
            })
            .collect();
        Self { per_account }
    }

    /// Über eine Zwischendatei, wie `ColorMode::save_to`.
    pub(crate) fn save_to(&self, target: &Path) -> std::io::Result<()> {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let content: String = self
            .per_account
            .iter()
            .map(|(account_id, is_open)| {
                format!("{} {account_id}\n", if *is_open { "auf" } else { "zu" })
            })
            .collect();
        let temporary = target.with_extension("neu");
        std::fs::write(&temporary, content)?;
        std::fs::rename(temporary, target)
    }

    /// Nie angefasst ist zu.
    pub(crate) fn is_open(&self, account_id: &str) -> bool {
        self.per_account.get(account_id).copied().unwrap_or(false)
    }

    /// `true`, wenn sich etwas geändert hat und gespeichert werden will.
    fn set(&mut self, account_id: &str, is_open: bool) -> bool {
        self.per_account.insert(account_id.to_owned(), is_open) != Some(is_open)
    }

    /// Die App hat das Konto gewählt, nicht der Mensch.
    fn default_open(&mut self, account_id: &str) -> bool {
        !self.per_account.contains_key(account_id) && self.set(account_id, true)
    }

    /// Entfernte Konten vergessen.
    fn only(&mut self, accounts: &[AccountInfo]) {
        self.per_account
            .retain(|account_id, _| accounts.iter().any(|account| account.id == *account_id));
    }
}

/// Die Ordner eines Kontos, das nicht gewählt ist. Die des gewählten stehen
/// in `Mailbox::folder`.
pub(crate) enum OtherFolders {
    Loading,
    Ready(Vec<FolderInfo>),
    Error,
}

pub(crate) type OtherAccounts = HashMap<String, OtherFolders>;

/// Was am zugeklappten Konto steht: die ungelesenen Mails im Eingang. Nicht
/// die Summe aller Ordner, sonst zählte der Junk mit.
fn inbox_unread(folder: &[FolderInfo]) -> u32 {
    folder
        .iter()
        .filter(|folder| folder.role == FolderRole::Inbox)
        .map(|folder| folder.unread)
        .sum()
}

/// Welcher Ordner aufgeht, wenn die Ordnerliste eines Kontos da ist: der
/// angeklickte, sonst der Eingang.
pub(crate) fn to_open(folder: &[FolderInfo], target: Option<&str>) -> Option<String> {
    folder
        .iter()
        .find(|folder| Some(folder.id.as_str()) == target)
        .or_else(|| {
            folder
                .iter()
                .find(|folder| folder.role == FolderRole::Inbox)
        })
        .map(|folder| folder.id.clone())
}

impl Mailbox {
    /// Die Ordner eines Kontos, soweit bekannt.
    pub(crate) fn folders_of(&self, account_id: &str) -> &[FolderInfo] {
        if self.selected_account.as_deref() == Some(account_id) && !self.folder.is_empty() {
            return &self.folder;
        }
        match self.other_accounts.get(account_id) {
            Some(OtherFolders::Ready(folder)) => folder,
            _ => &[],
        }
    }

    /// Die Zahl am zugeklappten Konto.
    pub(crate) fn account_unread(&self, account_id: &str) -> u32 {
        inbox_unread(self.folders_of(account_id))
    }

    /// Was unter einem offenen Konto steht, solange es keine Ordner zeigt.
    pub(crate) fn folder_placeholder(&self, account_id: &str) -> Option<&'static str> {
        if !self.folders_of(account_id).is_empty() {
            return None;
        }
        if self.selected_account.as_deref() == Some(account_id) {
            return self.loading.then_some("lädt…");
        }
        match self.other_accounts.get(account_id) {
            Some(OtherFolders::Loading) => Some("lädt…"),
            Some(OtherFolders::Error) => Some("Ordner nicht erreichbar"),
            _ => None,
        }
    }

    /// Der Pfeil am Kontokopf. Ein Knopf, damit er auch mit Tab und
    /// Leertaste geht.
    pub(crate) fn collapse_button(
        &self,
        index: usize,
        account: &AccountInfo,
        cx: &mut Context<Self>,
    ) -> Button {
        let is_open = self.sidebar_collapse.is_open(&account.id);
        let id = account.id.clone();
        Button::new(("konto-klappen", index))
            .ghost()
            .xsmall()
            .icon(
                Icon::new(if is_open {
                    Symbol::ChevronDown
                } else {
                    Symbol::ChevronRight
                })
                .xsmall()
                .text_color(cx.theme().muted_foreground),
            )
            .accessibility_label(format!("Ordner von {}", account.label))
            .aria_expanded(is_open)
            .tooltip(if is_open { "Zuklappen" } else { "Aufklappen" })
            .on_click(cx.listener(move |this, _, window, cx| {
                // Sonst nähme der Kopf darunter denselben Klick und wählte.
                cx.stop_propagation();
                let is_open = !this.sidebar_collapse.is_open(&id);
                this.collapse_account(&id, is_open, window, cx)
            }))
    }

    pub(crate) fn collapse_account(
        &mut self,
        account_id: &str,
        is_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_collapse.set(account_id, is_open) {
            self.save_collapse_state();
        }
        if is_open {
            // Kam die Ordnerliste vorhin nicht, ist das der neue Versuch.
            self.load_other_accounts(window, cx);
        }
        cx.notify();
    }

    /// Ein Konto, das die App von selbst wählt, zeigt seine Ordner, ausser
    /// jemand hat es zugeklappt.
    pub(crate) fn show_account(&mut self, account_id: &str) {
        if self.sidebar_collapse.default_open(account_id) {
            self.save_collapse_state();
        }
    }

    fn save_collapse_state(&mut self) {
        if let Err(error) = self
            .sidebar_collapse
            .save_to(&CollapseState::file(&data_dir()))
        {
            tracing::warn!(%error, "Seitenleiste nicht gespeichert");
            self.hint = Some(format!(
                "Seitenleiste gilt bis zum Beenden — speichern ging nicht: {error}"
            ));
        }
    }

    /// Nach jedem Lesen der Kontenliste: Entfernte vergessen, Fehlendes holen.
    pub(crate) fn sync_other_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_collapse.only(&self.accounts);
        let accounts = &self.accounts;
        self.other_accounts
            .retain(|account_id, _| accounts.iter().any(|account| account.id == *account_id));
        self.load_other_accounts(window, cx);
    }

    /// Holt die Ordnerlisten der nicht gewählten Konten, die noch fehlen oder
    /// beim letzten Mal nicht kamen — auch die der zugeklappten, denn an
    /// ihnen steht eine Zahl. Je Konto eine eigene Verbindung, das gewählte
    /// wartet also nicht. Ein Fehler steht beim Konto, nicht über der Liste
    /// des gewählten.
    pub(crate) fn load_other_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let missing: Vec<String> = self
            .accounts
            .iter()
            .map(|account| account.id.clone())
            .filter(|id| self.selected_account.as_ref() != Some(id))
            .filter(|id| {
                matches!(
                    self.other_accounts.get(id),
                    None | Some(OtherFolders::Error)
                )
            })
            .collect();
        for account_id in missing {
            self.other_accounts
                .insert(account_id.clone(), OtherFolders::Loading);
            let core = core.clone();
            let asked = account_id.clone();
            self.in_core(
                window,
                cx,
                async move { core.folders(account_id).await },
                move |this, result, _window, _cx| {
                    let state = match result {
                        Ok(folder) => OtherFolders::Ready(folder),
                        Err(error) => {
                            tracing::warn!(%error, "Ordnerliste eines Kontos fehlgeschlagen");
                            OtherFolders::Error
                        }
                    };
                    // Inzwischen entfernt oder vom Wählen schon versorgt?
                    if let Some(room @ OtherFolders::Loading) = this.other_accounts.get_mut(&asked)
                    {
                        *room = state;
                    }
                },
            );
        }
    }

    /// Das gewählte Konto wechselt: Die Ordner des alten bleiben stehen.
    pub(crate) fn folders_aside(&mut self) {
        let folder = std::mem::take(&mut self.folder);
        if let Some(account_id) = self.selected_account.clone()
            && !folder.is_empty()
        {
            self.other_accounts
                .insert(account_id, OtherFolders::Ready(folder));
        }
    }

    /// Setzt die Ungelesen-Zahlen eines Kontos, gewählt oder nicht.
    pub(crate) fn set_counts(&mut self, account_id: &str, per_folder: &HashMap<String, u32>) {
        let set = |list: &mut Vec<FolderInfo>| {
            for folder in list {
                folder.unread = per_folder.get(&folder.id).copied().unwrap_or(0);
            }
        };
        if self.selected_account.as_deref() == Some(account_id) {
            set(&mut self.folder);
        }
        if let Some(OtherFolders::Ready(folder)) = self.other_accounts.get_mut(account_id) {
            set(folder);
        }
    }

    /// Ein Klick auf einen Ordner der Seitenleiste. Gehört er zu einem
    /// anderen Konto, wird das gewählt und gleich dieser Ordner geöffnet.
    pub(crate) fn folder_clicked(
        &mut self,
        account_id: String,
        folder_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_some() {
            self.close_settings(cx);
        }
        if self.selected_account.as_ref() == Some(&account_id) {
            self.choose_folder(folder_id, window, cx);
        } else {
            self.choose_account_with(account_id, Some(folder_id), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;
    use mail_core::Health;

    fn account(id: &str) -> AccountInfo {
        AccountInfo {
            id: id.into(),
            label: id.into(),
            address: format!("{id}@localhost"),
            sender_name: None,
            health: Health::Good,
            unread: 0,
        }
    }

    fn folder(id: &str, role: FolderRole, unread: u32) -> FolderInfo {
        FolderInfo {
            id: id.into(),
            path: id.into(),
            label: id.into(),
            role,
            total: 9,
            unread,
            server_role: None,
            parent_id: None,
        }
    }

    #[test]
    fn collapse_state_survives_save_and_read() {
        let dir = std::env::temp_dir().join(format!("rustymail-klappen-{}", std::process::id()));
        let file = CollapseState::file(&dir.to_string_lossy());

        // Erster Start: keine Datei, kein Verzeichnis.
        assert_eq!(CollapseState::read_from(&file), CollapseState::default());

        let mut sidebar_collapse = CollapseState::default();
        sidebar_collapse.set("a", true);
        sidebar_collapse.set("b", true);
        sidebar_collapse.set("c", false);
        sidebar_collapse.save_to(&file).expect("speichern");
        let seen = CollapseState::read_from(&file);
        assert_eq!(seen, sidebar_collapse);
        assert!(seen.is_open("a") && seen.is_open("b") && !seen.is_open("c"));

        // Kaputte Zeilen halten die heilen nicht auf.
        std::fs::write(&file, "Unsinn\nvielleicht a\n\nauf b\n").expect("schreiben");
        let seen = CollapseState::read_from(&file);
        assert!(!seen.is_open("a") && seen.is_open("b"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn accounts_collapse_independently() {
        let mut sidebar_collapse = CollapseState::default();
        assert!(!sidebar_collapse.is_open("a"), "nie angefasst ist zu");
        assert!(sidebar_collapse.set("a", true));
        assert!(sidebar_collapse.set("b", true));
        assert!(sidebar_collapse.is_open("a") && sidebar_collapse.is_open("b"));
        assert!(!sidebar_collapse.set("a", true), "nichts geändert");
        assert!(sidebar_collapse.set("a", false));
        assert!(!sidebar_collapse.is_open("a") && sidebar_collapse.is_open("b"));
    }

    #[test]
    fn chosen_by_itself_expands_nothing_someone_collapsed() {
        let mut sidebar_collapse = CollapseState::default();
        assert!(sidebar_collapse.default_open("neu"));
        assert!(sidebar_collapse.is_open("neu"));

        sidebar_collapse.set("neu", false);
        assert!(!sidebar_collapse.default_open("neu"));
        assert!(!sidebar_collapse.is_open("neu"));
    }

    #[test]
    fn removed_accounts_are_forgotten() {
        let mut sidebar_collapse = CollapseState::default();
        sidebar_collapse.set("a", true);
        sidebar_collapse.set("weg", true);
        sidebar_collapse.only(&[account("a")]);
        assert!(sidebar_collapse.is_open("a") && !sidebar_collapse.is_open("weg"));
    }

    #[test]
    fn a_collapsed_account_counts_only_the_inbox() {
        let list = [
            folder("k/INBOX", FolderRole::Inbox, 3),
            folder("k/Junk", FolderRole::Spam, 40),
        ];
        assert_eq!(inbox_unread(&list), 3);
        assert_eq!(inbox_unread(&[]), 0);
    }

    #[test]
    fn the_clicked_folder_comes_before_the_inbox() {
        let list = [
            folder("k/Archiv", FolderRole::Archive, 0),
            folder("k/INBOX", FolderRole::Inbox, 0),
        ];
        let open = |target| to_open(&list, target);
        assert_eq!(open(Some("k/Archiv")).as_deref(), Some("k/Archiv"));
        assert_eq!(open(None).as_deref(), Some("k/INBOX"));
        // Inzwischen beim Server gelöscht: der Eingang statt nichts.
        assert_eq!(open(Some("k/weg")).as_deref(), Some("k/INBOX"));
        assert_eq!(to_open(&[], None), None);
    }
}
