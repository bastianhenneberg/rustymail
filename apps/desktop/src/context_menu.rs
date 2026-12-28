//! The context menu on a thread of the list (right click, Shift+F10).
//!
//! **What it applies to.** The clicked thread — not the one that is open
//! right now. If the clicked one belongs to the selection, it applies to the
//! whole selection (as in Thunderbird and Outlook). Dragging follows the
//! same rule (`dragged_for`): what you grab is what you move.
//!
//! **What it offers.** Only what the account can do. Archive, spam and trash
//! are looked up by the same rule as when clearing away in the core
//! (`mail_core::folder_info_for_role`): if the folder is missing, the entry
//! is off. Reply and forward exist only for a single thread.
//!
//! No shortcuts are shown next to the entries: there are none (yet) for
//! these actions.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{ComposeKind, FolderInfo, FolderRole};

use crate::{Mailbox, Symbol};

/// The threads an action acts on — all from one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub folder_id: String,
    pub thread_ids: Vec<String>,
}

impl Target {
    pub(crate) fn single(folder_id: String, thread_id: String) -> Self {
        Self {
            folder_id,
            thread_ids: vec![thread_id],
        }
    }

    /// Whether the thread `thread_id` from `folder_id` belongs to it.
    pub(crate) fn contains(&self, folder_id: &str, thread_id: &str) -> bool {
        self.folder_id == folder_id && self.thread_ids.iter().any(|id| id == thread_id)
    }
}

/// What a right click (or a grab for dragging) acts on: the selection if the
/// clicked one belongs to it, otherwise only the clicked one. Which thread
/// is open right now does not matter.
///
/// `selection` in list order, as `selection_in_list` returns it.
pub(crate) fn choose_target(clicked: &str, selection: Vec<String>) -> Vec<String> {
    if selection.iter().any(|choice| choice == clicked) {
        selection
    } else {
        vec![clicked.to_owned()]
    }
}

/// What the menu needs to know about its target, read when it opens.
/// Also read by the selection bar (`multi_select.rs`).
#[derive(Debug, Default)]
pub(crate) struct State {
    /// One of the threads is unread → "Als gelesen markieren".
    pub(crate) unread: bool,
    /// All are flagged → "Markierung entfernen".
    pub(crate) flagged: bool,
    pub(crate) archive: Option<String>,
    /// Id and display name — the name appears in the confirmation.
    pub(crate) spam: Option<(String, String)>,
    /// There is a trash to go to — or it is a draft, which needs none.
    pub(crate) trash: bool,
    /// The target is rows of "Entwürfe". They are drafts, not threads: all
    /// one can do with them from the list is delete them.
    pub(crate) drafts: bool,
    /// Where "Verschieben nach" can lead.
    pub(crate) filing_places: Vec<FilingPlace>,
}

/// One row of "Verschieben nach".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilingPlace {
    pub(crate) id: String,
    /// The display name — it appears in the confirmation.
    pub(crate) name: String,
    pub(crate) level: usize,
    /// `false`: only there to say what the rows below it belong to.
    pub(crate) selectable: bool,
}

impl FilingPlace {
    /// The row, indented as in the sidebar; the caller says what a click does.
    pub(crate) fn item(&self) -> PopupMenuItem {
        let (name, level) = (SharedString::from(self.name.clone()), self.level);
        PopupMenuItem::element({
            let name = name.clone();
            move |_, _| {
                h_flex()
                    .gap_2()
                    .pl(px(crate::folder_tree::INDENT_STEP * level as f32))
                    .child(Icon::from(Symbol::Folder).small())
                    .child(name.clone())
            }
        })
        .accessibility_label(name)
        .disabled(!self.selectable)
    }
}

/// The folder for the role — unless it is the one the target comes from.
fn elsewhere(folder: &[FolderInfo], role: FolderRole, from: &str) -> Option<String> {
    mail_core::folder_info_for_role(folder, role)
        .map(|found| found.id.clone())
        .filter(|id| id != from)
}

/// The folders of an account a thread from `from` can be moved to: the same
/// account, not `from` itself and not "Schlummern" (that one needs a time).
/// Order and levels are the sidebar's. `from` stays as a heading if a place
/// lies below it, else "2024" would stand there without "Archiv" (#12045).
fn filing_places(folder: &[FolderInfo], from: &str) -> Vec<FilingPlace> {
    let listed = folder
        .iter()
        .filter(|folder| folder.role != FolderRole::Snoozed)
        .filter(|folder| folder.id == from || crate::drag::may_file(from, &folder.id));
    let mut places: Vec<_> = crate::folder_tree::tree(&crate::folder_tree::sorted(listed))
        .into_iter()
        .map(|(folder, level)| FilingPlace {
            id: folder.id.clone(),
            name: crate::folder_display_name(folder),
            level,
            selectable: folder.id != from,
        })
        .collect();
    // Only `from` is not selectable, so whatever follows deeper is a place.
    if let Some(own) = places.iter().position(|place| !place.selectable)
        && places
            .get(own + 1)
            .is_none_or(|next| next.level <= places[own].level)
    {
        places.remove(own);
    }
    places
}

impl Mailbox {
    /// The target of a right click on row `position` of the list.
    pub(crate) fn target_row(&self, position: usize) -> Option<Target> {
        let folder_id = self.selected_folder.clone()?;
        let row = self.threads.get(position)?;
        Some(Target {
            folder_id,
            thread_ids: choose_target(&row.thread_id, self.selection_in_list()),
        })
    }

    /// The open thread — for the toolbar above it.
    pub(crate) fn target_open(&self) -> Option<Target> {
        let (_, folder_id, thread_id) = self.thread_reference()?;
        Some(Target::single(folder_id, thread_id))
    }

    /// Is the open thread part of the target?
    pub(crate) fn open_in_target(&self, target: &Target) -> bool {
        self.thread_reference()
            .is_some_and(|(_, folder, thread)| target.contains(&folder, &thread))
    }

    pub(crate) fn menu_state(&self, target: &Target) -> State {
        let in_list = self.selected_folder.as_deref() == Some(target.folder_id.as_str());
        let rows: Vec<_> = self
            .threads
            .iter()
            .filter(|_| in_list)
            .chain(
                self.search_result
                    .iter()
                    .flat_map(|result| &result.hits)
                    .filter(|hits| hits.folder_id == target.folder_id)
                    .map(|hits| &hits.row),
            )
            .filter(|row| target.thread_ids.contains(&row.thread_id))
            .collect();
        // The folders of the selected account — a target from another one
        // finds nothing here, so the entries stay off.
        let folder: &[FolderInfo] = if target_in_account(&self.folder, &target.folder_id) {
            &self.folder
        } else {
            &[]
        };
        let drafts = self.is_drafts(&target.folder_id);
        if drafts {
            return State {
                trash: true,
                drafts,
                ..State::default()
            };
        }
        State {
            unread: rows.iter().any(|row| row.unread),
            flagged: !rows.is_empty() && rows.iter().all(|row| row.flagged),
            archive: elsewhere(folder, FolderRole::Archive, &target.folder_id),
            spam: elsewhere(folder, FolderRole::Spam, &target.folder_id).and_then(|id| {
                let name = folder
                    .iter()
                    .find(|folder| folder.id == id)
                    .map(crate::folder_display_name)?;
                Some((id, name))
            }),
            trash: elsewhere(folder, FolderRole::Trash, &target.folder_id).is_some(),
            drafts,
            filing_places: filing_places(folder, &target.folder_id),
        }
    }

    /// Reply to or forward a thread that does not have to be open. If it is
    /// open, the same message as in the toolbar applies; otherwise the
    /// newest.
    pub(crate) fn reply_to(
        &mut self,
        kind: ComposeKind,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [thread_id] = target.thread_ids.as_slice() else {
            return;
        };
        if self.open_in_target(&target) {
            let reference = crate::reply_target(&self.messages, &self.expanded)
                .map(|message| message.id.clone());
            self.open_compose(kind, reference, None, window, cx);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let (folder_id, thread_id) = (target.folder_id.clone(), thread_id.clone());
        self.in_core(
            window,
            cx,
            async move { core.thread(folder_id, thread_id).await },
            move |this, result, window, cx| match result {
                Ok(messages) => {
                    let reference = messages.last().map(|message| message.id.clone());
                    this.open_compose(kind, reference, None, window, cx);
                }
                Err(error) => {
                    this.hint = Some(error.to_string());
                    cx.notify();
                }
            },
        );
    }

    /// The menu for `target`. The state (read, flagged, folders) is read when
    /// it opens, not when the row is drawn.
    pub(crate) fn build_context_menu(
        mailbox: WeakEntity<Mailbox>,
        target: Target,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menu, window, cx| {
            let Some(state) = mailbox
                .upgrade()
                .map(|this| this.read(cx).menu_state(&target))
            else {
                return menu;
            };
            build_menu(menu, mailbox.clone(), target.clone(), state, window, cx)
        }
    }
}

/// Whether `folder_id` belongs to the account whose folders are `folder`.
fn target_in_account(folder: &[FolderInfo], folder_id: &str) -> bool {
    folder.first().is_some_and(|first_one| {
        crate::drag::may_file(&first_one.id, folder_id) || first_one.id == folder_id
    })
}

/// An entry that does something on `mailbox`.
fn entry(
    label: impl Into<SharedString>,
    symbol: Symbol,
    mailbox: &WeakEntity<Mailbox>,
    act: impl Fn(&mut Mailbox, &mut Window, &mut Context<Mailbox>) + 'static,
) -> PopupMenuItem {
    let mailbox = mailbox.clone();
    PopupMenuItem::new(label)
        .icon(symbol)
        .on_click(move |_, window, cx| {
            mailbox.update(cx, |this, cx| act(this, window, cx)).ok();
        })
}

/// One entry per folder `target` can be moved to — for the context menu and
/// the selection bar.
pub(crate) fn move_entries(
    mut menu: PopupMenu,
    mailbox: &WeakEntity<Mailbox>,
    target: &Target,
    places: &[FilingPlace],
) -> PopupMenu {
    for place in places {
        let (mailbox, target) = (mailbox.clone(), target.clone());
        let (id, name) = (place.id.clone(), place.name.clone());
        menu = menu.item(place.item().on_click(move |_, window, cx| {
            mailbox
                .update(cx, |this, cx| {
                    this.file(target.clone(), id.clone(), name.clone(), window, cx)
                })
                .ok();
        }));
    }
    menu.scrollable(true).max_h(px(420.0))
}

fn build_menu(
    menu: PopupMenu,
    mailbox: WeakEntity<Mailbox>,
    target: Target,
    state: State,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    if state.drafts {
        return menu.min_w(px(220.0)).item(
            entry(
                mail_texts::delete(),
                Symbol::Trash,
                &mailbox,
                move |this, window, cx| {
                    this.clear_away(FolderRole::Trash, target.clone(), window, cx)
                },
            )
            .danger(),
        );
    }
    let single = target.thread_ids.len() == 1;
    let reply = |label: &'static str, symbol: Symbol, kind: ComposeKind| {
        let target = target.clone();
        entry(label, symbol, &mailbox, move |this, window, cx| {
            this.reply_to(kind, target.clone(), window, cx)
        })
        .disabled(!single)
    };
    let menu = menu
        .min_w(px(220.0))
        .item(reply(
            mail_texts::reply(),
            Symbol::Reply,
            ComposeKind::Reply,
        ))
        .item(reply(
            mail_texts::reply_all(),
            Symbol::ReplyAll,
            ComposeKind::ReplyAll,
        ))
        .item(reply(
            mail_texts::forward(),
            Symbol::Forward,
            ComposeKind::Forward,
        ))
        .separator();

    let seen = state.unread;
    let flagged = !state.flagged;
    let menu = menu
        .item({
            let target = target.clone();
            entry(
                if seen {
                    mail_texts::mark_read()
                } else {
                    mail_texts::mark_unread()
                },
                if seen { Symbol::MailOpen } else { Symbol::Mail },
                &mailbox,
                move |this, window, cx| this.set_seen(seen, target.clone(), window, cx),
            )
        })
        .item({
            let target = target.clone();
            entry(
                if flagged {
                    mail_texts::flag()
                } else {
                    mail_texts::unflag()
                },
                if flagged {
                    Symbol::Star
                } else {
                    Symbol::StarFill
                },
                &mailbox,
                move |this, window, cx| this.text_selection(flagged, target.clone(), window, cx),
            )
        });
    let snooze = {
        let (mailbox, target) = (mailbox.clone(), target.clone());
        move |menu, _window: &mut Window, _cx: &mut Context<PopupMenu>| {
            crate::drag::snooze_entries(menu, mailbox.clone(), Some(target.clone()))
        }
    };
    let menu = menu
        .submenu_with_icon(
            Some(Symbol::AlarmClock.into()),
            mail_texts::snooze(),
            window,
            cx,
            snooze,
        )
        .separator();

    let clear_away = |label: &'static str, symbol: Symbol, role: FolderRole, existing: bool| {
        let target = target.clone();
        entry(label, symbol, &mailbox, move |this, window, cx| {
            this.clear_away(role.clone(), target.clone(), window, cx)
        })
        .disabled(!existing)
    };
    let menu = menu.item(clear_away(
        mail_texts::archive(),
        Symbol::Archive,
        FolderRole::Archive,
        state.archive.is_some(),
    ));

    let menu = if state.filing_places.is_empty() {
        menu.item(
            PopupMenuItem::new(mail_texts::move_to())
                .icon(Symbol::Folder)
                .disabled(true),
        )
    } else {
        let (mailbox, target, places) =
            (mailbox.clone(), target.clone(), state.filing_places.clone());
        menu.submenu_with_icon(
            Some(Symbol::Folder.into()),
            mail_texts::move_to(),
            window,
            cx,
            move |menu, _window, _cx| move_entries(menu, &mailbox, &target, &places),
        )
    };

    let menu = menu.item({
        let target = target.clone();
        let spam = state.spam.clone();
        entry(
            mail_texts::move_to_spam(),
            Symbol::OctagonAlert,
            &mailbox,
            move |this, window, cx| {
                if let Some((after, name)) = spam.clone() {
                    this.file(target.clone(), after, name, window, cx)
                }
            },
        )
        .disabled(state.spam.is_none())
    });

    menu.item(
        clear_away(
            mail_texts::delete(),
            Symbol::Trash,
            FolderRole::Trash,
            state.trash,
        )
        .when(state.trash, PopupMenuItem::danger),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // See `main.rs`: otherwise `gpui_kit::*` shadows `#[test]`.
    use core::prelude::v1::test;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Without a selection the right click acts only on the clicked one.
    #[test]
    fn without_selection_only_the_clicked_one() {
        assert_eq!(choose_target("b", Vec::new()), ids(&["b"]));
    }

    /// If the clicked one belongs to the selection, the whole selection
    /// applies.
    #[test]
    fn clicked_inside_the_selection_takes_the_selection() {
        assert_eq!(
            choose_target("b", ids(&["a", "b", "c"])),
            ids(&["a", "b", "c"])
        );
    }

    /// Clicked outside the selection: only this one — the selection is not
    /// dragged along.
    #[test]
    fn clicked_outside_the_selection_only_the_clicked_one() {
        assert_eq!(choose_target("d", ids(&["a", "b"])), ids(&["d"]));
    }

    /// The opened thread is not the target if another one was clicked.
    #[test]
    fn the_opened_one_is_not_the_target() {
        let target = Target {
            folder_id: "k/INBOX".into(),
            thread_ids: choose_target("angeklickt", Vec::new()),
        };
        assert!(!target.contains("k/INBOX", "offen"));
        assert!(target.contains("k/INBOX", "angeklickt"));
        // The same thread in another folder is a different thread.
        assert!(!target.contains("k/Archive", "angeklickt"));
    }

    fn folder(id: &str, role: FolderRole) -> FolderInfo {
        let path = id.split_once('/').map_or(id, |(_, path)| path);
        FolderInfo {
            id: id.into(),
            path: path.into(),
            label: path.into(),
            role,
            total: 0,
            unread: 0,
            server_role: None,
            parent_id: None,
        }
    }

    /// Gmail has no archive, only "Alle Nachrichten" (`\All`). The toolbar
    /// archives there, so "Archivieren" in the menu is on too — just not in
    /// "Alle Nachrichten" itself.
    #[test]
    fn archive_at_gmail_covers_all_messages() {
        let gmail = [
            folder("g/INBOX", FolderRole::Inbox),
            FolderInfo {
                server_role: Some("all".into()),
                ..folder("g/[Gmail]/All Mail", FolderRole::Other)
            },
        ];
        assert_eq!(
            elsewhere(&gmail, FolderRole::Archive, "g/INBOX").as_deref(),
            Some("g/[Gmail]/All Mail")
        );
        assert_eq!(
            elsewhere(&gmail, FolderRole::Archive, "g/[Gmail]/All Mail"),
            None
        );
    }

    /// No archive folder → "Archivieren" off; in the archive itself as well.
    #[test]
    fn archive_only_when_the_account_has_one() {
        let without = [folder("k/INBOX", FolderRole::Inbox)];
        assert_eq!(elsewhere(&without, FolderRole::Archive, "k/INBOX"), None);
        let with = [
            folder("k/INBOX", FolderRole::Inbox),
            folder("k/Archive", FolderRole::Other),
        ];
        assert_eq!(
            elsewhere(&with, FolderRole::Archive, "k/INBOX").as_deref(),
            Some("k/Archive")
        );
        assert_eq!(elsewhere(&with, FolderRole::Archive, "k/Archive"), None);
    }

    /// "Verschieben nach" offers neither the own folder nor "Schlummern" nor
    /// folders of another account.
    #[test]
    fn filing_places_without_own_and_snooze() {
        let list = [
            folder("k/INBOX", FolderRole::Inbox),
            folder("k/Projekte", FolderRole::Other),
            folder("k/Schlummern", FolderRole::Snoozed),
            folder("j/INBOX", FolderRole::Inbox),
        ];
        let places: Vec<_> = filing_places(&list, "k/INBOX")
            .into_iter()
            .map(|place| place.id)
            .collect();
        assert_eq!(places, ids(&["k/Projekte"]));
    }

    /// "2024" alone does not say of what (#12045): the years stand below the
    /// archive, also when the mail lies in the archive itself.
    #[test]
    fn filing_places_are_the_tree_of_the_sidebar() {
        let year = |name: &str| FolderInfo {
            label: name.into(),
            parent_id: Some("k/Archiv".into()),
            ..folder(&format!("k/Archiv/{name}"), FolderRole::Other)
        };
        let list = [
            year("2024"),
            folder("k/Kunden", FolderRole::Other),
            folder("k/Archiv", FolderRole::Archive),
            year("2023"),
            folder("k/INBOX", FolderRole::Inbox),
        ];
        let rows = |from: &str| -> Vec<(String, usize, bool)> {
            filing_places(&list, from)
                .into_iter()
                .map(|place| (place.id, place.level, place.selectable))
                .collect()
        };
        let row = |id: &str, level, selectable| (id.to_owned(), level, selectable);
        assert_eq!(
            rows("k/INBOX"),
            [
                row("k/Archiv", 0, true),
                row("k/Archiv/2023", 1, true),
                row("k/Archiv/2024", 1, true),
                row("k/Kunden", 0, true),
            ]
        );
        assert_eq!(
            rows("k/Archiv"),
            [
                row("k/INBOX", 0, true),
                row("k/Archiv", 0, false),
                row("k/Archiv/2023", 1, true),
                row("k/Archiv/2024", 1, true),
                row("k/Kunden", 0, true),
            ]
        );
    }
}
