//! Der Kreis vor einer Mailzeile: die Initialen des Absenders auf seiner
//! Farbe. Beides rechnet der Kern (`mail_core::Absenderbild`), hier wird nur
//! gezeichnet.

use gpui_kit::component::{Icon, Sizable as _, Theme};
use gpui_kit::{Div, FontWeight, ParentElement as _, Styled as _, div, px, rgb};
use mail_core::SenderAvatar;

/// Ohne Bild — der Empfänger ist noch nicht bekannt — steht eine Person in
/// einem unbunten Kreis. So fangen die Zeilen trotzdem untereinander an.
pub(crate) fn absenderkreis(bild: Option<&SenderAvatar>, theme: &Theme) -> Div {
    let kreis = div()
        .size(px(34.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full();
    match bild {
        Some(bild) => kreis
            .bg(rgb(bild.color))
            .text_color(rgb(bild.font))
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .child(bild.initials.clone()),
        None => kreis
            .bg(theme.secondary)
            .text_color(theme.muted_foreground)
            .child(Icon::new(crate::Symbol::User).small()),
    }
}
