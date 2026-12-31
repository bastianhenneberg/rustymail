//! Expanding and collapsing the accounts in the sidebar (#11696).
//!
//! Every account collapses through the arrow at its header, no matter which
//! one is selected; several can be open at once. A click on the title does
//! the same (#12049), and when it expands, it also shows the inbox of the
//! account. Closing changes nothing else, through either of them.
//!
//! The state belongs to the device and the interface and is therefore kept,
//! like light/dark, in a file next to the database ([`CollapseState::file`]),
//! one line `auf <id>` or `zu <id>` per account. Both are written, not just
//! the open ones: if the app selects an account by itself (at start the only
//! one), it expands one that was never touched, but none that someone
//! collapsed.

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

    /// No file means: nothing collapsed or expanded yet. Lines nobody
    /// understands are skipped.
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

    /// Through a temporary file, like `ColorMode::save_to`.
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
        let temporary = target.with_extension("neu"); // i18n: keep — a stored name
        std::fs::write(&temporary, content)?;
        std::fs::rename(temporary, target)
    }

    /// Never touched means closed.
    pub(crate) fn is_open(&self, account_id: &str) -> bool {
        self.per_account.get(account_id).copied().unwrap_or(false)
    }

    /// `true` if something changed and wants to be saved.
    fn set(&mut self, account_id: &str, is_open: bool) -> bool {
        self.per_account.insert(account_id.to_owned(), is_open) != Some(is_open)
    }

    /// The app selected the account, not the person.
    fn default_open(&mut self, account_id: &str) -> bool {
        !self.per_account.contains_key(account_id) && self.set(account_id, true)
    }

    /// Forget removed accounts.
    fn only(&mut self, accounts: &[AccountInfo]) {
        self.per_account
            .retain(|account_id, _| accounts.iter().any(|account| account.id == *account_id));
    }
}

/// The folders of an account that is not selected. Those of the selected one
/// are in `Mailbox::folder`.
pub(crate) enum OtherFolders {
    Loading,
    Ready(Vec<FolderInfo>),
    Error,
}

pub(crate) type OtherAccounts = HashMap<String, OtherFolders>;

/// What is shown at a collapsed account: the unread mails in the inbox. Not
/// the sum of all folders, otherwise the junk would count too.
fn inbox_unread(folder: &[FolderInfo]) -> u32 {
    folder
        .iter()
        .filter(|folder| folder.role == FolderRole::Inbox)
        .map(|folder| folder.unread)
        .sum()
}

/// Which folder opens once an account's folder list is there: the clicked
/// one, otherwise the inbox.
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

/// The tooltip of the arrow and the title: what the next click does.
pub(crate) fn toggle_hint(is_open: bool) -> &'static str {
    if is_open {
        mail_texts::collapse()
    } else {
        mail_texts::expand()
    }
}

/// What a click on the title of an account does.
#[derive(Debug, PartialEq, Eq)]
enum TitleClick {
    /// Only that: whoever closes stays in the folder they are in.
    Collapse,
    /// Expand and show the inbox of the account that is already selected.
    ShowInbox(String),
    /// Expand and select the account; that opens its inbox. Also for a
    /// selected one whose folder list never came: this is the new attempt.
    SelectAccount,
}

/// `selected_folders`: the folders of the account if it is the selected one.
fn title_click(is_open: bool, selected_folders: Option<&[FolderInfo]>) -> TitleClick {
    if is_open {
        return TitleClick::Collapse;
    }
    selected_folders
        .and_then(|folders| to_open(folders, None))
        .map_or(TitleClick::SelectAccount, TitleClick::ShowInbox)
}

impl Mailbox {
    /// A click on the title of an account in the sidebar.
    pub(crate) fn title_clicked(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected_account.as_ref() == Some(&account_id);
        let click = title_click(
            self.sidebar_collapse.is_open(&account_id),
            selected.then_some(self.folder.as_slice()),
        );
        self.collapse_account(&account_id, click != TitleClick::Collapse, window, cx);
        match click {
            TitleClick::Collapse => {}
            TitleClick::ShowInbox(folder_id) => self.choose_folder(folder_id, window, cx),
            TitleClick::SelectAccount => self.choose_account(account_id, window, cx),
        }
    }

    /// The folders of an account, as far as known.
    pub(crate) fn folders_of(&self, account_id: &str) -> &[FolderInfo] {
        if self.selected_account.as_deref() == Some(account_id) && !self.folder.is_empty() {
            return &self.folder;
        }
        match self.other_accounts.get(account_id) {
            Some(OtherFolders::Ready(folder)) => folder,
            _ => &[],
        }
    }

    /// The number at a collapsed account.
    pub(crate) fn account_unread(&self, account_id: &str) -> u32 {
        inbox_unread(self.folders_of(account_id))
    }

    /// What is shown under an open account while it shows no folders.
    pub(crate) fn folder_placeholder(&self, account_id: &str) -> Option<&'static str> {
        if !self.folders_of(account_id).is_empty() {
            return None;
        }
        if self.selected_account.as_deref() == Some(account_id) {
            return self.loading.then_some(mail_texts::loading_short());
        }
        match self.other_accounts.get(account_id) {
            Some(OtherFolders::Loading) => Some(mail_texts::loading_short()),
            Some(OtherFolders::Error) => Some(mail_texts::folder_unreachable()),
            _ => None,
        }
    }

    /// The arrow at the account header. A button, so that it also works with
    /// Tab and Space.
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
            .accessibility_label(mail_texts::folders_of(&account.label))
            .aria_expanded(is_open)
            .tooltip(toggle_hint(is_open))
            .on_click(cx.listener(move |this, _, window, cx| {
                // Otherwise the header below would take the same click and
                // toggle back.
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
            // If the folder list did not come earlier, this is the new
            // attempt.
            self.load_other_accounts(window, cx);
        }
        cx.notify();
    }

    /// An account the app selects by itself shows its folders, unless
    /// someone collapsed it.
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
            tracing::warn!(%error, "sidebar not saved");
            self.hint = Some(mail_texts::sidebar_not_saved(error));
        }
    }

    /// After every read of the account list: forget removed ones, fetch
    /// missing ones.
    pub(crate) fn sync_other_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_collapse.only(&self.accounts);
        self.account_syncs.only(&self.accounts);
        let accounts = &self.accounts;
        self.other_accounts
            .retain(|account_id, _| accounts.iter().any(|account| account.id == *account_id));
        self.load_other_accounts(window, cx);
    }

    /// Fetches the folder lists of the accounts not selected that are still
    /// missing or did not come last time — also those of the collapsed ones,
    /// because a number is shown at them. One connection of its own per
    /// account, so the selected one does not wait. An error is shown at the
    /// account, not above the list of the selected one.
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
                move |this, result, window, cx| {
                    let state = match result {
                        Ok(folder) => {
                            this.watch_account(&asked, window, cx);
                            OtherFolders::Ready(folder)
                        }
                        Err(error) => {
                            tracing::warn!(%error, "folder list of an account failed");
                            OtherFolders::Error
                        }
                    };
                    // Removed in the meantime, or already supplied by
                    // selecting?
                    if let Some(room @ OtherFolders::Loading) = this.other_accounts.get_mut(&asked)
                    {
                        *room = state;
                    }
                },
            );
        }
    }

    /// The core has met a folder this list does not have, e.g. the first one
    /// of a new year in the archive.
    pub(crate) fn reread_folders(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let asked = account_id.clone();
        self.in_core(
            window,
            cx,
            async move { core.folders(account_id).await },
            move |this, result, _window, cx| {
                match result {
                    Ok(folders) if this.selected_account.as_ref() == Some(&asked) => {
                        // Empty: the account is just being opened and brings
                        // its own list.
                        if !this.folder.is_empty() {
                            this.folder = folders;
                        }
                    }
                    Ok(folders) => {
                        if let Some(room) = this.other_accounts.get_mut(&asked) {
                            *room = OtherFolders::Ready(folders);
                        }
                    }
                    Err(error) => tracing::warn!(%error, "folder list not read again"),
                }
                cx.notify();
            },
        );
    }

    /// The selected account changes: the folders of the old one stay.
    pub(crate) fn folders_aside(&mut self) {
        let folder = std::mem::take(&mut self.folder);
        if let Some(account_id) = self.selected_account.clone()
            && !folder.is_empty()
        {
            self.other_accounts
                .insert(account_id, OtherFolders::Ready(folder));
        }
    }

    /// Sets the unread counts of an account, selected or not.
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

    /// A click on a folder of the sidebar. If it belongs to another account,
    /// that account is selected and this folder opened right away.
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
    // See `main.rs`: otherwise `gpui_kit::*` shadows `#[test]`.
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
            area: Default::default(),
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

        // First start: no file, no directory.
        assert_eq!(CollapseState::read_from(&file), CollapseState::default());

        let mut sidebar_collapse = CollapseState::default();
        sidebar_collapse.set("a", true);
        sidebar_collapse.set("b", true);
        sidebar_collapse.set("c", false);
        sidebar_collapse.save_to(&file).expect("save");
        let seen = CollapseState::read_from(&file);
        assert_eq!(seen, sidebar_collapse);
        assert!(seen.is_open("a") && seen.is_open("b") && !seen.is_open("c"));

        // Broken lines do not hold up the intact ones.
        std::fs::write(&file, "Unsinn\nvielleicht a\n\nauf b\n").expect("write");
        let seen = CollapseState::read_from(&file);
        assert!(!seen.is_open("a") && seen.is_open("b"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn accounts_collapse_independently() {
        let mut sidebar_collapse = CollapseState::default();
        assert!(!sidebar_collapse.is_open("a"), "never touched means closed");
        assert!(sidebar_collapse.set("a", true));
        assert!(sidebar_collapse.set("b", true));
        assert!(sidebar_collapse.is_open("a") && sidebar_collapse.is_open("b"));
        assert!(!sidebar_collapse.set("a", true), "nothing changed");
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
    fn a_click_on_an_open_title_only_collapses() {
        let list = [folder("k/INBOX", FolderRole::Inbox, 0)];
        // Selected or not, folders known or not: no folder is opened.
        for selected_folders in [Some(&list[..]), Some(&[]), None] {
            assert_eq!(title_click(true, selected_folders), TitleClick::Collapse);
        }
    }

    #[test]
    fn a_click_on_a_closed_title_leads_to_the_inbox() {
        let list = [
            folder("k/Archiv", FolderRole::Archive, 0),
            folder("k/INBOX", FolderRole::Inbox, 0),
        ];
        assert_eq!(
            title_click(false, Some(&list)),
            TitleClick::ShowInbox("k/INBOX".into())
        );
        // Another account, or one whose folder list never came: selecting it
        // fetches the list and opens the inbox.
        assert_eq!(title_click(false, None), TitleClick::SelectAccount);
        assert_eq!(title_click(false, Some(&[])), TitleClick::SelectAccount);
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
        // Deleted at the server in the meantime: the inbox instead of nothing.
        assert_eq!(open(Some("k/weg")).as_deref(), Some("k/INBOX"));
        assert_eq!(to_open(&[], None), None);
    }
}
