//! The assistant in the compose form: proofread, rephrase, and the label of
//! a suggested reply (#754).
//!
//! Everything happens at the push of a button and ends as a preview; only
//! "Übernehmen" changes the text, and Ctrl+Z takes it back. Only the own
//! text goes out, never quote or signature. **Nothing here sends a mail**;
//! the test at the end holds that fast.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{AssistantError, AssistantSource, DiffKind, DiffPiece, Tone, text_diff};

use crate::assistant::{Display, error_display, running_with, who};
use crate::assistant_settings::origin;
use crate::editor::{NothingToRevise, Revision};
use crate::{Mailbox, Symbol, quiet, tool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Proofread,
    Rephrase(Tone),
}

const TONES: [(Tone, &str); 5] = [
    (Tone::Shorter, "kuerzer"),         // i18n: keep — element id
    (Tone::Friendlier, "freundlicher"), // i18n: keep — element id
    (Tone::MoreFormal, "foermlicher"),  // i18n: keep — element id
    (Tone::MoreCasual, "lockerer"),     // i18n: keep — element id
    (Tone::Clearer, "klarer"),          // i18n: keep — element id
];

fn tone_name(tone: Tone) -> &'static str {
    match tone {
        Tone::Shorter => mail_texts::tone_shorter(),
        Tone::Friendlier => mail_texts::tone_friendlier(),
        Tone::MoreFormal => mail_texts::tone_more_formal(),
        Tone::MoreCasual => mail_texts::tone_more_casual(),
        Tone::Clearer => mail_texts::tone_clearer(),
    }
}

/// What the panel above the text shows.
#[derive(Clone, Default)]
enum Panel {
    #[default]
    Closed,
    /// The five directions.
    Tones,
    Running {
        job: Job,
        origin: String,
        ollama: bool,
    },
    Preview {
        job: Job,
        origin: String,
        revision: Revision,
        new: String,
        pieces: Vec<DiffPiece>,
        /// In how many places formatting is lost.
        lost: usize,
    },
    /// An error or a hint, with the way into the settings if that helps.
    Message(Display),
    /// A plain sentence: nothing found, nothing to do.
    Note(String),
}

/// What a compose form knows about the assistant.
#[derive(Default)]
pub(crate) struct Writing {
    panel: Panel,
    /// Counts the requests: an answer to an older one is dropped.
    request: u64,
    /// The text is a suggested reply by this source, until closed.
    suggested_by: Option<String>,
}

/// An error as shown in the compose form: "too long" is about the own text
/// here, not about a conversation.
fn writing_error(error: &AssistantError) -> Display {
    match error {
        AssistantError::TooLong { chars, limit } => Display::Error {
            notice: mail_texts::own_text_too_long(*chars, *limit),
            to_settings: false,
        },
        other => error_display(other),
    }
}

impl Mailbox {
    /// A suggested reply goes into the form that was just opened for it.
    pub(crate) fn adopt_suggested_reply(
        &mut self,
        text: &str,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.compose.as_mut() else {
            return;
        };
        form.writing.suggested_by = Some(origin);
        form.text.update(cx, |field, cx| {
            field.insert_suggestion(text, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn show_writing(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if let Some(form) = self.compose.as_mut() {
            form.writing.panel = panel;
            // Whatever is still running no longer belongs to what is shown.
            form.writing.request += 1;
        }
        cx.notify();
    }

    fn start_writing(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(form)) = (self.core.clone(), self.compose.as_ref()) else {
            return;
        };
        let account_id = form.account_id.clone();
        if !self.assistant.consented(&account_id) {
            let hint = error_display(&AssistantError::NoConsent {
                account_id: String::new(),
            });
            return self.show_writing(Panel::Message(hint), cx);
        }
        let revision = match form.text.read(cx).revision() {
            Ok(revision) => revision,
            Err(nothing) => {
                let note = match nothing {
                    NothingToRevise::NoText => mail_texts::no_own_text_yet(),
                    NothingToRevise::NotOwn => mail_texts::selection_not_own_text(),
                };
                return self.show_writing(Panel::Note(note.to_owned()), cx);
            }
        };
        let source = self.assistant.source.clone();
        let origin = origin(&source).unwrap_or_default();
        self.show_writing(
            Panel::Running {
                job,
                origin: origin.clone(),
                ollama: matches!(source, AssistantSource::Ollama { .. }),
            },
            cx,
        );
        let Some(form) = self.compose.as_ref() else {
            return;
        };
        let asked = (form.draft.id.clone(), form.writing.request);
        let text = revision.text();
        let sent = text.clone();
        self.in_core(
            window,
            cx,
            async move {
                match job {
                    Job::Proofread => core.assistant_proofread(account_id, sent).await,
                    Job::Rephrase(tone) => core.assistant_rephrase(account_id, sent, tone).await,
                }
            },
            move |this, result, _window, cx| {
                let Some(form) = this.compose.as_mut() else {
                    return;
                };
                if (form.draft.id.clone(), form.writing.request) != asked {
                    return;
                }
                form.writing.panel = match result {
                    Err(error) => Panel::Message(writing_error(&error)),
                    Ok(new) if new == text => Panel::Note(
                        match job {
                            Job::Proofread => mail_texts::no_mistakes_found(),
                            Job::Rephrase(_) => mail_texts::nothing_rephrased(),
                        }
                        .to_owned(),
                    ),
                    Ok(new) => match revision.plan(form.text.read(cx).document(), &new) {
                        None => Panel::Note(mail_texts::text_changed_since().to_owned()),
                        Some(plan) => Panel::Preview {
                            job,
                            origin,
                            pieces: text_diff(text, new.clone()),
                            lost: plan.lost,
                            revision,
                            new,
                        },
                    },
                };
            },
        );
    }

    /// "Übernehmen": the only place where a revision gets into the text.
    fn adopt_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.compose.as_mut() else {
            return;
        };
        let Panel::Preview { revision, new, .. } = &form.writing.panel else {
            return;
        };
        let adopted = form.text.update(cx, |field, cx| {
            field.focus(window, cx);
            field.adopt_revision(revision, new, cx)
        });
        self.show_writing(
            if adopted {
                Panel::Closed
            } else {
                Panel::Note(mail_texts::text_changed_since().to_owned())
            },
            cx,
        );
    }

    /// At the right end of the editor's toolbar. Not there without a source.
    fn writing_buttons(&self, handle: &WeakEntity<Mailbox>) -> Option<AnyElement> {
        let form = self.compose.as_ref()?;
        if self.assistant.source == AssistantSource::Off {
            return None;
        }
        let consented = self.assistant.consented(&form.account_id);
        let running = match &form.writing.panel {
            Panel::Running { job, .. } => Some(*job),
            _ => None,
        };
        let open = matches!(form.writing.panel, Panel::Tones);
        let hint = |text: &'static str| {
            if consented {
                text
            } else {
                mail_texts::not_enabled_for_account()
            }
        };
        let (proofread, rephrase) = (handle.clone(), handle.clone());
        Some(
            h_flex()
                .gap_0p5()
                .child(
                    Button::new("rechtschreibung") // i18n: keep — element id
                        .ghost()
                        .small()
                        .icon(Symbol::Sparkles)
                        .label(mail_texts::proofread())
                        .tooltip(hint(mail_texts::proofread_tooltip()))
                        .loading(running == Some(Job::Proofread))
                        .disabled(running.is_some())
                        .on_click(move |_, window, cx| {
                            proofread
                                .update(cx, |this, cx| {
                                    this.start_writing(Job::Proofread, window, cx)
                                })
                                .ok();
                        }),
                )
                .child(
                    Button::new("umformulieren") // i18n: keep — element id
                        .ghost()
                        .small()
                        .icon(Symbol::ChevronDown)
                        .label(mail_texts::rephrase())
                        .selected(open)
                        .tooltip(hint(mail_texts::rephrase_tooltip()))
                        .loading(matches!(running, Some(Job::Rephrase(_))))
                        .disabled(running.is_some())
                        .on_click(move |_, _, cx| {
                            rephrase
                                .update(cx, |this, cx| {
                                    this.show_writing(
                                        if open { Panel::Closed } else { Panel::Tones },
                                        cx,
                                    )
                                })
                                .ok();
                        }),
                )
                .into_any_element(),
        )
    }

    /// Between toolbar and text: the label of a suggested reply, below it
    /// what the assistant is doing.
    fn writing_panel(&self, handle: &WeakEntity<Mailbox>, cx: &App) -> Option<AnyElement> {
        let form = self.compose.as_ref()?;
        let gaps = form.text.read(cx).gap_names();
        let label = form
            .writing
            .suggested_by
            .as_ref()
            .map(|origin| suggestion_label(origin, &gaps, handle, cx));
        let panel = panel(&form.writing.panel, handle, cx);
        if label.is_none() && panel.is_none() {
            return None;
        }
        Some(
            v_flex()
                .w_full()
                .children(label)
                .children(panel)
                .into_any_element(),
        )
    }
}

/// An action of the mailbox as a click handler.
fn on(
    handle: &WeakEntity<Mailbox>,
    act: impl Fn(&mut Mailbox, &mut Window, &mut Context<Mailbox>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.clone();
    move |_, window, cx| {
        handle.update(cx, |this, cx| act(this, window, cx)).ok();
    }
}

fn close_button(id: &'static str, handle: &WeakEntity<Mailbox>) -> Button {
    tool(id, Symbol::X, mail_texts::close())
        .xsmall()
        .on_click(on(handle, |this, _, cx| {
            this.show_writing(Panel::Closed, cx)
        }))
}

fn row(cx: &App) -> Div {
    h_flex()
        .w_full()
        .px_3()
        .py_1p5()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().muted.opacity(0.5))
        .text_sm()
}

fn sparkles(cx: &App) -> Icon {
    Icon::new(Symbol::Sparkles)
        .small()
        .text_color(cx.theme().muted_foreground)
}

fn suggestion_label(
    origin: &str,
    gaps: &[String],
    handle: &WeakEntity<Mailbox>,
    cx: &App,
) -> AnyElement {
    row(cx)
        .child(sparkles(cx))
        .child(quiet(mail_texts::suggestion_check(origin), cx).flex_shrink_0())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .when(!gaps.is_empty(), |line| {
                    line.child(mail_texts::gaps_to_fill(gaps.len() as u64, gaps.join(", ")))
                }),
        )
        .child(
            tool("vorschlag-schliessen", Symbol::X, mail_texts::close()) // i18n: keep — element id
                .xsmall()
                .on_click(on(handle, |this, _, cx| {
                    if let Some(form) = this.compose.as_mut() {
                        form.writing.suggested_by = None;
                    }
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn panel(panel: &Panel, handle: &WeakEntity<Mailbox>, cx: &App) -> Option<AnyElement> {
    let theme = cx.theme();
    let element = match panel {
        Panel::Closed => return None,
        Panel::Tones => row(cx)
            .gap_1()
            .child(div().mr_1().child(mail_texts::rephrase_how()))
            .children(TONES.map(|(tone, id)| {
                Button::new(id)
                    .outline()
                    .xsmall()
                    .label(tone_name(tone))
                    .on_click(on(handle, move |this, window, cx| {
                        this.start_writing(Job::Rephrase(tone), window, cx)
                    }))
            }))
            .child(div().flex_1())
            .child(close_button("richtungen-schliessen", handle)) // i18n: keep — element id
            .into_any_element(),
        Panel::Running {
            job,
            origin,
            ollama,
        } => row(cx)
            .child(Spinner::new().small().color(theme.muted_foreground))
            .child(
                quiet(
                    match job {
                        Job::Proofread => {
                            running_with(mail_texts::proofreading(who(origin)), *ollama)
                        }
                        Job::Rephrase(_) => {
                            running_with(mail_texts::rephrasing(who(origin)), *ollama)
                        }
                    },
                    cx,
                )
                .flex_1()
                .min_w_0()
                .whitespace_normal(),
            )
            .child(
                Button::new("schreiben-abbrechen") // i18n: keep — element id
                    .ghost()
                    .xsmall()
                    .label(mail_texts::cancel())
                    .on_click(on(handle, |this, _, cx| {
                        this.show_writing(Panel::Closed, cx)
                    })),
            )
            .into_any_element(),
        Panel::Note(note) => row(cx)
            .child(
                Icon::new(Symbol::Info)
                    .small()
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(note.clone()),
            )
            .child(close_button("hinweis-schliessen", handle)) // i18n: keep — element id
            .into_any_element(),
        Panel::Message(display) => {
            let (notice, to_settings, error) = match display {
                Display::Hint { notice } => (notice.clone(), true, false),
                Display::Error {
                    notice,
                    to_settings,
                } => (notice.clone(), *to_settings, true),
                Display::Running { .. } | Display::Done { .. } => return None,
            };
            let icon = if error {
                Icon::new(Symbol::CircleX).small().text_color(theme.danger)
            } else {
                Icon::new(Symbol::Info)
                    .small()
                    .text_color(theme.muted_foreground)
            };
            row(cx)
                .child(icon)
                .child(div().flex_1().min_w_0().whitespace_normal().child(notice))
                .when(to_settings, |row| {
                    row.child(
                        Button::new("schreiben-einstellungen") // i18n: keep — element id
                            .outline()
                            .xsmall()
                            .label(mail_texts::settings_assistant())
                            .on_click(on(handle, |this, window, cx| {
                                this.assistant_show_settings(window, cx)
                            })),
                    )
                })
                .child(close_button("meldung-schliessen", handle)) // i18n: keep — element id
                .into_any_element()
        }
        Panel::Preview {
            job,
            origin,
            pieces,
            lost,
            ..
        } => preview(*job, origin, pieces, *lost, handle, cx),
    };
    Some(element)
}

fn preview(
    job: Job,
    origin: &str,
    pieces: &[DiffPiece],
    lost: usize,
    handle: &WeakEntity<Mailbox>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let removed = HighlightStyle {
        color: Some(theme.danger),
        background_color: Some(theme.danger.opacity(0.12)),
        strikethrough: Some(StrikethroughStyle {
            thickness: px(1.0),
            color: Some(theme.danger),
        }),
        ..Default::default()
    };
    let added = HighlightStyle {
        color: Some(theme.success),
        background_color: Some(theme.success.opacity(0.15)),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    // Single corrections read best in place; a new wording does not, so old
    // and new stand below each other.
    let text = match job {
        Job::Proofread => div().child(styled(pieces, None, removed, added)),
        Job::Rephrase(_) => {
            // Nothing is struck through where the old text stands on its own.
            let old = HighlightStyle {
                strikethrough: None,
                ..removed
            };
            let part = |name: &'static str, without: DiffKind| {
                v_flex()
                    .gap_0p5()
                    .child(quiet(name, cx).text_xs())
                    .child(styled(pieces, Some(without), old, added))
            };
            v_flex()
                .gap_2()
                .child(part(mail_texts::text_before(), DiffKind::Added))
                .child(part(mail_texts::text_after(), DiffKind::Removed))
        }
    };
    let title = match job {
        Job::Proofread => mail_texts::proofread().to_owned(),
        Job::Rephrase(tone) => format!("{} {}", mail_texts::rephrase_how(), tone_name(tone)),
    };
    v_flex()
        .w_full()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted.opacity(0.5))
        .text_sm()
        .child(
            h_flex()
                .px_3()
                .pt_2()
                .gap_1p5()
                .items_center()
                .child(sparkles(cx))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    quiet(mail_texts::suggestion_check(origin), cx)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                ),
        )
        .child(
            div()
                .id("ueberarbeitung") // i18n: keep — element id
                .px_3()
                .py_2()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .whitespace_normal()
                .child(text),
        )
        .child(
            h_flex()
                .px_3()
                .pb_2()
                .gap_2()
                .items_center()
                .when(lost > 0, |row| {
                    row.child(
                        Icon::new(Symbol::TriangleAlert)
                            .small()
                            .text_color(theme.warning),
                    )
                    .child(mail_texts::formatting_lost(lost as u64))
                })
                .child(div().flex_1())
                .child(
                    Button::new("ueberarbeitung-verwerfen") // i18n: keep — element id
                        .ghost()
                        .small()
                        .label(mail_texts::discard())
                        .on_click(on(handle, |this, _, cx| {
                            this.show_writing(Panel::Closed, cx)
                        })),
                )
                .child(
                    Button::new("ueberarbeitung-uebernehmen") // i18n: keep — element id
                        .primary()
                        .small()
                        .label(mail_texts::apply())
                        .on_click(on(handle, |this, window, cx| {
                            this.adopt_writing(window, cx)
                        })),
                ),
        )
        .into_any_element()
}

/// The pieces as one text with highlights, leaving out one side.
fn styled(
    pieces: &[DiffPiece],
    without: Option<DiffKind>,
    removed: HighlightStyle,
    added: HighlightStyle,
) -> StyledText {
    let mut text = String::new();
    let mut highlights = Vec::new();
    for piece in pieces.iter().filter(|piece| Some(piece.kind) != without) {
        let start = text.len();
        text.push_str(&piece.text);
        match piece.kind {
            DiffKind::Same => {}
            DiffKind::Removed => highlights.push((start..text.len(), removed)),
            DiffKind::Added => highlights.push((start..text.len(), added)),
        }
    }
    StyledText::new(text).with_highlights(highlights)
}

/// The two places in the editor, drawn from the mailbox like the signature
/// (`signature::SignaturePlace`).
macro_rules! place {
    ($(#[$doc:meta])* $name:ident, |$mailbox:ident, $handle:ident, $cx:ident| $draw:expr) => {
        $(#[$doc])*
        pub(crate) struct $name {
            mailbox: WeakEntity<Mailbox>,
            _watcher: Subscription,
        }

        impl $name {
            pub(crate) fn new(mailbox: &Entity<Mailbox>, cx: &mut Context<Self>) -> Self {
                Self {
                    mailbox: mailbox.downgrade(),
                    _watcher: cx.observe(mailbox, |_, _, cx| cx.notify()),
                }
            }
        }

        impl Render for $name {
            fn render(&mut self, _: &mut Window, $cx: &mut Context<Self>) -> impl IntoElement {
                let $handle = &self.mailbox;
                let content = self.mailbox.upgrade().and_then(|mailbox| {
                    let $mailbox = mailbox.read($cx);
                    $draw
                });
                div().children(content)
            }
        }
    };
}

place!(
    /// The buttons in the toolbar.
    WritingButtons,
    |mailbox, handle, cx| mailbox.writing_buttons(handle)
);
place!(
    /// The panel below it.
    WritingPanel,
    |mailbox, handle, cx| mailbox.writing_panel(handle, cx)
);

#[cfg(test)]
mod tests {
    use super::{Display, writing_error};
    use mail_core::AssistantError;

    #[test]
    fn too_long_speaks_of_the_text_not_of_a_conversation() {
        let error = AssistantError::TooLong {
            chars: 20_001,
            limit: 20_000,
        };
        match writing_error(&error) {
            Display::Error { notice, .. } => {
                assert!(notice.starts_with("Der Text ist zu lang"), "{notice}");
            }
            other => panic!("{other:?}"),
        }
    }

    /// Nothing the assistant does may send a mail (Bastian, 22.12.2026: only
    /// when a human presses "Senden"). Every way to sending goes through
    /// `send_compose`; this holds fast who calls it, and that the
    /// assistant's files are not among them. A new caller is a decision:
    /// whoever adds one changes this list knowingly.
    #[test]
    fn no_way_from_a_suggestion_to_sending() {
        const FILES: [(&str, &str); 6] = [
            ("main.rs", include_str!("main.rs")),
            ("drafts.rs", include_str!("drafts.rs")),
            ("assistant.rs", include_str!("assistant.rs")),
            ("writing_assistant.rs", include_str!("writing_assistant.rs")),
            ("editor/revision.rs", include_str!("editor/revision.rs")),
            ("editor/mod.rs", include_str!("editor/mod.rs")),
        ];
        // Put together here, so that this test does not find itself.
        let calls = |source: &str, what: &str| source.matches(&format!(".{what}(")).count();
        let count = |what: &str| -> Vec<(&str, usize)> {
            FILES
                .iter()
                .map(|(name, source)| (*name, calls(source, what)))
                .filter(|(_, count)| *count > 0)
                .collect()
        };
        // The button, Ctrl+Enter in the window; Ctrl+Enter in a header field,
        // "Trotzdem senden" after an unclear attempt.
        assert_eq!(count("send_compose"), [("main.rs", 2), ("drafts.rs", 2)]);
        // The core's sending has one single caller, `send_compose` itself.
        assert_eq!(count("send_draft"), [("main.rs", 1)]);
    }
}
