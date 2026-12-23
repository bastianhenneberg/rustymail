//! Ziehen und Schlummern in der Gesprächsliste.
//!
//! - **Auswahl:** Strg-Klick nimmt ein Gespräch dazu oder heraus,
//!   Umschalt-Klick wählt den Bereich ab dem zuletzt geklickten. Ein
//!   gewöhnlicher Klick öffnet wie bisher und hebt die Auswahl auf.
//! - **Ziehen:** Eine Zeile — oder die ganze Auswahl, wenn die Zeile dazu
//!   gehört — lässt sich auf einen Ordner der Seitenleiste ziehen. Der Ordner
//!   leuchtet, solange etwas über ihm schwebt.
//! - **Rückgängig:** Nach dem Ablegen steht unter der Liste „Verschoben nach
//!   … · Rückgängig"; Strg+Z tut dasselbe. Die Zeilen kommen sofort zurück,
//!   der Kern holt die Nachrichten beim Server zurück.
//! - **Schlummern:** Ein Menü mit festen Zeiten und einem Kalender. Die
//!   Zeiten rechnet die Oberfläche in der Ortszeit des Rechners aus, mit
//!   Sommer- und Winterzeit; der Kern bekommt nur den Zeitpunkt.

use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Weekday};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{FolderInfo, FolderRole, MoveReceipt, ThreadSummary};

use crate::context_menu::Target;
use crate::{Mailbox, Symbol};

/// So lange steht „Rückgängig" unter der Liste.
const UNDO_VISIBLE: Duration = Duration::from_secs(15);

/// Ein anderer Ordner desselben Kontos (`<Account>/<Pfad>`).
pub(crate) fn may_file(from: &str, after: &str) -> bool {
    let account = |id: &str| id.split_once('/').map(|(account, _)| account.to_owned());
    from != after && account(from) == account(after)
}

/// Was beim Ziehen mitfliegt.
#[derive(Clone, Debug)]
pub(crate) struct Dragged {
    pub folder_id: String,
    pub thread_ids: Vec<String>,
    pub label: SharedString,
}

impl Dragged {
    fn target(&self) -> Target {
        Target {
            folder_id: self.folder_id.clone(),
            thread_ids: self.thread_ids.clone(),
        }
    }
}

/// Das Bild am Mauszeiger während des Ziehens.
pub(crate) struct DragImage {
    label: SharedString,
    /// Wo in der Zeile gegriffen wurde. GPUI setzt das Bild so, dass dieser
    /// Punkt unter dem Zeiger bleibt — ohne Ausgleich hinge es links aus der
    /// Liste heraus.
    handle: Point<Pixels>,
}

impl DragImage {
    pub(crate) fn for_drag(dragged: &Dragged, handle: Point<Pixels>) -> Self {
        Self {
            label: dragged.label.clone(),
            handle,
        }
    }
}

impl Render for DragImage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .pl(self.handle.x + px(14.0))
            .pt(self.handle.y + px(10.0))
            .child(
                h_flex()
                    .gap_1p5()
                    .px_3()
                    .py_1p5()
                    .max_w(px(320.0))
                    .rounded_md()
                    .shadow_md()
                    .bg(theme.primary)
                    .text_color(theme.primary_foreground)
                    .text_sm()
                    .child(Icon::new(Symbol::Mail).small())
                    .child(div().truncate().child(self.label.clone())),
            )
    }
}

/// Der letzte Umzug, solange er sich zurücknehmen lässt.
pub(crate) struct Latest {
    /// Kommt mit der Antwort des Kerns; bis dahin ist „Rückgängig" aus.
    receipt: Option<MoveReceipt>,
    /// Die Zeilen, wie sie vorher dastanden — sie kommen beim Zurücknehmen
    /// sofort wieder, nicht erst nach dem Abgleich.
    rows: Vec<ThreadSummary>,
    text: String,
    /// How many conversations were asked for; the receipt may count fewer.
    requested: usize,
}

#[derive(Default)]
pub(crate) struct Drag {
    /// Ausgewählte Gespräche (Thread-Kennungen) des gezeigten Ordners.
    pub(crate) selection: Vec<String>,
    /// Wo ein Umschalt-Klick den Bereich beginnt.
    pub(crate) anchor: Option<String>,
    latest: Option<Latest>,
    last_state: u64,
    _hide: Option<Task<()>>,
    /// Der Monat, den der Kalender für „Datum wählen…" zeigt (sein Erster),
    /// solange er offen ist.
    calendar: Option<NaiveDate>,
    calendar_day: Option<NaiveDate>,
    /// Wofür der Kalender schlummert; `None`: Auswahl oder offenes Gespräch.
    calendar_target: Option<Target>,
}

impl Mailbox {
    /// Ein Klick auf eine Zeile der Gesprächsliste.
    pub(crate) fn row_clicked(
        &mut self,
        position: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.threads.get(position).map(|row| row.thread_id.clone()) else {
            return;
        };
        let keys = event.modifiers();

        if keys.control || keys.platform {
            self.toggle_row(position, cx);
            return;
        }

        if keys.shift {
            let anchor = self
                .filing
                .anchor
                .clone()
                .or_else(|| self.selected_thread.clone())
                .and_then(|anchor| self.threads.iter().position(|z| z.thread_id == anchor))
                .unwrap_or(position);
            let (from, until) = (anchor.min(position), anchor.max(position));
            self.filing.selection = self.threads[from..=until]
                .iter()
                .map(|row| row.thread_id.clone())
                .collect();
            cx.notify();
            return;
        }

        self.filing.selection.clear();
        self.filing.anchor = Some(id.clone());
        self.choose_thread(id, window, cx);
    }

    pub(crate) fn is_selected(&self, thread_id: &str) -> bool {
        self.filing
            .selection
            .iter()
            .any(|choice| choice == thread_id)
    }

    /// Die Auswahl, soweit sie im gezeigten Ordner steht, in Listenreihenfolge.
    pub(crate) fn selection_in_list(&self) -> Vec<String> {
        self.threads
            .iter()
            .filter(|row| self.is_selected(&row.thread_id))
            .map(|row| row.thread_id.clone())
            .collect()
    }

    /// Was eine Zeile beim Ziehen mitnimmt: die Auswahl, wenn sie dazu
    /// gehört, sonst nur sich selbst — dieselbe Wahl wie beim Rechtsklick.
    pub(crate) fn dragged_for(&self, position: usize) -> Option<Dragged> {
        let Target {
            folder_id,
            thread_ids,
        } = self.target_row(position)?;
        let row = self.threads.get(position)?;
        let label = match thread_ids.len() {
            1 => row.subject.clone(),
            n => format!("{n} Gespräche"),
        };
        Some(Dragged {
            folder_id,
            thread_ids,
            label: label.into(),
        })
    }

    /// Macht eine Ordnerzeile der Seitenleiste zum Ablageort. Nicht für den
    /// Ordner, aus dem gezogen wird, nicht für die eines anderen Kontos
    /// (dorthin verschiebt der Kern nichts) und nicht für „Schlummern": Dorthin
    /// gehört eine Zeit, und die gibt das Schlummern-Menü.
    pub(crate) fn filing_place(
        &self,
        row: Stateful<Div>,
        folder: &FolderInfo,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if folder.role == FolderRole::Snoozed {
            return row;
        }
        let theme = cx.theme();
        let (glow, margin) = (theme.primary.opacity(0.18), theme.list_active_border);
        let target = folder.id.clone();
        let name = crate::folder_display_name(folder);
        let check = folder.id.clone();
        row.can_drop(move |value, _window, _cx| {
            value
                .downcast_ref::<Dragged>()
                .is_some_and(|dragged| may_file(&dragged.folder_id, &check))
        })
        .drag_over::<Dragged>(move |style, _, _, _| style.bg(glow).border_1().border_color(margin))
        .on_drop(cx.listener(move |this, dragged: &Dragged, window, cx| {
            this.file(dragged.target(), target.clone(), name.clone(), window, cx)
        }))
    }

    /// Nimmt die Zeilen sofort aus der Liste und gibt sie zurück.
    fn take_out_rows(&mut self, folder_id: &str, thread_ids: &[String]) -> Vec<ThreadSummary> {
        let mut out = Vec::new();
        if self.selected_folder.as_deref() == Some(folder_id) {
            let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.threads)
                .into_iter()
                .partition(|row| thread_ids.contains(&row.thread_id));
            self.threads = stay;
            out = gone;
        }
        if self
            .selected_thread
            .as_ref()
            .is_some_and(|is_open| thread_ids.contains(is_open))
        {
            self.selected_thread = None;
            self.thread_folder = None;
            self.messages.clear();
        }
        self.filing
            .selection
            .retain(|choice| !thread_ids.contains(choice));
        out
    }

    /// Gespräche in einen Ordner verschieben — abgelegt nach dem Ziehen oder
    /// über das Kontextmenü.
    pub(crate) fn file(
        &mut self,
        dragged: Target,
        after: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let count = dragged.thread_ids.len();
        let rows = self.take_out_rows(&dragged.folder_id, &dragged.thread_ids);
        let text = match count {
            1 => format!("Verschoben nach „{name}“"),
            n => format!("{n} verschoben nach „{name}“"),
        };
        self.hint = None;
        let state = self.start_last(rows, text, count);
        cx.notify();

        let Target {
            folder_id,
            thread_ids,
        } = dragged;
        self.in_core(
            window,
            cx,
            async move {
                core.move_threads(folder_id, thread_ids, after)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| this.last_acknowledged(state, result, window, cx),
        );
    }

    /// Gespräche ins Archiv oder in den Papierkorb — mit Rückgängig. Den
    /// Ordner sucht der Kern (`gespraeche_wegraeumen`): erst über die Rolle,
    /// die der Server nennt, dann über den Namen.
    ///
    /// Ist das offene Gespräch nicht dabei, bleibt es offen.
    pub(crate) fn clear_away(
        &mut self,
        target: FolderRole,
        threads: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Target {
            folder_id,
            thread_ids,
        } = threads;

        // Sofort aus Liste und Suchtreffern und zurück zur Übersicht: Ein
        // Gespräch, das nach dem Archivieren noch offen steht, wirkt wie ein
        // nicht angekommener Klick.
        if let Some(result) = self.search_result.as_mut() {
            result.hits.retain(|hits| {
                !(hits.folder_id == folder_id && thread_ids.contains(&hits.row.thread_id))
            });
        }
        let rows = self.take_out_rows(&folder_id, &thread_ids);
        let text = match (target.clone(), thread_ids.len()) {
            (FolderRole::Archive, 1) => "Archiviert".to_owned(),
            (FolderRole::Archive, n) => format!("{n} archiviert"),
            (_, 1) => "In den Papierkorb gelegt".to_owned(),
            (_, n) => format!("{n} in den Papierkorb gelegt"),
        };
        self.hint = None;
        let state = self.start_last(rows, text, thread_ids.len());
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                core.put_threads_away(folder_id, thread_ids, target)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| this.last_acknowledged(state, result, window, cx),
        );
    }

    /// Schlummert `target` — ohne Ziel die Auswahl oder, ohne Auswahl, das
    /// offene Gespräch.
    pub(crate) fn snooze_until(
        &mut self,
        until: i64,
        when: String,
        target: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let selection = self.selection_in_list();
        let (folder_id, thread_ids) = if let Some(target) = target {
            (target.folder_id, target.thread_ids)
        } else if !selection.is_empty() {
            match self.selected_folder.clone() {
                Some(folder) => (folder, selection),
                None => return,
            }
        } else {
            match self.thread_reference() {
                Some((_, folder, thread)) => (folder, vec![thread]),
                None => {
                    self.hint = Some("Erst ein Gespräch wählen.".to_owned());
                    cx.notify();
                    return;
                }
            }
        };
        self.filing.calendar = None;
        self.filing.calendar_target = None;

        let rows = self.take_out_rows(&folder_id, &thread_ids);
        let text = match thread_ids.len() {
            1 => format!("Schlummert bis {when}"),
            n => format!("{n} schlummern bis {when}"),
        };
        self.hint = None;
        let state = self.start_last(rows, text, thread_ids.len());
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                core.snooze(folder_id, thread_ids, until)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| this.last_acknowledged(state, result, window, cx),
        );
    }

    fn start_last(&mut self, rows: Vec<ThreadSummary>, text: String, requested: usize) -> u64 {
        self.filing.last_state += 1;
        self.filing.latest = Some(Latest {
            receipt: None,
            rows,
            text,
            requested,
        });
        self.filing._hide = None;
        self.filing.last_state
    }

    /// Die Antwort des Kerns auf Verschieben oder Schlummern.
    fn last_acknowledged(
        &mut self,
        state: u64,
        result: Result<MoveReceipt, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.filing.last_state == state;
        match result {
            Ok(receipt) => {
                if !current {
                    return;
                }
                if let Some(latest) = self.filing.latest.as_mut() {
                    // The core skips what is gone already: „2 von 3 …“.
                    latest.text = crate::multi_select::partial_text(
                        &latest.text,
                        receipt.threads as usize,
                        latest.requested,
                    );
                    if receipt.without_id > 0 {
                        latest.text.push_str(&format!(
                            " ({} ohne Message-ID lassen sich nicht zurückholen)",
                            receipt.without_id
                        ));
                    }
                    latest.receipt = Some(receipt);
                }
                // Die Zahlen in der Seitenleiste: Ungelesenes ist umgezogen.
                self.refresh_folders(window, cx);
                let clock = cx.background_executor().timer(UNDO_VISIBLE);
                self.filing._hide = Some(cx.spawn_in(window, async move |this, cx| {
                    clock.await;
                    this.update(cx, |this, cx| {
                        if this.filing.last_state == state {
                            this.filing.latest = None;
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
            Err(reason) => {
                tracing::warn!(%reason, "Verschieben oder Schlummern fehlgeschlagen");
                self.hint = Some(reason);
                if current {
                    self.filing.latest = None;
                }
                // Was lokal schon weg war, bringt die Liste aus dem Bestand zurück.
                self.reload_list(window, cx);
            }
        }
        cx.notify();
    }

    /// Strg+Z oder der Knopf: den letzten Umzug zurücknehmen.
    pub(crate) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some(latest) = self.filing.latest.take_if(|z| z.receipt.is_some()) else {
            return;
        };
        let Some(receipt) = latest.receipt else {
            return;
        };
        self.filing._hide = None;
        self.filing.last_state += 1;

        if self.selected_folder.as_deref() == Some(receipt.from_folder_id.as_str()) {
            for row in latest.rows {
                if !self.threads.iter().any(|z| z.thread_id == row.thread_id) {
                    self.threads.push(row);
                }
            }
            self.list_options.sort_into(&mut self.threads);
        }
        self.hint = None;
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                core.undo_move(receipt)
                    .await
                    .map_err(|error| error.to_string())
            },
            |this, result, window, cx| {
                if let Err(reason) = result {
                    tracing::warn!(%reason, "Rückgängig fehlgeschlagen");
                    this.hint = Some(reason);
                }
                // Die Zurückgeholten tragen beim Server neue Kennungen.
                this.reload_list(window, cx);
                this.refresh_folders(window, cx);
            },
        );
    }

    /// Unter der Liste: „Verschoben nach … · Rückgängig".
    pub(crate) fn undo_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let latest = self.filing.latest.as_ref()?;
        let ready = latest.receipt.is_some();
        let theme = cx.theme();
        Some(
            h_flex()
                .id("rueckgaengig-leiste")
                .flex_shrink_0()
                .mx_3()
                .my_2()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .rounded_md()
                .bg(theme.foreground)
                .text_color(theme.background)
                .text_sm()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(latest.text.clone()),
                )
                .child(
                    Button::new("rueckgaengig")
                        .ghost()
                        .xsmall()
                        .icon(Symbol::Undo2)
                        .label("Rückgängig")
                        .text_color(theme.background)
                        .disabled(!ready)
                        .tooltip(concat!("Rückgängig (", shortcut!("Z"), ")"))
                        .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
                )
                .child(
                    Button::new("rueckgaengig-schliessen")
                        .ghost()
                        .xsmall()
                        .icon(Symbol::X)
                        .text_color(theme.background)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.filing.latest = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// Der Knopf mit dem Schlummern-Menü. Die Zeiten werden beim Öffnen
    /// gerechnet, nicht beim Zeichnen — ein Fenster steht auch über Nacht.
    pub(crate) fn snooze_button(
        &self,
        id: &'static str,
        with_text: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mailbox = cx.entity().downgrade();
        let button = Button::new(id)
            .ghost()
            .small()
            .icon(Symbol::AlarmClock)
            .tooltip("Schlummern");
        let button = if with_text {
            button.label("Schlummern")
        } else {
            button
        };
        button.dropdown_menu(move |menu, _window, _cx| snooze_entries(menu, mailbox.clone(), None))
    }

    fn open_calendar(&mut self, target: Option<Target>, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        self.filing.calendar = today.with_day(1);
        self.filing.calendar_day = None;
        self.filing.calendar_target = target;
        cx.notify();
    }

    /// Der Kalender, solange „Datum wählen…" offen ist. Eigener statt des
    /// Datumswählers aus gpui-kit: Der kennt kein Deutsch und beginnt die
    /// Woche am Sonntag.
    pub(crate) fn calendar_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let month = self.filing.calendar?;
        let day = self.filing.calendar_day;
        let until = day.and_then(at_eight);
        let now = Local::now();
        let valid = until.is_some_and(|until| until > now);
        let today = now.date_naive();
        let theme = cx.theme();

        let mut grid = v_flex().gap_0p5().child(h_flex().children(
            ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map(|name| {
                div()
                    .flex_1()
                    .text_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(name)
            }),
        ));
        for week in calendar_weeks(month) {
            let mut strip = h_flex();
            for date in week {
                let in_month = date.month() == month.month();
                let past = date < today;
                let chosen = day == Some(date);
                let field = div()
                    .id(("kalendertag", date.num_days_from_ce() as usize))
                    .flex_1()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_sm()
                    .when(!in_month || past, |field| {
                        field.text_color(theme.muted_foreground.opacity(0.5))
                    })
                    .when(date == today && !chosen, |field| {
                        field.border_1().border_color(theme.border)
                    })
                    .when(chosen, |field| {
                        field.bg(theme.primary).text_color(theme.primary_foreground)
                    })
                    .when(!past && !chosen, |field| {
                        field
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.list_hover))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.filing.calendar_day = Some(date);
                                cx.notify();
                            }))
                    })
                    .child(date.day().to_string());
                strip = strip.child(field);
            }
            grid = grid.child(strip);
        }

        let paging = |id: &'static str, symbol: Symbol, by: i32, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(symbol)
                .disabled(by < 0 && month <= today.with_day(1).unwrap_or(today))
                .on_click(cx.listener(move |this, _, _window, cx| {
                    if let Some(month) = this.filing.calendar {
                        this.filing.calendar = shift_month(month, by);
                        cx.notify();
                    }
                }))
        };

        Some(
            v_flex()
                .flex_shrink_0()
                .px_3()
                .py_2()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(Icon::new(Symbol::AlarmClock).small())
                        .child(div().flex_1().text_sm().child("Schlummern bis"))
                        .child(paging("monat-zurueck", Symbol::ChevronLeft, -1, cx))
                        .child(
                            div()
                                .w(px(120.0))
                                .text_center()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} {}", month_name(month.month()), month.year())),
                        )
                        .child(paging("monat-vor", Symbol::ChevronRight, 1, cx)),
                )
                .child(grid)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().min_w_0().text_sm().child(match until {
                            Some(until) => when_readable(until, now),
                            None => "Tag wählen".to_owned(),
                        }))
                        .child(
                            Button::new("kalender-abbrechen")
                                .ghost()
                                .small()
                                .label("Abbrechen")
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.filing.calendar = None;
                                    this.filing.calendar_target = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("kalender-ok")
                                .primary()
                                .small()
                                .label("Schlummern")
                                .disabled(!valid)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(until) = until {
                                        let target = this.filing.calendar_target.clone();
                                        this.snooze_until(
                                            until.timestamp_millis(),
                                            when_readable(until, Local::now()),
                                            target,
                                            window,
                                            cx,
                                        );
                                    }
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Die Einträge des Schlummern-Menüs — am Knopf (`target: None`: Auswahl
/// oder offenes Gespräch) und im Kontextmenü einer Zeile. Die Zeiten werden
/// beim Öffnen gerechnet, nicht beim Zeichnen — ein Fenster steht auch über
/// Nacht.
pub(crate) fn snooze_entries(
    mut menu: PopupMenu,
    mailbox: WeakEntity<Mailbox>,
    target: Option<Target>,
) -> PopupMenu {
    for suggestion in suggestions(Local::now()) {
        let (mailbox, target) = (mailbox.clone(), target.clone());
        let (until, when) = (suggestion.until, suggestion.when.clone());
        menu = menu.item(
            PopupMenuItem::new(format!("{}  ·  {}", suggestion.name, suggestion.when)).on_click(
                move |_, window, cx| {
                    mailbox
                        .update(cx, |this, cx| {
                            this.snooze_until(until, when.clone(), target.clone(), window, cx)
                        })
                        .ok();
                },
            ),
        );
    }
    let (calendar, calendar_target) = (mailbox.clone(), target.clone());
    menu = menu.separator().item(
        PopupMenuItem::new("Datum wählen…")
            .icon(Symbol::CalendarDays)
            .on_click(move |_, _window, cx| {
                calendar
                    .update(cx, |this, cx| {
                        this.open_calendar(calendar_target.clone(), cx)
                    })
                    .ok();
            }),
    );
    if cfg!(feature = "test-support") {
        menu = menu
            .separator()
            .item(
                PopupMenuItem::new("In einer Minute (Test)").on_click(move |_, window, cx| {
                    let until = Local::now() + chrono::Duration::minutes(1);
                    mailbox
                        .update(cx, |this, cx| {
                            this.snooze_until(
                                until.timestamp_millis(),
                                until.format("%H:%M").to_string(),
                                target.clone(),
                                window,
                                cx,
                            )
                        })
                        .ok();
                }),
            );
    }
    menu
}

fn month_name(month: u32) -> &'static str {
    [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ]
    .get(month.saturating_sub(1) as usize)
    .copied()
    .unwrap_or("")
}

fn shift_month(first_one: NaiveDate, by: i32) -> Option<NaiveDate> {
    let counter = first_one.year() * 12 + first_one.month0() as i32 + by;
    NaiveDate::from_ymd_opt(counter.div_euclid(12), counter.rem_euclid(12) as u32 + 1, 1)
}

/// Die Wochen, die einen Monat zeigen, Montag zuerst — mit den Tagen davor
/// und danach, damit jede Reihe voll ist.
fn calendar_weeks(first_one: NaiveDate) -> Vec<[NaiveDate; 7]> {
    let start = first_one - Days::new(u64::from(first_one.weekday().num_days_from_monday()));
    let mut weeks = Vec::new();
    let mut monday = start;
    while monday.month() == first_one.month() || monday < first_one {
        let mut week = [monday; 7];
        for (position, day) in week.iter_mut().enumerate() {
            *day = monday + Days::new(position as u64);
        }
        weeks.push(week);
        monday = monday + Days::new(7);
    }
    weeks
}

/// Eine feste Schlummerzeit im Menü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub name: &'static str,
    pub when: String,
    pub until: i64,
}

/// Wochentag kurz, deutsch — chrono kennt nur Englisch.
fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Mo",
        Weekday::Tue => "Di",
        Weekday::Wed => "Mi",
        Weekday::Thu => "Do",
        Weekday::Fri => "Fr",
        Weekday::Sat => "Sa",
        Weekday::Sun => "So",
    }
}

/// „heute 18:00", „morgen 08:00", „Mo 22.12. 08:00".
fn when_readable<Tz: TimeZone>(until: DateTime<Tz>, now: DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let days = (until.date_naive() - now.date_naive()).num_days();
    let time_of_day = until.format("%H:%M");
    match days {
        0 => format!("heute {time_of_day}"),
        1 => format!("morgen {time_of_day}"),
        _ => format!(
            "{} {} {time_of_day}",
            weekday(until.weekday()),
            until.format("%d.%m.")
        ),
    }
}

/// 08:00 Ortszeit an diesem Tag. Fällt die Uhrzeit in eine Zeitumstellung,
/// gilt die frühere der beiden.
fn at_eight(day: NaiveDate) -> Option<DateTime<Local>> {
    by(day, 8, &Local)
}

fn by<Tz: TimeZone>(day: NaiveDate, hour: u32, zone: &Tz) -> Option<DateTime<Tz>> {
    zone.from_local_datetime(&day.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?))
        .earliest()
}

/// Die festen Zeiten:
/// - **Heute Abend** 18:00 — nur bis 17:00, sonst lohnt es nicht.
/// - **Morgen früh** 08:00.
/// - **Nächste Woche** Montag 08:00 (auch an einem Montag: der nächste).
pub(crate) fn suggestions<Tz: TimeZone>(now: DateTime<Tz>) -> Vec<Suggestion>
where
    Tz::Offset: std::fmt::Display,
{
    let zone = now.timezone();
    let today = now.date_naive();
    let mut list = Vec::new();
    let mut also = |name: &'static str, until: Option<DateTime<Tz>>| {
        // Sonntags ist „nächste Woche" morgen früh — dann nur einmal.
        if let Some(until) = until.filter(|until| *until > now)
            && !list
                .iter()
                .any(|v: &Suggestion| v.until == until.timestamp_millis())
        {
            list.push(Suggestion {
                name,
                when: when_readable(until.clone(), now.clone()),
                until: until.timestamp_millis(),
            });
        }
    };
    if now.hour() < 17 {
        also("Heute Abend", by(today, 18, &zone));
    }
    also("Morgen früh", by(today + Days::new(1), 8, &zone));
    let until_monday = 7 - u64::from(today.weekday().num_days_from_monday());
    also(
        "Nächste Woche",
        by(today + Days::new(until_monday), 8, &zone),
    );
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` bringt ein eigenes `test`-Makro mit — wie in main.rs.
    use chrono::FixedOffset;
    use core::prelude::v1::test;

    fn time(text: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(text).unwrap()
    }

    #[test]
    fn filing_stays_within_the_same_account() {
        assert!(may_file("a/INBOX", "a/Archiv/2026"));
        assert!(!may_file("a/INBOX", "a/INBOX"));
        assert!(!may_file("a/INBOX", "b/INBOX"));
    }

    #[test]
    fn the_calendar_starts_on_monday_and_shows_whole_weeks() {
        let december = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let weeks = calendar_weeks(december);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0][0], NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        assert_eq!(weeks[4][6], NaiveDate::from_ymd_opt(2027, 1, 3).unwrap());
        // Ein Monat, der am Montag beginnt, hat keine Woche davor.
        let march = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
        assert_eq!(calendar_weeks(march)[0][0], march);
        assert_eq!(
            shift_month(december, 1),
            NaiveDate::from_ymd_opt(2027, 1, 1)
        );
        assert_eq!(
            shift_month(december, -12),
            NaiveDate::from_ymd_opt(2025, 12, 1)
        );
        assert_eq!(month_name(3), "März");
    }

    #[test]
    fn in_the_morning_there_is_this_evening() {
        // Dienstag, 15.12.2026, 10:30
        let list = suggestions(time("2026-12-15T10:30:00+01:00"));
        let names: Vec<_> = list.iter().map(|v| (v.name, v.when.as_str())).collect();
        assert_eq!(
            names,
            [
                ("Heute Abend", "heute 18:00"),
                ("Morgen früh", "morgen 08:00"),
                ("Nächste Woche", "Mo 21.12. 08:00"),
            ]
        );
        assert_eq!(
            list[0].until,
            time("2026-12-15T18:00:00+01:00").timestamp_millis()
        );
    }

    #[test]
    fn not_tonight_in_the_evening_and_next_monday_on_mondays() {
        // Montag, 21.12.2026, 17:05
        let list = suggestions(time("2026-12-21T17:05:00+01:00"));
        assert_eq!(
            list.iter().map(|v| v.name).collect::<Vec<_>>(),
            ["Morgen früh", "Nächste Woche"]
        );
        assert_eq!(list[1].when, "Mo 28.12. 08:00");
    }

    #[test]
    fn on_sundays_next_week_is_tomorrow_morning_and_shows_only_once() {
        // Sonntag, 20.12.2026, 09:00 — der Montag ist morgen.
        let list = suggestions(time("2026-12-20T09:00:00+01:00"));
        assert_eq!(
            list.iter()
                .map(|v| (v.name, v.when.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Heute Abend", "heute 18:00"),
                ("Morgen früh", "morgen 08:00")
            ]
        );
    }

    #[test]
    fn across_the_clock_change_it_stays_eight_oclock() {
        // Freitag vor der Umstellung auf Sommerzeit (29.03.2026).
        let zone = chrono_tz_berlin();
        let now = zone
            .from_local_datetime(
                &NaiveDate::from_ymd_opt(2026, 3, 27)
                    .unwrap()
                    .and_hms_opt(20, 0, 0)
                    .unwrap(),
            )
            .unwrap();
        let week = suggestions(now)
            .into_iter()
            .find(|v| v.name == "Nächste Woche")
            .unwrap();
        // Montag, 30.03.2026, 08:00 Sommerzeit = 06:00 UTC.
        assert_eq!(
            week.until,
            time("2026-03-30T06:00:00+00:00").timestamp_millis()
        );
    }

    /// Berlin ohne Zeitzonendatenbank: Winterzeit +1, ab dem letzten
    /// Märzsonntag 02:00 UTC+1 Sommerzeit +2 — genug für den Test.
    fn chrono_tz_berlin() -> Berlin {
        Berlin
    }

    #[derive(Clone, Copy, Debug)]
    struct Berlin;

    impl TimeZone for Berlin {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Berlin
        }
        fn offset_from_local_date(&self, _: &NaiveDate) -> chrono::LocalResult<FixedOffset> {
            unimplemented!()
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::LocalResult<FixedOffset> {
            let switch = NaiveDate::from_ymd_opt(2026, 3, 29)
                .unwrap()
                .and_hms_opt(2, 0, 0)
                .unwrap();
            let hours = if *local < switch { 1 } else { 2 };
            chrono::LocalResult::Single(FixedOffset::east_opt(hours * 3600).unwrap())
        }
        fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
            unimplemented!()
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
            let switch = NaiveDate::from_ymd_opt(2026, 3, 29)
                .unwrap()
                .and_hms_opt(1, 0, 0)
                .unwrap();
            let hours = if *utc < switch { 1 } else { 2 };
            FixedOffset::east_opt(hours * 3600).unwrap()
        }
    }
}
