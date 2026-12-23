//! Die Werkzeugleiste über dem Text und was sie aufklappt: Verweis,
//! Textfarbe, Größe, Absatzart.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::compose_document::{self as sd, ParagraphFormat, StyleFlag};
use mail_core::{DraftFile, FontSize, TextAlign};

use super::{ComposeEvent, ComposeField};

type Symbol = gpui_kit::assets::IconName;

/// Was unter der Leiste aufgeklappt ist.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dropdown {
    Link,
    Color,
    Size,
    Paragraph,
}

/// Eine kleine Palette, die in jedem Mailprogramm gleich aussieht.
const COLORS: [(&str, &str); 8] = [
    ("Schwarz", "#000000"),
    ("Grau", "#666666"),
    ("Rot", "#c0392b"),
    ("Orange", "#d35400"),
    ("Grün", "#27ae60"),
    ("Blau", "#2563eb"),
    ("Lila", "#8e44ad"),
    ("Braun", "#8b5a2b"),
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
        let target = self.link_here().unwrap_or_default();
        self.link_field.update(cx, |field, cx| {
            field.set_value(target, window, cx);
            field.focus(window, cx);
        });
        self.dropdown = Some(Dropdown::Link);
        cx.notify();
    }

    fn adopt_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.link_field.read(cx).value().trim().to_owned();
        let target = (!target.is_empty()).then_some(target);
        if !self.set_link(target, cx) {
            cx.emit(ComposeEvent::Hint(
                "Dieses Ziel lässt sich nicht als Verweis setzen. Erlaubt sind Webadressen \
                 (https://…) und Mailadressen."
                    .into(),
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

    /// Bild aus einer Datei.
    pub(crate) fn choose_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Einfügen".into()),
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
                        return Err(format!(
                            "„{name}“ ist zu groß für ein Bild im Text — als Anhang geht es."
                        ));
                    }
                    let content =
                        std::fs::read(&path).map_err(|reason| format!("„{name}“: {reason}"))?;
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
    /// formatting away. The free space on the right is kept for the
    /// assistant (#754): its buttons come when they work, not before.
    pub(super) fn toolbar(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.paragraph_style();
        let button = |id: &'static str, symbol: Symbol, hint: &'static str, on: bool| {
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
            // Ein Klick auf die Leiste nimmt dem Text nicht den Fokus.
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
                            concat!("Fett (", shortcut!("B"), ")"),
                            self.feature_on(StyleFlag::Bold),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Bold, cx))),
                    )
                    .child(
                        button(
                            "kursiv",
                            Symbol::Italic,
                            concat!("Kursiv (", shortcut!("I"), ")"),
                            self.feature_on(StyleFlag::Italic),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Italic, cx))),
                    )
                    .child(
                        button(
                            "unterstrichen",
                            Symbol::Underline,
                            concat!("Unterstrichen (", shortcut!("U"), ")"),
                            self.feature_on(StyleFlag::Underline),
                        )
                        .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Underline, cx))),
                    )
                    .child(separator())
                    .child(
                        button(
                            "aufzaehlung",
                            Symbol::List,
                            "Aufzählung",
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
                            "Nummerierte Liste",
                            form == Some(ParagraphFormat::Numbered),
                        )
                        .on_click(cx.listener(|f, _, _, cx| {
                            f.set_paragraph_style(ParagraphFormat::Numbered, cx)
                        })),
                    )
                    .child(
                        button("zitat", Symbol::TextQuote, "Zitat", self.in_quote())
                            .on_click(cx.listener(|f, _, _, cx| f.toggle_quote(cx))),
                    )
                    .child(separator())
                    .child(
                        button(
                            "verweis",
                            Symbol::Link,
                            concat!("Verweis (", shortcut!("K"), ")"),
                            self.link_here().is_some(),
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.open_link(window, cx))),
                    )
                    .child(
                        button(
                            "bild",
                            Symbol::Image,
                            concat!("Bild einfügen (auch mit ", shortcut!("V"), ")"),
                            false,
                        )
                        .on_click(cx.listener(|f, _, window, cx| f.choose_image(window, cx))),
                    )
                    .child(separator())
                    .child(
                        Button::new("mehr-formate")
                            .ghost()
                            .small()
                            .label("Aa")
                            .icon(Icon::new(if self.more_formats {
                                Symbol::ChevronUp
                            } else {
                                Symbol::ChevronDown
                            }))
                            .selected(more_active)
                            .tooltip(if self.more_formats {
                                "Weniger Formate"
                            } else {
                                "Mehr Formate: Überschrift, Größe, Farbe, Ausrichtung …"
                            })
                            .on_click(cx.listener(|f, _, _, cx| {
                                f.more_formats = !f.more_formats;
                                cx.notify();
                            })),
                    ),
            )
            .when(self.more_formats, |toolbar| {
                toolbar.child(self.more_row(cx))
            })
    }

    /// The second row behind "Aa".
    fn more_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.paragraph_style();
        let alignment = self.alignment();
        let button = |id: &'static str, symbol: Symbol, hint: &'static str, on: bool| {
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
                    "Überschrift oder Absatz",
                    matches!(form, Some(ParagraphFormat::Heading(_))),
                )
                .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Paragraph, cx))),
            )
            .child(
                button(
                    "groesse",
                    Symbol::ALargeSmall,
                    "Schriftgröße",
                    self.size() != FontSize::Normal,
                )
                .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Size, cx))),
            )
            .child(
                button("farbe", Symbol::Palette, "Textfarbe", false)
                    .on_click(cx.listener(|f, _, _, cx| f.toggle(Dropdown::Color, cx))),
            )
            .child(
                button(
                    "durchgestrichen",
                    Symbol::Strikethrough,
                    "Durchgestrichen",
                    self.feature_on(StyleFlag::Strikethrough),
                )
                .on_click(cx.listener(|f, _, _, cx| f.feature(StyleFlag::Strikethrough, cx))),
            )
            .child(separator())
            .child(
                button(
                    "ausruecken",
                    Symbol::ListIndentDecrease,
                    "Ausrücken (Umschalt+Tab)",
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
                    "Einrücken (Tab)",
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
                    "Linksbündig",
                    alignment == TextAlign::Left,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Left, cx))),
            )
            .child(
                button(
                    "mitte",
                    Symbol::TextAlignCenter,
                    "Zentriert",
                    alignment == TextAlign::Center,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Center, cx))),
            )
            .child(
                button(
                    "rechts",
                    Symbol::TextAlignEnd,
                    "Rechtsbündig",
                    alignment == TextAlign::Right,
                )
                .on_click(cx.listener(|f, _, _, cx| f.set_alignment(TextAlign::Right, cx))),
            )
            .child(separator())
            .child(
                button(
                    "ohne",
                    Symbol::RemoveFormatting,
                    "Formatierung entfernen",
                    false,
                )
                .on_click(cx.listener(|f, _, _, cx| f.remove_formatting(cx))),
            )
            .child(separator())
            .child(
                button(
                    "zurueck",
                    Symbol::Undo,
                    concat!("Zurücknehmen (", shortcut!("Z"), ")"),
                    false,
                )
                .disabled(!self.can_undo())
                .on_click(cx.listener(|f, _, _, cx| f.undo(cx))),
            )
            .child(
                button(
                    "vor",
                    Symbol::Redo,
                    concat!("Wiederholen (", shortcut!(shift "Z"), ")"),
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
        let line =
            match dropdown {
                Dropdown::Link => {
                    let present = self.link_here().is_some();
                    line.child(div().text_sm().child("Verweis auf"))
                        .child(div().flex_1().child(Input::new(&self.link_field).small()))
                        .child(
                            Button::new("verweis-ok")
                                .primary()
                                .xsmall()
                                .label("Übernehmen")
                                .on_click(cx.listener(|f, _, window, cx| f.adopt_link(window, cx))),
                        )
                        .when(present, |line| {
                            line.child(
                                Button::new("verweis-weg")
                                    .ghost()
                                    .xsmall()
                                    .label("Entfernen")
                                    .on_click(cx.listener(|f, _, window, cx| {
                                        f.set_link(None, cx);
                                        f.dropdown = None;
                                        f.focus(window, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("verweis-nicht")
                                .ghost()
                                .xsmall()
                                .label("Abbrechen")
                                .on_click(cx.listener(|f, _, window, cx| {
                                    f.dropdown = None;
                                    f.focus(window, cx);
                                    cx.notify();
                                })),
                        )
                }
                Dropdown::Color => {
                    line.child(div().text_sm().mr_1().child("Textfarbe"))
                        .children(COLORS.iter().map(|(name, value)| {
                            let value = (*value).to_owned();
                            let color = super::read_color(&value).unwrap_or_default();
                            div()
                                .id(SharedString::from(format!("farbe-{name}")))
                                .size(px(18.0))
                                .rounded_full()
                                .border_1()
                                .border_color(cx.theme().border)
                                .bg(color)
                                .cursor_pointer()
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(*name)
                                        .build(window, cx)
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
                        .child(choice("farbe-ohne".into(), "Ohne Farbe", false).on_click(
                            cx.listener(|f, _, window, cx| {
                                f.set_color(None, cx);
                                f.dropdown = None;
                                f.focus(window, cx);
                            }),
                        ))
                }
                Dropdown::Size => {
                    let now = self.size();
                    line.child(div().text_sm().mr_1().child("Größe des Absatzes"))
                        .children(
                            [
                                (FontSize::Small, "Klein"),
                                (FontSize::Normal, "Normal"),
                                (FontSize::Large, "Groß"),
                            ]
                            .into_iter()
                            .map(|(size, text)| {
                                choice(format!("groesse-{text}").into(), text, now == size)
                                    .on_click(cx.listener(move |f, _, window, cx| {
                                        f.set_size(size, cx);
                                        f.dropdown = None;
                                        f.focus(window, cx);
                                    }))
                            }),
                        )
                }
                Dropdown::Paragraph => {
                    let now = self.paragraph_style();
                    line.child(div().text_sm().mr_1().child("Absatzart"))
                        .children(
                            [
                                (ParagraphFormat::Paragraph, "Absatz"),
                                (ParagraphFormat::Heading(1), "Überschrift 1"),
                                (ParagraphFormat::Heading(2), "Überschrift 2"),
                                (ParagraphFormat::Heading(3), "Überschrift 3"),
                            ]
                            .into_iter()
                            .map(|(form, text)| {
                                choice(format!("form-{text}").into(), text, now == Some(form))
                                    .on_click(cx.listener(move |f, _, window, cx| {
                                        f.set_paragraph_style(form, cx);
                                        f.dropdown = None;
                                        f.focus(window, cx);
                                    }))
                            }),
                        )
                }
            };
        Some(line.into_any_element())
    }
}
