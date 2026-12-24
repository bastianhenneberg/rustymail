//! "Zusammenfassen" in the reading view (#11762): the button in the
//! conversation's bar, the display while it runs, and the finished summary
//! at the top of the conversation — above the timeline's line, not as an
//! item on it.
//!
//! A summary is a suggestion: clearly marked as one, with its source,
//! closable, and only in memory. It is asked for only at the push of a
//! button (Bastian, 22.12.2026: "Erst Knopfdruck"), and only for an account
//! that has consented — otherwise a hint with the way into the settings is
//! shown, and nothing goes out.
//!
//! "Antwort vorschlagen" next to it works the same way. The finished
//! suggestion stands on its card, with a field below for what should be
//! different ("schlag fünf Termine vor"), as often as one likes (#11903).
//! "Übernehmen" puts it into the ordinary reply window, and it is a draft
//! from then on; nothing here can send it (`writing_assistant::tests`).
//!
//! "Ordner vorschlagen" ends in a button "Verschieben nach …". Only a click
//! on it moves the conversation, through the same [`Mailbox::file`] as
//! dragging, with the same undo.

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantError, AssistantSource, ComposeKind, FolderSuggestion};

use crate::assistant_settings::origin;
use crate::context_menu::Target;
use crate::settings::Section;
use crate::{Mailbox, Symbol, name_or_address, quiet, reply_target, tool};

/// What is shown for a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    /// The request is running. `ollama`: the model may still be loading.
    Running {
        origin: String,
        ollama: bool,
    },
    Done {
        text: String,
        origin: String,
    },
    Error {
        notice: String,
        /// Can be fixed in the settings.
        to_settings: bool,
    },
    /// Not an error but a setting: the assistant is not switched on for this
    /// account. With the way into the settings.
    Hint {
        notice: String,
    },
}

/// The display per conversation (account, conversation). Only in memory:
/// after quitting it is gone, as in the core.
#[derive(Default)]
pub(crate) struct Summaries {
    per: HashMap<(String, String), Display>,
}

/// A suggested reply per conversation, and which message it answers: the one
/// "Antworten" means ([`reply_target`]) at the click. The core hands the model
/// the conversation only up to there, so newer mail does not change it. Gone
/// as soon as it is taken over: then it is a draft. Only in memory, like the
/// whole round of instructions.
#[derive(Default)]
pub(crate) struct ReplySuggestions {
    per: HashMap<(String, String), SuggestedReply>,
    /// Counts the requests: an answer to an older one is dropped.
    request: u64,
}

struct SuggestedReply {
    /// The folder the conversation was opened in; the message belongs to it.
    folder: String,
    /// The message it answers.
    answered: String,
    /// The card's heading, naming whose message that is.
    title: String,
    /// The text so far and its source. `None` until the first one arrives.
    draft: Option<(String, String)>,
    /// What is worked into `draft`, oldest first.
    instructions: Vec<String>,
    /// Running, or why the last request failed. Never [`Display::Done`].
    notice: Option<Display>,
    request: u64,
    field: Entity<InputState>,
    _enter: Subscription,
}

impl ReplySuggestions {
    /// The entry that waits for the answer to `request`. `None` if it was
    /// closed in the meantime, or asked for anew: then the answer is dropped.
    fn awaiting(&mut self, key: &(String, String), request: u64) -> Option<&mut SuggestedReply> {
        self.per
            .get_mut(key)
            .filter(|entry| entry.request == request)
    }
}

impl SuggestedReply {
    fn running(&self) -> bool {
        matches!(self.notice, Some(Display::Running { .. }))
    }
}

/// The error of a revision: "too long" is about all of the round here, not
/// about the conversation alone.
fn revision_error(error: &AssistantError) -> Display {
    match error {
        AssistantError::TooLong { chars, limit } => Display::Error {
            notice: mail_texts::revise_too_long(*chars, *limit),
            to_settings: false,
        },
        other => error_display(other),
    }
}

/// A suggested folder per conversation. Gone with the click that moves it.
#[derive(Default)]
pub(crate) struct FolderSuggestions {
    per: HashMap<(String, String), SuggestedFolder>,
}

struct SuggestedFolder {
    display: Display,
    /// The folder the conversation was in when asked. In another one the
    /// suggestion no longer applies.
    from: String,
    /// With [`Display::Done`]; `None`: no folder fits.
    to: Option<FolderSuggestion>,
}

/// Which of the cards.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Summary,
    Reply,
    Folder,
}

impl Card {
    fn id(self) -> &'static str {
        // i18n: keep-start — element ids
        match self {
            Self::Summary => "zusammenfassung",
            Self::Reply => "antwortvorschlag",
            Self::Folder => "ordnervorschlag",
        }
        // i18n: keep-end
    }

    fn close_id(self) -> &'static str {
        // i18n: keep-start — element ids
        match self {
            Self::Summary => "zusammenfassung-schliessen",
            Self::Reply => "antwortvorschlag-schliessen",
            Self::Folder => "ordnervorschlag-schliessen",
        }
        // i18n: keep-end
    }

    fn title(self) -> &'static str {
        match self {
            Self::Summary => mail_texts::summary(),
            Self::Reply => mail_texts::reply_suggestion(),
            Self::Folder => mail_texts::folder_suggestion(),
        }
    }

    fn running(self, origin: &str, ollama: bool) -> String {
        match self {
            Self::Summary => running_sentence(origin, ollama),
            Self::Reply => running_with(mail_texts::suggesting_reply(who(origin)), ollama),
            Self::Folder => running_with(mail_texts::suggesting_folder(who(origin)), ollama),
        }
    }
}

/// From this width of the reading view on, the toolbar has room for the three
/// buttons with their names, in German, next to "Allen antworten". Below it
/// they would push each other and "Schließen" out of the window.
const BUTTONS_FIT: f32 = 800.0;

/// The account of a folder id (`account/path`).
pub(crate) fn account_of(folder_id: &str) -> &str {
    folder_id
        .split_once('/')
        .map_or(folder_id, |(account, _)| account)
}

/// A core error as a sentence for the display, and whether the settings
/// help. The core's sentences are German already and contain neither key
/// nor mail; here only what the person can do is added.
pub(crate) fn error_display(error: &AssistantError) -> Display {
    use AssistantError as F;
    let (notice, to_settings) = match error {
        F::NoConsent { .. } => {
            return Display::Hint {
                notice: mail_texts::assistant_not_enabled_nothing_sent().to_owned(),
            };
        }
        F::MissingKey => (mail_texts::claude_no_api_key().to_owned(), true),
        F::KeyRejected => (mail_texts::anthropic_key_rejected_check().to_owned(), true),
        F::TooManyRequests {
            retry_in_s: Some(seconds),
        } => (mail_texts::too_many_requests_retry_in(*seconds), false),
        F::Off
        | F::ModelNotFound { .. }
        | F::OllamaUnreachable { .. }
        | F::ModelNotLoaded { .. }
        | F::InvalidAddress { .. } => (error.to_string(), true),
        another => (another.to_string(), false),
    };
    Display::Error {
        notice,
        to_settings,
    }
}

/// The source's name for a running sentence. "von Claude" / "by Claude" →
/// "Claude": the origin is made in the language of the moment, which may
/// have changed since.
pub(crate) fn who(origin: &str) -> &str {
    ["von ", "by "] // i18n: keep — prefixes of origin_* in both languages
        .iter()
        .find_map(|prefix| origin.strip_prefix(prefix))
        .unwrap_or(origin)
}

/// The text of the running display. Honest for Ollama: a model that exists
/// but is not loaded is loaded by Ollama itself on the first call, and
/// RustyMail does not ask whether it is loaded already.
pub(crate) fn running_sentence(origin: &str, ollama: bool) -> String {
    if ollama {
        mail_texts::summarizing_ollama(who(origin))
    } else {
        mail_texts::summarizing(who(origin))
    }
}

/// The same for the other actions, from their own sentence.
pub(crate) fn running_with(sentence: String, ollama: bool) -> String {
    if ollama {
        format!("{sentence} {}", mail_texts::ollama_may_load_model())
    } else {
        sentence
    }
}

impl Mailbox {
    /// The open conversation: folder and conversation, if one is open.
    fn current_thread(&self) -> Option<(String, String)> {
        Some((self.thread_folder.clone()?, self.selected_thread.clone()?))
    }

    fn summary_key(&self) -> Option<(String, String)> {
        let (folder, thread) = self.current_thread()?;
        Some((account_of(&folder).to_owned(), thread))
    }

    /// What the assistant offers in the conversation's bar: three buttons, or
    /// where they do not fit one menu with the same three.
    pub(crate) fn assistant_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let widths = self.widths();
        if self.window_width - widths.sidebar - widths.list < BUTTONS_FIT {
            return self
                .assistant_menu(cx)
                .map(IntoElement::into_any_element)
                .into_iter()
                .collect();
        }
        [
            self.summarize_button(cx),
            self.suggest_reply_button(cx),
            self.suggest_folder_button(cx),
        ]
        .into_iter()
        .flatten()
        .map(IntoElement::into_any_element)
        .collect()
    }

    fn assistant_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.assistant.source == AssistantSource::Off || self.messages.is_empty() {
            return None;
        }
        let key = self.summary_key()?;
        let running = |display: Option<&Display>| matches!(display, Some(Display::Running { .. }));
        let summary = running(self.summaries.per.get(&key));
        let reply = self
            .reply_suggestions
            .per
            .get(&key)
            .is_some_and(SuggestedReply::running);
        let folder = running(
            self.folder_suggestions
                .per
                .get(&key)
                .map(|entry| &entry.display),
        );
        type Action = fn(&mut Mailbox, &mut Window, &mut Context<Mailbox>);
        let entries: [(&str, Symbol, bool, Action); 3] = [
            (
                mail_texts::summarize(),
                Symbol::Sparkles,
                summary,
                Self::summarize,
            ),
            (
                mail_texts::suggest_reply(),
                Symbol::Reply,
                reply,
                Self::suggest_reply,
            ),
            (
                mail_texts::suggest_folder(),
                Symbol::Folder,
                folder,
                Self::suggest_folder,
            ),
        ];
        let mailbox = cx.entity().downgrade();
        Some(
            Button::new("assistent-menue") // i18n: keep — element id
                .ghost()
                .small()
                .icon(Symbol::Sparkles)
                .tooltip(mail_texts::assistant())
                .loading(summary || reply || folder)
                .dropdown_menu(move |mut menu, _window, _cx| {
                    for (name, symbol, disabled, action) in entries {
                        let mailbox = mailbox.clone();
                        menu = menu.item(
                            PopupMenuItem::new(name)
                                .icon(symbol)
                                .disabled(disabled)
                                .on_click(move |_, window, cx| {
                                    mailbox.update(cx, |this, cx| action(this, window, cx)).ok();
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    /// The button in the conversation's bar. Only when a source is chosen;
    /// without consent for the account, the hint says why it sends
    /// nothing.
    pub(crate) fn summarize_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.assistant.source == AssistantSource::Off || self.messages.is_empty() {
            return None;
        }
        let (account, _) = self.summary_key()?;
        let running = matches!(
            self.summary_key()
                .and_then(|key| self.summaries.per.get(&key)),
            Some(Display::Running { .. })
        );
        let button = Button::new("zusammenfassen") // i18n: keep — element id
            .ghost()
            .small()
            .icon(Symbol::Sparkles)
            .label(mail_texts::summarize())
            .tooltip(if self.assistant.consented(&account) {
                mail_texts::summarize_tooltip()
            } else {
                mail_texts::not_enabled_for_account()
            })
            .loading(running)
            .disabled(running)
            .on_click(cx.listener(|this, _, window, cx| this.summarize(window, cx)));
        Some(button)
    }

    fn summarize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some((folder, thread))) = (self.core.clone(), self.current_thread())
        else {
            return;
        };
        let key = (account_of(&folder).to_owned(), thread.clone());
        // Without consent the UI does not even ask; the core would refuse it
        // just the same.
        if !self.assistant.consented(&key.0) {
            self.summaries.per.insert(
                key,
                error_display(&AssistantError::NoConsent {
                    account_id: String::new(),
                }),
            );
            cx.notify();
            return;
        }
        let source = self.assistant.source.clone();
        let origin = origin(&source).unwrap_or_default();
        let ollama = matches!(source, AssistantSource::Ollama { .. });
        self.summaries.per.insert(
            key.clone(),
            Display::Running {
                origin: origin.clone(),
                ollama,
            },
        );
        cx.notify();
        self.in_core(
            window,
            cx,
            async move { core.assistant_summarize(folder, thread).await },
            move |this, result, _window, _cx| {
                let display = match result {
                    Ok(text) => Display::Done { text, origin },
                    Err(error) => error_display(&error),
                };
                // If the display was closed in the meantime, it stays closed.
                if let Some(entry) = this.summaries.per.get_mut(&key) {
                    *entry = display;
                }
            },
        );
    }

    /// Next to "Zusammenfassen", with the same rules.
    pub(crate) fn suggest_reply_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.assistant.source == AssistantSource::Off || self.messages.is_empty() {
            return None;
        }
        let key = self.summary_key()?;
        let running = self
            .reply_suggestions
            .per
            .get(&key)
            .is_some_and(SuggestedReply::running);
        let target = reply_target(&self.messages, &self.expanded)?;
        Some(
            Button::new("antwort-vorschlagen") // i18n: keep — element id
                .ghost()
                .small()
                .icon(Symbol::Reply)
                .label(mail_texts::suggest_reply())
                .tooltip(if !self.assistant.consented(&key.0) {
                    mail_texts::not_enabled_for_account().to_owned()
                } else if target.from_me {
                    mail_texts::suggest_reply_own_tooltip().to_owned()
                } else {
                    mail_texts::suggest_reply_tooltip(name_or_address(&target.from))
                })
                .loading(running)
                .disabled(running)
                .on_click(cx.listener(|this, _, window, cx| this.suggest_reply(window, cx))),
        )
    }

    fn suggest_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some((folder, thread)), Some(target)) = (
            self.core.clone(),
            self.current_thread(),
            reply_target(&self.messages, &self.expanded),
        ) else {
            return;
        };
        let answered = target.id.clone();
        let title = if target.from_me {
            mail_texts::reply_suggestion_own().to_owned()
        } else {
            mail_texts::reply_suggestion_to(name_or_address(&target.from))
        };
        // The account of the conversation is the one that replies
        // (`adopt_reply_suggestion`), so its consent counts.
        let key = (account_of(&folder).to_owned(), thread.clone());
        let field = cx.new(|cx| {
            InputState::new(window, cx).placeholder(mail_texts::revise_reply_placeholder())
        });
        let enter = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.revise_reply(window, cx);
            }
        });
        let request = self.next_reply_request();
        let mut entry = SuggestedReply {
            folder: folder.clone(),
            answered: answered.clone(),
            title,
            draft: None,
            instructions: Vec::new(),
            notice: None,
            request,
            field,
            _enter: enter,
        };
        if !self.assistant.consented(&key.0) {
            entry.notice = Some(error_display(&AssistantError::NoConsent {
                account_id: String::new(),
            }));
            self.reply_suggestions.per.insert(key, entry);
            cx.notify();
            return;
        }
        let (running, origin) = self.reply_running();
        entry.notice = Some(running);
        self.reply_suggestions.per.insert(key.clone(), entry);
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.assistant_suggest_reply(folder, thread, answered, None)
                    .await
            },
            move |this, result, _window, _cx| {
                let Some(entry) = this.reply_suggestions.awaiting(&key, request) else {
                    return;
                };
                match result {
                    Ok(text) => {
                        entry.draft = Some((text, origin));
                        entry.notice = None;
                    }
                    Err(error) => entry.notice = Some(error_display(&error)),
                }
            },
        );
    }

    fn next_reply_request(&mut self) -> u64 {
        self.reply_suggestions.request += 1;
        self.reply_suggestions.request
    }

    /// The running display of a request about a reply, and its origin.
    fn reply_running(&self) -> (Display, String) {
        let source = &self.assistant.source;
        let origin = origin(source).unwrap_or_default();
        let running = Display::Running {
            origin: origin.clone(),
            ollama: matches!(source, AssistantSource::Ollama { .. }),
        };
        (running, origin)
    }

    /// Enter in the field below the suggestion, or "Ändern": the model gets
    /// the text so far and every instruction of this round. The old text stays
    /// until a new one is there, and after an error the instruction does too.
    fn revise_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(key)) = (self.core.clone(), self.summary_key()) else {
            return;
        };
        let (running, origin) = self.reply_running();
        let request = self.next_reply_request();
        let Some(entry) = self.reply_suggestions.per.get_mut(&key) else {
            return;
        };
        let instruction = entry.field.read(cx).value().trim().to_owned();
        let Some((draft, _)) = entry.draft.clone() else {
            return;
        };
        if instruction.is_empty() || entry.running() {
            return;
        }
        entry.notice = Some(running);
        entry.request = request;
        let mut instructions = entry.instructions.clone();
        instructions.push(instruction);
        let (folder, answered) = (entry.folder.clone(), entry.answered.clone());
        let (thread, sent) = (key.1.clone(), instructions.clone());
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                core.assistant_revise_reply(folder, thread, answered, draft, sent)
                    .await
            },
            move |this, result, window, cx| {
                let Some(entry) = this.reply_suggestions.awaiting(&key, request) else {
                    return;
                };
                match result {
                    Ok(text) => {
                        entry.draft = Some((text, origin));
                        entry.instructions = instructions;
                        entry.notice = None;
                        entry
                            .field
                            .update(cx, |field, cx| field.set_value("", window, cx));
                    }
                    Err(error) => entry.notice = Some(revision_error(&error)),
                }
            },
        );
    }

    /// "Übernehmen": puts the suggestion into an ordinary reply to the message
    /// it answers. From then on it is a draft like any other.
    fn adopt_reply_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.summary_key() else {
            return;
        };
        let Some(entry) = self.reply_suggestions.per.get(&key) else {
            return;
        };
        let (Some((text, origin)), answered) = (entry.draft.clone(), entry.answered.clone()) else {
            return;
        };
        self.open_compose_for(
            key.0.clone(),
            ComposeKind::Reply,
            Some(answered),
            None,
            move |this, window, cx| {
                this.reply_suggestions.per.remove(&key);
                this.adopt_suggested_reply(&text, origin, window, cx);
            },
            window,
            cx,
        );
    }

    /// Next to "Antwort vorschlagen", with the same rules.
    pub(crate) fn suggest_folder_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.assistant.source == AssistantSource::Off || self.messages.is_empty() {
            return None;
        }
        let key = self.summary_key()?;
        let running = self
            .folder_suggestions
            .per
            .get(&key)
            .is_some_and(|entry| matches!(entry.display, Display::Running { .. }));
        Some(
            Button::new("ordner-vorschlagen") // i18n: keep — element id
                .ghost()
                .small()
                .icon(Symbol::Folder)
                .label(mail_texts::suggest_folder())
                .tooltip(if self.assistant.consented(&key.0) {
                    mail_texts::suggest_folder_tooltip()
                } else {
                    mail_texts::not_enabled_for_account()
                })
                .loading(running)
                .disabled(running)
                .on_click(cx.listener(|this, _, window, cx| this.suggest_folder(window, cx))),
        )
    }

    fn suggest_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some((from, thread))) = (self.core.clone(), self.current_thread()) else {
            return;
        };
        let key = (account_of(&from).to_owned(), thread.clone());
        let entry = |display| SuggestedFolder {
            display,
            from: from.clone(),
            to: None,
        };
        if !self.assistant.consented(&key.0) {
            let display = error_display(&AssistantError::NoConsent {
                account_id: String::new(),
            });
            self.folder_suggestions.per.insert(key, entry(display));
            cx.notify();
            return;
        }
        let source = self.assistant.source.clone();
        let origin = origin(&source).unwrap_or_default();
        let running = Display::Running {
            origin: origin.clone(),
            ollama: matches!(source, AssistantSource::Ollama { .. }),
        };
        self.folder_suggestions
            .per
            .insert(key.clone(), entry(running));
        cx.notify();
        self.in_core(
            window,
            cx,
            async move { core.assistant_suggest_folder(from, thread).await },
            move |this, result, _window, _cx| {
                // If the display was closed in the meantime, it stays closed.
                let Some(entry) = this.folder_suggestions.per.get_mut(&key) else {
                    return;
                };
                match result {
                    Ok(to) => {
                        entry.display = Display::Done {
                            text: match &to {
                                Some(folder) => folder.name.clone(),
                                None => mail_texts::no_fitting_folder().to_owned(),
                            },
                            origin,
                        };
                        entry.to = to;
                    }
                    Err(error) => entry.display = error_display(&error),
                }
            },
        );
    }

    /// The click on "Verschieben nach …": the only way from a suggestion to
    /// a move (`tests::only_the_click_moves`). Moves the open conversation,
    /// never the selection.
    fn move_to_suggested_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((from, thread)), Some(key)) = (self.current_thread(), self.summary_key()) else {
            return;
        };
        let Some(SuggestedFolder { to: Some(to), .. }) = self
            .folder_suggestions
            .per
            .remove(&key)
            .filter(|entry| entry.from == from)
        else {
            cx.notify();
            return;
        };
        self.file(
            Target::single(from, thread),
            to.folder_id,
            to.name,
            window,
            cx,
        );
    }

    fn close_folder_suggestion(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.summary_key() {
            self.folder_suggestions.per.remove(&key);
        }
        cx.notify();
    }

    fn close_reply_suggestion(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.summary_key() {
            self.reply_suggestions.per.remove(&key);
        }
        cx.notify();
    }

    fn close_summary(&mut self, cx: &mut Context<Self>) {
        let Some((folder, thread)) = self.current_thread() else {
            return;
        };
        self.summaries
            .per
            .remove(&(account_of(&folder).to_owned(), thread.clone()));
        if let Some(core) = &self.core
            && let Err(error) = core.assistant_forget_state(folder, thread)
        {
            tracing::warn!(%error, "assistant state not forgotten");
        }
        cx.notify();
    }

    /// Opens the settings on the page "Assistent".
    pub(crate) fn assistant_show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = self
            .summary_key()
            .map(|(account, _)| account)
            .or_else(|| self.selected_account.clone());
        self.open_settings(account, window, cx);
        if let Some(settings) = self.settings.as_mut() {
            settings.section = Section::Assistant;
        }
        self.open_assistant_settings(window, cx);
    }

    /// At the top of the conversation, below the subject: what is running or
    /// ready.
    pub(crate) fn summary_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let display = self
            .summary_key()
            .and_then(|key| self.summaries.per.get(&key))?
            .clone();
        Some(self.card(Card::Summary, display, None, cx))
    }

    pub(crate) fn reply_suggestion_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entry = self
            .summary_key()
            .and_then(|key| self.reply_suggestions.per.get(&key))?;
        let Some((text, origin)) = &entry.draft else {
            let display = entry.notice.clone()?;
            return Some(self.card(Card::Reply, display, None, cx));
        };
        let running = entry.running();
        let theme = cx.theme();
        let frame = card_frame(Card::Reply, theme.border, cx)
            .child(self.card_head(Card::Reply, entry.title.clone(), origin, cx))
            .child(
                div()
                    .whitespace_normal()
                    .when(running, |text| text.opacity(0.5))
                    .child(text.clone()),
            )
            .when(!entry.instructions.is_empty(), |card| {
                let list = entry.instructions.join(" · ");
                card.child(quiet(mail_texts::revised_by(list), cx).whitespace_normal())
            })
            .children(entry.notice.as_ref().map(|notice| {
                match notice {
                    Display::Running { origin, ollama } => h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new().small().color(theme.muted_foreground))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .text_color(theme.muted_foreground)
                                .child(running_with(
                                    mail_texts::revising_reply(who(origin)),
                                    *ollama,
                                )),
                        ),
                    Display::Error { notice, .. }
                    | Display::Hint { notice }
                    | Display::Done { text: notice, .. } => h_flex()
                        .gap_2()
                        .items_start()
                        .child(Icon::new(Symbol::CircleX).small().text_color(theme.danger))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .child(notice.clone()),
                        ),
                }
            }))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&entry.field).small().disabled(running)),
                    )
                    .child(
                        Button::new("antwortvorschlag-aendern") // i18n: keep — element id
                            .outline()
                            .small()
                            .icon(Symbol::Sparkles)
                            .label(mail_texts::revise_reply())
                            .disabled(running)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.revise_reply(window, cx)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        Button::new("antwortvorschlag-uebernehmen") // i18n: keep — element id
                            .primary()
                            .small()
                            .label(mail_texts::apply())
                            .disabled(running)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.adopt_reply_suggestion(window, cx)
                            })),
                    )
                    .child(
                        quiet(mail_texts::reply_suggestion_ready(), cx)
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal(),
                    ),
            );
        Some(frame.into_any_element())
    }

    pub(crate) fn folder_suggestion_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (from, _) = self.current_thread()?;
        let entry = self
            .summary_key()
            .and_then(|key| self.folder_suggestions.per.get(&key))
            .filter(|entry| entry.from == from)?;
        let to = entry.to.as_ref().map(|folder| folder.name.clone());
        Some(self.card(Card::Folder, entry.display.clone(), to, cx))
    }

    fn card_close(&self, kind: Card, cx: &Context<Self>) -> Button {
        tool(kind.close_id(), Symbol::X, mail_texts::close())
            .xsmall()
            .on_click(cx.listener(move |this, _, _window, cx| match kind {
                Card::Summary => this.close_summary(cx),
                Card::Reply => this.close_reply_suggestion(cx),
                Card::Folder => this.close_folder_suggestion(cx),
            }))
    }

    fn card_head(&self, kind: Card, title: String, origin: &str, cx: &Context<Self>) -> Div {
        h_flex()
            .gap_1p5()
            .items_center()
            .child(
                Icon::new(Symbol::Sparkles)
                    .small()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(
                quiet(mail_texts::suggestion_check(origin), cx)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .child(self.card_close(kind, cx))
    }

    /// A finished folder or summary, and what is running or went wrong with
    /// any of the three. A reply that is there has its own card
    /// ([`Self::reply_suggestion_card`]).
    ///
    /// `move_to`: the folder's name on the button, only for [`Card::Folder`].
    fn card(
        &self,
        kind: Card,
        display: Display,
        move_to: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let frame = |color: Hsla| card_frame(kind, color, cx);
        let close = self.card_close(kind, cx);

        let card = match display {
            Display::Running { origin, ollama } => frame(theme.border).child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new().small().color(theme.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(theme.muted_foreground)
                            .child(kind.running(&origin, ollama)),
                    ),
            ),
            Display::Done { text, origin } => frame(theme.border)
                .child(self.card_head(kind, kind.title().to_owned(), &origin, cx))
                // A suggested folder stands on its button.
                .when(move_to.is_none(), |card| {
                    card.child(div().whitespace_normal().child(text))
                })
                .when_some(move_to, |card, name| {
                    let label = mail_texts::move_to_folder_named(&name);
                    card.child(
                        h_flex().child(
                            Button::new("ordnervorschlag-verschieben") // i18n: keep — element id
                                .outline()
                                .small()
                                .max_w_full()
                                .icon(Symbol::Folder)
                                .tooltip(label.clone())
                                // Its own line height: the button's is the font size, and
                                // `truncate` would cut off a "g" at the bottom.
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .line_height(relative(1.5))
                                        .child(label),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.move_to_suggested_folder(window, cx)
                                })),
                        ),
                    )
                }),
            Display::Hint { notice } => frame(theme.border).child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Icon::new(Symbol::Info)
                            .small()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_start()
                            .child(div().whitespace_normal().child(notice))
                            .child(
                                Button::new(("assistent-einschalten", kind as usize)) // i18n: keep — element id
                                    .outline()
                                    .small()
                                    .label(mail_texts::settings_assistant())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.assistant_show_settings(window, cx)
                                    })),
                            ),
                    )
                    .child(close),
            ),
            Display::Error {
                notice,
                to_settings,
            } => frame(theme.danger.opacity(0.5)).child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(Icon::new(Symbol::CircleX).small().text_color(theme.danger))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_start()
                            .child(div().whitespace_normal().child(notice))
                            .when(to_settings, |column| {
                                column.child(
                                    Button::new(("assistent-einstellungen", kind as usize)) // i18n: keep — element id
                                        .outline()
                                        .small()
                                        .label(mail_texts::settings_assistant())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.assistant_show_settings(window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(close),
            ),
        };
        card.into_any_element()
    }
}

fn card_frame(kind: Card, border: Hsla, cx: &App) -> Stateful<Div> {
    v_flex()
        .id(kind.id())
        .mt_3()
        .p_3()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(cx.theme().muted.opacity(0.5))
        .text_sm()
        .font_weight(FontWeight::NORMAL)
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that pulls in `gpui_kit::*`, and its `test` shadows
    // `#[test]` (#7313).
    use super::{Display, account_of, error_display, revision_error, running_sentence};
    use mail_core::AssistantError;

    #[test]
    fn account_from_the_folder_id() {
        assert_eq!(account_of("k1/INBOX"), "k1");
        assert_eq!(account_of("k1/Archiv/2026"), "k1");
        assert_eq!(account_of("ohne"), "ohne");
    }

    fn parsed(display: Display) -> (String, bool) {
        match display {
            Display::Error {
                notice,
                to_settings,
            } => (notice, to_settings),
            other => panic!("not an error: {other:?}"),
        }
    }

    /// What can be fixed in the settings gets the way there; nothing else
    /// does.
    #[test]
    fn error_with_and_without_a_way_into_settings() {
        let with = [
            AssistantError::Off,
            AssistantError::MissingKey,
            AssistantError::KeyRejected,
            AssistantError::ModelNotFound { model: "x".into() },
            AssistantError::OllamaUnreachable {
                address: "http://127.0.0.1:11434".into(),
            },
            AssistantError::ModelNotLoaded { model: "x".into() },
        ];
        for error in with {
            assert!(parsed(error_display(&error)).1, "{error:?}");
        }
        let without = [
            AssistantError::Rejected,
            AssistantError::Timeout { seconds: 180 },
            AssistantError::Service { status: 500 },
            AssistantError::TooManyRequests { retry_in_s: None },
        ];
        for error in without {
            assert!(!parsed(error_display(&error)).1, "{error:?}");
        }
    }

    /// Every error is a whole German sentence; the consent one also says
    /// that nothing went out.
    #[test]
    fn error_sentences() {
        let (sentence, _) = parsed(error_display(&AssistantError::KeyRejected));
        assert!(sentence.starts_with("Anthropic hat den API-Schlüssel abgelehnt."));
        // No consent is not an error but a hint, and it says that nothing
        // went out.
        match error_display(&AssistantError::NoConsent {
            account_id: "k1".into(),
        }) {
            Display::Hint { notice } => {
                assert!(notice.ends_with("Es wurde nichts verschickt."), "{notice}");
                assert!(!notice.contains("k1"));
            }
            other => panic!("not a hint: {other:?}"),
        }
        let (sentence, _) = parsed(error_display(&AssistantError::TooManyRequests {
            retry_in_s: Some(30),
        }));
        assert!(sentence.contains("30 Sekunden"), "{sentence}");
        for error in [
            AssistantError::Rejected,
            AssistantError::Timeout { seconds: 180 },
        ] {
            let (sentence, _) = parsed(error_display(&error));
            assert!(sentence.ends_with('.'), "{sentence}");
        }
    }

    /// A suggestion alone moves nothing (Bastian, 23.12.2026): this file
    /// calls `file` once, in the handler of the button "Verschieben nach …",
    /// and that handler has one caller, the button's click.
    #[test]
    fn only_the_click_moves() {
        let source = include_str!("assistant.rs");
        let source = source.split_once("#[cfg(test)]").expect("tests").0;
        // Every way in the core or the desktop that moves a conversation.
        let calls = |what: &str| source.matches(&format!(".{what}(")).count();
        assert_eq!(calls("file"), 1);
        for other in [
            "move_threads",
            "put_threads_away",
            "clear_away",
            "snooze",
            "snooze_until",
            "archive",
            "delete",
        ] {
            assert_eq!(calls(other), 0, "{other}");
        }
        let handler = source
            .split_once("fn move_to_suggested_folder(")
            .expect("handler")
            .1;
        let handler = handler.split_once("\n    }\n").expect("end").0;
        assert!(handler.contains("self.file("));

        assert_eq!(calls("move_to_suggested_folder"), 1);
        let before = source
            .split_once(".move_to_suggested_folder(")
            .expect("caller")
            .0;
        let button = before.rfind("Button::new(").expect("button");
        assert!(before[button..].starts_with("Button::new(\"ordnervorschlag-verschieben\")"));
        assert!(before[button..].contains(".on_click("));
    }

    /// For Ollama the display says that loading may take a while; for
    /// Claude it does not.
    #[test]
    fn running_sentence_says_for_ollama_that_it_may_take_a_while() {
        assert_eq!(
            running_sentence("von Claude", false),
            "Claude fasst zusammen …"
        );
        let ollama = running_sentence("von Ollama llama3.1:8b", true);
        assert!(ollama.starts_with("Ollama llama3.1:8b fasst zusammen …"));
        assert!(ollama.contains("lädt Ollama es zuerst"));
    }

    /// "Too long" while revising names everything that counts; other errors
    /// read as anywhere else.
    #[test]
    fn revision_error_speaks_of_the_whole_round() {
        let (sentence, to_settings) = parsed(revision_error(&AssistantError::TooLong {
            chars: 150_001,
            limit: 150_000,
        }));
        assert!(
            sentence.starts_with("Gespräch, Entwurf und Anweisungen"),
            "{sentence}"
        );
        assert!(sentence.contains("höchstens 150000"), "{sentence}");
        assert!(!to_settings);
        let timeout = AssistantError::Timeout { seconds: 300 };
        assert_eq!(revision_error(&timeout), error_display(&timeout));
    }
}
