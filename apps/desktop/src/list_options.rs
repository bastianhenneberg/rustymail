//! Die Gesprächsliste filtern und sortieren (#11664).
//!
//! - **Menü:** Ein Knopf im Kopf der Mittelspalte, darin Filter und
//!   Sortierung. Er ist eingefärbt, solange eines von beiden nicht die
//!   Vorgabe ist.
//! - **Filter:** Steht als Chip mit X unter dem Suchfeld; ein Klick darauf
//!   oder Esc hebt ihn auf. Er gilt, bis ein Ordner gewählt wird.
//! - **Sortierung:** Merkt sich der Kern je Ordner. Weicht sie von „Neueste
//!   zuerst" ab, steht auch sie als Chip da: Wer die Wahl vergessen hat, hält
//!   die Liste sonst für falsch sortiert. Das X setzt diesen Ordner zurück.
//! - **Suche:** Sie geht über alle Ordner und kennt den Filter nicht. Danach
//!   steht die Liste wieder so da wie vorher, mit Filter.
//!
//! Gerechnet wird im Kern (`mail_core::sorting`).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Core, ListFilter, SortOrder, ThreadPage, ThreadSummary};

use crate::paging::Paging;
use crate::{Mailbox, Symbol};

/// So viele Zeilen hat eine Seite; weiter geht es in `paging.rs`.
pub(crate) const ROWS: u32 = 100;

/// Was über der Liste steht und sich dort mit einem Klick zurücknehmen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chip {
    Filter(ListFilter),
    Sorting(SortOrder),
}

#[derive(Default)]
pub(crate) struct ListOptions {
    pub filter: ListFilter,
    /// Wie die gezeigte Liste sortiert ist — kommt mit ihr aus dem Kern.
    sorting: SortOrder,
    /// Zählt jede Wahl. Eine Antwort des Kerns auf eine frühere darf die
    /// neuere nicht überschreiben.
    state: u32,
    pub older_on_server: bool,
    pub paging: Paging,
    /// Das offene Gespräch, wenn die Liste es nicht mehr zeigt: Wer beim
    /// Lesen filtert, liest weiter, und Stern und „Gelesen" in der Leiste
    /// müssen dabei stimmen.
    pub outside: Option<ThreadSummary>,
}

impl ListOptions {
    /// Ein anderer Ordner beginnt ohne Filter; seine Sortierung kommt mit
    /// der Liste.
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

    /// Alles, was von „Alle, neueste zuerst" abweicht.
    fn chips(&self) -> Vec<Chip> {
        let filter = self.filtered().then_some(Chip::Filter(self.filter));
        let sorting =
            (self.sorting != SortOrder::NewestFirst).then_some(Chip::Sorting(self.sorting));
        filter.into_iter().chain(sorting).collect()
    }

    /// Ordnet zurückgeholte Zeilen ein, bis der Kern die Liste neu liest.
    /// Nach Absender kann das nur er; dort stehen sie so lange am Ende.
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

/// Welche Liste gelesen werden soll, festgehalten im Augenblick der Frage.
#[derive(Clone)]
pub(crate) struct ListRequest {
    folder_id: String,
    drafts: bool,
    filter: ListFilter,
    keep: Option<String>,
    /// So viele Zeilen wie schon dastehen: Sonst spränge die Liste bei jedem
    /// Abgleich auf die erste Seite zurück.
    pub count: u32,
    state: u32,
}

pub(crate) struct List {
    pub page: ThreadPage,
    sorting: SortOrder,
}

impl ListRequest {
    /// Die Seite nach `mark`.
    pub(crate) async fn page(self, core: &Core, mark: String) -> mail_core::Result<ThreadPage> {
        core.thread_list(self.folder_id, self.filter, Some(mark), ROWS, self.keep)
            .await
    }

    /// Im Ordner „Entwürfe" eine Zeile je Entwurf statt je Gespräch, samt
    /// denen, die nur auf diesem Gerät liegen.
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
        ListFilter::All => "Alle",
        ListFilter::Unread => "Ungelesen",
        ListFilter::Flagged => "Markiert",
        ListFilter::WithAttachment => "Mit Anhang",
    }
}

fn sort_name(sorting: SortOrder) -> &'static str {
    match sorting {
        SortOrder::NewestFirst => "Neueste zuerst",
        SortOrder::OldestFirst => "Älteste zuerst",
        SortOrder::Sender => "Absender A–Z",
    }
}

/// Was dasteht, wenn die Liste leer ist.
pub(crate) fn empty_hint(filter: ListFilter, folder: &str) -> String {
    match filter {
        ListFilter::All => "Keine Nachrichten in diesem Ordner.".to_owned(),
        ListFilter::Unread => format!("Keine ungelesenen Mails in {folder}."),
        ListFilter::Flagged => format!("Keine markierten Mails in {folder}."),
        ListFilter::WithAttachment => format!("Keine Mails mit Anhang in {folder}."),
    }
}

impl Mailbox {
    pub(crate) fn list_request(&self, folder_id: String) -> ListRequest {
        // Nur was schon in der Liste steht: Ein Filter soll nichts zeigen,
        // was ihm nie entsprochen hat.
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

    /// Seit der Frage wurde weitergeblättert: Die Antwort nähme Zeilen weg,
    /// die schon dastehen.
    pub(crate) fn request_too_short(&self, request: &ListRequest) -> bool {
        (request.count as usize) < self.threads.len()
    }

    /// Ob die Antwort darauf noch die ist, die gezeigt werden soll.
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
        self.threads = list.page.rows;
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

    /// Liest die Liste nach einer Wahl neu, von oben.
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
                        tracing::warn!(%error, "Liste nicht gefiltert oder sortiert");
                        this.hint = Some(error.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// Der Knopf im Kopf der Mittelspalte. Entwürfe sind eine eigene, kurze
    /// Liste und haben ihn nicht.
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
            Button::new("filtern-und-sortieren")
                .ghost()
                .small()
                .icon(symbol)
                .tooltip(format!("Filtern und sortieren ({})", sort_name(sorting)))
                .dropdown_menu(move |mut menu, _window, _cx| {
                    menu = menu.item(PopupMenuItem::label("Anzeigen"));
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
                        .item(PopupMenuItem::label("Sortieren (dieser Ordner)"));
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

    /// Unter dem Suchfeld: aktiver Filter und abweichende Sortierung mit X,
    /// und was die Liste nicht wissen kann.
    pub(crate) fn filter_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chips = self.list_options.chips();
        if chips.is_empty() {
            return None;
        }
        // Solange geladen wird, steht noch nicht fest, was fehlt.
        let incomplete = self.list_options.older_on_server && !self.loading;
        let chips = chips.into_iter().map(|chip| {
            let (id, name, hint) = match chip {
                Chip::Filter(filter) => (
                    "filter-aufheben",
                    filter_name(filter),
                    "Filter aufheben (Esc)",
                ),
                Chip::Sorting(sorting) => (
                    "sortierung-zuruecksetzen",
                    sort_name(sorting),
                    "Wieder neueste zuerst (dieser Ordner)",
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
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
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

    /// Der Filter gilt bis zum nächsten Ordner, und eine Antwort auf die
    /// Frage davor gilt danach nicht mehr.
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
