//! Loading a sender's remote images without asking (#11657): the bar above
//! the mail and the list in the settings.
//!
//! Whether the permission applies to a message is decided by the core
//! (`mail_core::remote_content`); it knows whether the sender is genuine. This
//! module only acts on that, and loads as if after a click
//! (`Mailbox::allow_remote_images`).

use std::collections::HashMap;

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{MessageInfo, RemoteContentPermission, RemoteContentState};

use crate::{Mailbox, Symbol, from_the_network, quiet, tool};

#[derive(Default)]
pub(crate) struct RemoteContentPermissions {
    /// What the core says about the messages of the open thread.
    state: HashMap<String, RemoteContentState>,
    /// The allowed senders, for the settings.
    sender: Vec<String>,
}

impl RemoteContentPermissions {
    fn for_message(&self, message_id: &str) -> Option<&RemoteContentState> {
        self.state.get(message_id)
    }
}

impl Mailbox {
    /// Asks the core about the messages of the open thread and loads the
    /// images that may load without asking. After opening, after catching up
    /// and after every change to a permission.
    pub(crate) fn fetch_image_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let ids: Vec<String> = self.messages.iter().map(|n| n.id.clone()).collect();
        self.in_core(
            window,
            cx,
            async move { core.remote_content_state(ids).await },
            |this, result, window, cx| match result {
                Ok(all) => {
                    for state in all {
                        this.image_state_ready(state, window, cx);
                    }
                }
                // Without an answer, remote images stay off; "Bilder laden" works.
                Err(error) => tracing::warn!(%error, "remote content permissions not read"),
            },
        );
    }

    fn image_state_ready(
        &mut self,
        state: RemoteContentState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another thread may be open by now.
        let id = state.local_id.clone();
        if !self.messages.iter().any(|message| message.id == id) {
            return;
        }
        let immediately = state.permission == RemoteContentPermission::Allowed;
        let before = self
            .remote_content_permissions
            .state
            .insert(id.clone(), state)
            .is_some_and(|old| old.permission == RemoteContentPermission::Allowed);
        if immediately && !self.remote_images.contains(&id) {
            self.allow_remote_images(id, window, cx);
        } else if before && !immediately {
            self.block_remote_images(&id, cx);
        }
    }

    /// The counterpart to `allow_remote_images`: the mail is shown without
    /// remote images again, and the bar offers them.
    fn block_remote_images(&mut self, message_id: &str, cx: &mut Context<Self>) {
        self.remote_images.remove(message_id);
        self.images
            .retain(|(id, source), _| id != message_id || !from_the_network(source));
        if let Some(original) = self.originals.get_mut(message_id) {
            original.tried.retain(|source| !from_the_network(source));
        }
        self.redraw(message_id);
        cx.notify();
    }

    /// Allows a sender or takes it back, and catches up the open thread and
    /// the settings.
    fn change_remote_content(
        &mut self,
        sender: String,
        always: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move {
                if always {
                    core.set_remote_content(sender).await
                } else {
                    core.remove_remote_content(sender).await
                }
            },
            |this, result, window, cx| {
                if let Err(error) = result {
                    tracing::warn!(%error, "remote content permission not saved");
                    this.hint = Some(error.to_string());
                    return;
                }
                this.fetch_image_state(window, cx);
                this.read_remote_content_permissions(window, cx);
            },
        );
    }

    /// The list for the settings.
    pub(crate) fn read_remote_content_permissions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.in_core(
            window,
            cx,
            async move { core.remote_content_permissions().await },
            |this, result, _window, _cx| match result {
                Ok(sender) => this.remote_content_permissions.sender = sender,
                Err(error) => tracing::warn!(%error, "remote content permissions not read"),
            },
        );
    }

    /// For the view panel: images of this sender load without asking, and
    /// the way to take that back.
    pub(crate) fn automatic_images_row(
        &self,
        position: usize,
        message: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> Option<(String, Button)> {
        let state = self
            .remote_content_permissions
            .for_message(&message.id)
            .filter(|state| state.permission == RemoteContentPermission::Allowed)?;
        // Many images are known only to the drawing, and it names no more than
        // the missing ones: count what has been loaded, too.
        let loaded = self
            .images
            .keys()
            .any(|(id, source)| *id == message.id && from_the_network(source));
        if !loaded && self.foreign_image_sources(message).is_empty() {
            return None;
        }
        let sender = state.sender.clone();
        let button = Button::new(("bilder-nicht-mehr", position)) // i18n: keep — element id
            .outline()
            .xsmall()
            .label(mail_texts::stop_loading_automatically())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.change_remote_content(sender.clone(), false, window, cx)
            }));
        Some((
            mail_texts::images_load_automatically_from(&state.sender),
            button,
        ))
    }

    /// Above a mail whose remote images are blocked. Inline images do not
    /// count. The bar spans the full width, like the content bar in
    /// Thunderbird and Outlook.
    pub(crate) fn images_bar(
        &self,
        position: usize,
        message: &MessageInfo,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let foreign = self.foreign_image_sources(message).len();
        let state = self.remote_content_permissions.for_message(&message.id);
        let permission = state.map_or(RemoteContentPermission::NotAllowed, |state| {
            state.permission
        });
        let sender = state.map(|state| state.sender.clone()).unwrap_or_default();
        let loaded = self.remote_images.contains(&message.id);
        if foreign == 0 || loaded {
            return None;
        }

        let text = match permission {
            RemoteContentPermission::Unverified => {
                mail_texts::sender_unconfirmed_images_off(&sender)
            }
            _ => mail_texts::external_images_not_loaded(foreign as u64),
        };
        let theme = cx.theme();
        let bar = h_flex()
            .w_full()
            .flex_wrap()
            .gap_3()
            .px_8()
            .py_2()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.0))
                    .whitespace_normal()
                    .child(quiet(text, cx)),
            );
        let id = message.id.clone();
        let buttons = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new(("bilder", position))
                    .outline()
                    .xsmall()
                    .label(mail_texts::load_images())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.allow_remote_images(id.clone(), window, cx)
                    })),
            )
            .when(
                permission == RemoteContentPermission::NotAllowed && !sender.is_empty(),
                |buttons| {
                    buttons.child(
                        Button::new(("bilder-immer", position))
                            .outline()
                            .xsmall()
                            .label(mail_texts::always_load_from(crate::short(&sender)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_remote_content(sender.clone(), true, window, cx)
                            })),
                    )
                },
            );
        Some(bar.child(buttons))
    }

    /// The list in the settings under "Lesen". Applies to all accounts on
    /// this device, so it is not in an account's form.
    pub(crate) fn show_remote_content_permissions(&self, cx: &mut Context<Self>) -> Div {
        let mut section = v_flex().gap_1();
        for (index, sender) in self.remote_content_permissions.sender.iter().enumerate() {
            let remove = sender.clone();
            section = section.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_sm()
                            .child(sender.clone()),
                    )
                    .child(
                        tool(("bilderfreigabe", index), Symbol::X, mail_texts::remove())
                            .xsmall()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_remote_content(remove.clone(), false, window, cx)
                            })),
                    ),
            );
        }
        section.child(quiet(
            if self.remote_content_permissions.sender.is_empty() {
                mail_texts::no_approved_sender_yet()
            } else {
                mail_texts::approved_senders_learn()
            },
            cx,
        ))
    }

    /// Another thread: what applied to the previous one no longer applies.
    pub(crate) fn clear_image_state(&mut self) {
        self.remote_content_permissions.state.clear();
    }
}
