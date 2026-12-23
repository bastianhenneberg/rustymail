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

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantError, AssistantSource};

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
                notice: "Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts \
                          verschickt."
                    .to_owned(),
            };
        }
        F::MissingKey => (
            "Für Claude ist noch kein API-Schlüssel hinterlegt.".to_owned(),
            true,
        ),
        F::KeyRejected => (
            "Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder \
             neu eintragen."
                .to_owned(),
            true,
        ),
        F::TooManyRequests {
            retry_in_s: Some(seconds),
        } => (
            format!(
                "Zu viele Anfragen an das Modell. Bitte in etwa {seconds} Sekunden noch einmal."
            ),
            false,
        ),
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

/// The text of the running display. Honest for Ollama: a model that exists
/// but is not loaded is loaded by Ollama itself on the first call, and
/// RustyMail does not ask whether it is loaded already.
pub(crate) fn running_sentence(origin: &str, ollama: bool) -> String {
    let who = origin.strip_prefix("von ").unwrap_or(origin);
    if ollama {
        format!(
            "{who} fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das \
             kann eine Weile dauern."
        )
    } else {
        format!("{who} fasst zusammen …")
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
        let button = Button::new("zusammenfassen")
            .ghost()
            .small()
            .icon(Symbol::Sparkles)
            .label("Zusammenfassen")
            .tooltip(if self.assistant.consented(&account) {
                "Das Gespräch zusammenfassen lassen"
            } else {
                "Für dieses Konto nicht eingeschaltet"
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
    fn assistant_show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let theme = cx.theme();
        let frame = |color: Hsla| {
            v_flex()
                .id("zusammenfassung")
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
        let close = tool("zusammenfassung-schliessen", Symbol::X, "Schließen")
            .xsmall()
            .on_click(cx.listener(|this, _, _window, cx| this.close_summary(cx)));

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
                            .child(running_sentence(&origin, ollama)),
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
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Zusammenfassung"),
                        )
                        .child(
                            quiet(format!("Vorschlag {origin} · bitte prüfen"), cx)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(close),
                )
                .child(div().whitespace_normal().child(text)),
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
                                Button::new("zusammenfassung-einschalten")
                                    .outline()
                                    .small()
                                    .label("Einstellungen → Assistent")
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
                                    Button::new("zusammenfassung-einstellungen")
                                        .outline()
                                        .small()
                                        .label("Einstellungen → Assistent")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.assistant_show_settings(window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(close),
            ),
        };
        Some(card.into_any_element())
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
