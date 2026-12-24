//! Filtering and sorting the conversation list (#11664).
//!
//! - **Menu:** A button in the header of the middle column, with filter and
//!   sorting in it. It is tinted as long as either of them is not the
//!   default.
//! - **Filter:** Shown as a chip with an X below the search field; a click
//!   on it or Esc removes it. It applies until a folder is selected.
//! - **Sorting:** The core remembers it per folder. If it differs from
//!   "Neueste zuerst", it is shown as a chip too: whoever forgot the choice
//!   would otherwise think the list is sorted wrong. The X resets this
//!   folder.
//! - **Search:** It goes across all folders and does not know the filter.
//!   Afterwards the list is back as it was, with the filter.
//!
//! The work is done in the core (`mail_core::sort_order`).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Core, ListFilter, SortOrder, ThreadPage, ThreadSummary};

use crate::paging::Paging;
use crate::{Mailbox, Symbol};

/// This many rows make a page; it continues in `paging.rs`.
pub(crate) const ROWS: u32 = 100;

/// What is shown above the list and can be undone there with one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chip {
    Filter(ListFilter),
    Sorting(SortOrder),
}

#[derive(Default)]
pub(crate) struct ListOptions {
    pub filter: ListFilter,
    /// How the shown list is sorted — comes with it from the core.
    sorting: SortOrder,
    /// Counts every choice. An answer of the core to an earlier one must not
    /// overwrite the newer one.
    state: u32,
    pub older_on_server: bool,
    pub paging: Paging,
    /// The open conversation when the list no longer shows it: whoever
    /// filters while reading keeps reading, and the star and "Gelesen" in the
    /// toolbar must still be right.
    pub outside: Option<ThreadSummary>,
}

impl ListOptions {
    /// Another folder starts without a filter; its sorting comes with the
    /// list.
    pub(crate) fn new_folder(&mut self) {
        *self = Self {
            state: self.state + 1,
            ..Self::default()
        };
    }

    pub(crate) fn filtered(&self) -> bool {
        self.filter != ListFilter::All
    }

    pub(crate) fn is_default(&self) -> bool {
        self.chips().is_empty()
    }

    /// Everything that differs from "Alle, neueste zuerst".
    fn chips(&self) -> Vec<Chip> {
        let filter = self.filtered().then_some(Chip::Filter(self.filter));
        let sorting =
            (self.sorting != SortOrder::NewestFirst).then_some(Chip::Sorting(self.sorting));
        filter.into_iter().chain(sorting).collect()
    }

    /// Puts rows that were brought back in place until the core reads the
    /// list again. By sender only the core can do that; there they stay at
    /// the end until then.
    pub(crate) fn sort_into(&self, rows: &mut [ThreadSummary]) {
        match self.sorting {
            SortOrder::NewestFirst => {
                rows.sort_by_key(|row| std::cmp::Reverse(row.last_message_at));
            }
            SortOrder::OldestFirst => rows.sort_by_key(|row| row.last_message_at),
            SortOrder::Sender => {}
        }
    }
}

/// Which list is to be read, captured at the moment of the request.
#[derive(Clone)]
pub(crate) struct ListRequest {
    folder_id: String,
    drafts: bool,
    filter: ListFilter,
    keep: Option<String>,
    /// As many rows as are already shown: otherwise the list would jump back
    /// to the first page on every sync.
    pub count: u32,
    state: u32,
}

pub(crate) struct List {
    pub page: ThreadPage,
    sorting: SortOrder,
}

impl ListRequest {
    /// The page after `mark`.
    pub(crate) async fn page(self, core: &Core, mark: String) -> mail_core::Result<ThreadPage> {
        core.thread_list(self.folder_id, self.filter, Some(mark), ROWS, self.keep)
            .await
    }

    /// In the folder "Entwürfe" one row per draft instead of per
    /// conversation, including those that only exist on this device.
    pub(crate) async fn read(self, core: &Core) -> mail_core::Result<List> {
        if self.drafts {
            return Ok(List {
                page: ThreadPage {
                    rows: core.drafts(self.folder_id).await?,
                    next_cursor: None,
                    older_at_server: false,
                },
                sorting: SortOrder::NewestFirst,
            });
        }
        let sorting = core.sort_order(self.folder_id.clone()).await?;
        let page = core
            .thread_list(self.folder_id, self.filter, None, self.count, self.keep)
            .await?;
        Ok(List { page, sorting })
    }
}

fn filter_name(filter: ListFilter) -> &'static str {
    match filter {
        ListFilter::All => mail_texts::filter_all(),
        ListFilter::Unread => mail_texts::filter_unread(),
        ListFilter::Flagged => mail_texts::filter_flagged(),
        ListFilter::WithAttachment => mail_texts::filter_with_attachment(),
    }
}

fn sort_name(sorting: SortOrder) -> &'static str {
    match sorting {
        SortOrder::NewestFirst => mail_texts::sort_newest_first(),
        SortOrder::OldestFirst => mail_texts::sort_oldest_first(),
        SortOrder::Sender => mail_texts::sort_sender(),
    }
}

/// What is shown when the list is empty.
pub(crate) fn empty_hint(filter: ListFilter, folder: &str) -> String {
    match filter {
        ListFilter::All => mail_texts::no_messages_in_folder().to_owned(),
        ListFilter::Unread => mail_texts::no_unread_mails_in(folder),
        ListFilter::Flagged => mail_texts::no_flagged_mails_in(folder),
        ListFilter::WithAttachment => mail_texts::no_mails_with_attachment_in(folder),
    }
}

impl Mailbox {
    pub(crate) fn list_request(&self, folder_id: String) -> ListRequest {
        // Only what is already in the list: a filter should show nothing that
        // never matched it.
        let keep = self
            .selected_thread
            .clone()
            .filter(|is_open| self.threads.iter().any(|row| row.thread_id == *is_open));
        ListRequest {
            drafts: self.is_drafts(&folder_id),
            folder_id,
            filter: self.list_options.filter,
            keep,
            count: ROWS.max(self.threads.len() as u32),
            state: self.list_options.state,
        }
    }

    /// Paged further since the request: the answer would take away rows that
    /// are already shown.
    pub(crate) fn request_too_short(&self, request: &ListRequest) -> bool {
        (request.count as usize) < self.threads.len()
    }

    /// Whether the answer to it is still the one to be shown.
    pub(crate) fn request_is_current(&self, request: &ListRequest) -> bool {
        self.selected_folder.as_deref() == Some(request.folder_id.as_str())
            && self.list_options.state == request.state
    }

    pub(crate) fn adopt_list(&mut self, list: List) {
        let is_open = self.selected_thread.as_deref();
        if let Some(row) = self
            .threads
            .iter()
            .find(|row| Some(row.thread_id.as_str()) == is_open)
        {
            self.list_options.outside = Some(row.clone());
        }
        self.list_options.sorting = list.sorting;
        self.list_options.older_on_server = list.page.older_at_server;
        self.list_options.paging.list_ready(list.page.next_cursor);
        // The store may be behind what one just did.
        self.threads = list
            .page
            .rows
            .into_iter()
            .filter(|row| !self.is_leaving(&row.thread_id))
            .collect();
    }

    pub(crate) fn filter(
        &mut self,
        filter: ListFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.list_options.filter == filter {
            return;
        }
        self.list_options.filter = filter;
        self.apply_choice(None, window, cx);
    }

    fn sort(&mut self, sorting: SortOrder, window: &mut Window, cx: &mut Context<Self>) {
        if self.list_options.sorting != sorting {
            self.apply_choice(Some(sorting), window, cx);
        }
    }

    /// Reads the list again after a choice, from the top.
    fn apply_choice(
        &mut self,
        save: Option<SortOrder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(core), Some(folder_id)) = (self.core.clone(), self.selected_folder.clone())
        else {
            return;
        };
        self.list_options.state += 1;
        self.list_options.paging = Paging::default();
        let mut request = self.list_request(folder_id.clone());
        request.keep = None;
        request.count = ROWS;
        let asked = request.clone();
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                if let Some(sorting) = save {
                    core.set_sort_order(folder_id, sorting).await?;
                }
                request.read(&core).await
            },
            move |this, list, _window, cx| {
                if !this.request_is_current(&asked) {
                    return;
                }
                match list {
                    Ok(list) => {
                        this.adopt_list(list);
                        this.list_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.0), px(0.0)));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "list not filtered or sorted");
                        this.hint = Some(error.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// The button in the header of the middle column. Drafts are a short
    /// list of their own and do not have it.
    pub(crate) fn list_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let folder = self.selected_folder.as_deref()?;
        if self.is_drafts(folder) {
            return None;
        }
        let (filter, sorting) = (self.list_options.filter, self.list_options.sorting);
        let symbol = Icon::new(Symbol::ListFilter)
            .when(!self.list_options.is_default(), |symbol| {
                symbol.text_color(cx.theme().primary)
            });
        let mailbox = cx.entity().downgrade();
        Some(
            Button::new("filtern-und-sortieren") // i18n: keep — element id
                .ghost()
                .small()
                .icon(symbol)
                .tooltip(mail_texts::filter_and_sort_with(sort_name(sorting)))
                .dropdown_menu(move |mut menu, _window, _cx| {
                    menu = menu.item(PopupMenuItem::label(mail_texts::show()));
                    for choice in [
                        ListFilter::All,
                        ListFilter::Unread,
                        ListFilter::Flagged,
                        ListFilter::WithAttachment,
                    ] {
                        let mailbox = mailbox.clone();
                        menu = menu.item(
                            PopupMenuItem::new(filter_name(choice))
                                .checked(choice == filter)
                                .on_click(move |_, window, cx| {
                                    mailbox
                                        .update(cx, |this, cx| this.filter(choice, window, cx))
                                        .ok();
                                }),
                        );
                    }
                    menu = menu
                        .separator()
                        .item(PopupMenuItem::label(mail_texts::sort_this_folder()));
                    for choice in [
                        SortOrder::NewestFirst,
                        SortOrder::OldestFirst,
                        SortOrder::Sender,
                    ] {
                        let mailbox = mailbox.clone();
                        menu = menu.item(
                            PopupMenuItem::new(sort_name(choice))
                                .checked(choice == sorting)
                                .on_click(move |_, window, cx| {
                                    mailbox
                                        .update(cx, |this, cx| this.sort(choice, window, cx))
                                        .ok();
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    /// Below the search field: the active filter and a differing sorting with
    /// an X, and what the list cannot know.
    pub(crate) fn filter_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chips = self.list_options.chips();
        if chips.is_empty() {
            return None;
        }
        // While loading, it is not yet clear what is missing.
        let incomplete = self.list_options.older_on_server && !self.loading;
        let chips = chips.into_iter().map(|chip| {
            let (id, name, hint) = match chip {
                Chip::Filter(filter) => (
                    "filter-aufheben",
                    filter_name(filter),
                    mail_texts::clear_filter_with_key(),
                ),
                Chip::Sorting(sorting) => (
                    "sortierung-zuruecksetzen",
                    sort_name(sorting),
                    mail_texts::back_to_newest_first_this_folder(),
                ),
            };
            Button::new(id)
                .primary()
                .xsmall()
                .label(name)
                .child(Icon::new(Symbol::X).xsmall())
                .tooltip(hint)
                .on_click(cx.listener(move |this, _, window, cx| match chip {
                    Chip::Filter(_) => this.filter(ListFilter::All, window, cx),
                    Chip::Sorting(_) => this.sort(SortOrder::NewestFirst, window, cx),
                }))
        });
        let chips = h_flex().flex_wrap().gap_1().children(chips);
        Some(
            v_flex()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(chips)
                .when(incomplete, |bar| bar.child(self.backfill_hint(cx)))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // See `main.rs`: otherwise `gpui_kit::*` shadows `#[test]`.
    use core::prelude::v1::test;

    #[test]
    fn an_empty_filter_says_what_is_missing_and_where() {
        for (filter, expected) in [
            (ListFilter::All, "Keine Nachrichten in diesem Ordner."),
            (
                ListFilter::Unread,
                "Keine ungelesenen Mails in Posteingang.",
            ),
            (
                ListFilter::Flagged,
                "Keine markierten Mails in Posteingang.",
            ),
            (
                ListFilter::WithAttachment,
                "Keine Mails mit Anhang in Posteingang.",
            ),
        ] {
            assert_eq!(empty_hint(filter, "Posteingang"), expected);
        }
    }

    #[test]
    fn only_what_differs_from_the_default_shows_as_a_chip() {
        let chips = |filter, sorting| {
            ListOptions {
                filter,
                sorting,
                ..Default::default()
            }
            .chips()
        };
        assert_eq!(chips(ListFilter::All, SortOrder::NewestFirst), []);
        assert_eq!(
            chips(ListFilter::All, SortOrder::Sender),
            [Chip::Sorting(SortOrder::Sender)]
        );
        assert_eq!(
            chips(ListFilter::Flagged, SortOrder::OldestFirst),
            [
                Chip::Filter(ListFilter::Flagged),
                Chip::Sorting(SortOrder::OldestFirst)
            ]
        );
    }

    /// The filter applies until the next folder, and an answer to the request
    /// before that no longer applies afterwards.
    #[test]
    fn another_folder_starts_without_filter() {
        let mut choice = ListOptions {
            filter: ListFilter::Unread,
            sorting: SortOrder::Sender,
            state: 4,
            ..Default::default()
        };
        assert!(choice.filtered() && !choice.is_default());
        choice.new_folder();
        assert!(choice.is_default());
        assert_eq!(choice.state, 5);
    }
}
