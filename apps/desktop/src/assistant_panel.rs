//! How everything the assistant says looks, in one place (#11903): an edge
//! and a tint in the accent of the color scheme, and a head with sparkles
//! that names the model. So a suggestion never reads as part of the mail
//! above or below it.
//!
//! All colors come from the theme. The test below measures the text on the
//! tint in every scheme, light and dark.

use gpui_kit::component::{ActiveTheme, Icon, Sizable, Theme, h_flex, v_flex};
use gpui_kit::*;

use crate::{Symbol, color_scheme, quiet};

/// How much of the accent the tint takes. More, and the muted text on it
/// falls below 4.5:1.
const TINT: f32 = 0.09;

/// The tint, without what is behind it.
fn tint(theme: &Theme) -> Hsla {
    theme.list_active_border.opacity(TINT)
}

/// The most a highlight behind a mark may take of its color ([`mark`]).
pub(crate) const HIGHLIGHT: f32 = 0.15;

/// Red, green or yellow of the theme as text on the tint, also on a highlight
/// of its own color. Some schemes have them too pale for that ("Standard" in
/// light mode: yellow 1.7:1), so the color moves towards the text color until
/// it is readable.
pub(crate) fn mark(color: Hsla, theme: &Theme) -> Hsla {
    let behind = theme
        .background
        .blend(tint(theme))
        .blend(color.opacity(HIGHLIGHT));
    (0..=10u8)
        .map(|step| color.blend(theme.foreground.opacity(f32::from(step) / 10.0)))
        .find(|candidate| color_scheme::contrast(*candidate, behind) >= 4.5)
        .unwrap_or(theme.foreground)
}

/// Edge and tint on any element; a caller with a layout of its own (a row in
/// the compose window) uses this, everybody else [`assistant_panel`].
pub(crate) fn assistant_surface<E: Styled>(element: E, cx: &App) -> E {
    let theme = cx.theme();
    element
        .border_l_3()
        .border_color(theme.list_active_border)
        .bg(tint(theme))
        .text_sm()
}

/// The box for what the assistant suggests, reports or asks: content below
/// each other, [`assistant_heading`] first.
pub(crate) fn assistant_panel(cx: &App) -> Div {
    assistant_surface(v_flex(), cx)
        .p_3()
        .gap_2()
        .rounded_r_md()
        .font_weight(FontWeight::NORMAL)
}

/// Sparkles in the accent, the sign of the assistant.
pub(crate) fn assistant_sparkles(cx: &App) -> Icon {
    Icon::new(Symbol::Sparkles)
        .small()
        .text_color(color_scheme::accent_text(cx.theme()))
}

/// The head: sparkles, what it is, and "Vorschlag von … · bitte prüfen".
/// Takes the whole width, a close button may follow as another child.
pub(crate) fn assistant_heading(title: impl Into<SharedString>, origin: &str, cx: &App) -> Div {
    h_flex()
        .gap_1p5()
        .items_center()
        .child(assistant_sparkles(cx))
        .child(
            div()
                .flex_shrink_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            quiet(mail_texts::suggestion_check(origin), cx)
                .flex_1()
                .min_w_0()
                .truncate(),
        )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    // Not `super::*`: its `gpui_kit::*` brings a `test` that shadows the
    // built-in one.
    use super::{HIGHLIGHT, mark, tint};
    use crate::color_scheme::{self, ColorScheme, contrast};
    use gpui_kit::Hsla;
    use gpui_kit::component::{Theme, ThemeMode};
    use std::cell::Cell;
    use std::rc::Rc;

    /// WCAG AA on the tint, in every scheme and mode: text 4.5:1, the edge
    /// 3:1. And the tint has to differ from the page, else nothing stands out.
    #[test]
    fn text_on_the_tint_is_readable_in_every_color_scheme() {
        let done = Rc::new(Cell::new(false));
        let ran = done.clone();
        gpui_kit::platform::headless().run(move |cx| {
            gpui_kit::init(cx);
            for (scheme, name) in ColorScheme::all() {
                for mode in [ThemeMode::Light, ThemeMode::Dark] {
                    scheme.apply(mode, cx);
                    let t = Theme::global(cx);
                    let surface = t.background.blend(tint(t));
                    let highlighted = |color: Hsla| surface.blend(color.opacity(HIGHLIGHT));
                    let accent = color_scheme::accent_text(t);
                    for (what, front, back, min) in [
                        ("text", t.foreground, surface, 4.5),
                        ("muted", t.muted_foreground, surface, 4.5),
                        ("sparkles", accent, surface, 4.5),
                        ("red", mark(t.danger, t), surface, 4.5),
                        ("yellow", mark(t.warning, t), surface, 4.5),
                        ("removed", mark(t.danger, t), highlighted(t.danger), 4.5),
                        ("added", mark(t.success, t), highlighted(t.success), 4.5),
                        ("edge", t.list_active_border, t.background, 3.0),
                        ("edge on tint", t.list_active_border, surface, 3.0),
                    ] {
                        let value = contrast(front, back);
                        println!("{name} {mode:?} | {what} | {value:.2}");
                        assert!(value >= min, "{name} {mode:?} {what}: {value:.2}");
                    }
                    assert_ne!(surface, t.background, "{name} {mode:?}");
                }
            }
            ran.set(true);
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
        assert!(done.get(), "the app did not run");
    }
}
