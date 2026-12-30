//! "Jetzt abgleichen" at every account in the sidebar, F5 and Ctrl+R for the
//! account of the open folder (#11907).
//!
//! The core does the work (`Core::sync_account`), and the lists follow its
//! `SyncFinished` events as with every other sync. Here is only what the
//! button shows: the turning icon while it runs, the reason if it failed.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, tooltip::Tooltip};
use gpui_kit::*;
use mail_core::AccountInfo;

use crate::sidebar_collapse::OtherFolders;
use crate::{Mailbox, Symbol};

/// Which accounts are syncing at the press of the button, and why the last
/// press failed.
#[derive(Default)]
pub(crate) struct AccountSyncs {
    running: HashSet<String>,
    failed: HashMap<String, String>,
}

impl AccountSyncs {
    pub(crate) fn is_running(&self, account_id: &str) -> bool {
        self.running.contains(account_id)
    }

    pub(crate) fn failure(&self, account_id: &str) -> Option<&str> {
        self.failed.get(account_id).map(String::as_str)
    }

    /// `false`: it is already running, a second press changes nothing.
    fn start(&mut self, account_id: &str) -> bool {
        self.failed.remove(account_id);
        self.running.insert(account_id.to_owned())
    }

    fn finish(&mut self, account_id: &str, failure: Option<String>) {
        // Removed while it ran: nothing to show any more.
        if self.running.remove(account_id)
            && let Some(reason) = failure
        {
            self.failed.insert(account_id.to_owned(), reason);
        }
    }

    /// A folder of the account came through, for instance on the watcher's
    /// tick: the old failure is no longer true. `true` if one was shown.
    pub(crate) fn synced(&mut self, account_id: &str) -> bool {
        self.failed.remove(account_id).is_some()
    }

    /// A core task died without a result. Nobody knows whose it was, and a
    /// button that turns forever could never be pressed again.
    pub(crate) fn aborted(&mut self) {
        self.running.clear();
    }

    /// Forget removed accounts.
    pub(crate) fn only(&mut self, accounts: &[AccountInfo]) {
        let exists = |id: &String| accounts.iter().any(|account| account.id == *id);
        self.running.retain(exists);
        self.failed.retain(|id, _| exists(id));
    }
}

impl Mailbox {
    pub(crate) fn sync_account(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if !self.account_syncs.start(&account_id) {
            return;
        }
        cx.notify();
        let asked = account_id.clone();
        self.in_core(
            window,
            cx,
            async move {
                core.sync_account(account_id.clone()).await?;
                // The list again, not just its numbers: another device may
                // have created a folder.
                core.folders(account_id).await
            },
            move |this, result, window, cx| {
                let failure = result.as_ref().err().map(ToString::to_string);
                if let Some(reason) = &failure {
                    tracing::warn!(%reason, "account sync failed");
                }
                this.account_syncs.finish(&asked, failure);
                let Ok(folders) = result else { return };
                if this.selected_account.as_ref() != Some(&asked) {
                    if this.accounts.iter().any(|account| account.id == asked) {
                        this.other_accounts
                            .insert(asked, OtherFolders::Ready(folders));
                    }
                } else if this.folder.is_empty() {
                    // Its folder list never came (server away at startup):
                    // now it opens as if just selected.
                    this.choose_account(asked, window, cx);
                } else {
                    this.folder = folders;
                }
            },
        );
    }

    /// The button at the account header.
    pub(crate) fn sync_button(
        &self,
        index: usize,
        account: &AccountInfo,
        cx: &mut Context<Self>,
    ) -> Button {
        let running = self.account_syncs.is_running(&account.id);
        let id = account.id.clone();
        Button::new(("account-sync", index))
            .ghost()
            .xsmall()
            .icon(
                Icon::new(Symbol::RefreshCw)
                    .xsmall()
                    .text_color(cx.theme().muted_foreground),
            )
            .loading_icon(Symbol::RefreshCw)
            .loading(running)
            .accessibility_label(mail_texts::sync_account_now(&account.label))
            .tooltip(if running {
                mail_texts::syncing()
            } else {
                mail_texts::sync_now()
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                // Otherwise the header below would take the same click and
                // select the account.
                cx.stop_propagation();
                this.sync_account(id.clone(), window, cx)
            }))
    }

    /// Under the account header: the last press failed. The reason is in the
    /// tooltip, the sidebar is too narrow for it.
    pub(crate) fn sync_failure(
        &self,
        index: usize,
        account: &AccountInfo,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let reason = SharedString::from(self.account_syncs.failure(&account.id)?.to_owned());
        let theme = cx.theme();
        Some(
            h_flex()
                .id(("account-sync-failed", index))
                .px_2()
                .pb_1()
                .gap_1p5()
                .items_center()
                .text_xs()
                .child(
                    Icon::new(Symbol::TriangleAlert)
                        .xsmall()
                        .text_color(theme.warning),
                )
                .child(div().truncate().child(mail_texts::sync_failed()))
                .tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx)),
        )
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

    #[test]
    fn a_second_press_does_not_start_a_second_sync() {
        let mut syncs = AccountSyncs::default();
        assert!(syncs.start("a"));
        assert!(!syncs.start("a"));
        assert!(syncs.start("b"), "every account for itself");
        syncs.finish("a", None);
        assert!(!syncs.is_running("a") && syncs.is_running("b"));
        assert!(syncs.start("a"));
    }

    #[test]
    fn a_failure_stays_until_the_next_press_or_a_sync_that_works() {
        let mut syncs = AccountSyncs::default();
        for ends_it in [
            (|syncs| syncs.start("a")) as fn(&mut AccountSyncs) -> bool,
            |syncs| syncs.synced("a"),
        ] {
            syncs.finish("a", None);
            syncs.start("a");
            syncs.finish("a", Some("weg".into()));
            assert_eq!(syncs.failure("a"), Some("weg"));
            assert!(!syncs.synced("b"));
            assert!(ends_it(&mut syncs));
            assert_eq!(syncs.failure("a"), None);
        }
    }

    #[test]
    fn a_removed_account_leaves_nothing_behind() {
        let mut syncs = AccountSyncs::default();
        syncs.start("weg");
        syncs.only(&[account("a")]);
        syncs.finish("weg", Some("zu spät".into()));
        assert_eq!(syncs.failure("weg"), None);
    }

    #[test]
    fn after_a_crash_the_button_can_be_pressed_again() {
        let mut syncs = AccountSyncs::default();
        syncs.start("a");
        syncs.aborted();
        assert!(syncs.start("a"));
    }
}
