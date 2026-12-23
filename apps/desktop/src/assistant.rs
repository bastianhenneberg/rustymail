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
//! suggestion opens the ordinary reply window and is a draft from then on;
//! nothing here can send it (`writing_assistant::tests`).

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantError, AssistantSource, ComposeKind};

use crate::assistant_settings::origin;
use crate::settings::Section;
use crate::{Mailbox, Symbol, quiet, tool};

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

/// A suggested reply per conversation, and which message it answers. Gone
/// as soon as it is opened: then it is a draft.
#[derive(Default)]
pub(crate) struct ReplySuggestions {
    per: HashMap<(String, String), (Display, String)>,
}

/// Which of the two cards.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Summary,
    Reply,
}

/// The message a suggested reply answers: the last one that is not from the
/// account itself. The instructions to the model say the same
/// (`prompts/reply.txt`); taking the last expanded message instead, as the
/// ordinary reply button does, could address the wrong person.
fn message_to_answer(messages: &[mail_core::MessageInfo]) -> Option<&mail_core::MessageInfo> {
    messages.iter().rev().find(|message| !message.from_me)
}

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
        let running = matches!(
            self.reply_suggestions.per.get(&key),
            Some((Display::Running { .. }, _))
        );
        let answerable = message_to_answer(&self.messages).is_some();
        Some(
            Button::new("antwort-vorschlagen") // i18n: keep — element id
                .ghost()
                .small()
                .icon(Symbol::Reply)
                .label(mail_texts::suggest_reply())
                .tooltip(if !answerable {
                    mail_texts::no_message_to_answer()
                } else if self.assistant.consented(&key.0) {
                    mail_texts::suggest_reply_tooltip()
                } else {
                    mail_texts::not_enabled_for_account()
                })
                .loading(running)
                .disabled(running || !answerable)
                .on_click(cx.listener(|this, _, window, cx| this.suggest_reply(window, cx))),
        )
    }

    fn suggest_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some((folder, thread)), Some(answered)) = (
            self.core.clone(),
            self.current_thread(),
            message_to_answer(&self.messages).map(|message| message.id.clone()),
        ) else {
            return;
        };
        // The account of the conversation is the one that replies
        // (`open_suggested_reply`), so its consent counts.
        let key = (account_of(&folder).to_owned(), thread.clone());
        if !self.assistant.consented(&key.0) {
            let display = error_display(&AssistantError::NoConsent {
                account_id: String::new(),
            });
            self.reply_suggestions.per.insert(key, (display, answered));
            cx.notify();
            return;
        }
        let source = self.assistant.source.clone();
        let origin = origin(&source).unwrap_or_default();
        let running = Display::Running {
            origin: origin.clone(),
            ollama: matches!(source, AssistantSource::Ollama { .. }),
        };
        self.reply_suggestions
            .per
            .insert(key.clone(), (running, answered.clone()));
        cx.notify();
        self.in_core(
            window,
            cx,
            async move { core.assistant_suggest_reply(folder, thread, None).await },
            move |this, result, window, cx| {
                let here = this.summary_key().as_ref() == Some(&key);
                let still_last =
                    message_to_answer(&this.messages).is_some_and(|last| last.id == answered);
                // If the display was closed in the meantime, it stays closed.
                let Some((entry, _)) = this.reply_suggestions.per.get_mut(&key) else {
                    return;
                };
                *entry = match result {
                    // The model may have answered the newer message.
                    Ok(_) if here && !still_last => Display::Error {
                        notice: mail_texts::reply_suggestion_outdated().to_owned(),
                        to_settings: false,
                    },
                    Ok(text) => Display::Done { text, origin },
                    Err(error) => error_display(&error),
                };
                // Whoever reads or writes something else is not interrupted:
                // the card waits in the conversation.
                if here && this.compose.is_none() {
                    this.open_suggested_reply(window, cx);
                }
            },
        );
    }

    /// Opens the finished suggestion as an ordinary reply. From then on it is
    /// a draft like any other.
    fn open_suggested_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.summary_key() else {
            return;
        };
        let Some((Display::Done { text, origin }, answered)) =
            self.reply_suggestions.per.get(&key).cloned()
        else {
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
        Some(self.card(Card::Summary, display, cx))
    }

    pub(crate) fn reply_suggestion_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (display, _) = self
            .summary_key()
            .and_then(|key| self.reply_suggestions.per.get(&key))?
            .clone();
        Some(self.card(Card::Reply, display, cx))
    }

    fn card(&self, kind: Card, display: Display, cx: &mut Context<Self>) -> AnyElement {
        let reply = kind == Card::Reply;
        let theme = cx.theme();
        let frame = |color: Hsla| {
            v_flex()
                .id(if reply {
                    "antwortvorschlag" // i18n: keep — element id
                } else {
                    "zusammenfassung" // i18n: keep — element id
                })
                .mt_3()
                .p_3()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(color)
                .bg(theme.muted.opacity(0.5))
                .text_sm()
                .font_weight(FontWeight::NORMAL)
        };
        let close = tool(
            if reply {
                "antwortvorschlag-schliessen" // i18n: keep — element id
            } else {
                "zusammenfassung-schliessen" // i18n: keep — element id
            },
            Symbol::X,
            mail_texts::close(),
        )
        .xsmall()
        .on_click(cx.listener(move |this, _, _window, cx| {
            if reply {
                this.close_reply_suggestion(cx)
            } else {
                this.close_summary(cx)
            }
        }));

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
                            .child(if reply {
                                running_with(mail_texts::suggesting_reply(who(&origin)), ollama)
                            } else {
                                running_sentence(&origin, ollama)
                            }),
                    ),
            ),
            Display::Done { text, origin } => frame(theme.border)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            Icon::new(Symbol::Sparkles)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(if reply {
                            mail_texts::reply_suggestion()
                        } else {
                            mail_texts::summary()
                        }))
                        .child(
                            quiet(mail_texts::suggestion_check(&origin), cx)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(close),
                )
                .child(div().whitespace_normal().child(if reply {
                    mail_texts::reply_suggestion_ready().to_owned()
                } else {
                    text
                }))
                .when(reply, |card| {
                    card.child(
                        h_flex().child(
                            Button::new("antwortvorschlag-oeffnen") // i18n: keep — element id
                                .outline()
                                .small()
                                .label(mail_texts::open_as_reply())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_suggested_reply(window, cx)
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
                                Button::new(("assistent-einschalten", usize::from(reply))) // i18n: keep — element id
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
                                    Button::new(("assistent-einstellungen", usize::from(reply))) // i18n: keep — element id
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

#[cfg(test)]
mod tests {
    // Not `super::*`: that pulls in `gpui_kit::*`, and its `test` shadows
    // `#[test]` (#7313).
    use super::{Display, account_of, error_display, running_sentence};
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
}
