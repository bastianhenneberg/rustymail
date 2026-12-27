//! "Papierkorb leeren" (#12027): one bar above the list of the trash. The
//! button, the question, the progress and the outcome take turns in it, so the
//! question stands where one has just clicked.
//!
//! What is deleted is what the core counted at the server when the question
//! came up (`mail_core::TrashContents`), never "whatever is there now".

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use mail_core::{EmptiedTrash, Event, FolderRole, TrashContents, folder_info_for_role};

use crate::{Mailbox, Symbol, quiet};

/// Where emptying stands. It belongs to one folder; the bar of another trash
/// shows nothing of it.
#[derive(Default)]
pub(crate) enum EmptyTrash {
    #[default]
    Idle,
    /// The server is being asked how many there are.
    Counting(String),
    Asking(TrashContents),
    /// Folder, done, total.
    Running(String, u32, u32),
    /// Folder, how it ended.
    Said(String, String),
}

impl EmptyTrash {
    fn folder(&self) -> Option<&str> {
        match self {
            Self::Idle => None,
            Self::Asking(contents) => Some(&contents.folder_id),
            Self::Counting(folder) | Self::Running(folder, ..) | Self::Said(folder, _) => {
                Some(folder)
            }
        }
    }

    /// Nothing may be started next to it.
    fn is_busy(&self) -> bool {
        matches!(self, Self::Counting(_) | Self::Running(..))
    }

    /// Another folder is opened: a question nobody sees any more must not be
    /// answered later by accident. What is running goes on.
    pub(crate) fn folder_left(&mut self) {
        if !self.is_busy() {
            *self = Self::Idle;
        }
    }

    /// Esc: closes the question. `false` if there was none.
    pub(crate) fn dismiss(&mut self) -> bool {
        let asking = matches!(self, Self::Asking(_));
        if asking {
            *self = Self::Idle;
        }
        asking
    }

    /// Takes the core's progress; anything else is not for this bar.
    pub(crate) fn report(&mut self, event: &Event) {
        if let (
            Self::Running(running, done, total),
            Event::TrashProgress {
                folder_id,
                done: now,
                total: of,
            },
        ) = (self, event)
            && running == folder_id
        {
            (*done, *total) = (*now, *of);
        }
    }
}

fn outcome(result: Result<EmptiedTrash, String>) -> String {
    match result {
        Ok(result) if result.left == 0 => mail_texts::trash_emptied().to_owned(),
        Ok(result) => mail_texts::trash_not_fully_emptied(
            result.left.into(),
            result.total.into(),
            result.reason.unwrap_or_default(),
        ),
        Err(reason) => mail_texts::trash_not_emptied(reason),
    }
}

impl Mailbox {
    /// The trash of the account shown, if it is the folder shown.
    fn open_trash(&self) -> Option<&str> {
        let selected = self.selected_folder.as_deref()?;
        folder_info_for_role(&self.folder, FolderRole::Trash)
            .filter(|trash| trash.id == selected)
            .map(|trash| trash.id.as_str())
    }

    fn count_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder)) = (self.core.clone(), self.open_trash().map(str::to_owned))
        else {
            return;
        };
        if self.empty_trash.is_busy() {
            return;
        }
        self.empty_trash = EmptyTrash::Counting(folder.clone());
        cx.notify();
        let asked = folder.clone();
        self.in_core(
            window,
            cx,
            async move { core.trash_contents(asked).await },
            move |this, contents, _window, cx| {
                this.empty_trash = match contents {
                    // Another folder is on the screen by now.
                    _ if this.selected_folder.as_deref() != Some(folder.as_str()) => {
                        EmptyTrash::Idle
                    }
                    Ok(contents) if contents.count == 0 => {
                        EmptyTrash::Said(folder, mail_texts::trash_already_empty().to_owned())
                    }
                    Ok(contents) => EmptyTrash::Asking(contents),
                    Err(error) => EmptyTrash::Said(folder, mail_texts::trash_not_emptied(error)),
                };
                cx.notify();
            },
        );
    }

    fn empty_trash_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let contents = match std::mem::take(&mut self.empty_trash) {
            EmptyTrash::Asking(contents) => contents,
            other => {
                self.empty_trash = other;
                return;
            }
        };
        let folder = contents.folder_id.clone();
        self.empty_trash = EmptyTrash::Running(folder.clone(), 0, contents.count);
        // What is about to be deleted cannot be brought back or read on.
        self.forget_undo_from(&folder);
        if self.thread_folder.as_deref() == Some(folder.as_str()) {
            self.back(cx);
        }
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.empty_trash(contents)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| {
                this.empty_trash = EmptyTrash::Said(folder.clone(), outcome(result));
                if this.selected_folder.as_deref() == Some(folder.as_str()) {
                    this.reload_list(window, cx);
                }
                this.refresh_folders(window, cx);
                cx.notify();
            },
        );
    }

    /// The bar above the list; `None` everywhere but in the trash, and in an
    /// empty trash that has nothing to say.
    pub(crate) fn trash_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let trash = self.open_trash()?;
        let idle = EmptyTrash::Idle;
        let state = match self.empty_trash.folder() {
            Some(folder) if folder == trash => &self.empty_trash,
            _ => &idle,
        };
        // A filter can hide everything although there is something.
        let empty = self.list_length() == 0 && !self.list_options.filtered();
        let button = |cx: &mut Context<Self>| {
            Button::new("empty-trash") // i18n: keep — element id
                .outline()
                .xsmall()
                .icon(Symbol::Trash)
                .label(mail_texts::empty_trash())
                // Only one at a time, also across accounts.
                .disabled(self.empty_trash.is_busy())
                .on_click(cx.listener(|this, _, window, cx| this.count_trash(window, cx)))
        };
        let running = |text: String, cx: &mut Context<Self>| {
            h_flex()
                .gap_2()
                .items_center()
                .child(Spinner::new().xsmall().color(cx.theme().muted_foreground))
                .child(quiet(text, cx))
                .into_any_element()
        };
        let content = match state {
            EmptyTrash::Idle if empty => return None,
            EmptyTrash::Idle => h_flex().child(button(cx)).into_any_element(),
            EmptyTrash::Counting(_) => running(mail_texts::trash_counting().to_owned(), cx),
            EmptyTrash::Running(_, 0, _) => running(mail_texts::trash_emptying().to_owned(), cx),
            EmptyTrash::Running(_, done, total) => running(
                mail_texts::trash_emptying_progress((*done).into(), (*total).into()),
                cx,
            ),
            EmptyTrash::Asking(contents) => v_flex()
                .gap_1p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(mail_texts::empty_trash_question(contents.count.into())),
                )
                .child(quiet(mail_texts::empty_trash_warning(), cx))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("empty-trash-yes") // i18n: keep — element id
                                .danger()
                                .small()
                                .label(mail_texts::delete_permanently())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.empty_trash_confirmed(window, cx)
                                })),
                        )
                        .child(
                            Button::new("empty-trash-no") // i18n: keep — element id
                                .ghost()
                                .small()
                                .label(mail_texts::cancel())
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.empty_trash.dismiss();
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
            EmptyTrash::Said(_, text) => v_flex()
                .gap_1p5()
                .child(quiet(text.clone(), cx))
                .when(!empty, |bar| bar.child(h_flex().child(button(cx))))
                .into_any_element(),
        };
        Some(
            div()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(content)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // See `main.rs`: otherwise `gpui_kit::*` shadows `#[test]`.
    use core::prelude::v1::test;

    fn asking() -> EmptyTrash {
        EmptyTrash::Asking(TrashContents {
            folder_id: "k/Trash".into(),
            count: 3,
            server_ids: Vec::new(),
            uidvalidity: None,
        })
    }

    #[test]
    fn leaving_the_folder_drops_the_question_but_not_the_work() {
        let mut state = asking();
        state.folder_left();
        assert!(matches!(state, EmptyTrash::Idle));

        let mut state = EmptyTrash::Running("k/Trash".into(), 200, 450);
        state.folder_left();
        assert!(!state.dismiss());
        assert!(state.is_busy());
    }

    #[test]
    fn progress_counts_only_for_its_own_folder() {
        let progress = |folder: &str| Event::TrashProgress {
            folder_id: folder.into(),
            done: 200,
            total: 450,
        };
        let mut state = EmptyTrash::Running("k/Trash".into(), 0, 450);
        state.report(&progress("other/Trash"));
        assert!(matches!(state, EmptyTrash::Running(_, 0, 450)));
        state.report(&progress("k/Trash"));
        assert!(matches!(state, EmptyTrash::Running(_, 200, 450)));

        // A question is not answered by an event.
        let mut state = asking();
        state.report(&progress("k/Trash"));
        assert!(state.dismiss());
    }

    #[test]
    fn the_outcome_never_claims_more_than_happened() {
        let result = |left, reason: Option<&str>| {
            outcome(Ok(EmptiedTrash {
                total: 450,
                left,
                reason: reason.map(str::to_owned),
            }))
        };
        assert_eq!(result(0, None), "Papierkorb geleert.");
        assert_eq!(
            result(150, Some("Leitung weg.")),
            "Papierkorb nicht ganz geleert, noch da: 150 (von 450). Leitung weg."
        );
        assert_eq!(
            outcome(Err("Leitung weg.".into())),
            "Papierkorb nicht geleert, es wurde nichts gelöscht. Leitung weg."
        );
    }
}
