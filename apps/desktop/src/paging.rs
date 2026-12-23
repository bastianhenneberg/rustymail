//! Die Gesprächsliste bis zur ältesten Mail des Ordners (#11666, #11667).
//!
//! - **Auf diesem Gerät:** Kommt das Ende in Sicht, hängt sich die nächste
//!   Seite an, in jeder Sortierung und mit jedem Filter.
//! - **Vom Server:** Ist hier alles gezeigt und der Server hat Älteres, holt
//!   die Liste in „Neueste zuerst" ohne Filter selbst nach. Sonst steht oben
//!   beim Hinweis ein Knopf: Bei „Älteste zuerst" gehört das Nachgeholte an
//!   den Anfang, und ein Filter, der nichts findet, zöge sonst den ganzen
//!   Ordner herunter.
//! - **Bringt ein Nachschub keine Zeile** (alles gehörte zu Gesprächen, die
//!   schon dastehen), geht es erst auf Knopfdruck weiter.

use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex};
use gpui_kit::*;
use mail_core::CoreError;

use crate::list_options::ROWS;
use crate::{Mailbox, quiet};

/// So viele Zeilen vor dem Ende beginnt das Nachladen.
const LEAD: usize = 20;

/// Wie es um den Nachschub vom Server steht.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Supply {
    /// Die Liste ist noch nicht gelesen. Was dasteht, gehört zur alten Wahl
    /// und sagt nichts über das Ende der neuen.
    #[default]
    Waiting,
    Ready,
    Running,
    /// Der letzte brachte keine neue Zeile.
    OnButtonPress,
    Offline,
    Error(String),
}

#[derive(Default)]
pub(crate) struct Paging {
    /// Die Marke für die nächste Seite auf diesem Gerät.
    more_mark: Option<String>,
    /// Eine Seite aus dem Bestand ist unterwegs.
    page_loading: bool,
    supply: Supply,
    /// Es kam schon etwas dazu. Erst dann ist das Ende eine Nachricht wert —
    /// unter drei Mails sagt es nichts.
    paged: bool,
}

/// Was unter der letzten Zeile steht.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ListEnd {
    Loading,
    Button,
    Offline,
    Error(String),
    All,
}

impl Paging {
    /// `itself`: Die Liste darf am Ende von allein nachholen.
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

    /// Die Liste ist gelesen.
    pub(crate) fn list_ready(&mut self, more_mark: Option<String>) {
        self.more_mark = more_mark;
        if self.supply == Supply::Waiting {
            self.supply = Supply::Ready;
        }
    }

    /// Ein Abgleich ist gelungen, der Server also wieder da.
    pub(crate) fn reachable_again(&mut self) {
        if self.supply == Supply::Offline {
            self.supply = Supply::Ready;
        }
    }
}

const OFFLINE: &str = "Offline. Ältere Mails fehlen noch.";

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

    /// Die Zeilen der Liste samt der am Ende.
    pub(crate) fn list_length(&self) -> usize {
        self.threads.len() + usize::from(self.list_end().is_some())
    }

    /// Die Liste hat die Zeilen bis `until` gezeichnet. Kommt das Ende in
    /// Sicht, geht es weiter.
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
        // Nicht mitten im Zeichnen.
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
                // Gehört sie noch zu dieser Liste?
                if !this.request_is_current(&asked) {
                    return;
                }
                this.list_options.paging.page_loading = false;
                // Inzwischen neu gelesen, und sie endet woanders: Angehängt
                // fehlten dazwischen Zeilen. Das Zeichnen fragt noch einmal.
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
                        tracing::info!(count = this.threads.len(), "Gesprächsliste geblättert");
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Nächste Seite nicht gelesen");
                        this.list_options.paging.more_mark = None;
                        this.hint = Some(error.to_string());
                    }
                }
                cx.notify();
            },
        );
    }

    /// Die nächsten älteren Mails vom Server, danach die Liste neu: Eine alte
    /// Mail kann auch zu einem Gespräch gehören, das schon dasteht.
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
                        tracing::warn!(%error, "Ältere Mails nicht geholt");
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
                        // Auch Ungelesenes kann dabei sein.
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

    /// Die Zeile unter der letzten, so hoch wie alle anderen.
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
                .child(quiet("Ältere Mails werden geholt …", cx)),
            Some(ListEnd::Button) => row.child(self.fetch_button("Ältere vom Server holen", cx)),
            Some(ListEnd::Offline) => row
                .child(quiet(OFFLINE, cx))
                .child(self.fetch_button("Erneut versuchen", cx)),
            Some(ListEnd::Error(reason)) => row
                .child(error_text(&reason, cx))
                .child(self.fetch_button("Erneut versuchen", cx)),
            Some(ListEnd::All) => row.child(quiet("Keine älteren Mails in diesem Ordner.", cx)),
            None => row,
        }
    }

    fn fetch_button(&self, text: &'static str, cx: &mut Context<Self>) -> Button {
        let running = self.list_options.paging.supply == Supply::Running;
        Button::new("aeltere-holen")
            .outline()
            .xsmall()
            .flex_shrink_0()
            .label(text)
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, window, cx| this.fetch_older(window, cx)))
    }

    /// Unter den Chips, wenn die Liste nicht von selbst nachholt.
    pub(crate) fn backfill_hint(&self, cx: &mut Context<Self>) -> AnyElement {
        let (text, label) = match &self.list_options.paging.supply {
            Supply::Running => (None, "Ältere werden geholt …"),
            Supply::Offline => (Some(quiet(OFFLINE, cx).id("offline")), "Erneut versuchen"),
            Supply::Error(reason) => (Some(error_text(reason, cx)), "Erneut versuchen"),
            Supply::Waiting | Supply::Ready | Supply::OnButtonPress => (
                Some(quiet("Nur Mails auf diesem Gerät.", cx).id("nur-hier")),
                "Ältere vom Server holen",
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

/// Was schiefging, in einer Zeile; ganz steht es im Hinweis unter dem Zeiger.
fn error_text(reason: &str, cx: &App) -> Stateful<Div> {
    let text: SharedString = format!("Nicht geholt: {reason}").into();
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
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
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

    /// Sonst holte das Ende der alten, gefilterten Liste sofort nach.
    #[test]
    fn nothing_starts_before_the_first_list() {
        let mut paging = Paging::default();
        assert_eq!(paging.end(true, true), None);
        paging.list_ready(None);
        assert_eq!(paging.end(true, true), Some(ListEnd::Loading));
    }

    /// Mit Filter oder anderer Sortierung holt die Liste nie selbst.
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
