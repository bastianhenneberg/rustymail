//! What can be changed about how one open message is shown (#12048): its
//! remote images, the shortened signature, the folded history, the plain
//! view. All of it sits in one panel behind a button in the header and takes
//! no room until someone opens it. Only blocked images keep a bar of their
//! own (`remote_content.rs`).

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{Body, MessageInfo};

use crate::{Mailbox, quiet};

impl Mailbox {
    /// Whether there is anything to choose at this message.
    pub(crate) fn has_view_options(&self, message: &MessageInfo) -> bool {
        matches!(message.body, Body::Html { .. })
            || message.quote_fold.as_ref().is_some_and(|fold| {
                fold.without_quote.is_some() || fold.without_signature.is_some()
            })
    }

    /// Whether signature or history are hidden right now; the button says so
    /// by its colour.
    pub(crate) fn is_shortened(&self, message: &MessageInfo) -> bool {
        self.version(message).is_some()
    }

    /// The rows of the panel: what applies, and a button each to change it.
    /// Hidden is only what the core has folded as found (`thread.rs`).
    pub(crate) fn view_panel(
        &self,
        position: usize,
        message: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut rows: Vec<(String, Button)> = Vec::new();
        rows.extend(self.automatic_images_row(position, message, cx));

        let button = |name: &'static str, label: &'static str| {
            Button::new((name, position))
                .outline()
                .xsmall()
                .label(label)
        };
        if let Some(fold) = message.quote_fold.as_ref() {
            let history_open = self.history_open.contains(&message.id);
            let signature_open = self.signature_open.contains(&message.id);
            // With the history open the mail is shown in full, signature included.
            if let Some(line) = fold
                .signature_line
                .as_ref()
                .filter(|_| fold.without_signature.is_some() && !history_open)
            {
                let id = message.id.clone();
                let label = if signature_open {
                    mail_texts::shorten_signature()
                } else {
                    mail_texts::whole_signature()
                };
                rows.push((
                    mail_texts::signature_as_before(line),
                    button("signatur", label).on_click(cx.listener(move |this, _, _window, cx| {
                        this.toggle_signature(id.clone(), cx)
                    })),
                ));
            }
            if fold.without_quote.is_some() {
                let id = message.id.clone();
                let (text, label) = if history_open {
                    (
                        mail_texts::history_shown().to_owned(),
                        mail_texts::hide_history(),
                    )
                } else {
                    (
                        mail_texts::quoted_hidden_above(fold.quoted_count as u64),
                        mail_texts::show_history(),
                    )
                };
                rows.push((
                    text,
                    button("verlauf", label).on_click(
                        cx.listener(move |this, _, _window, cx| {
                            this.toggle_history(id.clone(), cx)
                        }),
                    ),
                ));
            }
        }
        if matches!(message.body, Body::Html { .. }) {
            let (now, label) = if self.original_view {
                (mail_texts::original_view(), mail_texts::plain_view())
            } else {
                (mail_texts::plain_view(), mail_texts::original_view())
            };
            rows.push((
                now.to_owned(),
                button("plain_view", label).on_click(cx.listener(|this, _, _window, cx| {
                    this.original_view = !this.original_view;
                    cx.notify();
                })),
            ));
        }

        let theme = cx.theme();
        let mut panel = v_flex()
            .w_full()
            .gap_1()
            .px_8()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary);
        for (text, button) in rows {
            panel = panel.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().flex_1().min_w_0().truncate().child(quiet(text, cx)))
                    .child(button),
            );
        }
        panel
    }
}
