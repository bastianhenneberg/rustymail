//! Externe Bilder eines Absenders ohne Nachfrage laden (#11657): die Leiste
//! über der Mail und die Liste in den Einstellungen.
//!
//! Ob die Freigabe für eine Nachricht gilt, entscheidet der Kern
//! (`mail_core::remote_content`) — er weiss, ob der Absender echt ist. Hier
//! wird nur danach gehandelt, und geladen wird wie nach einem Klick
//! (`Mailbox::allow_remote_images`).

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{MessageInfo, RemoteContentPermission, RemoteContentState};

use crate::{Mailbox, Symbol, from_the_network, quiet, tool};

#[derive(Default)]
pub(crate) struct RemoteContentPermissions {
    /// Was der Kern über die Nachrichten des offenen Gesprächs sagt.
    state: HashMap<String, RemoteContentState>,
    /// Die freigegebenen Absender, für die Einstellungen.
    sender: Vec<String>,
}

impl RemoteContentPermissions {
    fn for_message(&self, message_id: &str) -> Option<&RemoteContentState> {
        self.state.get(message_id)
    }
}

impl Mailbox {
    /// Fragt den Kern nach den Nachrichten des offenen Gesprächs und lädt die
    /// Bilder, die ohne Nachfrage laden dürfen. Nach dem Öffnen, nach dem
    /// Nachziehen und nach jeder Änderung einer Freigabe.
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
                // Ohne Auskunft bleiben fremde Bilder aus; „Bilder laden" geht.
                Err(error) => tracing::warn!(%error, "Bilderfreigaben nicht gelesen"),
            },
        );
    }

    fn image_state_ready(
        &mut self,
        state: RemoteContentState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Inzwischen kann ein anderes Gespräch offen sein.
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

    /// Das Gegenstück zu `allow_remote_images`: Die Mail steht wieder ohne
    /// fremde Bilder da, und die Leiste bietet sie an.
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

    /// Gibt einen Absender frei oder nimmt es zurück, und zieht das offene
    /// Gespräch und die Einstellungen nach.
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
                    tracing::warn!(%error, "Bilderfreigabe nicht gespeichert");
                    this.hint = Some(error.to_string());
                    return;
                }
                this.fetch_image_state(window, cx);
                this.read_remote_content_permissions(window, cx);
            },
        );
    }

    /// Die Liste für die Einstellungen.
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
                Err(error) => tracing::warn!(%error, "Bilderfreigaben nicht gelesen"),
            },
        );
    }

    /// Über einer Mail mit externen Bildern. Inline-Bilder zählen nicht. Die
    /// Leiste geht über die ganze Breite, wie die Inhaltsleiste in
    /// Thunderbird und Outlook.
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
        if foreign == 0 || (loaded && permission != RemoteContentPermission::Allowed) {
            return None;
        }

        let text = match (loaded, permission) {
            (true, _) => format!("Bilder von {sender} laden automatisch."),
            (false, RemoteContentPermission::Unverified) => format!(
                "Absender nicht bestätigt, Bilder bleiben aus — die Mail nennt {sender}, aber dein Mailserver konnte das nicht bestätigen."
            ),
            (false, _) if foreign == 1 => {
                "1 externes Bild nicht geladen — Laden verrät dem Absender, dass und wann du gelesen hast.".to_owned()
            }
            (false, _) => format!(
                "{foreign} externe Bilder nicht geladen — Laden verrät dem Absender, dass und wann du gelesen hast."
            ),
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
        if loaded {
            return Some(
                bar.child(
                    Button::new(("bilder-nicht-mehr", position))
                        .ghost()
                        .xsmall()
                        .label("Nicht mehr automatisch laden")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.change_remote_content(sender.clone(), false, window, cx)
                        })),
                ),
            );
        }
        let id = message.id.clone();
        let buttons = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Button::new(("bilder", position))
                    .outline()
                    .xsmall()
                    .label("Bilder laden")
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
                            .label(format!("Immer von {} laden", crate::short(&sender)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_remote_content(sender.clone(), true, window, cx)
                            })),
                    )
                },
            );
        Some(bar.child(buttons))
    }

    /// Die Liste in den Einstellungen unter „Lesen“. Gilt für alle Konten
    /// auf diesem Gerät, deshalb nicht im Formular eines Kontos.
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
                        tool(("bilderfreigabe", index), Symbol::X, "Entfernen")
                            .xsmall()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_remote_content(remove.clone(), false, window, cx)
                            })),
                    ),
            );
        }
        section.child(quiet(
            if self.remote_content_permissions.sender.is_empty() {
                "Noch kein Absender. In einer Mail mit externen Bildern: „Immer von … laden“."
            } else {
                "Diese Absender erfahren, wann du ihre Mails öffnest."
            },
            cx,
        ))
    }

    /// Ein anderes Gespräch: Was für das vorige galt, gilt nicht mehr.
    pub(crate) fn clear_image_state(&mut self) {
        self.remote_content_permissions.state.clear();
    }
}
