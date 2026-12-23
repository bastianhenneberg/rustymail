//! „Zusammenfassen“ in der Leseansicht (#11762): der Knopf in der Leiste
//! des Gesprächs, die Anzeige, während es läuft, und die fertige
//! Zusammenfassung oben im Gespräch — über der Verlaufslinie, nicht als
//! Glied auf ihr.
//!
//! Eine Zusammenfassung ist ein Vorschlag: deutlich als solcher markiert,
//! mit der Quelle, schließbar, und nur im Arbeitsspeicher. Gefragt wird
//! nur auf Knopfdruck (Bastian, 22.12.2026: „Erst Knopfdruck“), und nur für
//! ein Konto, das eingewilligt hat — sonst steht ein Hinweis mit dem Weg in
//! die Einstellungen da, und es geht nichts hinaus.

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

/// Was für ein Gespräch angezeigt wird.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    /// Der Auftrag läuft. `ollama`: Das Modell wird vielleicht erst geladen.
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
        /// Lässt sich in den Einstellungen beheben.
        to_settings: bool,
    },
    /// Kein Fehler, sondern eine Einstellung: Für dieses Konto ist der
    /// Assistent nicht eingeschaltet. Mit Weg in die Einstellungen.
    Hint {
        notice: String,
    },
}

/// Je Gespräch (Konto, Gespräch) die Anzeige. Nur im Arbeitsspeicher:
/// Nach dem Beenden ist sie weg, wie im Kern.
#[derive(Default)]
pub(crate) struct Summaries {
    per: HashMap<(String, String), Display>,
}

/// Das Konto einer Ordnerkennung (`account/path`).
pub(crate) fn account_of(folder_id: &str) -> &str {
    folder_id
        .split_once('/')
        .map_or(folder_id, |(account, _)| account)
}

/// Ein Fehler des Kerns als Satz für die Anzeige, und ob die Einstellungen
/// helfen. Die Sätze des Kerns sind schon deutsch und enthalten weder
/// Schlüssel noch Mail; hier wird nur ergänzt, was der Mensch tun kann.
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

/// Der Text der Laufanzeige. Bei Ollama ehrlich: Ein vorhandenes, aber
/// nicht geladenes Modell lädt Ollama beim ersten Aufruf selbst, und ob es
/// schon geladen ist, fragt RustyMail nicht nach.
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
    /// Das offene Gespräch: Ordner und Gespräch, falls eins offen ist.
    fn current_thread(&self) -> Option<(String, String)> {
        Some((self.thread_folder.clone()?, self.selected_thread.clone()?))
    }

    fn summary_key(&self) -> Option<(String, String)> {
        let (folder, thread) = self.current_thread()?;
        Some((account_of(&folder).to_owned(), thread))
    }

    /// Der Knopf in der Leiste des Gesprächs. Nur, wenn eine Quelle gewählt
    /// ist; ohne Einwilligung für das Konto sagt der Hinweis, warum er nichts
    /// schickt.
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
        // Ohne Einwilligung fragt die Oberfläche gar nicht erst; der Kern
        // würde es ebenso ablehnen.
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
                // Wurde die Anzeige inzwischen geschlossen, bleibt sie zu.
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
            tracing::warn!(%error, "Assistent: Lage nicht vergessen");
        }
        cx.notify();
    }

    /// Öffnet die Einstellungen auf der Seite „Assistent“.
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

    /// Oben im Gespräch, unter dem Betreff: was gerade läuft oder vorliegt.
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
    // Nicht `super::*`: Das holt `gpui_kit::*` herein, und dessen `test`
    // überdeckt `#[test]` (#7313).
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
            other => panic!("kein Fehler: {other:?}"),
        }
    }

    /// Was sich in den Einstellungen beheben lässt, bekommt den Weg
    /// dorthin; alles andere nicht.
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

    /// Jeder Fehler ist ein ganzer deutscher Satz; die Einwilligung sagt
    /// dazu, dass nichts hinausging.
    #[test]
    fn error_sentences() {
        let (sentence, _) = parsed(error_display(&AssistantError::KeyRejected));
        assert!(sentence.starts_with("Anthropic hat den API-Schlüssel abgelehnt."));
        // Keine Einwilligung ist kein Fehler, sondern ein Hinweis, und er
        // sagt, dass nichts hinausging.
        match error_display(&AssistantError::NoConsent {
            account_id: "k1".into(),
        }) {
            Display::Hint { notice } => {
                assert!(notice.ends_with("Es wurde nichts verschickt."), "{notice}");
                assert!(!notice.contains("k1"));
            }
            other => panic!("kein Hinweis: {other:?}"),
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

    /// Bei Ollama sagt die Anzeige, dass das Laden dauern kann; bei
    /// Claude nicht.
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
