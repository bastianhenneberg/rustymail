//! "Ordner vorschlagen" for several selected conversations (#11904): the
//! assistant names a folder for each, and the person clicks through the list.
//!
//! - **One request per conversation**, one after the other. Measured with
//!   qwen3:8b (24.12.2026, made-up mail): 30 conversations take 15 s this way
//!   and 80 s in a single request, which hits slightly more often (27 instead
//!   of 24 of 30). This way the first suggestion is there at once, cancelling
//!   really stops, and an error costs one conversation instead of all.
//! - **Nothing moves by itself.** Only a click moves: "Übernehmen", a folder
//!   under "Anderer Ordner", or "Alle übernehmen" — the last one as one step
//!   with one undo ([`Mailbox::file_parts`]).
//! - **The list stands in place of the reading view.** Opening a conversation
//!   hides it, a bar below the conversation list brings it back.
//! - **Consent** counts per account, asked for each row. The rows of an
//!   account without it say "Nicht freigegeben", and nothing goes out.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantError, AssistantSource, Core, FolderSuggestion};

use crate::assistant::{Display, account_of, error_display};
use crate::assistant_panel::{assistant_panel, assistant_sparkles, assistant_surface, mark};
use crate::assistant_settings::origin;
use crate::color_scheme::accent_text;
use crate::drag::Part;
use crate::{HEADER_HEIGHT, Mailbox, Symbol, quiet, tool};

/// At most this many conversations at once. Above that there is a notice and
/// no request — a selection cut off silently would look complete. With a
/// source that takes 5 s per conversation this is already four minutes.
pub(crate) const MAX_THREADS: usize = 50;

/// What the assistant said about a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    /// Not asked yet, or stopped before the answer came.
    Waiting,
    Running,
    Folder(FolderSuggestion),
    NoFolder,
    Failed(String),
    /// No consent for this account; nothing goes out.
    NotAllowed,
}

/// What became of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Decision {
    Open,
    Moved {
        name: String,
    },
    Skipped,
    /// Left the folder another way: archived, deleted, snoozed.
    Left,
}

#[derive(Clone, Debug)]
struct Row {
    folder_id: String,
    thread_id: String,
    subject: String,
    participants: String,
    answer: Answer,
    decision: Decision,
}

impl Row {
    /// Waits for a click on a suggested folder.
    fn acceptable(&self) -> Option<&FolderSuggestion> {
        match (&self.decision, &self.answer) {
            (Decision::Open, Answer::Folder(folder)) => Some(folder),
            _ => None,
        }
    }

    /// Still to be asked.
    fn due(&self) -> bool {
        self.decision == Decision::Open && self.answer == Answer::Waiting
    }
}

/// The rows and what happens to them, without any window.
#[derive(Debug, Default)]
struct Rows(Vec<Row>);

impl Rows {
    fn start_next(&mut self) -> Option<(usize, String, String)> {
        let position = self.0.iter().position(Row::due)?;
        let row = &mut self.0[position];
        row.answer = Answer::Running;
        Some((position, row.folder_id.clone(), row.thread_id.clone()))
    }

    /// Takes the answer for a row. An error that would meet every other
    /// conversation too comes back: then the run stops, and this row and the
    /// rest stay unasked. Any other error stays with its row.
    fn answered(
        &mut self,
        position: usize,
        result: Result<Option<FolderSuggestion>, AssistantError>,
    ) -> Option<AssistantError> {
        let row = self.0.get_mut(position)?;
        let (answer, stop) = match result {
            Ok(Some(folder)) => (Answer::Folder(folder), None),
            Ok(None) => (Answer::NoFolder, None),
            Err(AssistantError::NoConsent { .. }) => (Answer::NotAllowed, None),
            Err(error) if meets_all(&error) => (Answer::Waiting, Some(error)),
            Err(error) => (Answer::Failed(error.to_string()), None),
        };
        row.answer = answer;
        stop
    }

    /// The run ended early: what was being asked was not answered.
    fn stopped(&mut self) {
        for row in &mut self.0 {
            if row.answer == Answer::Running {
                row.answer = Answer::Waiting;
            }
        }
    }

    /// Takes over the consents as they are now, for what was not asked yet.
    fn apply_consents(&mut self, consented: impl Fn(&str) -> bool) {
        for row in &mut self.0 {
            if matches!(row.answer, Answer::Waiting | Answer::NotAllowed) {
                row.answer = if consented(account_of(&row.folder_id)) {
                    Answer::Waiting
                } else {
                    Answer::NotAllowed
                };
            }
        }
    }

    /// (done, total) of the conversations that are asked about.
    fn progress(&self) -> (usize, usize) {
        let asked = || self.0.iter().filter(|row| row.answer != Answer::NotAllowed);
        let done = asked()
            .filter(|row| row.answer != Answer::Running && !row.due())
            .count();
        (done, asked().count())
    }

    fn open(&self) -> usize {
        self.0
            .iter()
            .filter(|row| row.decision == Decision::Open)
            .count()
    }

    fn acceptable(&self) -> usize {
        self.0
            .iter()
            .filter(|row| row.acceptable().is_some())
            .count()
    }

    /// Every open suggestion, by the folder the conversations are in and then
    /// by target folder: each entry is one move with one undo.
    fn accept_all(&self) -> Vec<(String, Vec<Part>)> {
        let mut moves: Vec<(String, Vec<Part>)> = Vec::new();
        for row in &self.0 {
            let Some(to) = row.acceptable() else {
                continue;
            };
            let at = moves
                .iter()
                .position(|(from, _)| *from == row.folder_id)
                .unwrap_or_else(|| {
                    moves.push((row.folder_id.clone(), Vec::new()));
                    moves.len() - 1
                });
            let parts = &mut moves[at].1;
            match parts
                .iter_mut()
                .find(|part| part.to_folder_id == to.folder_id)
            {
                Some(part) => part.thread_ids.push(row.thread_id.clone()),
                None => parts.push(Part {
                    to_folder_id: to.folder_id.clone(),
                    name: to.name.clone(),
                    thread_ids: vec![row.thread_id.clone()],
                }),
            }
        }
        moves
    }

    fn decide(&mut self, folder_id: &str, thread_ids: &[String], decision: &Decision) {
        for row in &mut self.0 {
            if row.folder_id == folder_id && thread_ids.contains(&row.thread_id) {
                row.decision = decision.clone();
            }
        }
    }

    /// The conversations are back in their folder. A skipped one stays skipped.
    fn reopen(&mut self, folder_id: &str, thread_ids: &[String]) {
        for row in &mut self.0 {
            if row.folder_id == folder_id
                && thread_ids.contains(&row.thread_id)
                && row.decision != Decision::Skipped
            {
                row.decision = Decision::Open;
            }
        }
    }
}

/// The notice for a selection above [`MAX_THREADS`].
fn too_many(count: usize) -> Option<String> {
    (count > MAX_THREADS)
        .then(|| mail_texts::folder_review_too_many(MAX_THREADS as u64, count as u64))
}

/// Errors of the source, not of a conversation: asking on would only repeat
/// them.
fn meets_all(error: &AssistantError) -> bool {
    use AssistantError as F;
    matches!(
        error,
        F::Off
            | F::Keyring { .. }
            | F::MissingKey
            | F::KeyRejected
            | F::NoCredit
            | F::TooManyRequests { .. }
            | F::ModelNotFound { .. }
            | F::OllamaUnreachable { .. }
            | F::ModelNotLoaded { .. }
            | F::InvalidAddress { .. }
            | F::ProgramNotFound { .. }
            | F::NotLoggedIn { .. }
            | F::SubscriptionLimit
            | F::CoreConfig { .. }
    )
}

/// The list as long as it is there: in memory only, like every suggestion.
pub(crate) struct FolderReview {
    rows: Rows,
    /// Where "Anderer Ordner" can lead: (id, display name).
    places: Vec<(String, String)>,
    origin: String,
    /// In place of the reading view; otherwise the bar below the list.
    shown: bool,
    /// Why the run stopped, or that an account is not allowed.
    notice: Option<Display>,
    /// The run. Dropping it cancels the request that is on its way.
    run: Option<Task<()>>,
    scroll: ScrollHandle,
}

/// Cancels the work in the core when it is dropped. A plain `JoinHandle`
/// would let the request run on.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Mailbox {
    /// For the selection bar. Only when a source is chosen.
    pub(crate) fn suggest_folders_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.assistant.source == AssistantSource::Off {
            return None;
        }
        let running = self
            .folder_review
            .as_ref()
            .is_some_and(|review| review.run.is_some());
        Some(
            tool(
                "auswahl-ordner-vorschlagen", // i18n: keep — element id
                Symbol::Sparkles,
                mail_texts::suggest_folder(),
            )
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, window, cx| this.suggest_folders(window, cx))),
        )
    }

    fn suggest_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.selection_target() else {
            return;
        };
        if let Some(notice) = too_many(target.thread_ids.len()) {
            self.hint = Some(notice);
            cx.notify();
            return;
        }
        let rows = self
            .threads
            .iter()
            .filter(|row| target.thread_ids.contains(&row.thread_id))
            .map(|row| Row {
                folder_id: target.folder_id.clone(),
                thread_id: row.thread_id.clone(),
                subject: row.subject.clone(),
                participants: row.participants.join(", "),
                answer: Answer::Waiting,
                decision: Decision::Open,
            })
            .collect();
        self.hint = None;
        self.folder_review = Some(FolderReview {
            rows: Rows(rows),
            places: self.menu_state(&target).filing_places,
            origin: origin(&self.assistant.source).unwrap_or_default(),
            shown: true,
            notice: None,
            run: None,
            scroll: ScrollHandle::new(),
        });
        self.folder_review_run(window, cx);
    }

    /// Asks for every row that waits, one after the other. Also "Fortsetzen".
    fn folder_review_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(review)) = (self.core.clone(), self.folder_review.as_mut()) else {
            return;
        };
        let assistant = &self.assistant;
        review
            .rows
            .apply_consents(|account| assistant.consented(account));
        review.notice = review
            .rows
            .0
            .iter()
            .any(|row| row.answer == Answer::NotAllowed)
            .then(|| {
                error_display(&AssistantError::NoConsent {
                    account_id: String::new(),
                })
            });
        review.origin = origin(&assistant.source).unwrap_or_default();
        cx.notify();
        let Some(first) = review.rows.start_next() else {
            review.run = None;
            return;
        };
        let runtime = self.runtime.clone();
        review.run = Some(cx.spawn_in(window, async move |this, cx| {
            let mut next = Some(first);
            while let Some((position, folder, thread)) = next {
                let core: Arc<Core> = core.clone();
                let mut job = AbortOnDrop(
                    runtime
                        .spawn(async move { core.assistant_suggest_folder(folder, thread).await }),
                );
                let result = (&mut job.0).await.unwrap_or_else(|error| {
                    tracing::error!(%error, "core task aborted");
                    Err(AssistantError::Unusable {
                        reason: mail_texts::internal_error(error),
                    })
                });
                next = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.folder_review_answered(position, result)
                    })
                    .ok()
                    .flatten();
            }
        }));
    }

    /// Files an answer and names the next row to ask for.
    fn folder_review_answered(
        &mut self,
        position: usize,
        result: Result<Option<FolderSuggestion>, AssistantError>,
    ) -> Option<(usize, String, String)> {
        let review = self.folder_review.as_mut()?;
        let next = match review.rows.answered(position, result) {
            Some(error) => {
                review.notice = Some(error_display(&error));
                None
            }
            None => review.rows.start_next(),
        };
        if next.is_none() {
            review.run = None;
        }
        next
    }

    fn folder_review_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(review) = self.folder_review.as_mut() {
            review.run = None;
            review.rows.stopped();
        }
        cx.notify();
    }

    /// "Übernehmen" and "Anderer Ordner": one row into one folder.
    fn folder_review_accept(
        &mut self,
        position: usize,
        to: FolderSuggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self
            .folder_review
            .as_ref()
            .and_then(|review| review.rows.0.get(position))
            .filter(|row| row.decision == Decision::Open)
        else {
            return;
        };
        let part = Part {
            to_folder_id: to.folder_id,
            name: to.name,
            thread_ids: vec![row.thread_id.clone()],
        };
        self.file_parts(row.folder_id.clone(), vec![part], window, cx);
    }

    fn folder_review_accept_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(moves) = self
            .folder_review
            .as_ref()
            .filter(|review| review.run.is_none())
            .map(|review| review.rows.accept_all())
        else {
            return;
        };
        for (from, parts) in moves {
            self.file_parts(from, parts, window, cx);
        }
    }

    fn folder_review_skip(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(row) = self
            .folder_review
            .as_mut()
            .and_then(|review| review.rows.0.get_mut(position))
        {
            row.decision = Decision::Skipped;
        }
        cx.notify();
    }

    /// The conversations are gone from the shown folder, whichever way.
    pub(crate) fn folder_review_left(&mut self, folder_id: &str, thread_ids: &[String]) {
        if let Some(review) = self.folder_review.as_mut() {
            review.rows.decide(folder_id, thread_ids, &Decision::Left);
        }
    }

    /// They were moved into a folder, from the list or by dragging.
    pub(crate) fn folder_review_moved(&mut self, folder_id: &str, parts: &[Part]) {
        if let Some(review) = self.folder_review.as_mut() {
            for part in parts {
                let decision = Decision::Moved {
                    name: part.name.clone(),
                };
                review.rows.decide(folder_id, &part.thread_ids, &decision);
            }
        }
    }

    /// They are back, by undoing or because the move failed.
    pub(crate) fn folder_review_reopen(&mut self, folder_id: &str, thread_ids: &[String]) {
        if let Some(review) = self.folder_review.as_mut() {
            review.rows.reopen(folder_id, thread_ids);
        }
    }

    /// A conversation opens: it needs the place of the list.
    pub(crate) fn folder_review_hide(&mut self) {
        if let Some(review) = self.folder_review.as_mut() {
            review.shown = false;
        }
    }

    fn folder_review_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What is being written goes into the drafts, as when opening a
        // conversation; only while sending does it stay.
        if !self.close_compose(window, cx) {
            return;
        }
        if let Some(review) = self.folder_review.as_mut() {
            review.shown = true;
        }
        cx.notify();
    }

    /// Closing also cancels what is still running.
    fn folder_review_close(&mut self, cx: &mut Context<Self>) {
        self.folder_review = None;
        cx.notify();
    }

    pub(crate) fn folder_review_shown(&self) -> bool {
        self.compose.is_none()
            && self
                .folder_review
                .as_ref()
                .is_some_and(|review| review.shown)
    }

    /// Below the conversation list while something else stands in the
    /// reading view.
    pub(crate) fn folder_review_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.folder_review_shown() {
            return None;
        }
        let review = self.folder_review.as_ref()?;
        let theme = cx.theme();
        let state = if review.run.is_some() {
            let (done, total) = review.rows.progress();
            mail_texts::folder_review_progress(done as u64, total as u64)
        } else {
            mail_texts::folder_review_open(review.rows.open() as u64)
        };
        Some(
            h_flex()
                .id("ordnervorschlaege-leiste") // i18n: keep — element id
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(theme.border)
                .text_sm()
                .child(assistant_sparkles(cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(mail_texts::folder_suggestions()),
                )
                .child(quiet(state, cx).flex_shrink_0())
                .child(
                    Button::new("ordnervorschlaege-anzeigen") // i18n: keep — element id
                        .outline()
                        .xsmall()
                        .label(mail_texts::show())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.folder_review_show(window, cx)),
                        ),
                )
                .child(
                    tool(
                        "ordnervorschlaege-leiste-schliessen", // i18n: keep — element id
                        Symbol::X,
                        mail_texts::close(),
                    )
                    .xsmall()
                    .on_click(cx.listener(|this, _, _window, cx| this.folder_review_close(cx))),
                )
                .into_any_element(),
        )
    }

    /// The list, in place of the reading view.
    pub(crate) fn column_folder_review(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.folder_review_shown() {
            return None;
        }
        let review = self.folder_review.as_ref()?;
        let theme = cx.theme();
        let danger = theme.danger;
        let running = review.run.is_some();
        let (done, total) = review.rows.progress();
        let acceptable = review.rows.acceptable();
        // Not above rows that nobody was asked about.
        let any_suggestion = running
            || review
                .rows
                .0
                .iter()
                .any(|row| matches!(row.answer, Answer::Folder(_)));
        // After a consent given in the meantime there is something to ask, too.
        let due = review.rows.0.iter().any(|row| {
            row.due()
                || (row.decision == Decision::Open
                    && row.answer == Answer::NotAllowed
                    && self.assistant.consented(account_of(&row.folder_id)))
        });

        let header = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(mail_texts::folder_suggestions()),
            )
            .when(running, |header| {
                header
                    .child(Spinner::new().small().color(theme.muted_foreground))
                    .child(
                        quiet(
                            mail_texts::folder_review_progress(done as u64, total as u64),
                            cx,
                        )
                        .flex_shrink_0(),
                    )
                    .child(
                        Button::new("ordnervorschlaege-abbrechen") // i18n: keep — element id
                            .outline()
                            .small()
                            .label(mail_texts::cancel())
                            .on_click(
                                cx.listener(|this, _, _window, cx| this.folder_review_cancel(cx)),
                            ),
                    )
            })
            .when(!running && due, |header| {
                header.child(
                    Button::new("ordnervorschlaege-fortsetzen") // i18n: keep — element id
                        .outline()
                        .small()
                        .label(mail_texts::resume())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.folder_review_run(window, cx)),
                        ),
                )
            })
            // Off while it runs: a suggestion could arrive between looking and
            // clicking, and would move unseen. But already in its place: if it
            // came where "Abbrechen" was, a late click on that would move all.
            .when(running || acceptable > 0, |header| {
                header.child(
                    Button::new("ordnervorschlaege-alle") // i18n: keep — element id
                        .primary()
                        .small()
                        .label(mail_texts::accept_all_suggestions(acceptable as u64))
                        .disabled(running)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.folder_review_accept_all(window, cx)
                        })),
                )
            })
            .child(
                tool(
                    "ordnervorschlaege-schliessen", // i18n: keep — element id
                    Symbol::X,
                    mail_texts::close(),
                )
                .on_click(cx.listener(|this, _, _window, cx| this.folder_review_close(cx))),
            );

        let rows: Vec<AnyElement> = review
            .rows
            .0
            .iter()
            .enumerate()
            .map(|(position, row)| self.folder_review_row(position, row, review, cx))
            .collect();

        Some(
            v_flex()
                .id("spalte-ordnervorschlaege") // i18n: keep — element id
                .flex_1()
                .min_w_0()
                .h_full()
                .child(header)
                .children(self.hint.clone().map(|hint| {
                    div()
                        .px_4()
                        .pt_3()
                        .text_sm()
                        .text_color(danger)
                        .whitespace_normal()
                        .child(hint)
                }))
                .children(
                    review
                        .notice
                        .as_ref()
                        .and_then(|notice| self.folder_review_notice(notice, cx)),
                )
                .child(
                    assistant_surface(v_flex(), cx)
                        .id("ordnervorschlaege-liste") // i18n: keep — element id
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&review.scroll)
                        .when(any_suggestion, |list| {
                            // Not `assistant_heading`: the title is in the bar
                            // above, and here the line has the whole width.
                            list.child(
                                h_flex()
                                    .px_4()
                                    .pt_3()
                                    .pb_1()
                                    .gap_1p5()
                                    .items_center()
                                    .child(assistant_sparkles(cx))
                                    .child(quiet(mail_texts::suggestion_check(&review.origin), cx)),
                            )
                        })
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    fn folder_review_notice(&self, notice: &Display, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (text, to_settings, symbol, color) = match notice {
            Display::Hint { notice } => (notice, true, Symbol::Info, theme.muted_foreground),
            Display::Error {
                notice,
                to_settings,
            } => (
                notice,
                *to_settings,
                Symbol::CircleX,
                mark(theme.danger, theme),
            ),
            Display::Running { .. } | Display::Done { .. } => return None,
        };
        Some(
            assistant_panel(cx)
                .flex_row()
                .mx_4()
                .my_3()
                .items_center()
                .flex_shrink_0()
                .child(Icon::new(symbol).small().text_color(color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(text.clone()),
                )
                .when(to_settings, |card| {
                    card.child(
                        Button::new("ordnervorschlaege-einstellungen") // i18n: keep — element id
                            .outline()
                            .small()
                            .label(mail_texts::settings_assistant())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.assistant_show_settings(window, cx)
                            })),
                    )
                }),
        )
    }

    fn folder_review_row(
        &self,
        position: usize,
        row: &Row,
        review: &FolderReview,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let open = row.decision == Decision::Open;
        let (symbol, text, strong) = match (&row.decision, &row.answer) {
            (Decision::Moved { name }, _) => {
                (Symbol::Check, mail_texts::moved_to_folder(1, name), false)
            }
            (Decision::Skipped, _) => (Symbol::X, mail_texts::skipped().to_owned(), false),
            (Decision::Left, _) => (
                Symbol::Check,
                mail_texts::no_longer_in_folder().to_owned(),
                false,
            ),
            (Decision::Open, Answer::Folder(folder)) => (Symbol::Folder, folder.name.clone(), true),
            (Decision::Open, Answer::NoFolder) => (
                Symbol::Info,
                mail_texts::no_fitting_folder().to_owned(),
                false,
            ),
            (Decision::Open, Answer::Failed(reason)) => (Symbol::CircleX, reason.clone(), false),
            (Decision::Open, Answer::NotAllowed) => (
                Symbol::Info,
                mail_texts::account_not_allowed().to_owned(),
                false,
            ),
            (Decision::Open, Answer::Running) => (
                Symbol::Sparkles,
                mail_texts::suggestion_searching().to_owned(),
                false,
            ),
            (Decision::Open, Answer::Waiting) => (
                Symbol::Sparkles,
                if review.run.is_some() {
                    mail_texts::suggestion_waiting()
                } else {
                    mail_texts::suggestion_not_asked()
                }
                .to_owned(),
                false,
            ),
        };
        let failed = open && matches!(row.answer, Answer::Failed(_));

        let what = v_flex()
            .id(("ordnervorschlag-gespraech", position))
            .min_w_0()
            .w_full()
            .cursor_pointer()
            .child(
                div()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(!open, |subject| subject.text_color(theme.muted_foreground))
                    .child(row.subject.clone()),
            )
            .child(quiet(row.participants.clone(), cx).truncate())
            .on_click(cx.listener({
                let (folder, thread) = (row.folder_id.clone(), row.thread_id.clone());
                move |this, _: &ClickEvent, window, cx| {
                    this.open_thread(folder.clone(), thread.clone(), window, cx)
                }
            }));

        let answer = h_flex()
            .flex_1()
            // Below this width the buttons go into a line of their own.
            .min_w(px(200.0))
            .gap_1p5()
            .items_center()
            .text_sm()
            .child(Icon::new(symbol).small().text_color(if strong {
                accent_text(theme)
            } else {
                theme.muted_foreground
            }))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .when(!failed, |text| text.truncate())
                    .when(failed, |text| text.whitespace_normal())
                    .when(strong, |text| text.font_weight(FontWeight::MEDIUM))
                    .when(!strong, |text| text.text_color(theme.muted_foreground))
                    .child(text),
            );

        let mailbox = cx.entity().downgrade();
        let places = review.places.clone();
        let buttons = h_flex()
            .flex_shrink_0()
            .gap_1()
            .children(row.acceptable().cloned().map(|to| {
                Button::new(("ordnervorschlag-uebernehmen", position)) // i18n: keep — element id
                    .outline()
                    .small()
                    .icon(Symbol::Check)
                    .label(mail_texts::apply())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.folder_review_accept(position, to.clone(), window, cx)
                    }))
            }))
            .child(
                Button::new(("ordnervorschlag-anderer", position)) // i18n: keep — element id
                    .ghost()
                    .small()
                    .label(mail_texts::other_folder())
                    .disabled(places.is_empty())
                    .dropdown_menu(move |mut menu, _window, _cx| {
                        for (id, name) in &places {
                            let mailbox = mailbox.clone();
                            let to = FolderSuggestion {
                                folder_id: id.clone(),
                                name: name.clone(),
                            };
                            menu = menu.item(
                                PopupMenuItem::new(name.clone())
                                    .icon(Symbol::Folder)
                                    .on_click(move |_, window, cx| {
                                        mailbox
                                            .update(cx, |this, cx| {
                                                this.folder_review_accept(
                                                    position,
                                                    to.clone(),
                                                    window,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    }),
                            );
                        }
                        menu.scrollable(true).max_h(px(420.0))
                    }),
            )
            .child(
                Button::new(("ordnervorschlag-ueberspringen", position)) // i18n: keep — element id
                    .ghost()
                    .small()
                    .label(mail_texts::skip())
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.folder_review_skip(position, cx)
                    })),
            );

        v_flex()
            .px_4()
            .py_2()
            .gap_1()
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border)
            .child(what)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .min_h(px(28.0))
                    .items_center()
                    .child(answer)
                    .when(open, |line| line.child(buttons)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that pulls in `gpui_kit::*`, and its `test` shadows
    // `#[test]` (#7313).
    use super::{Answer, Decision, Row, Rows, too_many};
    use mail_core::{AssistantError, FolderSuggestion};

    fn row(thread: &str) -> Row {
        Row {
            folder_id: "k1/INBOX".into(),
            thread_id: thread.into(),
            subject: thread.into(),
            participants: String::new(),
            answer: Answer::Waiting,
            decision: Decision::Open,
        }
    }

    fn rows(threads: &[&str]) -> Rows {
        Rows(threads.iter().map(|thread| row(thread)).collect())
    }

    fn folder(name: &str) -> FolderSuggestion {
        FolderSuggestion {
            folder_id: format!("k1/{name}"),
            name: name.into(),
        }
    }

    /// Runs to the end, with one result per request. Returns the
    /// conversations asked for and the error that stopped the run.
    fn run(
        rows: &mut Rows,
        mut answer: impl FnMut(&str) -> Result<Option<FolderSuggestion>, AssistantError>,
    ) -> (Vec<String>, Option<AssistantError>) {
        let mut asked = Vec::new();
        while let Some((position, _, thread)) = rows.start_next() {
            let result = answer(&thread);
            asked.push(thread);
            if let Some(error) = rows.answered(position, result) {
                return (asked, Some(error));
            }
        }
        (asked, None)
    }

    /// An error of one conversation stays with it, the others get theirs.
    #[test]
    fn one_error_does_not_stop_the_others() {
        let mut rows = rows(&["a", "b", "c"]);
        let (asked, stopped) = run(&mut rows, |thread| match thread {
            "b" => Err(AssistantError::Timeout { seconds: 300 }),
            _ => Ok(Some(folder("Bank"))),
        });
        assert_eq!(asked, ["a", "b", "c"]);
        assert_eq!(stopped, None);
        assert!(matches!(rows.0[1].answer, Answer::Failed(_)));
        assert_eq!(rows.0[2].answer, Answer::Folder(folder("Bank")));
        assert_eq!(rows.progress(), (3, 3));
    }

    /// A rejected key meets every conversation: one request, not three, and
    /// "Fortsetzen" asks for all that are left, the first one included.
    #[test]
    fn an_error_of_the_source_stops_and_can_be_resumed() {
        let mut rows = rows(&["a", "b", "c"]);
        let (asked, stopped) = run(&mut rows, |_| Err(AssistantError::KeyRejected));
        assert_eq!(asked, ["a"]);
        assert_eq!(stopped, Some(AssistantError::KeyRejected));
        assert_eq!(rows.progress(), (0, 3));

        let (asked, stopped) = run(&mut rows, |_| Ok(None));
        assert_eq!(asked, ["a", "b", "c"]);
        assert_eq!(stopped, None);
    }

    /// Cancelled: what was on its way counts as not asked.
    #[test]
    fn cancelling_keeps_the_answers_and_leaves_the_rest_unasked() {
        let mut rows = rows(&["a", "b", "c"]);
        let (position, ..) = rows.start_next().expect("a");
        rows.answered(position, Ok(Some(folder("Bank"))));
        rows.start_next().expect("b");
        rows.stopped();
        let answers: Vec<_> = rows.0.iter().map(|row| row.answer.clone()).collect();
        assert_eq!(
            answers,
            [
                Answer::Folder(folder("Bank")),
                Answer::Waiting,
                Answer::Waiting
            ]
        );
    }

    /// Mixed accounts: only those with consent are asked for, the others say
    /// so. Consent given later is picked up.
    #[test]
    fn only_accounts_with_consent_are_asked_for() {
        let mut rows = rows(&["a", "b"]);
        rows.0[1].folder_id = "k2/INBOX".into();
        rows.apply_consents(|account| account == "k1");
        let (asked, _) = run(&mut rows, |_| Ok(None));
        assert_eq!(asked, ["a"]);
        assert_eq!(rows.0[1].answer, Answer::NotAllowed);
        assert_eq!(rows.progress(), (1, 1));

        rows.apply_consents(|_| true);
        assert_eq!(rows.0[0].answer, Answer::NoFolder);
        let (asked, _) = run(&mut rows, |_| Ok(None));
        assert_eq!(asked, ["b"]);
    }

    /// "Alle übernehmen" takes the open suggestions only — not the skipped,
    /// the moved, the ones without a folder — and one part per target folder.
    #[test]
    fn accept_all_takes_only_open_suggestions_grouped_by_folder() {
        let mut rows = rows(&["a", "b", "c", "d", "e", "f"]);
        run(&mut rows, |thread| {
            Ok(match thread {
                "a" | "c" | "d" => Some(folder("Bank")),
                "b" | "f" => Some(folder("Reisen")),
                _ => None,
            })
        });
        rows.0[2].decision = Decision::Skipped;
        rows.decide(
            "k1/INBOX",
            &["f".into()],
            &Decision::Moved {
                name: "Server".into(),
            },
        );
        assert_eq!(rows.acceptable(), 3);
        let moves = rows.accept_all();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0, "k1/INBOX");
        let parts: Vec<_> = moves[0]
            .1
            .iter()
            .map(|part| (part.to_folder_id.as_str(), part.thread_ids.join(",")))
            .collect();
        assert_eq!(
            parts,
            [("k1/Bank", "a,d".to_owned()), ("k1/Reisen", "b".to_owned())]
        );
    }

    /// Undo opens the moved ones again with their suggestion. Skipped stays
    /// skipped, and another folder's conversation of the same id is not meant.
    #[test]
    fn undo_reopens_what_came_back() {
        let mut rows = rows(&["a", "b", "c"]);
        rows.0[2].folder_id = "k1/Archiv".into();
        run(&mut rows, |_| Ok(Some(folder("Bank"))));
        let all: Vec<String> = ["a", "b", "c"].map(str::to_owned).to_vec();
        rows.decide("k1/INBOX", &all, &Decision::Left);
        rows.decide("k1/Archiv", &all, &Decision::Left);
        rows.0[1].decision = Decision::Skipped;
        assert_eq!(rows.acceptable(), 0);

        rows.reopen("k1/INBOX", &all);
        assert_eq!(rows.0[0].decision, Decision::Open);
        assert_eq!(rows.0[1].decision, Decision::Skipped);
        assert_eq!(rows.0[2].decision, Decision::Left);
        assert_eq!(rows.acceptable(), 1);
    }

    /// Above the limit there is a sentence with both numbers, and it says that
    /// nothing went out.
    #[test]
    fn too_many_conversations_get_a_notice() {
        assert_eq!(too_many(50), None);
        let notice = too_many(51).expect("notice");
        assert!(notice.contains("höchstens 50 Gespräche"), "{notice}");
        assert!(notice.contains("ausgewählt sind 51."), "{notice}");
        assert!(notice.ends_with("Es wurde nichts angefragt."), "{notice}");
    }

    /// What was decided before its turn is not asked for any more.
    #[test]
    fn a_decided_row_is_not_asked_for() {
        let mut rows = rows(&["a", "b"]);
        rows.0[0].decision = Decision::Skipped;
        let (asked, _) = run(&mut rows, |_| Ok(None));
        assert_eq!(asked, ["b"]);
    }

    /// Nothing moves by itself: this file moves in two places, both are
    /// handlers of a click, and the run is not among their callers.
    #[test]
    fn only_a_click_moves() {
        let source = include_str!("folder_review.rs");
        let source = source.split_once("#[cfg(test)]").expect("tests").0;
        let calls = |what: &str| source.matches(&format!(".{what}(")).count();
        assert_eq!(calls("file_parts"), 2);
        for other in [
            "file",
            "move_threads",
            "put_threads_away",
            "clear_away",
            "snooze",
        ] {
            assert_eq!(calls(other), 0, "{other}");
        }
        for (handler, callers) in [("folder_review_accept", 2), ("folder_review_accept_all", 1)] {
            let body = source
                .split_once(&format!("fn {handler}("))
                .expect("handler")
                .1;
            let body = body.split_once("\n    }\n").expect("end").0;
            assert!(body.contains(".file_parts("), "{handler}");

            assert_eq!(calls(handler), callers, "{handler}");
            for (at, _) in source.match_indices(&format!(".{handler}(")) {
                let before = &source[..at];
                let item = before
                    .rfind("Button::new(")
                    .max(before.rfind("PopupMenuItem::new("))
                    .expect("button");
                assert!(before[item..].contains(".on_click("), "{handler}");
            }
        }
    }
}
