//! Multi-select in the conversation list (#11780).
//!
//! - **Look:** A selected row keeps its blue background, and its sender
//!   circle turns into a checkmark, as on Android. A click on the circle
//!   selects or deselects the row, like Ctrl-click; a click elsewhere opens
//!   the conversation as before.
//! - **Selection bar:** While something is selected it takes the place of
//!   the list header: close, "N ausgewählt", then every action for all of
//!   them at once: archive, delete, move, spam, read/unread, flag, snooze.
//! - **Toolbar:** The toolbar above an open conversation acts on the whole
//!   selection when the open conversation belongs to it, the same rule as
//!   the context menu (`context_menu::choose_target`).
//! - **Keys:** Delete moves the selection (or the open conversation) to the
//!   trash, Ctrl+A selects the whole list.
//! - **Errors:** Moving goes through the core in one call with one receipt,
//!   so "Rückgängig" brings all of them back. Read and flag go thread by
//!   thread; a failure in one does not stop the others, and the app says
//!   "N von M …" at the end.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{FolderRole, SenderAvatar};

use crate::context_menu::Target;
use crate::{Mailbox, Symbol};

actions!(rustymail, [DeleteThreads, SelectAllThreads]);

/// Ctrl-click (or a click on the sender circle) on `id`. The first one
/// also takes the open conversation: whoever reads one and adds a second
/// means both. `open_in_list` is the open conversation, if it stands in
/// the shown list.
pub(crate) fn toggle(selection: &mut Vec<String>, id: &str, open_in_list: Option<&str>) {
    if selection.is_empty()
        && let Some(open) = open_in_list
        && open != id
    {
        selection.push(open.to_owned());
    }
    if let Some(position) = selection.iter().position(|chosen| chosen == id) {
        selection.remove(position);
    } else {
        selection.push(id.to_owned());
    }
}

/// What a key (Delete) acts on: the selection, if there is one — it is
/// what the list shows marked — otherwise the open conversation.
pub(crate) fn key_target(open: Option<Target>, selection: Option<Target>) -> Option<Target> {
    selection.or(open)
}

/// How an action over several conversations went, one result each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchOutcome {
    pub done: usize,
    pub total: usize,
    /// The first reason something failed; the others are in the log.
    pub first_error: Option<String>,
}

impl BatchOutcome {
    pub(crate) fn from_results(results: impl IntoIterator<Item = Result<(), String>>) -> Self {
        let mut outcome = Self {
            done: 0,
            total: 0,
            first_error: None,
        };
        for result in results {
            outcome.total += 1;
            match result {
                Ok(()) => outcome.done += 1,
                Err(reason) => {
                    tracing::warn!(%reason, "action failed for one thread");
                    outcome.first_error.get_or_insert(reason);
                }
            }
        }
        outcome
    }

    /// The notice for the user, `None` when all went through. A single
    /// conversation just gets its reason; several get "2 von 3 …".
    pub(crate) fn notice(&self, what: &str) -> Option<String> {
        let reason = self.first_error.as_deref()?;
        Some(if self.total == 1 {
            reason.to_owned()
        } else {
            mail_texts::batch_partly_failed(self.done as u64, self.total as u64, what, reason)
        })
    }
}

/// The text after a move when the core found fewer conversations than were
/// asked for (the others were gone already): "3 archiviert" becomes
/// "2 von 3 archiviert". Unchanged when all were moved.
pub(crate) fn partial_text(text: &str, moved: usize, requested: usize) -> String {
    if moved >= requested {
        return text.to_owned();
    }
    match text.strip_prefix(&format!("{requested} ")) {
        Some(rest) => mail_texts::partial_count(moved as u64, requested as u64, rest),
        None => mail_texts::partial_count_after(text, moved as u64, requested as u64),
    }
}

impl Mailbox {
    /// The selection as a target, if anything is selected.
    pub(crate) fn selection_target(&self) -> Option<Target> {
        let thread_ids = self.selection_in_list();
        if thread_ids.is_empty() {
            return None;
        }
        Some(Target {
            folder_id: self.selected_folder.clone()?,
            thread_ids,
        })
    }

    /// What the toolbar above the open conversation acts on: the whole
    /// selection when the open one belongs to it, otherwise the open one.
    pub(crate) fn toolbar_target(&self) -> Option<Target> {
        let open = self.target_open()?;
        let [thread_id] = open.thread_ids.as_slice() else {
            return Some(open);
        };
        if self.selected_folder.as_deref() != Some(open.folder_id.as_str()) {
            return Some(open);
        }
        let thread_ids = crate::context_menu::choose_target(thread_id, self.selection_in_list());
        Some(Target {
            folder_id: open.folder_id,
            thread_ids,
        })
    }

    /// Delete key: the selection, or the open conversation, into the trash.
    pub(crate) fn delete_threads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = key_target(self.target_open(), self.selection_target()) else {
            return;
        };
        if !self.menu_state(&target).trash {
            self.hint = Some(mail_texts::no_trash_here().to_owned());
            cx.notify();
            return;
        }
        self.clear_away(FolderRole::Trash, target, window, cx);
    }

    /// Ctrl+A: every conversation of the list.
    pub(crate) fn select_all_threads(&mut self, cx: &mut Context<Self>) {
        self.filing.selection = self
            .threads
            .iter()
            .map(|row| row.thread_id.clone())
            .collect();
        cx.notify();
    }

    /// The sender circle of a row — or, when the row is selected, a
    /// checkmark in the same place. A click on it selects or deselects.
    pub(crate) fn sender_or_check(
        &self,
        position: usize,
        image: Option<&SenderAvatar>,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let circle = if selected {
            div()
                .size(px(34.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(theme.primary)
                .text_color(theme.primary_foreground)
                .child(Icon::new(Symbol::Check).small())
        } else {
            crate::sender_avatar::sender_circle(image, theme)
        };
        div()
            .id(("auswahlkreis", position))
            .flex_shrink_0()
            .rounded_full()
            .child(circle)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                this.toggle_row(position, cx);
            }))
    }

    /// Like Ctrl-click on row `position`.
    pub(crate) fn toggle_row(&mut self, position: usize, cx: &mut Context<Self>) {
        let Some(id) = self.threads.get(position).map(|row| row.thread_id.clone()) else {
            return;
        };
        let open_in_list = self
            .selected_thread
            .clone()
            .filter(|open| self.threads.iter().any(|row| row.thread_id == *open));
        toggle(&mut self.filing.selection, &id, open_in_list.as_deref());
        self.filing.anchor = Some(id);
        cx.notify();
    }

    /// Above the list while something is selected, in place of its header:
    /// every action for the whole selection, like Android's selection bar.
    pub(crate) fn selection_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let target = self.selection_target()?;
        let count = target.thread_ids.len();
        let state = self.menu_state(&target);
        let mailbox = cx.entity().downgrade();
        let theme = cx.theme();

        let tool = |id: &'static str, symbol: Symbol, hint: &'static str| {
            Button::new(id).ghost().small().icon(symbol).tooltip(hint)
        };
        let unread = state.unread;
        let flag = !state.flagged;

        let archive = {
            let target = target.clone();
            tool(
                "auswahl-archivieren",
                Symbol::Archive,
                mail_texts::archive(),
            )
            .disabled(state.archive.is_none())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.clear_away(FolderRole::Archive, target.clone(), window, cx)
            }))
        };
        let delete = {
            let target = target.clone();
            tool(
                "auswahl-loeschen",
                Symbol::Trash,
                mail_texts::delete_with_key(),
            )
            .disabled(!state.trash)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.clear_away(FolderRole::Trash, target.clone(), window, cx)
            }))
        };
        let move_to = {
            let (target, places) = (target.clone(), state.filing_places.clone());
            let button = tool("auswahl-verschieben", Symbol::Folder, mail_texts::move_to())
                .disabled(places.is_empty());
            if places.is_empty() {
                button.into_any_element()
            } else {
                let mailbox = mailbox.clone();
                button
                    .dropdown_menu(move |menu, _window, _cx| {
                        crate::context_menu::move_entries(menu, &mailbox, &target, &places)
                    })
                    .into_any_element()
            }
        };
        let spam = {
            let (target, spam) = (target.clone(), state.spam.clone());
            tool(
                "auswahl-spam",
                Symbol::OctagonAlert,
                mail_texts::move_to_spam(),
            )
            .disabled(spam.is_none())
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some((after, name)) = spam.clone() {
                    this.file(target.clone(), after, name, window, cx)
                }
            }))
        };
        let read = {
            let target = target.clone();
            tool(
                "auswahl-gelesen",
                if unread {
                    Symbol::MailOpen
                } else {
                    Symbol::Mail
                },
                if unread {
                    mail_texts::mark_read()
                } else {
                    mail_texts::mark_unread()
                },
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_seen(unread, target.clone(), window, cx)
            }))
        };
        let flagged = {
            let target = target.clone();
            Button::new("auswahl-markieren") // i18n: keep — element id
                .ghost()
                .small()
                .when(!flag, |button| {
                    button.icon(Icon::new(Symbol::StarFill).text_color(theme.warning))
                })
                .when(flag, |button| button.icon(Symbol::Star))
                .tooltip(if flag {
                    mail_texts::flag()
                } else {
                    mail_texts::unflag()
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.text_selection(flag, target.clone(), window, cx)
                }))
        };

        Some(
            h_flex()
                .h(px(crate::HEADER_HEIGHT))
                .flex_shrink_0()
                .pl_2()
                .pr_2()
                .gap_0p5()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.list_active)
                .child(
                    Button::new("auswahl-aufheben") // i18n: keep — element id
                        .ghost()
                        .small()
                        .icon(Symbol::X)
                        .tooltip(mail_texts::clear_selection_with_key())
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.filing.selection.clear();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl_1()
                        .truncate()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(mail_texts::selected_count(count as u64)),
                )
                .when(!state.drafts, |bar| bar.child(archive))
                .child(delete)
                .when(!state.drafts, |bar| {
                    bar.child(move_to)
                        .children(self.suggest_folders_button(cx))
                        .child(spam)
                        .child(read)
                        .child(flagged)
                        .child(self.snooze_button("schlummern-auswahl", false, cx))
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // See `main.rs`: `gpui_kit::*` would shadow `#[test]` otherwise.
    use core::prelude::v1::test;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    /// The first toggle takes the open conversation along, the next ones
    /// do not; toggling again removes.
    #[test]
    fn toggle_takes_the_open_one_first_and_removes_again() {
        let mut selection = Vec::new();
        toggle(&mut selection, "b", Some("a"));
        assert_eq!(selection, ids(&["a", "b"]));
        toggle(&mut selection, "c", Some("a"));
        assert_eq!(selection, ids(&["a", "b", "c"]));
        toggle(&mut selection, "b", Some("a"));
        assert_eq!(selection, ids(&["a", "c"]));
    }

    /// Clicking the open conversation's own circle selects only it.
    #[test]
    fn toggle_on_the_open_one_selects_it_once() {
        let mut selection = Vec::new();
        toggle(&mut selection, "a", Some("a"));
        assert_eq!(selection, ids(&["a"]));
        toggle(&mut selection, "a", Some("a"));
        assert!(selection.is_empty());
    }

    /// Delete hits every selected conversation — not just the open one.
    #[test]
    fn delete_key_hits_all_selected() {
        let target = |names: &[&str]| Target {
            folder_id: "k/INBOX".into(),
            thread_ids: ids(names),
        };
        assert_eq!(
            key_target(Some(target(&["x"])), Some(target(&["a", "b", "c"]))),
            Some(target(&["a", "b", "c"]))
        );
        assert_eq!(key_target(Some(target(&["x"])), None), Some(target(&["x"])));
        assert_eq!(key_target(None, None), None);
    }

    /// Delete and Ctrl+A act on the list only while no text field has the
    /// focus: in the search field or the compose editor they stay with the
    /// text (wish of the keeper, 23.12.2026).
    #[test]
    fn delete_and_select_all_stay_out_of_text_fields() {
        let stack = |names: &[&str]| -> Vec<KeyContext> {
            names
                .iter()
                .map(|name| KeyContext::parse(name).expect("context"))
                .collect()
        };
        let bindings = crate::mailbox_keys();
        for action in [&DeleteThreads as &dyn Action, &SelectAllThreads] {
            let binding = bindings
                .iter()
                .find(|binding| binding.action().partial_eq(action))
                .unwrap_or_else(|| panic!("{} is not bound", action.name()));
            let predicate = binding.predicate().expect("bound to a context");
            // As the dispatcher asks: does it match at any depth of the
            // focus path? (`eval` alone looks only at the innermost.)
            let matches = |names: &[&str]| predicate.depth_of(&stack(names)).is_some();
            assert!(matches(&["Mailbox"]), "{}", action.name());
            // Search field, settings fields: gpui-kit's `Input`.
            assert!(!matches(&["Mailbox", "Input"]), "{}", action.name());
            // The compose editor.
            assert!(!matches(&["Mailbox", "ComposeField"]), "{}", action.name());
            // Outside the mailbox (e.g. a dialog of its own) nothing.
            assert!(!matches(&["Input"]), "{}", action.name());
        }
    }

    /// All went through: no notice.
    #[test]
    fn all_done_says_nothing() {
        let outcome = BatchOutcome::from_results([Ok(()), Ok(()), Ok(())]);
        assert_eq!(outcome.done, 3);
        assert_eq!(outcome.total, 3);
        assert_eq!(outcome.notice("als gelesen markiert"), None);
    }

    /// One failure in the middle does not stop the rest, and the notice
    /// counts both.
    #[test]
    fn one_failure_does_not_stop_the_others() {
        let outcome = BatchOutcome::from_results([
            Ok(()),
            Err("Speicher voll".to_owned()),
            Ok(()),
            Err("zweiter Fehler".to_owned()),
        ]);
        assert_eq!(outcome.done, 2);
        assert_eq!(outcome.total, 4);
        assert_eq!(
            outcome.notice("markiert").as_deref(),
            Some("2 von 4 markiert. Speicher voll")
        );
    }

    /// One conversation: just the reason, no "0 von 1".
    #[test]
    fn single_failure_is_just_the_reason() {
        let outcome = BatchOutcome::from_results([Err("nicht erreichbar".to_owned())]);
        assert_eq!(
            outcome.notice("markiert").as_deref(),
            Some("nicht erreichbar")
        );
    }

    /// Fewer moved than asked for: "2 von 3 …".
    #[test]
    fn partial_move_counts_moved_and_requested() {
        assert_eq!(partial_text("3 archiviert", 2, 3), "2 von 3 archiviert");
        assert_eq!(
            partial_text("3 verschoben nach „Projekte“", 1, 3),
            "1 von 3 verschoben nach „Projekte“"
        );
        assert_eq!(partial_text("3 archiviert", 3, 3), "3 archiviert");
    }
}
