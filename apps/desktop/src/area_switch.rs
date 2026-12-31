//! "Alle · Privat · Geschäftlich": one choice for the mail and the tasks.
//!
//! It only decides what is shown. New mail notifies from every account.
//! The choice is kept on the device, in the file `area` in the data directory.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Selectable, Sizable, h_flex};
use gpui_kit::*;
use mail_core::{AccountArea, AccountInfo};
use mail_tasks::{AreaFilter, Purpose};

use crate::{Mailbox, data_dir};

const CHOICES: [AreaFilter; 3] = [AreaFilter::All, AreaFilter::Private, AreaFilter::Business];

fn word(filter: AreaFilter) -> &'static str {
    match filter {
        AreaFilter::All => "all",
        AreaFilter::Private => "private",
        AreaFilter::Business => "business",
    }
}

fn name(filter: AreaFilter) -> &'static str {
    match filter {
        AreaFilter::All => mail_texts::area_all(),
        AreaFilter::Private => mail_texts::area_private(),
        AreaFilter::Business => mail_texts::area_business(),
    }
}

pub(crate) fn file(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("area")
}

/// Without a readable choice everything is shown: nothing may vanish by
/// itself.
pub(crate) fn read_from(target: &Path) -> AreaFilter {
    let content = std::fs::read_to_string(target).unwrap_or_default();
    CHOICES
        .into_iter()
        .find(|filter| word(*filter) == content.trim())
        .unwrap_or_default()
}

pub(crate) fn save_to(filter: AreaFilter, target: &Path) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(target, word(filter))
}

pub(crate) fn shows(filter: AreaFilter, account: &AccountInfo) -> bool {
    filter.shows(match account.area {
        AccountArea::Private => Purpose::Private,
        AccountArea::Business => Purpose::Business,
    })
}

/// What to do with the selected account under a filter.
#[derive(Debug, PartialEq, Eq)]
enum Settle {
    Keep,
    /// It is hidden, and this one is the first that is shown.
    Choose(String),
    /// It is hidden, and so is every other one.
    Nothing,
}

fn settle(filter: AreaFilter, accounts: &[AccountInfo], selected: Option<&str>) -> Settle {
    let hidden = accounts
        .iter()
        .any(|account| Some(account.id.as_str()) == selected && !shows(filter, account));
    if !hidden {
        return Settle::Keep;
    }
    match accounts.iter().find(|account| shows(filter, account)) {
        Some(first) => Settle::Choose(first.id.clone()),
        None => Settle::Nothing,
    }
}

/// The three buttons.
pub(crate) fn area_switch(
    filter: AreaFilter,
    choose: impl Fn(AreaFilter, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let choose = Rc::new(choose);
    h_flex()
        .w_full()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded_md()
        .bg(cx.theme().muted)
        .children(CHOICES.into_iter().enumerate().map(|(index, choice)| {
            let choose = Rc::clone(&choose);
            div().flex_auto().child(
                Button::new(("area-switch", index)) // i18n: keep — element id
                    .ghost()
                    .xsmall()
                    .w_full()
                    .label(name(choice))
                    .selected(choice == filter)
                    .on_click(move |_, window, cx| choose(choice, window, cx)),
            )
        }))
}

impl Mailbox {
    pub(crate) fn choose_area(
        &mut self,
        filter: AreaFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.area == filter {
            return;
        }
        self.area = filter;
        if let Err(error) = save_to(filter, &file(&data_dir())) {
            tracing::warn!(%error, "area not saved");
        }
        #[cfg(unix)]
        self.tasks
            .update(cx, |tasks, cx| tasks.set_area(filter, window, cx));
        self.settle_area(window, cx);
        cx.notify();
    }

    /// Mail of a hidden account does not stay on the screen: the first
    /// account that is shown takes its place.
    pub(crate) fn settle_area(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match settle(self.area, &self.accounts, self.selected_account.as_deref()) {
            Settle::Keep => {}
            Settle::Choose(id) => {
                self.selected_thread = None;
                self.choose_account(id, window, cx);
            }
            Settle::Nothing => {
                self.end_search(window, cx);
                self.folders_aside();
                self.selected_account = None;
                self.selected_folder = None;
                self.selected_thread = None;
                self.threads.clear();
                self.messages.clear();
                self.filing.selection.clear();
                // The watcher stays: which area is shown changes nothing about
                // the notifications.
                if let Some(watching) = &self.watching {
                    watching.show_folder(None);
                }
                self.loading = false;
            }
        }
    }

    /// Something of this account is to be shown, whatever is chosen above.
    pub(crate) fn uncover_account(
        &mut self,
        account_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self
            .accounts
            .iter()
            .any(|account| account.id == account_id && !shows(self.area, account));
        if hidden {
            self.choose_area(AreaFilter::All, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use mail_core::Health;

    fn account(id: &str, area: AccountArea) -> AccountInfo {
        AccountInfo {
            id: id.into(),
            label: id.into(),
            address: String::new(),
            sender_name: Default::default(),
            unread: Default::default(),
            health: Health::Good,
            area,
        }
    }

    fn accounts() -> Vec<AccountInfo> {
        vec![
            account("home", AccountArea::Private),
            account("work", AccountArea::Business),
            account("club", AccountArea::Private),
        ]
    }

    #[test]
    fn the_choice_survives_and_a_broken_file_shows_everything() {
        let folder = std::env::temp_dir().join(format!("rustymail-area-{}", std::process::id()));
        let target = file(folder.to_str().unwrap());
        assert_eq!(read_from(&target), AreaFilter::All);
        for choice in CHOICES {
            save_to(choice, &target).unwrap();
            assert_eq!(read_from(&target), choice);
        }
        std::fs::write(&target, "geheim").unwrap();
        assert_eq!(read_from(&target), AreaFilter::All);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn each_choice_shows_its_accounts() {
        let shown = |filter| -> Vec<String> {
            accounts()
                .into_iter()
                .filter(|account| shows(filter, account))
                .map(|account| account.id)
                .collect()
        };
        assert_eq!(shown(AreaFilter::All), ["home", "work", "club"]);
        assert_eq!(shown(AreaFilter::Private), ["home", "club"]);
        assert_eq!(shown(AreaFilter::Business), ["work"]);
    }

    #[test]
    fn a_hidden_account_gives_way_to_the_first_one_shown() {
        let all = accounts();
        let settled = |filter, selected| settle(filter, &all, selected);
        assert_eq!(settled(AreaFilter::Private, Some("club")), Settle::Keep);
        assert_eq!(
            settled(AreaFilter::Business, Some("club")),
            Settle::Choose("work".into())
        );
        assert_eq!(settled(AreaFilter::All, Some("work")), Settle::Keep);
        // Nobody chose one yet: that stays so.
        assert_eq!(settled(AreaFilter::Business, None), Settle::Keep);
    }

    #[test]
    fn without_an_account_in_the_area_none_is_selected() {
        let private = [account("home", AccountArea::Private)];
        assert_eq!(
            settle(AreaFilter::Business, &private, Some("home")),
            Settle::Nothing
        );
    }
}
