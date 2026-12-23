//! The circle in front of a mail row: the sender's initials on their color.
//! The core computes both (`mail_core::SenderAvatar`); this only draws them.

use gpui_kit::component::{Icon, Sizable as _, Theme};
use gpui_kit::{Div, FontWeight, ParentElement as _, Styled as _, div, px, rgb};
use mail_core::SenderAvatar;

/// Without an avatar (the recipient is not known yet) a person icon sits in a
/// grey circle. That way the rows still start one below the other.
pub(crate) fn sender_circle(image: Option<&SenderAvatar>, theme: &Theme) -> Div {
    let circle = div()
        .size(px(34.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full();
    match image {
        Some(image) => circle
            .bg(rgb(image.color))
            .text_color(rgb(image.font))
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .child(image.initials.clone()),
        None => circle
            .bg(theme.secondary)
            .text_color(theme.muted_foreground)
            .child(Icon::new(crate::Symbol::User).small()),
    }
}
