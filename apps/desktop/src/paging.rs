//! The thread list down to the oldest mail of the folder (#11666, #11667).
//!
//! - **On this device:** when the end comes into sight, the next page is
//!   appended, in every sort order and with every filter.
//! - **From the server:** when everything here is shown and the server has
//!   older mail, the list backfills by itself in "Neueste zuerst" without a
//!   filter. Otherwise a button sits up by the hint: with "Älteste zuerst"
//!   the backfilled mail belongs at the top, and a filter that finds nothing
//!   would otherwise pull down the whole folder.
//! - **If a backfill brings no row** (everything belonged to threads already
//!   shown), it only goes on at the press of a button.

use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex};
use gpui_kit::*;
use mail_core::CoreError;

use crate::list_options::ROWS;
use crate::{Mailbox, quiet};

/// Loading more starts this many rows before the end.
const LEAD: usize = 20;

/// The state of the backfill from the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Supply {
    /// The list is not read yet. What is shown belongs to the old choice
    /// and says nothing about the end of the new one.
    #[default]
    Waiting,
    Ready,
    Running,
    /// The last one brought no new row.
    OnButtonPress,
    Offline,
    Error(String),
}

#[derive(Default)]
pub(crate) struct Paging {
    /// The cursor for the next page on this device.
    more_mark: Option<String>,
    /// A page from the local contents is on its way.
    page_loading: bool,
    supply: Supply,
    /// Something has already been added. Only then is the end worth a notice;
    /// under three mails it says nothing.
    paged: bool,
}

/// What stands below the last row.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ListEnd {
    Loading,
    Button,
    Offline,
    Error(String),
    All,
}

impl Paging {
    /// `itself`: the list may backfill by itself at the end.
    fn end(&self, itself: bool, older_on_server: bool) -> Option<ListEnd> {
        if self.more_mark.is_some() || !itself {
            return None;
        }
        match &self.supply {
            Supply::Waiting => None,
            Supply::Running => Some(ListEnd::Loading),
            _ if !older_on_server => self.paged.then_some(ListEnd::All),
            Supply::Ready => Some(ListEnd::Loading),
            Supply::OnButtonPress => Some(ListEnd::Button),
            Supply::Offline => Some(ListEnd::Offline),
            Supply::Error(reason) => Some(ListEnd::Error(reason.clone())),
        }
    }

    /// The list has been read.
    pub(crate) fn list_ready(&mut self, more_mark: Option<String>) {
        self.more_mark = more_mark;
        if self.supply == Supply::Waiting {
            self.supply = Supply::Ready;
        }
    }

    /// A sync succeeded, so the server is back.
    pub(crate) fn reachable_again(&mut self) {
        if self.supply == Supply::Offline {
            self.supply = Supply::Ready;
        }
    }
}

impl Mailbox {
    fn list_end(&self) -> Option<ListEnd> {
        if self.loading || self.selected_folder.is_none() {
            return None;
        }
        self.list_options.paging.end(
            self.list_options.is_default(),
            self.list_options.older_on_server,
        )
    }

    /// The rows of the list, including the one at the end.
    pub(crate) fn list_length(&self) -> usize {
        self.threads.len() + usize::from(self.list_end().is_some())
    }

    /// The list has drawn the rows up to `until`. When the end comes into
    /// sight, it goes on.
    pub(crate) fn end_in_sight(
        &mut self,
        until: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || until + LEAD < self.threads.len() {
            return;
        }
        let paging = &self.list_options.paging;
        let local = paging.more_mark.is_some() && !paging.page_loading;
        let from_server =
            paging.supply == Supply::Ready && self.list_end() == Some(ListEnd::Loading);
        if !local && !from_server {
            return;
        }
        // Not in the middle of drawing.
        cx.defer_in(window, move |this, window, cx| {
            if local {
                this.next_page(window, cx);
            } else {
                this.fetch_older(window, cx);
            }
        });
    }

    fn next_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder_id)) = (self.core.clone(), self.selected_folder.clone())
        else {
            return;
        };
        if self.list_options.paging.page_loading {
            return;
        }
        let Some(mark) = self.list_options.paging.more_mark.clone() else {
            return;
        };
        self.list_options.paging.page_loading = true;
        let asked = self.list_request(folder_id);
        let request = asked.clone();
        let from_mark = mark.clone();
        self.in_core(
            window,
            cx,
            async move { request.page(&core, from_mark).await },
            move |this, page, _window, cx| {
                // Does it still belong to this list?
                if !this.request_is_current(&asked) {
                    return;
                }
                this.list_options.paging.page_loading = false;
                // Read again in the meantime, and it ends elsewhere: appended,
                // rows in between would be missing. Drawing asks again.
                if this.list_options.paging.more_mark.as_ref() != Some(&mark) {
                    cx.notify();
                    return;
                }
                match page {
                    Ok(page) => {
                        let new_items = page.rows.into_iter().filter(|new| {
                            !this
                                .threads
                                .iter()
                                .any(|existing| existing.thread_id == new.thread_id)
                        });
                        let new_items: Vec<_> = new_items.collect();
                        this.threads.extend(new_items);
                        this.list_options.paging.more_mark = page.next_cursor;
                        this.list_options.paging.paged = true;
                        tracing::info!(count = this.threads.len(), "thread list paged");
                    }
                    Err(error) => {
                        tracing::warn!(%error, "next page not read");
                        this.list_options.paging.more_mark = None;
                        this.hint = Some(error.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// The next older mails from the server, then the list anew: an old mail
    /// can also belong to a thread that is already shown.
    fn fetch_older(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder_id)) = (self.core.clone(), self.selected_folder.clone())
        else {
            return;
        };
        if self.list_options.paging.supply == Supply::Running {
            return;
        }
        self.list_options.paging.supply = Supply::Running;
        cx.notify();
        let asked = self.list_request(folder_id.clone());
        self.in_core(
            window,
            cx,
            async move { core.backfill_older(folder_id).await },
            move |this, result, window, cx| {
                if !this.request_is_current(&asked) {
                    return;
                }
                match result {
                    Ok(_) => this.after_fetching(window, cx),
                    Err(error) => {
                        tracing::warn!(%error, "older mails not fetched");
                        this.list_options.paging.supply = match error {
                            CoreError::Unreachable { .. } => Supply::Offline,
                            other => Supply::Error(other.to_string()),
                        };
                        cx.notify();
                    }
                }
            },
        );
    }

    fn after_fetching(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(folder_id)) = (self.core.clone(), self.selected_folder.clone())
        else {
            return;
        };
        let mut request = self.list_request(folder_id);
        request.count += ROWS;
        let asked = request.clone();
        self.in_core(
            window,
            cx,
            async move { request.read(&core).await },
            move |this, list, window, cx| {
                if !this.request_is_current(&asked) {
                    return;
                }
                this.list_options.paging.supply = Supply::Ready;
                match list {
                    Ok(list) => {
                        let before = this.threads.len();
                        this.insert_on_top_without_shifting(&list.page.rows);
                        this.adopt_list(list);
                        this.list_options.paging.paged = true;
                        if this.threads.len() <= before {
                            this.list_options.paging.supply = Supply::OnButtonPress;
                        }
                        // There may be unread mail among them.
                        this.refresh_folders(window, cx);
                    }
                    Err(error) => {
                        this.list_options.paging.supply = Supply::Error(error.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// The row below the last one, as tall as all the others.
    pub(crate) fn end_row(&self, height: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = h_flex()
            .id("listenende")
            .w_full()
            .h(height)
            .px_4()
            .gap_2()
            .items_center()
            .justify_center();
        match self.list_end() {
            Some(ListEnd::Loading) => row
                .child(Spinner::new().small())
                .child(quiet(mail_texts::fetching_older(), cx)),
            Some(ListEnd::Button) => row.child(self.fetch_button(mail_texts::fetch_older(), cx)),
            Some(ListEnd::Offline) => row
                .child(quiet(mail_texts::offline_older_missing(), cx))
                .child(self.fetch_button(mail_texts::retry(), cx)),
            Some(ListEnd::Error(reason)) => row
                .child(error_text(&reason, cx))
                .child(self.fetch_button(mail_texts::retry(), cx)),
            Some(ListEnd::All) => row.child(quiet(mail_texts::no_older_mails(), cx)),
            None => row,
        }
    }

    fn fetch_button(&self, text: &'static str, cx: &mut Context<Self>) -> Button {
        let running = self.list_options.paging.supply == Supply::Running;
        Button::new("aeltere-holen") // i18n: keep — element id
            .outline()
            .xsmall()
            .flex_shrink_0()
            .label(text)
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, window, cx| this.fetch_older(window, cx)))
    }

    /// Below the chips, when the list does not backfill by itself.
    pub(crate) fn backfill_hint(&self, cx: &mut Context<Self>) -> AnyElement {
        let (text, label) = match &self.list_options.paging.supply {
            Supply::Running => (None, mail_texts::fetching_older_short()),
            Supply::Offline => (
                Some(quiet(mail_texts::offline_older_missing(), cx).id("offline")),
                mail_texts::retry(),
            ),
            Supply::Error(reason) => (Some(error_text(reason, cx)), mail_texts::retry()),
            Supply::Waiting | Supply::Ready | Supply::OnButtonPress => (
                Some(quiet(mail_texts::only_mails_on_device(), cx).id("nur-hier")),
                mail_texts::fetch_older(),
            ),
        };
        h_flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .children(text)
            .child(self.fetch_button(label, cx))
            .into_any_element()
    }
}

/// What went wrong, in one line; in full it is in the tooltip under the pointer.
fn error_text(reason: &str, cx: &App) -> Stateful<Div> {
    let text: SharedString = mail_texts::not_fetched(reason).into();
    div()
        .id("nachholen-fehler")
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(text.clone())
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    // See `main.rs`: `gpui_kit::*` would otherwise shadow `#[test]`.
    use core::prelude::v1::test;

    fn with(supply: Supply) -> Paging {
        Paging {
            supply,
            ..Default::default()
        }
    }

    #[test]
    fn first_stock_then_server() {
        let mut paging = with(Supply::Ready);
        paging.more_mark = Some("m".into());
        assert_eq!(paging.end(true, true), None);
        paging.more_mark = None;
        assert_eq!(paging.end(true, true), Some(ListEnd::Loading));
    }

    /// Otherwise the end of the old, filtered list would backfill at once.
    #[test]
    fn nothing_starts_before_the_first_list() {
        let mut paging = Paging::default();
        assert_eq!(paging.end(true, true), None);
        paging.list_ready(None);
        assert_eq!(paging.end(true, true), Some(ListEnd::Loading));
    }

    /// With a filter or another sort order the list never fetches by itself.
    #[test]
    fn without_default_nothing_stands_at_the_end() {
        for supply in [Supply::Ready, Supply::Running, Supply::Offline] {
            assert_eq!(with(supply).end(false, true), None);
        }
    }

    #[test]
    fn the_end_is_only_named_after_paging() {
        let mut paging = with(Supply::Ready);
        assert_eq!(paging.end(true, false), None);
        paging.paged = true;
        assert_eq!(paging.end(true, false), Some(ListEnd::All));
    }

    #[test]
    fn after_an_error_nothing_retries_by_itself() {
        let mut offline = with(Supply::Offline);
        assert_eq!(offline.end(true, true), Some(ListEnd::Offline));
        offline.reachable_again();
        assert_eq!(offline.end(true, true), Some(ListEnd::Loading));

        let mut broken = with(Supply::Error("voll".into()));
        broken.reachable_again();
        assert_eq!(broken.end(true, true), Some(ListEnd::Error("voll".into())));
        assert_eq!(
            with(Supply::OnButtonPress).end(true, true),
            Some(ListEnd::Button)
        );
    }
}
