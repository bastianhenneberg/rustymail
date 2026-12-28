//! What can be changed about how one open message is shown (#12048): its
//! remote images, the shortened signature, the folded history, the plain
//! view. All of it sits in one panel behind the labelled button in the header
//! and takes no room until someone opens it. Only blocked images say so in a
//! line of their own, and that line opens the panel, too. As on Android
//! (`ViewPanel.kt`) and iOS (`ViewPanel.swift`).

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, Icon, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{Body, MessageInfo};

use crate::{Mailbox, Symbol, quiet};

/// The remote images of a message, as far as there is something to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RemoteImages {
    /// They wait for a click. `verified`: whether the sender may be approved.
    Blocked { sender: String, verified: bool },
    /// They load because the sender is approved.
    Automatic { sender: String },
}

/// One button of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    LoadImages,
    AlwaysLoadFrom(String),
    StopLoadingFrom(String),
    /// Whether the signature is hidden now.
    Signature(bool),
    /// Whether the history is hidden now.
    History(bool),
    /// Whether the plain view is on now.
    PlainView(bool),
}

/// What the panel of one message offers.
pub(crate) struct ViewOptions {
    images: Option<RemoteImages>,
    /// The shortened signature in one line, and whether it is hidden now.
    signature: Option<(String, bool)>,
    /// How many messages the history quotes, and whether it is hidden now.
    history: Option<(u64, bool)>,
    /// Whether the plain view is on; `None` for a mail that has no other.
    plain: Option<bool>,
}

impl ViewOptions {
    /// Hidden is only what the core has folded as found (`thread.rs`).
    fn new(
        message: &MessageInfo,
        images: Option<RemoteImages>,
        signature_open: bool,
        history_open: bool,
        plain_view: bool,
    ) -> Self {
        let fold = message.quote_fold.as_ref();
        Self {
            images,
            // With the history open the mail is shown in full, signature
            // included.
            signature: fold
                .filter(|fold| fold.without_signature.is_some() && !history_open)
                .and_then(|fold| fold.signature_line.clone())
                .map(|line| (line, !signature_open)),
            history: fold
                .filter(|fold| fold.without_quote.is_some())
                .map(|fold| (fold.quoted_count as u64, !history_open)),
            plain: matches!(message.body, Body::Html { .. }).then_some(plain_view),
        }
    }

    /// Whether the images wait for a click: then a line says so even while
    /// the panel is closed.
    fn images_blocked(&self) -> bool {
        matches!(self.images, Some(RemoteImages::Blocked { .. }))
    }

    /// Something of the mail is not on the screen; the button says so by its
    /// colour.
    fn shortened(&self) -> bool {
        self.images_blocked()
            || matches!(self.signature, Some((_, true)))
            || matches!(self.history, Some((_, true)))
    }

    /// The buttons, in the order of the phones.
    fn choices(&self) -> Vec<Choice> {
        let mut choices = Vec::new();
        match &self.images {
            Some(RemoteImages::Blocked { sender, verified }) => {
                choices.push(Choice::LoadImages);
                if *verified && !sender.is_empty() {
                    choices.push(Choice::AlwaysLoadFrom(sender.clone()));
                }
            }
            Some(RemoteImages::Automatic { sender }) => {
                choices.push(Choice::StopLoadingFrom(sender.clone()));
            }
            None => {}
        }
        choices.extend(
            self.signature
                .as_ref()
                .map(|(_, hidden)| Choice::Signature(*hidden)),
        );
        choices.extend(self.history.map(|(_, hidden)| Choice::History(hidden)));
        choices.extend(self.plain.map(Choice::PlainView));
        choices
    }

    /// One sentence above the buttons: about the images first, for they
    /// concern what the sender learns.
    fn note(&self) -> Option<String> {
        if let Some(images) = &self.images {
            return Some(match images {
                RemoteImages::Blocked { verified: true, .. } => {
                    mail_texts::images_blocked().to_owned()
                }
                RemoteImages::Blocked { sender, .. } => {
                    mail_texts::sender_unconfirmed_images_off(sender)
                }
                RemoteImages::Automatic { sender } => {
                    mail_texts::images_load_automatically_from(sender)
                }
            });
        }
        if let Some((line, _)) = &self.signature {
            return Some(mail_texts::signature_as_before(line));
        }
        self.history.map(|(quoted, hidden)| {
            if hidden {
                mail_texts::quoted_hidden_above(quoted)
            } else {
                mail_texts::history_shown().to_owned()
            }
        })
    }

    /// The same in the closed line, as short as on the phones.
    fn short_note(&self) -> &'static str {
        match self.images {
            Some(RemoteImages::Blocked {
                verified: false, ..
            }) => mail_texts::sender_not_verified_short(),
            _ => mail_texts::images_blocked_short(),
        }
    }
}

fn chevron(open: bool) -> Icon {
    Icon::new(if open {
        Symbol::ChevronUp
    } else {
        Symbol::ChevronDown
    })
}

/// The edge of the buttons. The theme's own can hardly be seen in dark mode,
/// and then they look like plain text.
fn edge(cx: &App) -> Hsla {
    cx.theme().muted_foreground.opacity(0.45)
}

impl Mailbox {
    pub(crate) fn view_options(&self, message: &MessageInfo) -> ViewOptions {
        ViewOptions::new(
            message,
            self.remote_images_of(message),
            self.signature_open.contains(&message.id),
            self.history_open.contains(&message.id),
            !self.original_view,
        )
    }

    /// In the header beside reply and forward, with its name: an arrow alone
    /// is easily overlooked there.
    pub(crate) fn view_button(
        &self,
        position: usize,
        message: &MessageInfo,
        options: &ViewOptions,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        if options.choices().is_empty() {
            return None;
        }
        let open = self.view_panel_open.contains(&message.id);
        let id = message.id.clone();
        let accent = cx.theme().primary;
        let edge = edge(cx);
        Some(
            Button::new(("ansicht", position)) // i18n: keep — element id
                .outline()
                .small()
                .border_color(edge)
                .label(mail_texts::view_options())
                .child(chevron(open).xsmall())
                .selected(open)
                .when(options.shortened(), |button| button.text_color(accent))
                .on_click(
                    cx.listener(move |this, _, _window, cx| this.toggle_view_panel(id.clone(), cx)),
                ),
        )
    }

    /// Between header and mail: the panel if it is open, otherwise one narrow
    /// line if images are blocked, otherwise nothing. Its upper row opens and
    /// closes it, like the button in the header.
    pub(crate) fn view_bar(
        &self,
        position: usize,
        message: &MessageInfo,
        options: &ViewOptions,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let choices = options.choices();
        let open = self.view_panel_open.contains(&message.id) && !choices.is_empty();
        if !open && !options.images_blocked() {
            return None;
        }
        let note = if open {
            options.note()
        } else {
            Some(options.short_note().to_owned())
        };
        let theme = cx.theme();
        let hover = theme.secondary_hover;
        let in_original = self.original_view && matches!(message.body, Body::Html { .. });
        let bar = v_flex()
            .w_full()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            // The original view brings its own line; the text would touch
            // the bar.
            .when(!in_original, |bar| bar.border_b_1().mb_2());

        let id = message.id.clone();
        let row = note.map(|note| {
            h_flex()
                .id(("ansicht-zeile", position)) // i18n: keep — element id
                .w_full()
                .gap_2()
                .px_8()
                .py_1p5()
                .items_center()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(chevron(open).small())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(quiet(note, cx)),
                )
                .when(!open, |row| {
                    row.child(self.choice_button(position, message, Choice::LoadImages, cx))
                })
                .on_click(
                    cx.listener(move |this, _, _window, cx| this.toggle_view_panel(id.clone(), cx)),
                )
        });
        let has_note = row.is_some();
        let bar = bar.children(row);
        if !open {
            return Some(bar);
        }
        let mut buttons = h_flex()
            .flex_wrap()
            .gap_2()
            .px_8()
            .pb_2()
            .when(!has_note, |buttons| buttons.pt_2());
        for choice in choices {
            buttons = buttons.child(self.choice_button(position, message, choice, cx));
        }
        Some(bar.child(buttons))
    }

    fn choice_button(
        &self,
        position: usize,
        message: &MessageInfo,
        choice: Choice,
        cx: &mut Context<Self>,
    ) -> Button {
        let (name, label): (&'static str, String) = match &choice {
            Choice::LoadImages => ("bilder", mail_texts::load_images().into()),
            Choice::AlwaysLoadFrom(sender) => (
                "bilder-immer",
                mail_texts::always_load_from(crate::short(sender)),
            ),
            Choice::StopLoadingFrom(_) => (
                "bilder-nicht-mehr", // i18n: keep — element id
                mail_texts::stop_loading_automatically().into(),
            ),
            Choice::Signature(true) => ("signatur", mail_texts::whole_signature().into()),
            Choice::Signature(false) => ("signatur", mail_texts::shorten_signature().into()),
            Choice::History(true) => ("verlauf", mail_texts::show_history().into()),
            Choice::History(false) => ("verlauf", mail_texts::hide_history().into()),
            Choice::PlainView(true) => ("plain_view", mail_texts::original_view().into()),
            Choice::PlainView(false) => ("plain_view", mail_texts::plain_view().into()),
        };
        let id = message.id.clone();
        Button::new((name, position))
            .outline()
            .small()
            .border_color(edge(cx))
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                // The closed line below the button would open the panel.
                cx.stop_propagation();
                match &choice {
                    Choice::LoadImages => this.allow_remote_images(id.clone(), window, cx),
                    Choice::AlwaysLoadFrom(sender) => {
                        this.change_remote_content(sender.clone(), true, window, cx)
                    }
                    Choice::StopLoadingFrom(sender) => {
                        this.change_remote_content(sender.clone(), false, window, cx)
                    }
                    Choice::Signature(_) => this.toggle_signature(id.clone(), cx),
                    Choice::History(_) => this.toggle_history(id.clone(), cx),
                    Choice::PlainView(_) => {
                        this.original_view = !this.original_view;
                        cx.notify();
                    }
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use mail_core::{Address, Body, MessageInfo, QuoteFold};

    use super::{Choice, RemoteImages, ViewOptions};

    /// The help desk's second mail: HTML, its signature shortened.
    fn desk_mail() -> MessageInfo {
        MessageInfo {
            id: "2".into(),
            thread_id: "t".into(),
            subject: "Lieferzeiten".into(),
            from: Address {
                name: None,
                address: DESK.into(),
            },
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            sent_at: 0,
            unread: false,
            body: Body::Html {
                html: "<p>ab Februar</p>".into(),
                document: Default::default(),
                text_fallback: "ab Februar".into(),
            },
            attachments: Vec::new(),
            from_me: false,
            reply_to_id: None,
            quote_fold: Some(QuoteFold {
                without_signature: Some("ab Februar".into()),
                signature_line: Some("Mira Beispiel".into()),
                ..QuoteFold::default()
            }),
        }
    }

    const DESK: &str = "helpdesk@muster-textil.example";

    fn blocked(verified: bool) -> Option<RemoteImages> {
        Some(RemoteImages::Blocked {
            sender: DESK.into(),
            verified,
        })
    }

    #[test]
    fn one_panel_offers_images_signature_and_view_together() {
        let options = ViewOptions::new(&desk_mail(), blocked(true), false, false, false);
        assert_eq!(
            options.choices(),
            [
                Choice::LoadImages,
                Choice::AlwaysLoadFrom(DESK.into()),
                Choice::Signature(true),
                Choice::PlainView(false),
            ]
        );
        assert!(options.images_blocked() && options.shortened());
    }

    #[test]
    fn an_unverified_sender_cannot_be_approved() {
        let options = ViewOptions::new(&desk_mail(), blocked(false), false, false, false);
        assert_eq!(options.choices()[0], Choice::LoadImages);
        assert!(
            !options
                .choices()
                .contains(&Choice::AlwaysLoadFrom(DESK.into()))
        );
        assert!(options.note().expect("note").contains(DESK));
    }

    #[test]
    fn loaded_images_cost_no_line_and_can_be_taken_back() {
        let images = Some(RemoteImages::Automatic {
            sender: DESK.into(),
        });
        let options = ViewOptions::new(&desk_mail(), images, true, false, false);
        assert!(!options.images_blocked() && !options.shortened());
        assert_eq!(options.choices()[0], Choice::StopLoadingFrom(DESK.into()));
    }

    #[test]
    fn with_the_history_open_the_signature_is_no_choice() {
        let mut mail = desk_mail();
        let fold = mail.quote_fold.as_mut().expect("fold");
        fold.without_quote = Some("ab Februar".into());
        let closed = ViewOptions::new(&mail, None, false, false, true);
        assert_eq!(
            closed.choices(),
            [
                Choice::Signature(true),
                Choice::History(true),
                Choice::PlainView(true)
            ]
        );
        let open = ViewOptions::new(&mail, None, false, true, true);
        assert_eq!(
            open.choices(),
            [Choice::History(false), Choice::PlainView(true)]
        );
    }

    #[test]
    fn a_plain_text_mail_has_no_view_button() {
        let mut mail = desk_mail();
        mail.body = Body::Text {
            content: "ab Februar".into(),
        };
        mail.quote_fold = None;
        let options = ViewOptions::new(&mail, None, false, false, false);
        assert!(options.choices().is_empty() && options.note().is_none());
    }
}
