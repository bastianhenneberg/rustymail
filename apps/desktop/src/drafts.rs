//! Drafts in the UI: when they are saved, and how a row in the folder
//! "Entwürfe" becomes a compose form again.
//!
//! To this device after every pause in typing, at the latest every few
//! seconds; to the server only after a longer quiet spell or when the form
//! closes. Every version there is a new message, and the old one is deleted —
//! that should not happen at the pace of the keyboard.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{ComposeKind, Core, Draft, DraftContent, FolderRole};

use crate::editor::ComposeEvent;
use crate::{ComposeForm, Mailbox, quiet, read_files, timestamp_long};

/// Key context of the compose form: Ctrl+Enter sends from anywhere in it.
pub(crate) const CONTEXT_COMPOSE: &str = "ComposeForm";

actions!(rustymail, [SendMail]);

/// Ctrl+Enter (⌘↩ on the Mac) sends, as in Outlook, Gmail, Thunderbird,
/// Spark and Mimestream. In the address fields the field itself reports it
/// (`InputEvent::PressEnter { secondary: true }`, see `watch`).
pub(crate) fn compose_keys() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        ctrl!("enter"),
        SendMail,
        Some(CONTEXT_COMPOSE),
    )]
}

/// A field of the mail header: no box, and the text starts where the
/// "Von" line does.
pub(crate) fn header_field(field: &Entity<InputState>) -> Input {
    Input::new(field).appearance(false).px_0()
}

/// One line of the mail header: a narrow grey label, then the field, a
/// rule below — a header, not a form of boxes.
pub(crate) fn header_row(label: &'static str, cx: &App) -> Div {
    h_flex()
        .min_h(px(40.0))
        .px_6()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().w(px(64.0)).flex_shrink_0().child(quiet(label, cx)))
}

/// How long the keyboard rests before saving.
const PAUSE: Duration = Duration::from_millis(800);
/// Whoever types without a pause is still saved this often.
const LATEST: Duration = Duration::from_secs(5);
/// How long it stays quiet before the draft goes to the server.
const PAUSE_SERVER: Duration = Duration::from_secs(10);

/// What the compose form knows about its draft.
pub(crate) struct DraftState {
    pub id: String,
    /// The last number handed out (`Core::save_draft`).
    state: i64,
    /// The highest state whose save the core has confirmed. Only when it
    /// reaches `state` is what was sent off last saved.
    confirmed: i64,
    /// What was saved last, at the start the prefill: a reply nobody has
    /// written anything in is not a draft. `None` after an error — then
    /// everything counts as unsaved.
    saved: Option<DraftContent>,
    /// Whether it already exists in the core.
    created: bool,
    /// Files are being read. Sending now would mean: without them.
    pub hangs_on: bool,
    /// Counts the changes to the attachments. An older answer from the core
    /// must not overwrite the newer list.
    attachment_state: u64,
    unsaved_since: Option<Instant>,
    /// When the device last confirmed a save, as "HH:MM" for the header.
    saved_at: Option<String>,
    /// Why the last save failed — the hint as it stands at the bottom of the
    /// form.
    error: Option<String>,
    /// The state whose save failed.
    error_state: i64,
    /// An earlier send broke off, and whether the mail is out is not certain
    /// (Bug #1851): time of the attempt. The form asks.
    pub sending_unclear_since: Option<i64>,
    /// When a timer is replaced, the old one no longer runs out.
    _pause: Option<Task<()>>,
    _pause_server: Option<Task<()>>,
    _fields: Vec<Subscription>,
}

impl DraftState {
    pub(crate) fn new(id: String) -> Self {
        Self {
            id,
            state: 0,
            confirmed: 0,
            saved: None,
            created: false,
            hangs_on: false,
            attachment_state: 0,
            unsaved_since: None,
            saved_at: None,
            error: None,
            error_state: 0,
            sending_unclear_since: None,
            _pause: None,
            _pause_server: None,
            _fields: Vec::new(),
        }
    }

    /// For the header of the form.
    pub(crate) fn display(&self) -> Option<Display> {
        if self.error.is_some() {
            return Some(Display::NotSaved);
        }
        (self.created
            && self.saved.is_some()
            && self.unsaved_since.is_none()
            && self.confirmed >= self.state)
            .then_some(Display::Stored)
    }

    /// The time of the last confirmed save, for "Gespeichert · 03:42".
    pub(crate) fn saved_at(&self) -> Option<&str> {
        self.saved_at.as_deref()
    }

    /// Typed since the last save?
    fn unsaved(&self) -> bool {
        self.unsaved_since.is_some()
    }

    /// An input. Returns since when it is unsaved, and whether only since
    /// just now — then the display changes.
    fn changed(&mut self, now: Instant) -> (Instant, bool) {
        let new = self.unsaved_since.is_none();
        (*self.unsaved_since.get_or_insert(now), new)
    }

    /// The pause is over. The state for the core, or `None` if what is in
    /// the form is already saved.
    fn save_starts(&mut self, content: &DraftContent) -> Option<i64> {
        self.unsaved_since = None;
        if self.saved.as_ref() == Some(content) {
            return None;
        }
        self.state += 1;
        self.saved = Some(content.clone());
        Some(self.state)
    }

    /// The core has answered — to `state`, with the `content` of that time.
    /// The answers can overtake each other.
    fn save_back(&mut self, state: i64, content: DraftContent, error: Option<String>) {
        match error {
            None => {
                self.created = true;
                self.confirmed = self.confirmed.max(state);
                if state > self.error_state {
                    self.error = None;
                }
                // The one sent off last is saved — even if an older one
                // failed in between and emptied `saved`.
                if state == self.state {
                    self.saved = Some(content);
                    self.saved_at = Some(chrono::Local::now().format("%H:%M").to_string());
                }
            }
            // A newer one is already stored: the core keeps the higher
            // state, this error lost nothing.
            Some(_) if state <= self.confirmed => {}
            Some(error) => {
                self.saved = None;
                self.error = Some(error);
                self.error_state = state;
            }
        }
    }
}

/// What the header of the form says about the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Display {
    Stored,
    NotSaved,
}

impl Display {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Display::Stored => "Entwurf gespeichert",
            Display::NotSaved => "Entwurf nicht gesichert",
        }
    }
}

impl ComposeForm {
    /// From here on every input counts. What is in the fields now counts as
    /// the prefill.
    pub(crate) fn watch(&mut self, window: &mut Window, cx: &mut Context<Mailbox>) {
        self.draft.saved = Some(self.content(cx));
        let mut fields: Vec<Subscription> = [&self.to, &self.cc, &self.bcc, &self.subject]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                    InputEvent::Change => this.draft_changed(window, cx),
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.send_compose(window, cx),
                    _ => {}
                })
            })
            .collect();
        fields.push(cx.subscribe_in(
            &self.text,
            window,
            |this, _, event, window, cx| match event {
                ComposeEvent::Changed => this.draft_changed(window, cx),
                ComposeEvent::Hint(hint) => {
                    this.hint = Some(hint.clone());
                    cx.notify();
                }
            },
        ));
        self.draft._fields = fields;
    }

    pub(crate) fn content(&self, cx: &App) -> DraftContent {
        let field = self.text.read(cx);
        DraftContent {
            account_id: self.account_id.clone(),
            kind: self.kind,
            reference_local_id: self.reference.clone(),
            to: self.to.read(cx).value().to_string(),
            cc: self.cc.read(cx).value().to_string(),
            bcc: self.bcc.read(cx).value().to_string(),
            subject: self.subject.read(cx).value().to_string(),
            text: field.document().as_text(),
            with_signature: self.with_signature,
            document: (!field.is_plain_text()).then(|| field.document().clone()),
        }
    }

    fn empty(&self, content: &DraftContent) -> bool {
        self.attachments.is_empty()
            && !self.draft.hangs_on
            && [&content.to, &content.cc, &content.bcc, &content.subject]
                .iter()
                .all(|field| field.trim().is_empty())
            && without_own_text(content.kind, &content.text)
    }
}

impl Mailbox {
    /// The text field of the form with the switch "Formatiert / Nur Text".
    /// The editor fills the compose form below the header (#11800): one
    /// scroll, the editor's own. A fixed box inside a scrolling column
    /// scrolled twice, and the caret followed only the inner one.
    pub(crate) fn compose_field_in_form(&self, compose_form: &ComposeForm) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .px_3()
            .pt_1()
            .child(compose_form.text.clone())
            .into_any_element()
    }

    /// "Nur Text" / "Formatiert schreiben", in the footer: a choice for the
    /// whole mail, not a tool for the text.
    pub(crate) fn compose_format_button(
        &self,
        compose_form: &ComposeForm,
        cx: &mut Context<Self>,
    ) -> Button {
        let plain_text = compose_form.text.read(cx).is_plain_text();
        let field = compose_form.text.clone();
        Button::new("schreibweise")
            .ghost()
            .xsmall()
            .label(if plain_text {
                "Formatiert schreiben"
            } else {
                "Nur Text"
            })
            .tooltip(if plain_text {
                "Mit Formatierung, Listen, Verweisen und Bildern"
            } else {
                "Ohne Formatierung — die Mail geht als reiner Text"
            })
            .on_click(cx.listener(move |_, _, _, cx| {
                field.update(cx, |field, cx| field.set_plain_text(!plain_text, cx));
            }))
    }
}

/// Nothing written. In a new mail the signature alone does not count either;
/// in a reply the quote is still below it.
pub(crate) fn without_own_text(kind: ComposeKind, text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || (kind == ComposeKind::New && text.starts_with("-- \n"))
}

/// What the text field starts with. Room to write at the top, below it the
/// signature, in replies the quote last — the signature above the quote,
/// because the own text is there and the signature belongs to it.
pub(crate) fn prefill(signature: Option<&str>, quote: Option<&str>) -> String {
    signature
        .into_iter()
        .chain(quote)
        .map(|part| format!("\n\n{part}"))
        .collect()
}

impl Mailbox {
    pub(crate) fn is_drafts(&self, folder_id: &str) -> bool {
        self.folder
            .iter()
            .any(|folder| folder.id == folder_id && folder.role == FolderRole::Drafts)
    }

    /// Is the list showing the folder "Entwürfe" right now?
    pub(crate) fn drafts_chosen(&self) -> bool {
        self.selected_folder
            .as_deref()
            .is_some_and(|id| self.is_drafts(id))
    }

    fn sending(&self) -> bool {
        self.compose
            .as_ref()
            .is_some_and(|compose_form| compose_form.running)
    }

    fn compose_form_with(&mut self, draft_id: &str) -> Option<&mut ComposeForm> {
        self.compose
            .as_mut()
            .filter(|compose_form| compose_form.draft.id == draft_id)
    }

    /// After every input in the form.
    pub(crate) fn draft_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let (since, new) = compose_form.draft.changed(Instant::now());
        // "Entwurf gespeichert" is no longer true from now on.
        if new {
            cx.notify();
        }
        let wait = PAUSE.min(LATEST.saturating_sub(since.elapsed()));
        let clock = cx.background_executor().timer(wait);
        compose_form.draft._pause = Some(cx.spawn_in(window, async move |this, cx| {
            clock.await;
            this.update_in(cx, |this, window, cx| this.save_draft(window, cx))
                .ok();
        }));
    }

    /// Sending failed, the form stays. It was saved before; only what was
    /// typed in the meantime needs saving again. Otherwise
    /// "Entwurf gespeichert" would be gone for a pause, although everything
    /// is stored.
    pub(crate) fn after_failed_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .compose
            .as_ref()
            .is_some_and(|compose_form| compose_form.draft.unsaved())
        {
            self.draft_changed(window, cx);
        }
    }

    /// Saves to this device, in the background.
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        // When sending it is already saved; if sending fails, it goes on here.
        if compose_form.running {
            return;
        }
        let content = compose_form.content(cx);
        let Some(state) = compose_form.draft.save_starts(&content) else {
            cx.notify();
            return;
        };
        // Images in the text are stored with the draft, not in the document.
        let images = compose_form
            .text
            .update(cx, |field, _| field.take_new_images());
        let back = images.clone();
        let field = compose_form.text.clone();
        let id = compose_form.draft.id.clone();
        let then = content.clone();
        let attachment_state = compose_form.draft.attachment_state;
        let asked = id.clone();
        // Bug #1852: once "Entwurf gespeichert" was missing, not reproducible.
        // The time until the answer goes into the log, so that next time one
        // can see whether the answer came late or was only not drawn.
        let dispatched = Instant::now();
        self.in_core(
            window,
            cx,
            async move {
                let attachments = core.save_draft(id.clone(), state, content).await?;
                if !images.is_empty() {
                    core.save_draft_images(id, images).await?;
                }
                Ok::<_, mail_core::CoreError>(attachments)
            },
            move |this, result, window, cx| {
                if result.is_err() {
                    field.update(cx, |field, _| field.return_images(&back));
                }
                tracing::debug!(
                    draft = %asked,
                    state,
                    duration_ms = dispatched.elapsed().as_millis() as u64,
                    success = result.is_ok(),
                    "save answered"
                );
                let Some(compose_form) = this.compose_form_with(&asked) else {
                    tracing::debug!(draft = %asked, "save answered, form already closed");
                    return;
                };
                let hint = result
                    .as_ref()
                    .err()
                    .map(|error| format!("Der Entwurf ließ sich nicht sichern: {error}"));
                let before = compose_form.draft.error.clone();
                compose_form.draft.save_back(state, then, hint);
                let after = compose_form.draft.error.clone();
                match result {
                    Ok(attachments) => {
                        if compose_form.draft.attachment_state == attachment_state {
                            compose_form.attachments = attachments;
                        }
                        this.draft_to_server_soon(window, cx);
                        if this.drafts_chosen() {
                            this.reload_list(window, cx);
                        }
                    }
                    Err(error) => tracing::error!(%error, state, "draft not saved"),
                }
                this.refresh_error_hint(before, after);
            },
        );
    }

    /// Saves right away and waits for it — above all for whatever closes the
    /// form or builds on its draft. No network, one write in the database;
    /// and only this way is it certain that the text is stored BEFORE the
    /// form lets go of it.
    ///
    /// `create`: even if nothing has changed.
    fn save_draft_now(&mut self, create: bool, cx: &mut Context<Self>) -> bool {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return true;
        };
        let content = compose_form.content(cx);
        compose_form.draft._pause = None;
        compose_form.draft.unsaved_since = None;
        let images = compose_form
            .text
            .update(cx, |field, _| field.take_new_images());
        let unchanged = compose_form.draft.saved.as_ref() == Some(&content) && images.is_empty();
        if unchanged
            && (compose_form.draft.created || !create)
            && compose_form.draft.state_present()
        {
            return true;
        }
        compose_form.draft.state += 1;
        let id = compose_form.draft.id.clone();
        let state = compose_form.draft.state;
        let then = content.clone();
        let back = images.clone();
        let saved = self.runtime.block_on({
            let content = content.clone();
            async move {
                let attachments = core.save_draft(id.clone(), state, content).await?;
                if !images.is_empty() {
                    core.save_draft_images(id, images).await?;
                }
                Ok::<_, mail_core::CoreError>(attachments)
            }
        });
        if saved.is_err() {
            compose_form
                .text
                .update(cx, |field, _| field.return_images(&back));
        }
        let before = compose_form.draft.error.clone();
        let hint = saved
            .as_ref()
            .err()
            .map(|error| format!("Der Entwurf ließ sich nicht sichern: {error}"));
        compose_form.draft.save_back(state, then, hint);
        let after = compose_form.draft.error.clone();
        let ok = match saved {
            Ok(attachments) => {
                compose_form.attachments = attachments;
                true
            }
            Err(error) => {
                tracing::error!(%error, state, "draft not saved");
                false
            }
        };
        self.refresh_error_hint(before, after);
        cx.notify();
        ok
    }

    /// The hint at the bottom of the form follows the save error: a new one
    /// is shown there, and one that a later save has settled is taken away
    /// again — unless something else has long since replaced it.
    fn refresh_error_hint(&mut self, before: Option<String>, after: Option<String>) {
        if after == before {
            return;
        }
        match after {
            Some(new) => self.hint = Some(new),
            None => {
                if self.hint == before {
                    self.hint = None;
                }
            }
        }
    }

    fn draft_to_server_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let account_id = compose_form.account_id.clone();
        let clock = cx.background_executor().timer(PAUSE_SERVER);
        compose_form.draft._pause_server = Some(cx.spawn_in(window, async move |this, cx| {
            clock.await;
            this.update_in(cx, |this, window, cx| {
                this.drafts_to_server(account_id, window, cx)
            })
            .ok();
        }));
    }

    /// Brings the account's drafts to the server. If that fails, nothing is
    /// lost and there is nothing to report: the text is stored here, and
    /// every sync tries again.
    pub(crate) fn drafts_to_server(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        // If the server has no such folder yet, the core creates it now; then
        // it has to go into the sidebar as well.
        let folder_missing = self.selected_account.as_deref() == Some(account_id.as_str())
            && !self.folder.is_empty()
            && !self
                .folder
                .iter()
                .any(|folder| folder.role == FolderRole::Drafts);
        let asked = account_id.clone();
        self.in_core(
            window,
            cx,
            async move {
                core.sync_drafts(account_id.clone()).await?;
                if folder_missing {
                    return core.folders(account_id).await.map(Some);
                }
                Ok(None)
            },
            move |this, result, window, cx| match result {
                Ok(folder) => {
                    if let Some(folder) = folder
                        && this.selected_account.as_deref() == Some(asked.as_str())
                    {
                        this.folder = folder;
                    }
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
                Err(error) => tracing::warn!(%error, "drafts not on the server yet"),
            },
        );
    }

    /// Puts the open form away. What is in it is then in "Entwürfe" —
    /// without asking. `false` if the form has to stay open: it is being
    /// sent right now, or saving failed.
    /// Opens the Cc (`cc`) or Bcc row and puts the cursor there.
    pub(crate) fn show_header_row(
        &mut self,
        cc: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(compose_form) = self.compose.as_mut() else {
            return;
        };
        let field = if cc {
            compose_form.show_cc = true;
            compose_form.cc.clone()
        } else {
            compose_form.show_bcc = true;
            compose_form.bcc.clone()
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn close_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(compose_form) = self.compose.as_ref() else {
            return true;
        };
        if compose_form.running {
            return false;
        }
        if compose_form.empty(&compose_form.content(cx)) {
            self.discard_compose(window, cx);
            return true;
        }
        if !self.save_draft_now(false, cx) {
            return false;
        }
        let Some(compose_form) = self.compose.take() else {
            return true;
        };
        self.hint = None;
        cx.notify();
        if compose_form.draft.created {
            if self.drafts_chosen() {
                self.reload_list(window, cx);
            }
            self.drafts_to_server(compose_form.account_id, window, cx);
        }
        true
    }

    /// The window closes. Only save; the next start brings it to the server.
    /// If saving fails, the window stays open once and shows why — the second
    /// time it closes, otherwise one would never get out.
    pub(crate) fn close_window(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(compose_form) = self.compose.as_ref() else {
            return true;
        };
        let already_warned = compose_form.draft.saved.is_none();
        compose_form.running
            || compose_form.empty(&compose_form.content(cx))
            || self.save_draft_now(false, cx)
            || already_warned
    }

    /// Not while sending: the mail would go out anyway.
    pub(crate) fn discard_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.take()) else {
            return;
        };
        self.hint = None;
        cx.notify();
        let account_id = compose_form.account_id.clone();
        // Even without a created draft: a save may still be on its way, and
        // it must not create the draft again afterwards.
        self.in_core(
            window,
            cx,
            async move { core.discard_draft(compose_form.draft.id.clone()).await },
            move |this, result, window, cx| match result {
                Ok(()) => {
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                    this.drafts_to_server(account_id, window, cx);
                }
                Err(error) => {
                    this.hint = Some(format!("Der Entwurf ließ sich nicht verwerfen: {error}"))
                }
            },
        );
    }

    /// Before sending: what is in the form has to be in the draft, because
    /// that is what is sent. `None` if it cannot go.
    pub(crate) fn draft_for_sending(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !self.save_draft_now(true, cx) {
            return None;
        }
        Some(self.compose.as_ref()?.draft.id.clone())
    }

    /// Attaches files. The draft is created for this if it does not exist
    /// yet — even whoever closes the form meanwhile finds them in "Entwürfe"
    /// afterwards.
    pub(crate) fn attach_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.sending() || !self.save_draft_now(true, cx) {
            return;
        }
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        compose_form.draft.hangs_on = true;
        compose_form.draft.attachment_state += 1;
        let id = compose_form.draft.id.clone();
        let account_id = compose_form.account_id.clone();
        self.hint = None;
        cx.notify();
        let asked = id.clone();
        self.in_core(
            window,
            cx,
            async move {
                let (files, mut error) = tokio::task::spawn_blocking(move || read_files(&paths))
                    .await
                    .unwrap_or_else(|reason| (Vec::new(), vec![reason.to_string()]));
                let attachments = match files.is_empty() {
                    true => None,
                    false => match core.attach_to_draft(id, files).await {
                        Ok(attachments) => Some(attachments),
                        Err(reason) => {
                            error.push(reason.to_string());
                            None
                        }
                    },
                };
                (attachments, error)
            },
            move |this, (attachments, error), window, cx| {
                if !error.is_empty() {
                    this.hint = Some(error.join(" "));
                }
                if let Some(compose_form) = this.compose_form_with(&asked) {
                    compose_form.draft.hangs_on = false;
                    if let Some(attachments) = attachments {
                        compose_form.attachments = attachments;
                    }
                    this.draft_to_server_soon(window, cx);
                } else {
                    this.drafts_to_server(account_id, window, cx);
                }
            },
        );
    }

    /// Removes an attachment, a forwarded one too.
    pub(crate) fn remove_attachment(
        &mut self,
        position: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let meant = |compose_form: &ComposeForm| {
            compose_form
                .attachments
                .get(position)
                .map(|attachment| (attachment.id.clone(), attachment.file_name.clone()))
        };
        let Some((_, name)) = self.compose.as_ref().and_then(meant) else {
            return;
        };
        if self.sending() {
            return;
        }
        // Before the first save the attachments of a forward still carry the
        // original's ID; afterwards, at the same position, their own.
        if !self.save_draft_now(true, cx) {
            return;
        }
        let Some((attachment_id, _)) = self
            .compose
            .as_ref()
            .and_then(meant)
            .filter(|(_, now)| *now == name)
        else {
            return;
        };
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_mut()) else {
            return;
        };
        compose_form.draft.attachment_state += 1;
        let id = compose_form.draft.id.clone();
        let asked = id.clone();
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.remove_draft_attachment(id, attachment_id).await },
            move |this, result, window, cx| match result {
                Ok(attachments) => {
                    if let Some(compose_form) = this.compose_form_with(&asked) {
                        compose_form.attachments = attachments;
                        this.draft_to_server_soon(window, cx);
                    }
                }
                Err(error) => this.hint = Some(error.to_string()),
            },
        );
    }

    /// Opens a row from "Entwürfe" to go on writing — instead of showing it
    /// as a thread.
    pub(crate) fn open_draft(
        &mut self,
        core: Arc<Core>,
        folder_id: String,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.back(cx);
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.open_draft(folder_id, key).await },
            |this, result, window, cx| match result {
                // Another form in the meantime? Then that one wins.
                Ok(_) if this.compose.is_some() => {}
                Ok(draft) => {
                    if draft.loses_formatting {
                        this.hint = Some(
                            "Dieser Entwurf kam mit Formatierung aus einem anderen Programm. \
                             Schreibst du hier weiter, bleibt davon nur der Text."
                                .to_owned(),
                        );
                    }
                    let account_id = draft.content.account_id.clone();
                    this.compose = Some(ComposeForm::from_draft(draft, window, cx));
                    this.load_signature(account_id, window, cx);
                    // A foreign one is now an own one and so has a new ID
                    // in the list.
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
                Err(error) => {
                    this.hint = Some(error.to_string());
                    // Sent or deleted elsewhere: the row is out of date.
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                }
            },
        );
    }

    /// Above the form when an earlier send broke off: the person decides —
    /// "Trotzdem senden" or "Als gesendet behandeln". The core does not send
    /// such a draft again on its own.
    pub(crate) fn sending_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let compose_form = self.compose.as_ref()?;
        let since = compose_form.draft.sending_unclear_since?;
        let text = format!(
            "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. \
             Beim Senden am {} brach die App ab.",
            timestamp_long(since)
        );
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().warning)
                .bg(cx.theme().warning.opacity(0.08))
                .child(div().text_sm().child(text))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("versand-trotzdem")
                                .small()
                                .label("Trotzdem senden")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_sending(false, window, cx)
                                })),
                        )
                        .child(
                            Button::new("versand-als-gesendet")
                                .small()
                                .label("Als gesendet behandeln")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_sending(true, window, cx)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn resolve_sending(&mut self, sent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(compose_form)) = (self.core.clone(), self.compose.as_ref()) else {
            return;
        };
        if compose_form.running {
            return;
        }
        let id = compose_form.draft.id.clone();
        let account_id = compose_form.account_id.clone();
        let asked = id.clone();
        self.hint = None;
        self.in_core(
            window,
            cx,
            async move { core.resolve_draft_submission(id, sent).await },
            move |this, result, window, cx| match result {
                Ok(()) if sent => {
                    if this.compose_form_with(&asked).is_some() {
                        this.compose = None;
                    }
                    this.hint = Some("Als gesendet abgelegt.".to_owned());
                    if this.drafts_chosen() {
                        this.reload_list(window, cx);
                    }
                    this.drafts_to_server(account_id, window, cx);
                }
                // "Trotzdem senden": explicitly wanted, so go right away.
                Ok(()) => {
                    if let Some(compose_form) = this.compose_form_with(&asked) {
                        compose_form.draft.sending_unclear_since = None;
                        this.send_compose(window, cx);
                    }
                }
                Err(error) => this.hint = Some(error.to_string()),
            },
        );
    }

    /// Does this row of the list belong to the open form?
    pub(crate) fn row_is_form(&self, thread_id: &str) -> bool {
        self.compose.as_ref().is_some_and(|compose_form| {
            thread_id.strip_prefix("entwurf:") == Some(compose_form.draft.id.as_str())
        })
    }
}

impl DraftState {
    /// A state saved in the background may still be on its way; then it is
    /// better to save once more before closing.
    fn state_present(&self) -> bool {
        self.created || self.state == 0
    }

    pub(crate) fn off(draft: &Draft) -> Self {
        Self {
            state: draft.state,
            confirmed: draft.state,
            created: true,
            sending_unclear_since: draft.sending_unclear_since,
            ..Self::new(draft.id.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it contains GPUI's own `test`.
    use super::{
        ComposeKind, Display, DraftContent, DraftState, Instant, prefill, without_own_text,
    };

    fn content(text: &str) -> DraftContent {
        DraftContent {
            account_id: "k".into(),
            kind: ComposeKind::New,
            reference_local_id: None,
            to: "a@b.de".into(),
            cc: String::new(),
            bcc: String::new(),
            subject: "B".into(),
            text: text.into(),
            with_signature: false,
            document: None,
        }
    }

    /// Bug #1852: when "Entwurf gespeichert" shows — in the order in which
    /// `draft_changed` and `save_draft` change the state.
    #[test]
    fn the_display_follows_saving_a_new_mail() {
        let mut state = DraftState::new("e".into());
        // Form open, prefill saved: nothing saved, nothing shown.
        state.saved = Some(content(""));
        assert_eq!(state.display(), None);
        // Typed.
        state.unsaved_since = Some(Instant::now());
        assert_eq!(state.display(), None);
        // Pause over, save on its way: not created yet.
        state.unsaved_since = None;
        state.saved = Some(content("Hallo"));
        assert_eq!(state.display(), None);
        // Answer is in.
        state.created = true;
        assert_eq!(state.display(), Some(Display::Stored));
        // Typed on: gone until the next save begins.
        state.unsaved_since = Some(Instant::now());
        assert_eq!(state.display(), None);
        state.unsaved_since = None;
        assert_eq!(state.display(), Some(Display::Stored));
        // Error while saving: do not claim it is saved.
        state.saved = None;
        assert_eq!(state.display(), None);
    }

    /// A form whose first save is confirmed.
    fn saved_with(text: &str) -> DraftState {
        let mut state = DraftState::new("e".into());
        state.saved = Some(content(""));
        state.changed(Instant::now());
        let first_one = state.save_starts(&content(text)).unwrap();
        state.save_back(first_one, content(text), None);
        assert_eq!(state.display(), Some(Display::Stored));
        state
    }

    /// Bug #1852, gap 1: if the save fails, the header says so — the hint at
    /// the bottom is below the text field and cannot be seen without
    /// scrolling. If a later one succeeds, it is gone.
    #[test]
    fn a_failed_save_stays_in_the_header_until_a_later_one_succeeds() {
        let mut state = saved_with("Hallo");
        state.changed(Instant::now());
        let second = state.save_starts(&content("Hallo Welt")).unwrap();
        state.save_back(second, content("Hallo Welt"), Some("voll".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        // Typed on: unsaved stays unsaved.
        state.changed(Instant::now());
        assert_eq!(state.display(), Some(Display::NotSaved));
        let third = state.save_starts(&content("Hallo Welt!")).unwrap();
        state.save_back(third, content("Hallo Welt!"), None);
        assert_eq!(state.display(), Some(Display::Stored));
    }

    /// Bug #1852, gap 4: the answers overtake each other. If the error of an
    /// older state comes after the success of the newer one, the draft is
    /// still saved — the core keeps the higher state.
    #[test]
    fn a_late_error_of_an_older_state_does_not_take_the_display_away() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(new, content("ABC"), None);
        state.save_back(old_save, content("AB"), Some("gesperrt".into()));
        assert_eq!(state.display(), Some(Display::Stored));
        // And nothing counts as unsaved: the same input does not save again.
        assert_eq!(state.save_starts(&content("ABC")), None);
    }

    /// Gap 4, the other way round: the older one fails first, the newer one
    /// is still on its way and then succeeds. The newer one is saved — the
    /// display comes back without typing again.
    #[test]
    fn success_of_the_newer_state_restores_the_display_after_an_error() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(old_save, content("AB"), Some("gesperrt".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        state.save_back(new, content("ABC"), None);
        assert_eq!(state.display(), Some(Display::Stored));
        assert_eq!(state.save_starts(&content("ABC")), None);
    }

    /// Gap 4, third case: a late success of an older state says nothing about
    /// the newer one. As long as its answer is missing, "gespeichert" does
    /// not show; if it fails, "nicht gesichert" shows.
    #[test]
    fn a_late_success_of_an_older_state_claims_nothing_about_the_newer() {
        let mut state = saved_with("A");
        state.changed(Instant::now());
        let old_save = state.save_starts(&content("AB")).unwrap();
        state.changed(Instant::now());
        let new = state.save_starts(&content("ABC")).unwrap();
        state.save_back(old_save, content("AB"), None);
        assert_eq!(state.display(), None);
        state.save_back(new, content("ABC"), Some("voll".into()));
        assert_eq!(state.display(), Some(Display::NotSaved));
        // The newer one is not saved: it is tried again next time.
        assert_eq!(state.save_starts(&content("ABC")), Some(new + 1));
    }

    /// Gap 3: the first input after a save reports that the display changes —
    /// otherwise "gespeichert" stays while typing, until something else
    /// redraws. Further inputs report nothing.
    #[test]
    fn the_first_input_after_saving_changes_the_display() {
        let mut state = saved_with("A");
        let (_, new) = state.changed(Instant::now());
        assert!(new);
        assert_eq!(state.display(), None);
        let (_, new) = state.changed(Instant::now());
        assert!(!new);
    }

    /// Gap 2 (sending in progress): `save_draft` returns early then, the
    /// state stays unsaved until sending fails and `draft_changed` saves
    /// again. What the state has to do meanwhile: keep the old time, so
    /// that `LATEST` applies right away.
    #[test]
    fn typed_while_sending_stays_unsaved_with_the_first_time() {
        let mut state = saved_with("A");
        let early = Instant::now();
        state.changed(early);
        let (since, new) = state.changed(Instant::now());
        assert_eq!((since, new), (early, false));
        assert_eq!(state.display(), None);
        assert!(state.unsaved());
        // Sending failed, pause over: what was typed goes to the core.
        assert!(state.save_starts(&content("A und mehr")).is_some());
    }

    /// Gap 2, the other way round: nothing typed while sending. After the
    /// failure nothing is unsaved — the display stays.
    #[test]
    fn without_input_while_sending_the_display_stays_after_failure() {
        let state = saved_with("A");
        assert!(!state.unsaved());
        assert_eq!(state.display(), Some(Display::Stored));
    }

    #[test]
    fn the_signature_stands_above_the_quote() {
        assert_eq!(prefill(None, None), "");
        assert_eq!(prefill(Some("-- \nB"), None), "\n\n-- \nB");
        assert_eq!(prefill(None, Some("> x")), "\n\n> x");
        assert_eq!(prefill(Some("-- \nB"), Some("> x")), "\n\n-- \nB\n\n> x");
    }

    #[test]
    fn the_signature_alone_is_no_message() {
        assert!(without_own_text(ComposeKind::New, "\n\n-- \nBastian"));
        assert!(without_own_text(ComposeKind::Reply, " \n"));
        assert!(!without_own_text(ComposeKind::New, "Hallo\n\n-- \nBastian"));
        // The quote is below it; that was always allowed.
        assert!(!without_own_text(ComposeKind::Reply, "\n\n-- \nB\n\n> x"));
    }
}
