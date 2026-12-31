//! Every account is watched, not only the open one: new mail notifies from
//! all of them, whatever is chosen above ("Alle", "Privat", "Geschäftlich").
//!
//! The core does the work (`Core::watch`, one watch per account: IMAP IDLE or
//! JMAP push, polling where neither rings). Here is only which watches run.
//! Selecting another account changes nothing about that; the watches are only
//! told which folder is on screen.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{Context, Window};
use mail_core::{AccountInfo, Watch};

use crate::Mailbox;

/// The watches by account id. `None`: one is being started.
pub(crate) struct Watches<W = Arc<Watch>>(HashMap<String, Option<W>>);

impl<W> Default for Watches<W> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<W> Watches<W> {
    /// Ends the watches of removed accounts.
    fn only(&mut self, accounts: &[AccountInfo]) {
        self.0
            .retain(|id, _| accounts.iter().any(|account| account.id == *id));
    }

    /// `true` if a watch is to be started. The account counts as watched from
    /// now on, so that two folder lists in a row do not start two.
    fn claim(&mut self, id: &str) -> bool {
        if self.0.contains_key(id) {
            return false;
        }
        self.0.insert(id.to_owned(), None);
        true
    }

    /// Keeps the watch. `None` if the account went away meanwhile: then the
    /// watch is dropped and ends.
    fn started(&mut self, id: &str, watch: W) -> Option<&W> {
        let place = self.0.get_mut(id)?;
        Some(place.insert(watch))
    }

    /// Starting failed, or the access data changed: the next
    /// folder list starts a new one.
    pub(crate) fn forget(&mut self, id: &str) {
        self.0.remove(id);
    }

    fn running(&self) -> impl Iterator<Item = (&str, &W)> {
        self.0
            .iter()
            .filter_map(|(id, watch)| Some((id.as_str(), watch.as_ref()?)))
    }
}

impl Mailbox {
    /// After every read of the account list.
    pub(crate) fn watch_only_accounts(&mut self) {
        self.watches.only(&self.accounts);
    }

    /// Once the folder list of the account has come, that is after a login
    /// that worked: a watch tries again and again, and a refused password
    /// must not go to the server every few minutes.
    pub(crate) fn watch_account(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        // Not asked whether the account is in the list: a new one may have its
        // folders before the list is read again. The core refuses an unknown.
        if !self.watches.claim(id) {
            return;
        }
        let asked = id.to_owned();
        let id = id.to_owned();
        self.in_core(
            window,
            cx,
            async move { core.watch(id).await },
            move |this, result, _window, _cx| match result {
                Ok(watch) => {
                    this.watches.started(&asked, watch);
                    this.watch_shown_folder();
                }
                Err(error) => {
                    this.watches.forget(&asked);
                    tracing::warn!(%error, "watcher not started");
                }
            },
        );
    }

    /// Tells the watches which folder is on screen: it is polled on the short
    /// interval. The other accounts show none.
    pub(crate) fn watch_shown_folder(&self) {
        for (id, watch) in self.watches.running() {
            let shown = self.selected_account.as_deref() == Some(id);
            watch.show_folder(self.selected_folder.clone().filter(|_| shown));
        }
    }

    /// The window is in front again: look now instead of at the next tick.
    pub(crate) fn nudge_watches(&self) {
        for (_, watch) in self.watches.running() {
            watch.nudge();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use mail_core::{AccountArea, Health};

    fn accounts(ids: &[&str]) -> Vec<AccountInfo> {
        ids.iter()
            .map(|id| AccountInfo {
                id: (*id).into(),
                label: (*id).into(),
                address: String::new(),
                sender_name: Default::default(),
                unread: Default::default(),
                health: Health::Good,
                area: AccountArea::Private,
            })
            .collect()
    }

    #[test]
    fn an_account_gets_exactly_one_watch() {
        let mut watches = Watches::<u8>::default();
        assert!(watches.claim("a"));
        // The folder list came again before the first watch stands.
        assert!(!watches.claim("a"));
        watches.started("a", 1);
        assert!(!watches.claim("a"));
        assert!(watches.claim("b"));
        assert_eq!(watches.running().collect::<Vec<_>>(), [("a", &1)]);
    }

    #[test]
    fn a_removed_account_is_no_longer_watched() {
        let mut watches = Watches::<u8>::default();
        watches.claim("a");
        watches.claim("b");
        watches.started("b", 1);
        watches.only(&accounts(&["c"]));
        assert_eq!(watches.running().count(), 0);
        // Its watch stood only after the account was gone.
        assert_eq!(watches.started("a", 1), None);
    }

    #[test]
    fn a_forgotten_watch_is_started_again() {
        let mut watches = Watches::<u8>::default();
        watches.claim("a");
        watches.forget("a");
        assert!(watches.claim("a"));
    }
}
