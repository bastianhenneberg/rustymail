//! Loading a sender's remote images without asking (#11657): what the
//! view panel offers about them and the list in the settings.
//!
//! Whether the permission applies to a message is decided by the core
//! (`mail_core::remote_content`); it knows whether the sender is genuine. This
//! module only acts on that, and loads as if after a click
//! (`Mailbox::allow_remote_images`).

use std::collections::HashMap;

use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{MessageInfo, RemoteContentPermission, RemoteContentState};

use crate::view_panel::RemoteImages;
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
    /// remote images again, and the view panel offers them.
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
    pub(crate) fn change_remote_content(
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

    /// For the view panel (`view_panel.rs`): what there is to choose about the
    /// remote images of a message. Inline images do not count.
    pub(crate) fn remote_images_of(&self, message: &MessageInfo) -> Option<RemoteImages> {
        let state = self.remote_content_permissions.for_message(&message.id);
        let permission = state.map_or(RemoteContentPermission::NotAllowed, |state| {
            state.permission
        });
        let sender = state.map(|state| state.sender.clone()).unwrap_or_default();
        let missing = !self.foreign_image_sources(message).is_empty();
        if permission == RemoteContentPermission::Allowed {
            // Many images are known only to the drawing, and it names no more
            // than the missing ones: count what has been loaded, too.
            let loaded = self
                .images
                .keys()
                .any(|(id, source)| *id == message.id && from_the_network(source));
            return (missing || loaded).then_some(RemoteImages::Automatic { sender });
        }
        // A single "load" is not worth a word once it is done.
        (missing && !self.remote_images.contains(&message.id)).then_some(RemoteImages::Blocked {
            sender,
            verified: permission != RemoteContentPermission::Unverified,
        })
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
