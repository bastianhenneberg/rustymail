//! The toolbar above the text and what it opens: link, text color, size,
//! paragraph format.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::compose_document::{self as sd, ParagraphFormat, StyleFlag};
use mail_core::{DraftFile, FontSize, TextAlign};

use super::{ComposeEvent, ComposeField};

type Symbol = gpui_kit::assets::IconName;

/// What is open below the toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dropdown {
    Link,
    Color,
    Size,
    Paragraph,
}

/// The name of a colour in the app language, and its value in the mail.
type NamedColor = (fn() -> &'static str, &'static str);

/// A small palette that looks the same in every mail program.
const COLORS: [NamedColor; 8] = [
    (mail_texts::color_black, "#000000"),
    (mail_texts::color_grey, "#666666"),
    (mail_texts::color_red, "#c0392b"),
    (mail_texts::color_orange, "#d35400"),
    (mail_texts::color_green, "#27ae60"),
    (mail_texts::color_blue, "#2563eb"),
    (mail_texts::color_purple, "#8e44ad"),
    (mail_texts::color_brown, "#8b5a2b"),
];

pub(super) fn link_field_event(
    field: &mut ComposeField,
    _: &Entity<InputState>,
    event: &InputEvent,
    window: &mut Window,
    cx: &mut Context<ComposeField>,
) {
    if let InputEvent::PressEnter { .. } = event {
        field.adopt_link(window, cx);
    }
}

impl ComposeField {
    pub(crate) fn open_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.plain_text {
            return;
        }
        let target = self
            .link_here()
            .or_else(|| self.suggested_link(cx))
            .unwrap_or_default();
        self.link_field.update(cx, |field, cx| {
            field.set_value(target, window, cx);
            // Selected: whoever wants another target just types it.
            field.select_all(window, cx);
            field.focus(window, cx);
        });
        self.dropdown = Some(Dropdown::Link);
        cx.notify();
    }

    /// The target the selected text names itself ("www.beispiel.de"). Without
    /// a selection, an address that was just copied: it gets inserted then.
    /// Only a suggestion in the field, set by "Enter" as any other.
    fn suggested_link(&self, cx: &App) -> Option<String> {
        if self.has_selection() {
            let (from, until) = self.ordered();
            return sd::suggest_link(&sd::snippet(&self.document, from, until).as_text());
        }
        sd::suggest_link(&cx.read_from_clipboard()?.text()?)
    }

    fn adopt_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.link_field.read(cx).value().trim().to_owned();
        let target = (!target.is_empty()).then_some(target);
        if !self.set_link(target, cx) {
            cx.emit(ComposeEvent::Hint(
                mail_texts::link_target_not_allowed().into(),
            ));
            return;
        }
        self.dropdown = None;
        self.focus(window, cx);
        cx.notify();
    }

    fn toggle(&mut self, dropdown: Dropdown, cx: &mut Context<Self>) {
        self.dropdown = (self.dropdown != Some(dropdown)).then_some(dropdown);
        cx.notify();
    }

    /// An image from a file.
    pub(crate) fn choose_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(mail_texts::insert_button().into()),
        });
        cx.spawn_in(window, async move |field, cx| {
            let Ok(Ok(Some(paths))) = selection.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let seen = cx
                .background_spawn(async move {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "bild".into());
                    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    if size > sd::MAX_IMAGE as u64 {
                        return Err(mail_texts::image_too_big_inline(&name));
                    }
                    let content = std::fs::read(&path)
                        .map_err(|reason| mail_texts::file_reason(&name, reason))?;
                    sd::prepare_image(DraftFile {
                        file_name: name,
                        media_type: None,
                        content,
                    })
                    .map_err(|error| error.to_string())
                })
                .await;
            field
                .update_in(cx, |field, window, cx| {
                    match seen {
                        Ok(embedded) => field.insert_image(embedded, cx),
                        Err(hint) => cx.emit(ComposeEvent::Hint(hint)),
                    }
                    field.focus(window, cx);
                })
                .ok();
        })
        .detach();
    }

    /// The toolbar above the text. One row with what a mail needs most —
    /// bold, italic, underline, lists, quote, link, picture — and "Aa" for
    /// a second row with the rest. No other mail program shows twenty
    /// buttons at once; Gmail, Outlook on the web and Mimestream fold their
    /// formatting away. On the right are the assistant's buttons (#754).
    pub(super) fn toolbar(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.paragraph_style();
        let button = |id: &'static str, symbol: Symbol, hint: SharedString, on: bool| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(symbol))
                .selected(on)
                .tooltip(hint)
        };
        let separator = || div().w(px(1.0)).h(px(18.0)).mx_1().bg(cx.theme().border);
        // "Aa" shows that something from the second row is in effect here,
        // even while the row is closed.
        let more_active = self.more_formats
            || self.feature_on(StyleFlag::Strikethrough)
            || matches!(form, Some(ParagraphFormat::Heading(_)))
            || self.size() != FontSize::Normal
            || self.alignment() != TextAlign::Left;
        v_flex()
            .id("schreibleiste")
            .w_full()
            .border_b_1()
            .border_color(cx.theme().border)
            // A click on the toolbar does not take the focus from the text.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_0p5()
                    .px_2()
                    .py_1()
                    .child(
                        button(
                            "fett",
                            Symbol::Bold,
                            mail_texts::bold_with_shortcut(shortcut!("B")).into(),
                            self.feature_on(StyleFlag::Bold),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Bold, cx))),
                    )
                    .child(
                        button(
                            "kursiv",
                            Symbol::Italic,
                            mail_texts::italic_with_shortcut(shortcut!("I")).into(),
                            self.feature_on(StyleFlag::Italic),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Italic, cx))),
                    )
                    .child(
                        button(
                            "unterstrichen",
                            Symbol::Underline,
                            mail_texts::underline_with_shortcut(shortcut!("U")).into(),
                            self.feature_on(StyleFlag::Underline),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Underline, cx))),
                    )
                    .child(separator())
                    .child(
                        button(
                            "aufzaehlung",
                            Symbol::List,
                            mail_texts::bulleted_list().into(),
                            form == Some(ParagraphFormat::Bullet),
                        )
                        .on_click(cx.listener(|f, _, _, cx| {
                            f.set_paragraph_style(ParagraphFormat::Bullet, cx)
                        })),
                    )
                    .child(
                        button(
                            "nummeriert",
                            Symbol::ListOrdered,
                            mail_texts::numbered_list().into(),
                            form == Some(ParagraphFormat::Numbered),
                        )
                        .on_click(cx.listener(|f, _, _, cx| {
                            f.set_paragraph_style(ParagraphFormat::Numbered, cx)
                        })),
                    )
                    .child(
                        button(
                            "zitat",
                            Symbol::TextQuote,
                            mail_texts::block_quote().into(),
                            self.in_quote(),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.toggle_quote(cx))),
                    )
                    .child(separator())
                    .child(
                        button(
                            "verweis",
                            Symbol::Link,
                            mail_texts::link_with_shortcut(shortcut!("K")).into(),
                            self.link_here().is_some(),
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.open_link(window, cx))),
                    )
                    .child(
                        button(
                            "bild",
                            Symbol::Image,
                            mail_texts::insert_image_with_shortcut(shortcut!("V")).into(),
                            false,
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.choose_image(window, cx))),
                    )
                    .child(separator())
                    .child(
                        Button::new("mehr-formate") // i18n: keep — element id
                            .ghost()
                            .small()
                            .label("Aa") // i18n: keep — a sign for "formats", the same in every language
                            .icon(Icon::new(if self.more_formats {
                                Symbol::ChevronUp
                            } else {
                                Symbol::ChevronDown
                            }))
                            .selected(more_active)
                            .tooltip(if self.more_formats {
                                mail_texts::fewer_formats()
                            } else {
                                mail_texts::more_formats()
                            })
                            .on_click(cx.listener(|f, _, _, cx| {
                                f.more_formats = !f.more_formats;
                                cx.notify();
                            })),
                    )
                    .when_some(self.toolbar_slot.clone(), |row, slot| {
                        row.child(div().flex_1()).child(slot)
                    }),
            )
            .when(self.more_formats, |toolbar| {
                toolbar.child(self.more_row(cx))
            })
    }

    /// "Nur Text" has nothing to format; only the assistant's buttons stay.
    pub(super) fn plain_toolbar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slot = self.toolbar_slot.clone()?;
        Some(
            h_flex()
                .w_full()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(div().flex_1())
                .child(slot)
                .into_any_element(),
        )
    }

    /// The second row behind "Aa".
    fn more_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.paragraph_style();
        let alignment = self.alignment();
        let button = |id: &'static str, symbol: Symbol, hint: SharedString, on: bool| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(symbol))
                .selected(on)
                .tooltip(hint)
        };
        let separator = || div().w(px(1.0)).h(px(18.0)).mx_1().bg(cx.theme().border);
        h_flex()
            .id("schreibleiste-mehr")
            .w_full()
            .flex_wrap()
            .gap_0p5()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                button(
                    "absatz",
                    Symbol::Heading,
                    mail_texts::heading_or_paragraph().into(),
                    matches!(form, Some(ParagraphFormat::Heading(_))),
                )
                .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Paragraph, cx))),
            )
            .child(
                button(
                    "groesse",
                    Symbol::ALargeSmall,
                    mail_texts::font_size().into(),
                    self.size() != FontSize::Normal,
                )
                .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Size, cx))),
            )
            .child(
                button(
                    "farbe",
                    Symbol::Palette,
                    mail_texts::text_color().into(),
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Color, cx))),
            )
            .child(
                button(
                    "durchgestrichen",
                    Symbol::Strikethrough,
                    mail_texts::strikethrough().into(),
                    self.feature_on(StyleFlag::Strikethrough),
                )
                .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Strikethrough, cx))),
            )
            .child(separator())
            .child(
                button(
                    "ausruecken",
                    Symbol::ListIndentDecrease,
                    mail_texts::outdent_with_key().into(),
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| {
                    f.indent(-1, cx);
                })),
            )
            .child(
                button(
                    "einruecken",
                    Symbol::ListIndentIncrease,
                    mail_texts::indent_with_key().into(),
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| {
                    f.indent(1, cx);
                })),
            )
            .child(separator())
            .child(
                button(
                    "links",
                    Symbol::TextAlignStart,
                    mail_texts::align_left_full().into(),
                    alignment == TextAlign::Left,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Left, cx))),
            )
            .child(
                button(
                    "mitte",
                    Symbol::TextAlignCenter,
                    mail_texts::align_center().into(),
                    alignment == TextAlign::Center,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Center, cx))),
            )
            .child(
                button(
                    "rechts",
                    Symbol::TextAlignEnd,
                    mail_texts::align_right_full().into(),
                    alignment == TextAlign::Right,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Right, cx))),
            )
            .child(separator())
            .child(
                button(
                    "ohne", // i18n: keep — element id
                    Symbol::RemoveFormatting,
                    mail_texts::clear_formatting().into(),
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| f.remove_formatting(cx))),
            )
            .child(separator())
            .child(
                button(
                    "zurueck",
                    Symbol::Undo,
                    mail_texts::undo_edit_with_shortcut(shortcut!("Z")).into(),
                    false,
                )
                .disabled(!self.can_undo())
                .on_click(cx.listener(|f, _, _, cx| f.undo(cx))),
            )
            .child(
                button(
                    "vor",
                    Symbol::Redo,
                    mail_texts::redo_with_shortcut(shortcut!(shift "Z")).into(),
                    false,
                )
                .disabled(!self.can_redo())
                .on_click(cx.listener(|f, _, _, cx| f.redo(cx))),
            )
    }

    pub(super) fn dropdown_row(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dropdown = self.dropdown?;
        let line = h_flex()
            .id("ausklapp")
            .w_full()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted);
        let choice = |id: SharedString, text: &'static str, on: bool| {
            Button::new(id)
                .xsmall()
                .label(text)
                .when(on, |k| k.primary())
                .when(!on, |k| k.ghost())
        };
        let line = match dropdown {
            Dropdown::Link => {
                let present = self.link_here().is_some();
                line.child(div().text_sm().child(mail_texts::link_to()))
                    .child(div().flex_1().child(crate::text_field::text_field(
                        &self.link_field,
                        Input::new(&self.link_field).small(),
                    )))
                    .child(
                        Button::new("verweis-ok") // i18n: keep — element id
                            .primary()
                            .xsmall()
                            .label(mail_texts::apply())
                            .on_click(cx.listener(|f, _, window, cx| f.adopt_link(window, cx))),
                    )
                    .when(present, |line| {
                        line.child(
                            Button::new("verweis-weg") // i18n: keep — element id
                                .ghost()
                                .xsmall()
                                .label(mail_texts::remove())
                                .on_click(cx.listener(|f, _, window, cx| {
                                    f.set_link(None, cx);
                                    f.dropdown = None;
                                    f.focus(window, cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("verweis-nicht") // i18n: keep — element id
                            .ghost()
                            .xsmall()
                            .label(mail_texts::cancel())
                            .on_click(cx.listener(|f, _, window, cx| {
                                f.dropdown = None;
                                f.focus(window, cx);
                                cx.notify();
                            })),
                    )
            }
            Dropdown::Color => line
                .child(div().text_sm().mr_1().child(mail_texts::text_color()))
                .children(COLORS.iter().map(|(name, value)| {
                    let value = (*value).to_owned();
                    let color = super::read_color(&value).unwrap_or_default();
                    div()
                        .id(SharedString::from(format!("farbe-{value}")))
                        .size(px(18.0))
                        .rounded_full()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(color)
                        .cursor_pointer()
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(name()).build(window, cx)
                        })
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(move |f, _, window, cx| {
                            f.set_color(Some(value.clone()), cx);
                            f.dropdown = None;
                            f.focus(window, cx);
                        }))
                }))
                .child(
                    choice(
                        "farbe-ohne".into(), // i18n: keep — element id
                        mail_texts::no_color(),
                        false,
                    )
                    .on_click(cx.listener(|f, _, window, cx| {
                        f.set_color(None, cx);
                        f.dropdown = None;
                        f.focus(window, cx);
                    })),
                ),
            Dropdown::Size => {
                let now = self.size();
                line.child(div().text_sm().mr_1().child(mail_texts::paragraph_size()))
                    .children(
                        [
                            (FontSize::Small, "klein", mail_texts::size_small()),
                            (FontSize::Normal, "normal", mail_texts::size_normal()),
                            (FontSize::Large, "gross", mail_texts::size_large()),
                        ]
                        .into_iter()
                        .map(|(size, id, text)| {
                            choice(format!("groesse-{id}").into(), text, now == size).on_click(
                                cx.listener(move |f, _, window, cx| {
                                    f.set_size(size, cx);
                                    f.dropdown = None;
                                    f.focus(window, cx);
                                }),
                            )
                        }),
                    )
            }
            Dropdown::Paragraph => {
                let now = self.paragraph_style();
                line.child(div().text_sm().mr_1().child(mail_texts::paragraph_kind()))
                    .children(
                        [
                            (
                                ParagraphFormat::Paragraph,
                                "absatz",
                                mail_texts::paragraph(),
                            ),
                            (ParagraphFormat::Heading(1), "h1", mail_texts::heading_1()),
                            (ParagraphFormat::Heading(2), "h2", mail_texts::heading_2()),
                            (ParagraphFormat::Heading(3), "h3", mail_texts::heading_3()),
                        ]
                        .into_iter()
                        .map(|(form, id, text)| {
                            choice(format!("form-{id}").into(), text, now == Some(form)).on_click(
                                cx.listener(move |f, _, window, cx| {
                                    f.set_paragraph_style(form, cx);
                                    f.dropdown = None;
                                    f.focus(window, cx);
                                }),
                            )
                        }),
                    )
            }
        };
        Some(line.into_any_element())
    }
}
