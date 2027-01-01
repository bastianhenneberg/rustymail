//! Dragging and snoozing in the conversation list.
//!
//! - **Selection:** Ctrl-click adds a conversation or takes it out,
//!   Shift-click selects the range from the one clicked last. An ordinary
//!   click opens as before and clears the selection.
//! - **Dragging:** a row — or the whole selection, if the row belongs to
//!   it — can be dragged onto a folder in the sidebar. The folder lights up
//!   while something hovers over it.
//! - **Undo:** after the drop, "Verschoben nach … · Rückgängig" is shown
//!   below the list; Ctrl+Z does the same. The rows come back right away,
//!   the core fetches the messages back at the server.
//! - **Snooze:** a menu with fixed times and a calendar. The UI computes
//!   the times in the machine's local time, with summer and winter time;
//!   the core only gets the point in time.

use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Weekday};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{FolderInfo, FolderRole, MoveReceipt, RefusedMoves, ThreadSummary};

use crate::context_menu::Target;
use crate::timeline::{month_name, weekday_short};
use crate::{LINE_HEIGHT, Mailbox, Symbol};

/// How long "Rückgängig" stays below the list.
const UNDO_VISIBLE: Duration = Duration::from_secs(15);

/// Another folder of the same account (`<account>/<path>`).
pub(crate) fn may_file(from: &str, after: &str) -> bool {
    let account = |id: &str| id.split_once('/').map(|(account, _)| account.to_owned());
    from != after && account(from) == account(after)
}

/// What travels along while dragging.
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

/// The image at the mouse pointer while dragging.
pub(crate) struct DragImage {
    label: SharedString,
    symbol: Symbol,
    /// Where in the row it was grabbed. GPUI places the image so that this
    /// point stays under the pointer — without compensating, it would hang
    /// out of the list to the left.
    handle: Point<Pixels>,
}

impl DragImage {
    pub(crate) fn for_drag(dragged: &Dragged, handle: Point<Pixels>) -> Self {
        Self::new(dragged.label.clone(), Symbol::Mail, handle)
    }

    pub(crate) fn new(label: SharedString, symbol: Symbol, handle: Point<Pixels>) -> Self {
        Self {
            label,
            symbol,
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
                    .child(Icon::new(self.symbol).small())
                    .child(div().truncate().child(self.label.clone())),
            )
    }
}

/// What "Rückgängig" needs from the core's answer.
enum WayBack {
    /// One per target folder, all from the same one; never empty.
    Moves(Vec<MoveReceipt>),
    /// Deleted drafts, by id, and their folder.
    Drafts {
        folder_id: String,
        draft_ids: Vec<String>,
    },
}

impl WayBack {
    /// The folder the rows come back to.
    fn folder_id(&self) -> Option<&str> {
        match self {
            Self::Moves(receipts) => receipts
                .first()
                .map(|receipt| receipt.from_folder_id.as_str()),
            Self::Drafts { folder_id, .. } => Some(folder_id),
        }
    }

    async fn go(self, core: &mail_core::Core) -> Result<(), String> {
        match self {
            Self::Moves(receipts) => {
                // One that cannot come back does not hold up the others.
                let mut outcome = Ok(());
                for receipt in receipts {
                    if let Err(error) = core.undo_move(receipt).await {
                        outcome = outcome.and(Err(error.to_string()));
                    }
                }
                outcome
            }
            Self::Drafts {
                folder_id,
                draft_ids,
            } => core
                .restore_drafts(folder_id, draft_ids)
                .await
                .map_err(|error| error.to_string()),
        }
    }
}

/// The latest move, as long as it can be undone.
pub(crate) struct Latest {
    /// Comes with the core's answer; until then "Rückgängig" is off.
    way_back: Option<WayBack>,
    /// The rows as they stood before — on undo they come back right away,
    /// not only after the sync.
    taken_out: TakenOut,
    text: String,
    /// The conversations asked for; the receipts may count fewer.
    thread_ids: Vec<String>,
}

/// One target folder of a move and the conversations that go there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub to_folder_id: String,
    pub name: String,
    pub thread_ids: Vec<String>,
}

/// Rows taken out of the list, and where the list stood before.
#[derive(Default)]
struct TakenOut {
    rows: Vec<ThreadSummary>,
    /// The row at the top edge, and how much of it was scrolled away.
    top: Option<(String, f32)>,
}

/// Where the list stands (pixels from its start) once the rows marked in
/// `gone` have left it: what stays in sight does not move, and the first row
/// after a removed block takes the place of the block — also when the block
/// began above the visible part (#2002).
fn top_after_removal(top: f32, gone: &[bool]) -> f32 {
    let first = (top / LINE_HEIGHT) as usize;
    let above = gone.iter().take(first).filter(|gone| **gone).count();
    // Half a row at the edge that is gone leaves no half row behind.
    let top = match gone.get(first) {
        Some(true) => first as f32 * LINE_HEIGHT,
        _ => top,
    };
    top - above as f32 * LINE_HEIGHT
}

/// The conversations that stayed although they were asked for: all of a part
/// that failed, and of one that stopped halfway those from there on.
fn stayed(parts: &[Part], results: &[Result<MoveReceipt, String>]) -> Vec<String> {
    parts
        .iter()
        .zip(results)
        .flat_map(|(part, result)| {
            let moved = match result {
                Err(_) => 0,
                Ok(receipt) if receipt.failure.is_some() => receipt.threads as usize,
                Ok(_) => part.thread_ids.len(),
            };
            part.thread_ids.iter().skip(moved).cloned()
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct Drag {
    /// Selected conversations (thread ids) of the folder shown.
    pub(crate) selection: Vec<String>,
    /// Where a Shift-click starts the range.
    pub(crate) anchor: Option<String>,
    latest: Option<Latest>,
    /// Steps the core has not answered yet: number, folder, conversations.
    /// The store may still have them, the list does not show them again.
    leaving: Vec<(u64, String, Vec<String>)>,
    /// Moves and deletes the server refused, each with its sentence. Stays
    /// until the person tries again or closes it.
    refused: Vec<(String, RefusedMoves)>,
    last_state: u64,
    _hide: Option<Task<()>>,
    /// The month the calendar for "Datum wählen…" shows (its first day),
    /// while it is open.
    calendar: Option<NaiveDate>,
    calendar_day: Option<NaiveDate>,
    /// What the calendar snoozes; `None`: the selection or the open conversation.
    calendar_target: Option<Target>,
}

impl Mailbox {
    /// A click on a row of the conversation list.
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

    /// The selection, as far as it is in the folder shown, in list order.
    pub(crate) fn selection_in_list(&self) -> Vec<String> {
        self.threads
            .iter()
            .filter(|row| self.is_selected(&row.thread_id))
            .map(|row| row.thread_id.clone())
            .collect()
    }

    /// What a row takes along when dragged: the selection, if the row belongs
    /// to it, otherwise only itself — the same choice as for the right-click.
    pub(crate) fn dragged_for(&self, position: usize) -> Option<Dragged> {
        let Target {
            folder_id,
            thread_ids,
        } = self.target_row(position)?;
        // A draft is no conversation: no folder could take it.
        if self.is_drafts(&folder_id) {
            return None;
        }
        let row = self.threads.get(position)?;
        let label = match thread_ids.len() {
            1 => row.subject.clone(),
            n => mail_texts::thread_count(n as u64),
        };
        Some(Dragged {
            folder_id,
            thread_ids,
            label: label.into(),
        })
    }

    /// Makes a folder row of the sidebar a drop target. Not for the folder
    /// being dragged from, not for those of another account (the core moves
    /// nothing there) and not for "Schlummern": that needs a time, and the
    /// snooze menu gives it.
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

    /// Pixels from the start of the list to its top edge in sight.
    fn list_top(&self) -> f32 {
        -f32::from(self.list_scroll.0.borrow().base_handle.offset().y)
    }

    fn set_list_top(&self, top: f32) {
        let handle = &self.list_scroll.0.borrow().base_handle;
        handle.set_offset(point(handle.offset().x, px(-top)));
    }

    /// Is this row of the folder shown on its way out?
    pub(crate) fn is_leaving(&self, thread_id: &str) -> bool {
        self.filing.leaving.iter().any(|(_, folder_id, ids)| {
            self.selected_folder.as_ref() == Some(folder_id) && ids.iter().any(|id| id == thread_id)
        })
    }

    /// Takes the rows out of the list right away and returns them.
    fn take_out_rows(&mut self, folder_id: &str, thread_ids: &[String]) -> TakenOut {
        let mut out = TakenOut::default();
        if self.selected_folder.as_deref() == Some(folder_id) {
            let top = self.list_top();
            let first = (top / LINE_HEIGHT) as usize;
            out.top = self
                .threads
                .get(first)
                .map(|row| (row.thread_id.clone(), top - first as f32 * LINE_HEIGHT));
            let gone: Vec<bool> = self
                .threads
                .iter()
                .map(|row| thread_ids.contains(&row.thread_id))
                .collect();
            self.set_list_top(top_after_removal(top, &gone));
            let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.threads)
                .into_iter()
                .partition(|row| thread_ids.contains(&row.thread_id));
            self.threads = stay;
            out.rows = gone;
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
        self.folder_review_left(folder_id, thread_ids);
        out
    }

    /// Moves conversations into a folder — dropped after dragging or via the
    /// context menu.
    pub(crate) fn file(
        &mut self,
        dragged: Target,
        after: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let part = Part {
            to_folder_id: after,
            name,
            thread_ids: dragged.thread_ids,
        };
        self.file_parts(dragged.folder_id, vec![part], window, cx);
    }

    /// Moves conversations from one folder into several others, as one step:
    /// one notice, and one "Rückgängig" that brings all of them back. A part
    /// that fails does not stop the others.
    pub(crate) fn file_parts(
        &mut self,
        folder_id: String,
        parts: Vec<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let thread_ids: Vec<String> = parts
            .iter()
            .flat_map(|part| part.thread_ids.iter().cloned())
            .collect();
        let count = thread_ids.len() as u64;
        let text = match parts.as_slice() {
            [] => return,
            [part] => mail_texts::moved_to_folder(count, &part.name),
            several => mail_texts::moved_to_folders(count, several.len() as u64),
        };
        let taken_out = self.take_out_rows(&folder_id, &thread_ids);
        self.folder_review_moved(&folder_id, &parts);
        self.hint = None;
        let state = self.start_last(&folder_id, taken_out, text, thread_ids);
        cx.notify();

        let from = folder_id.clone();
        let moves = parts
            .iter()
            .map(|part| (part.to_folder_id.clone(), part.thread_ids.clone()))
            .collect();
        self.in_core(
            window,
            cx,
            async move {
                core.move_threads_apart(from, moves)
                    .await
                    .into_iter()
                    .map(|result| result.map_err(|error| error.to_string()))
                    .collect::<Vec<_>>()
            },
            move |this, results, window, cx| {
                this.folder_review_reopen(&folder_id, &stayed(&parts, &results));
                this.last_acknowledged(state, results, window, cx)
            },
        );
    }

    /// Conversations into the archive or the trash — with undo. The core
    /// finds the folder (`put_threads_away`): first by the role the server
    /// names, then by the name.
    ///
    /// If the open conversation is not among them, it stays open.
    pub(crate) fn clear_away(
        &mut self,
        target: FolderRole,
        threads: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_drafts(&threads.folder_id) {
            // The menus offer nothing but deleting there.
            if target == FolderRole::Trash {
                self.delete_drafts(threads, window, cx);
            }
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let Target {
            folder_id,
            thread_ids,
        } = threads;

        // Out of the list and the search hits right away, and back to the
        // overview: a conversation that is still open after archiving looks
        // like a click that did not arrive.
        if let Some(result) = self.search_result.as_mut() {
            result.hits.retain(|hits| {
                !(hits.folder_id == folder_id && thread_ids.contains(&hits.row.thread_id))
            });
        }
        let taken_out = self.take_out_rows(&folder_id, &thread_ids);
        let count = thread_ids.len() as u64;
        let text = match target {
            FolderRole::Archive => mail_texts::archived_desktop(count),
            _ => mail_texts::put_in_trash(count),
        };
        self.hint = None;
        let state = self.start_last(&folder_id, taken_out, text, thread_ids.clone());
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                core.put_threads_away(folder_id, thread_ids, target)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| this.last_acknowledged(state, vec![result], window, cx),
        );
    }

    /// Rows of "Entwürfe": they are drafts, not conversations, so nothing can
    /// be moved into the trash. They are gone at the server too, with undo.
    fn delete_drafts(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        // One of them is open: what is in the form belongs to it, otherwise
        // undo would bring back less than was there.
        if target.thread_ids.iter().any(|id| self.row_is_form(id))
            && !self.close_compose(window, cx)
        {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let Target {
            folder_id,
            thread_ids,
        } = target;
        if let Some(result) = self.search_result.as_mut() {
            result.hits.retain(|hits| {
                !(hits.folder_id == folder_id && thread_ids.contains(&hits.row.thread_id))
            });
        }
        let taken_out = self.take_out_rows(&folder_id, &thread_ids);
        let text = mail_texts::drafts_deleted(thread_ids.len() as u64);
        self.hint = None;
        let state = self.start_last(&folder_id, taken_out, text, thread_ids.clone());
        cx.notify();

        let asked = folder_id.clone();
        self.in_core(
            window,
            cx,
            async move { core.discard_drafts(asked, thread_ids).await },
            move |this, results, window, cx| {
                let mut draft_ids = Vec::new();
                let mut failure = None;
                for result in results {
                    match result {
                        Ok(id) => draft_ids.push(id),
                        Err(error) => {
                            tracing::warn!(%error, "draft not deleted");
                            failure.get_or_insert(error.to_string());
                        }
                    }
                }
                let deleted = draft_ids.len();
                let way_back = (deleted > 0).then_some(WayBack::Drafts {
                    folder_id,
                    draft_ids,
                });
                this.settle_last(state, way_back, deleted, 0, failure, window, cx);
            },
        );
    }

    /// Snoozes `target` — without a target the selection or, without a
    /// selection, the open conversation.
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
                    self.hint = Some(mail_texts::pick_conversation_first().to_owned());
                    cx.notify();
                    return;
                }
            }
        };
        self.filing.calendar = None;
        self.filing.calendar_target = None;

        let taken_out = self.take_out_rows(&folder_id, &thread_ids);
        let text = mail_texts::snoozed_until_notice(thread_ids.len() as u64, &when);
        self.hint = None;
        let state = self.start_last(&folder_id, taken_out, text, thread_ids.clone());
        cx.notify();

        self.in_core(
            window,
            cx,
            async move {
                core.snooze(folder_id, thread_ids, until)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |this, result, window, cx| this.last_acknowledged(state, vec![result], window, cx),
        );
    }

    fn start_last(
        &mut self,
        folder_id: &str,
        taken_out: TakenOut,
        text: String,
        thread_ids: Vec<String>,
    ) -> u64 {
        self.filing.last_state += 1;
        self.filing.leaving.push((
            self.filing.last_state,
            folder_id.to_owned(),
            thread_ids.clone(),
        ));
        self.filing.latest = Some(Latest {
            way_back: None,
            taken_out,
            text,
            thread_ids,
        });
        self.filing._hide = None;
        self.filing.last_state
    }

    /// The core's answer to a move or a snooze, one result per target folder.
    fn last_acknowledged(
        &mut self,
        state: u64,
        results: Vec<Result<MoveReceipt, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut receipts = Vec::new();
        let mut failure = None;
        for result in results {
            match result {
                Ok(receipt) => {
                    if let Some(reason) = receipt.failure.clone() {
                        failure.get_or_insert(reason);
                    }
                    receipts.push(receipt);
                }
                Err(reason) => {
                    tracing::warn!(%reason, "move or snooze failed");
                    failure.get_or_insert(reason);
                }
            }
        }
        let moved = receipts
            .iter()
            .map(|receipt| receipt.threads as usize)
            .sum();
        let without_id = receipts
            .iter()
            .map(|receipt| u64::from(receipt.without_id))
            .sum();
        let way_back = (!receipts.is_empty()).then_some(WayBack::Moves(receipts));
        self.settle_last(state, way_back, moved, without_id, failure, window, cx);
    }

    /// The core is done with step `state`: `done` rows are gone, `way_back`
    /// undoes that (`None`: nothing happened).
    #[allow(clippy::too_many_arguments)]
    fn settle_last(
        &mut self,
        state: u64,
        way_back: Option<WayBack>,
        done: usize,
        without_id: u64,
        failure: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filing.leaving.retain(|(step, ..)| *step != state);
        if let Some(reason) = failure {
            // What was already gone locally, the list brings back from the
            // store. What did move, the notice below counts and undoes.
            self.hint = Some(reason);
            self.reload_list(window, cx);
        }
        if self.filing.last_state == state {
            if way_back.is_none() {
                self.filing.latest = None;
            } else {
                if let Some(latest) = self.filing.latest.as_mut() {
                    // The core skips what is gone already: „2 von 3 …“.
                    latest.text = crate::multi_select::partial_text(
                        &latest.text,
                        done,
                        latest.thread_ids.len(),
                    );
                    if without_id > 0 {
                        latest
                            .text
                            .push_str(&mail_texts::without_message_id_not_undoable(without_id));
                    }
                    latest.way_back = way_back;
                }
                // The counts in the sidebar: unread mail has moved.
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
        }
        cx.notify();
    }

    /// Ctrl+Z or the button: undo the latest move.
    pub(crate) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let Some(latest) = self.filing.latest.take_if(|z| z.way_back.is_some()) else {
            return;
        };
        let Some(way_back) = latest.way_back else {
            return;
        };
        let Some(from) = way_back.folder_id().map(str::to_owned) else {
            return;
        };
        self.filing._hide = None;
        self.filing.last_state += 1;

        self.folder_review_reopen(&from, &latest.thread_ids);
        if self.selected_folder.as_deref() == Some(from.as_str()) {
            for row in latest.taken_out.rows {
                if !self.threads.iter().any(|z| z.thread_id == row.thread_id) {
                    self.threads.push(row);
                }
            }
            self.list_options.sort_into(&mut self.threads);
            // Back to where one was, not only the rows.
            if let Some((id, rest)) = latest.taken_out.top
                && let Some(position) = self.threads.iter().position(|z| z.thread_id == id)
            {
                self.set_list_top(position as f32 * LINE_HEIGHT + rest);
            }
        }
        self.hint = None;
        cx.notify();

        self.in_core(
            window,
            cx,
            async move { way_back.go(&core).await },
            |this, result, window, cx| {
                if let Err(reason) = result {
                    tracing::warn!(%reason, "undo failed");
                    this.hint = Some(reason);
                }
                // The restored ones carry new ids at the server.
                this.reload_list(window, cx);
                this.refresh_folders(window, cx);
            },
        );
    }

    /// The trash is being emptied: what was deleted into it a moment ago
    /// cannot be brought back any more, so "Rückgängig" must not offer it.
    pub(crate) fn forget_undo_from(&mut self, trash: &str) {
        let latest = self.filing.latest.as_ref();
        if let Some(WayBack::Moves(receipts)) = latest.and_then(|latest| latest.way_back.as_ref())
            && receipts.iter().any(|receipt| receipt.to_folder_id == trash)
        {
            self.filing.latest = None;
        }
    }

    /// Below the list: "Verschoben nach … · Rückgängig".
    pub(crate) fn undo_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let latest = self.filing.latest.as_ref()?;
        let ready = latest.way_back.is_some();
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
                    Button::new("rueckgaengig") // i18n: keep — element id
                        .ghost()
                        .xsmall()
                        .icon(Symbol::Undo2)
                        .label(mail_texts::undo())
                        .text_color(theme.background)
                        .disabled(!ready)
                        .tooltip(mail_texts::undo_with_shortcut(shortcut!("Z")))
                        .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
                )
                .child(
                    Button::new("rueckgaengig-schliessen") // i18n: keep — element id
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

    /// The server refused a move or a delete; the messages are back.
    pub(crate) fn move_refused(
        &mut self,
        text: String,
        refused: RefusedMoves,
        cx: &mut Context<Self>,
    ) {
        self.filing.refused.push((text, refused));
        cx.notify();
    }

    fn retry_refused(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if position >= self.filing.refused.len() {
            return;
        }
        let (_, refused) = self.filing.refused.remove(position);
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.retry_move(refused)
                    .await
                    .map_err(|error| error.to_string())
            },
            |this, result, window, cx| {
                if let Err(reason) = result {
                    tracing::warn!(%reason, "retry of a refused move failed");
                    this.hint = Some(reason);
                }
                this.reload_list(window, cx);
                this.refresh_folders(window, cx);
            },
        );
    }

    /// Below the list, one per refusal: the sentence and "Erneut versuchen".
    pub(crate) fn refused_bars(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        self.filing
            .refused
            .iter()
            .enumerate()
            .map(|(position, (text, _))| {
                v_flex()
                    .id(("move-refused", position))
                    .flex_shrink_0()
                    .mx_3()
                    .my_2()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .rounded_md()
                    .bg(theme.foreground)
                    .text_color(theme.background)
                    .text_sm()
                    // The reason is the point: it wraps, nothing is cut off.
                    .child(div().w_full().child(text.clone()))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new(("move-refused-retry", position))
                                    .ghost()
                                    .xsmall()
                                    .label(mail_texts::retry())
                                    .text_color(theme.background)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.retry_refused(position, window, cx);
                                    })),
                            )
                            .child(
                                Button::new(("move-refused-close", position))
                                    .ghost()
                                    .xsmall()
                                    .icon(Symbol::X)
                                    .text_color(theme.background)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        if position < this.filing.refused.len() {
                                            this.filing.refused.remove(position);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The button with the snooze menu. The times are computed on opening,
    /// not on drawing — a window stays open overnight too.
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
            .tooltip(mail_texts::snooze());
        let button = if with_text {
            button.label(mail_texts::snooze())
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

    /// The calendar, while "Datum wählen…" is open. Our own instead of
    /// gpui-kit's date picker: that one knows no German and starts the week
    /// on Sunday.
    pub(crate) fn calendar_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let month = self.filing.calendar?;
        let day = self.filing.calendar_day;
        let until = day.and_then(at_eight);
        let now = Local::now();
        let valid = until.is_some_and(|until| until > now);
        let today = now.date_naive();
        let theme = cx.theme();

        let mut grid = v_flex().gap_0p5().child(
            h_flex().children(
                [
                    Weekday::Mon,
                    Weekday::Tue,
                    Weekday::Wed,
                    Weekday::Thu,
                    Weekday::Fri,
                    Weekday::Sat,
                    Weekday::Sun,
                ]
                .map(|day| {
                    let name = crate::timeline::weekday_short(day);
                    div()
                        .flex_1()
                        .text_center()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(name)
                }),
            ),
        );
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
                        .child(div().flex_1().text_sm().child(mail_texts::snooze_until()))
                        .child(paging("monat-zurueck", Symbol::ChevronLeft, -1, cx))
                        .child(
                            div()
                                .w(px(120.0))
                                .text_center()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(mail_texts::month_and_year(
                                    month_name(month.month()),
                                    u64::try_from(month.year()).unwrap_or_default(),
                                )),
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
                            None => mail_texts::pick_day().to_owned(),
                        }))
                        .child(
                            Button::new("kalender-abbrechen") // i18n: keep — element id
                                .ghost()
                                .small()
                                .label(mail_texts::cancel())
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.filing.calendar = None;
                                    this.filing.calendar_target = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("kalender-ok") // i18n: keep — element id
                                .primary()
                                .small()
                                .label(mail_texts::snooze())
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

/// The entries of the snooze menu — at the button (`target: None`: the
/// selection or the open conversation) and in a row's context menu. The
/// times are computed on opening, not on drawing — a window stays open
/// overnight too.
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
        PopupMenuItem::new(mail_texts::pick_date())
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
        menu = menu.separator().item(
            PopupMenuItem::new(mail_texts::in_one_minute_test()).on_click(move |_, window, cx| {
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

fn shift_month(first_one: NaiveDate, by: i32) -> Option<NaiveDate> {
    let counter = first_one.year() * 12 + first_one.month0() as i32 + by;
    NaiveDate::from_ymd_opt(counter.div_euclid(12), counter.rem_euclid(12) as u32 + 1, 1)
}

/// The weeks that show a month, Monday first — with the days before and
/// after, so that every row is full.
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

/// A fixed snooze time in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub name: &'static str,
    pub when: String,
    pub until: i64,
}

/// "heute 18:00", "morgen 08:00", "Mo 22.12. 08:00".
fn when_readable<Tz: TimeZone>(until: DateTime<Tz>, now: DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let days = (until.date_naive() - now.date_naive()).num_days();
    let time_of_day = until.format("%H:%M");
    match days {
        0 => mail_texts::snooze_when_today(time_of_day),
        1 => mail_texts::tomorrow_at(time_of_day),
        _ => mail_texts::snooze_when_day(
            weekday_short(until.weekday()),
            until.format(mail_texts::date_pattern_snooze_day()),
            time_of_day,
        ),
    }
}

/// 08:00 local time on this day. If the time falls into a clock change,
/// the earlier of the two applies.
fn at_eight(day: NaiveDate) -> Option<DateTime<Local>> {
    by(day, 8, &Local)
}

fn by<Tz: TimeZone>(day: NaiveDate, hour: u32, zone: &Tz) -> Option<DateTime<Tz>> {
    zone.from_local_datetime(&day.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?))
        .earliest()
}

/// The fixed times:
/// - **Heute Abend** 18:00 — only until 17:00, otherwise it is not worth it.
/// - **Morgen früh** 08:00.
/// - **Nächste Woche** Monday 08:00 (on a Monday too: the next one).
pub(crate) fn suggestions<Tz: TimeZone>(now: DateTime<Tz>) -> Vec<Suggestion>
where
    Tz::Offset: std::fmt::Display,
{
    let zone = now.timezone();
    let today = now.date_naive();
    let mut list = Vec::new();
    let mut also = |name: &'static str, until: Option<DateTime<Tz>>| {
        // On Sundays "nächste Woche" is tomorrow morning — then only once.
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
        also(mail_texts::this_evening(), by(today, 18, &zone));
    }
    also(
        mail_texts::tomorrow_morning(),
        by(today + Days::new(1), 8, &zone),
    );
    let until_monday = 7 - u64::from(today.weekday().num_days_from_monday());
    also(
        mail_texts::next_week(),
        by(today + Days::new(until_monday), 8, &zone),
    );
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings its own `test` macro — as in main.rs.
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

    /// "Alle übernehmen" into three folders: the failed part and the rest of
    /// the one that stopped halfway are still there, what was gone is not.
    #[test]
    fn what_stayed_after_a_move_into_several_folders() {
        let part = |folder: &str, ids: &[&str]| Part {
            to_folder_id: format!("k/{folder}"),
            name: folder.into(),
            thread_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        let receipt = |threads: u32, failure: Option<&str>| MoveReceipt {
            from_folder_id: "k/INBOX".into(),
            to_folder_id: "k/x".into(),
            threads,
            message_ids: Vec::new(),
            without_id: 0,
            keyword: None,
            snoozed: false,
            failure: failure.map(str::to_owned),
            previous_snoozes: Vec::new(),
            years: Vec::new(),
        };
        let parts = [
            part("Bank", &["a", "b"]),
            part("Reisen", &["c", "d"]),
            part("Server", &["e", "f", "g"]),
        ];
        let results = [
            // "b" was gone already: no failure, nothing to bring back.
            Ok(receipt(1, None)),
            Err("Speicher voll".to_owned()),
            Ok(receipt(1, Some("Speicher voll"))),
        ];
        assert_eq!(stayed(&parts, &results), ["c", "d", "f", "g"]);
    }

    /// #2002, in rows: the list of 300, `gone` left it, `top` was the first
    /// one in sight. Returns the row that is at the top edge afterwards.
    fn first_after(top: f32, gone: &[std::ops::Range<usize>]) -> (usize, f32) {
        let marked: Vec<bool> = (0..300)
            .map(|row| gone.iter().any(|range| range.contains(&row)))
            .collect();
        let after = top_after_removal(top * LINE_HEIGHT, &marked) / LINE_HEIGHT;
        let left: Vec<usize> = (0..300).filter(|row| !marked[*row]).collect();
        (left[after as usize], after.fract())
    }

    #[test]
    fn after_a_block_left_the_next_row_takes_its_place() {
        use std::slice::from_ref;

        let block = 179..194;
        // Selected from top to bottom, its beginning is out of sight: the row
        // after it is at the top, none of them above.
        assert_eq!(first_after(186.0, from_ref(&block)), (194, 0.0));
        assert_eq!(first_after(185.75, from_ref(&block)), (194, 0.0));
        // In the middle of what one sees, or below: nothing above it moves.
        assert_eq!(first_after(175.5, from_ref(&block)), (175, 0.5));
        assert_eq!(first_after(10.0, from_ref(&block)), (10, 0.0));
        // Scrolled past it: what one looks at stays.
        assert_eq!(first_after(200.5, from_ref(&block)), (200, 0.5));
        // With gaps: the row after the one at the edge, or the edge itself.
        let gaps = [170..175, 180..182, 186..188];
        assert_eq!(first_after(186.5, &gaps), (188, 0.0));
        assert_eq!(first_after(183.0, &gaps), (183, 0.0));
        // From the very top.
        assert_eq!(first_after(0.0, from_ref(&(0..15))), (15, 0.0));
    }

    #[test]
    fn the_calendar_starts_on_monday_and_shows_whole_weeks() {
        let december = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let weeks = calendar_weeks(december);
        assert_eq!(weeks.len(), 5);
        assert_eq!(weeks[0][0], NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        assert_eq!(weeks[4][6], NaiveDate::from_ymd_opt(2027, 1, 3).unwrap());
        // A month that starts on a Monday has no week before it.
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
        // Tuesday, 15.12.2026, 10:30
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
        // Monday, 21.12.2026, 17:05
        let list = suggestions(time("2026-12-21T17:05:00+01:00"));
        assert_eq!(
            list.iter().map(|v| v.name).collect::<Vec<_>>(),
            ["Morgen früh", "Nächste Woche"]
        );
        assert_eq!(list[1].when, "Mo 28.12. 08:00");
    }

    #[test]
    fn on_sundays_next_week_is_tomorrow_morning_and_shows_only_once() {
        // Sunday, 20.12.2026, 09:00 — Monday is tomorrow.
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
        // Friday before the switch to summer time (29.03.2026).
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
        // Monday, 30.03.2026, 08:00 summer time = 06:00 UTC.
        assert_eq!(
            week.until,
            time("2026-03-30T06:00:00+00:00").timestamp_millis()
        );
    }

    /// Berlin without a time zone database: winter time +1, from the last
    /// Sunday in March 02:00 UTC+1 summer time +2 — enough for the test.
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
