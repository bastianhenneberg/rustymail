//! The HTML signature on the desktop (#11448): settings per account and the
//! preview in the compose form.
//!
//! It is written in the same editor as mails (#11452). HTML as it comes from
//! Outlook, a generator or the web designer can still be pasted or loaded
//! from a file; the core sanitizes it, and then it is in the editor. What
//! the editor cannot display (tables, layout) is kept unchanged as a block —
//! visibly outlined, deletable as a whole, never silently taken apart. The
//! preview shows what arrives, drawn with the same original view as read
//! mails (`mail_html`) and always light: that is how it looks for the vast
//! majority of recipients.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{ComposeDocument, ComposeImage, Signature, SignatureKind};

use crate::editor::{ComposeEvent, ComposeField};
use crate::{Drawn, Mailbox, allow_images, quiet, tile_image};

/// The width the preview is drawn at — about the column of a mail program.
const PREVIEW_WIDTH: f32 = 560.0;

/// What the desktop knows about the signatures.
#[derive(Default)]
pub(crate) struct Signatures {
    /// The latest state from the core, per account.
    state: HashMap<String, Signature>,
    /// The drawn preview, per account.
    preview: HashMap<String, Preview>,
}

struct Preview {
    /// Which HTML and which scale it was drawn for.
    for_: (String, u32),
    drawn: Option<Drawn>,
}

/// What belongs to the signature in the settings and is not in the form.
pub(crate) struct SignatureForm {
    pub kind: SignatureKind,
    /// The HTML signature in the editor (#11452).
    pub editor: Entity<ComposeField>,
    /// HTML source to paste; open after "HTML einfügen …".
    pub source_text: Entity<TextareaState>,
    pub source_text_open: bool,
    /// New mails of this account start formatted (otherwise "Nur Text").
    pub formatted: bool,
    pub running: bool,
    pub hints: Vec<String>,
}

impl SignatureForm {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Mailbox>) -> Self {
        let editor = cx.new(|cx| {
            ComposeField::new(ComposeDocument::default(), Vec::new(), false, window, cx)
                .placeholder(mail_texts::signature_text_placeholder())
        });
        cx.subscribe(&editor, |this, _, event, cx| {
            if let ComposeEvent::Hint(hint) = event {
                this.signature_form.hints = vec![hint.clone()];
                cx.notify();
            }
        })
        .detach();
        Self {
            kind: SignatureKind::Text,
            editor,
            source_text: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder(mail_texts::signature_html_placeholder())
            }),
            source_text_open: false,
            formatted: true,
            running: false,
            hints: Vec::new(),
        }
    }

    pub(crate) fn clear(&mut self, window: &mut Window, cx: &mut App) {
        self.kind = SignatureKind::Text;
        self.running = false;
        self.formatted = true;
        self.source_text_open = false;
        self.hints.clear();
        self.source_text
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.editor.update(cx, |field, cx| {
            field.load(ComposeDocument::default(), Vec::new(), cx)
        });
    }

    /// What goes to the core on save: the document and the images added since
    /// the last load.
    pub(crate) fn to_save(&self, cx: &mut App) -> (ComposeDocument, Vec<ComposeImage>) {
        self.editor.update(cx, |field, _| {
            (field.document().clone(), field.take_new_images())
        })
    }
}

/// What an action in the settings does with the core.
enum Action {
    /// Save the document from the editor.
    Save,
    /// Have HTML (pasted or from a file) sanitized and then show it in the
    /// editor.
    Insert(String),
    /// Fetch foreign images and embed them.
    LoadImages,
}

impl Mailbox {
    /// Fetches an account's signature from the core. Afterwards the form, the
    /// preview and an open compose form are up to date.
    pub(crate) fn load_signature(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let id = account_id.clone();
        self.in_core(
            window,
            cx,
            async move {
                let signature = core.signature(id.clone()).await?;
                let formatted = core.compose_format(id).await?;
                Ok::<_, mail_core::CoreError>((signature, formatted))
            },
            move |this, result, window, cx| match result {
                Ok((signature, formatted)) => {
                    if this
                        .settings
                        .as_ref()
                        .is_some_and(|e| e.account_id.as_deref() == Some(account_id.as_str()))
                    {
                        this.signature_form.formatted = formatted;
                    }
                    this.signature_stands(account_id, signature, true, window, cx)
                }
                Err(error) => tracing::warn!(%error, "signature not read"),
            },
        );
    }

    /// A new state from the core. `form`: also set the HTML field of the
    /// settings (after loading and after adopting — then it holds the
    /// sanitized version).
    fn signature_stands(
        &mut self,
        account_id: String,
        signature: Signature,
        form: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_settings = self
            .settings
            .as_ref()
            .is_some_and(|e| e.account_id.as_deref() == Some(account_id.as_str()));
        if in_settings && form {
            let document = signature
                .html
                .as_deref()
                .map(mail_core::compose_document::from_html)
                .unwrap_or_default();
            let images = signature
                .images
                .iter()
                .map(|image| ComposeImage {
                    content_id: image.content_id.clone(),
                    file_name: image.file_name.clone(),
                    media_type: image.media_type.clone(),
                    content: image.content.clone(),
                })
                .collect();
            self.signature_form
                .editor
                .update(cx, |field, cx| field.load(document, images, cx));
            self.signature_form.kind = signature.kind;
        }
        if in_settings {
            self.signature_form.hints = signature.hints.clone();
        }
        let has_html = signature.kind == SignatureKind::Html && signature.html.is_some();
        if let Some(compose_form) = self.compose.as_mut()
            && compose_form.account_id == account_id
            && has_html
        {
            compose_form.html_signature = true;
        }
        self.signatures.state.insert(account_id.clone(), signature);
        self.request_signature_preview(account_id, window, cx);
        cx.notify();
    }

    /// Draws the preview if the HTML or the scale has changed.
    fn request_signature_preview(
        &mut self,
        account_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(signature) = self.signatures.state.get(&account_id) else {
            return;
        };
        let Some(html) = signature.html.clone() else {
            if let Some(alt) = self.signatures.preview.remove(&account_id) {
                allow_images(alt.drawn, window, cx);
            }
            return;
        };
        let scale = window.scale_factor();
        let for_ = (html.clone(), (scale * 100.0) as u32);
        if self
            .signatures
            .preview
            .get(&account_id)
            .is_some_and(|preview| preview.for_ == for_)
        {
            return;
        }
        let preview = self
            .signatures
            .preview
            .entry(account_id.clone())
            .or_insert(Preview {
                for_: for_.clone(),
                drawn: None,
            });
        preview.for_ = for_.clone();
        let images = signature
            .images
            .iter()
            .map(|image| {
                (
                    format!("cid:{}", image.content_id),
                    Arc::new(image.content.clone()),
                )
            })
            .collect();
        let receiving = self.painter.paint(
            format!("signatur:{account_id}"),
            mail_html::RenderRequest {
                html: Arc::from(format!(
                    "<!DOCTYPE html><html><body style=\"margin:0;font-family:sans-serif\">{html}</body></html>"
                )),
                width: PREVIEW_WIDTH,
                scale,
                images,
                // As for the recipient: light almost everywhere.
                dark: false,
                // The preview has its own frame.
                margin: 0.0,
                // The preview names its font itself.
                default_font: mail_html::DefaultFont::default(),
            },
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(appearance) = receiving.await else {
                return;
            };
            let scale = appearance.scale;
            let height = appearance.height;
            let width = appearance.width;
            let missing_sources = appearance.missing;
            let tiles = cx
                .background_spawn(async move {
                    appearance
                        .tiles
                        .into_iter()
                        .map(|tile| {
                            let image = tile_image(&tile);
                            (
                                tile.top as f32 / scale,
                                tile.width as f32 / scale,
                                tile.height as f32 / scale,
                                image,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let drawn = Drawn {
                    height,
                    width,
                    tiles,
                    missing_sources,
                    reason: None,
                };
                match this.signatures.preview.get_mut(&account_id) {
                    Some(preview) if preview.for_ == for_ => {
                        let alt = preview.drawn.replace(drawn);
                        allow_images(alt, window, cx);
                    }
                    // Outdated: a different HTML by now.
                    _ => allow_images(Some(drawn), window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The drawn preview on a white sheet, `width` wide.
    fn signature_preview(&self, account_id: &str, width: Length, cx: &App) -> AnyElement {
        let sheet = div()
            .w(width)
            .max_w_full()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(gpui_kit::rgb(0xffffff))
            // Narrower than the signature (the settings are): scroll sideways
            // instead of cutting off — what arrives should be visible.
            .id(SharedString::from(format!(
                "signatur-vorschau-{account_id}"
            )))
            .overflow_x_scroll();
        let Some(drawn) = self
            .signatures
            .preview
            .get(account_id)
            .and_then(|preview| preview.drawn.as_ref())
        else {
            return sheet
                .child(
                    div()
                        .text_sm()
                        .text_color(gpui_kit::rgb(0x5c626c))
                        .child(mail_texts::drawing_ellipsis()),
                )
                .into_any_element();
        };
        let mut surface = div().relative().w(px(PREVIEW_WIDTH)).h(px(drawn.height));
        for (top, width, height, image) in &drawn.tiles {
            surface = surface.child(
                img(ImageSource::Render(image.clone()))
                    .absolute()
                    .top(px(*top))
                    .left_0()
                    .w(px(*width))
                    .h(px(*height)),
            );
        }
        sheet.child(surface).into_any_element()
    }

    /// The signature part of the settings: how new mails start, then the
    /// signature — text or formatted, formatted in the editor with import and
    /// preview.
    pub(crate) fn signature_settings(
        &self,
        account_id: Option<&str>,
        text: &Entity<TextareaState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let form = &self.signature_form;
        let html = form.kind == SignatureKind::Html;
        let choice = |id: &'static str, label: &'static str, chosen: bool| {
            Button::new(id)
                .small()
                .when(chosen, |button| button.primary())
                .when(!chosen, |button| button.outline())
                .label(label)
        };
        let kind_button = |id: &'static str, label: &'static str, kind: SignatureKind| {
            choice(id, label, form.kind == kind).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.signature_form.kind = kind;
                    cx.notify();
                },
            ))
        };
        let compose_format = |id: &'static str, label: &'static str, formatted: bool| {
            choice(id, label, form.formatted == formatted).on_click(cx.listener(
                move |this, _, _window, cx| {
                    this.signature_form.formatted = formatted;
                    cx.notify();
                },
            ))
        };
        let mut block = v_flex()
            .gap_1()
            .child(quiet(mail_texts::write_new_mails(), cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(compose_format(
                        "schreibweise-formatiert",
                        mail_texts::formatted(),
                        true,
                    ))
                    .child(compose_format(
                        "schreibweise-text",
                        mail_texts::plain_text(),
                        false,
                    )),
            )
            .child(div().h(px(6.0)))
            .child(quiet(mail_texts::signature_under_every_mail(), cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(kind_button(
                        "signatur-text",
                        mail_texts::text(),
                        SignatureKind::Text,
                    ))
                    .child(kind_button(
                        "signatur-html",
                        mail_texts::formatted(),
                        SignatureKind::Html,
                    )),
            );
        if !html {
            return block
                .child(Textarea::new(text).h(px(88.0)))
                .into_any_element();
        }

        let stored = account_id.is_some();
        let foreign = account_id
            .and_then(|id| self.signatures.state.get(id))
            .map(|signature| signature.remote_images)
            .unwrap_or(0);
        let preserved = form
            .editor
            .read(cx)
            .document()
            .blocks
            .iter()
            .filter(|block| block.is_preserved())
            .count();
        let button = |id: &'static str, label: String| {
            Button::new(id)
                .small()
                .outline()
                .label(label)
                .disabled(form.running)
        };
        block = block
            .child(
                div()
                    .h(px(200.0))
                    .w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().input)
                    .bg(cx.theme().background)
                    .overflow_hidden()
                    .child(form.editor.clone()),
            )
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .when(stored, |bar| {
                        bar.child(
                            Button::new("signatur-speichern") // i18n: keep — element id
                                .small()
                                .primary()
                                .label(mail_texts::save_signature())
                                .disabled(form.running)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.signature_action(Action::Save, window, cx)
                                })),
                        )
                    })
                    .child(
                        button(
                            "signatur-einfuegen",
                            mail_texts::insert_html_ellipsis().into(),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            let form = &mut this.signature_form;
                            form.source_text_open = !form.source_text_open;
                            if form.source_text_open {
                                form.source_text
                                    .update(cx, |field, cx| field.focus(window, cx));
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        button("signatur-datei", mail_texts::load_from_file().into()).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.choose_signature_file(window, cx)
                            }),
                        ),
                    )
                    .when(foreign > 0, |bar| {
                        bar.child(
                            button(
                                "signatur-bilder-holen",
                                mail_texts::take_over_images(foreign as u64),
                            )
                            .disabled(!stored || form.running)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.signature_action(Action::LoadImages, window, cx)
                                },
                            )),
                        )
                    }),
            );
        if form.source_text_open {
            block = block
                .child(quiet(mail_texts::signature_html_source_hint(), cx))
                .child(Textarea::new(&form.source_text).h(px(120.0)))
                .child(
                    h_flex().gap_1().child(
                        button(
                            "signatur-quelltext-ok",
                            mail_texts::insert_into_editor().into(),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            let html = this.signature_form.source_text.read(cx).value().to_string();
                            this.signature_action(Action::Insert(html), window, cx)
                        })),
                    ),
                );
        }
        if preserved > 0 {
            block = block.child(quiet(
                mail_texts::signature_preserved_parts(preserved as u64),
                cx,
            ));
        }
        if foreign > 0 {
            block = block.child(quiet(mail_texts::signature_foreign_images(), cx));
        }
        for hint in &form.hints {
            block = block.child(quiet(hint.clone(), cx));
        }
        if let Some(id) = account_id
            && self
                .signatures
                .state
                .get(id)
                .is_some_and(|signature| signature.html.is_some())
        {
            block = block
                .child(quiet(mail_texts::signature_preview_heading(), cx))
                .child(self.signature_preview(id, px(PREVIEW_WIDTH + 24.0).into(), cx));
        }
        block.into_any_element()
    }

    /// Chooses an HTML file and pastes it.
    fn choose_signature_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(mail_texts::load_html().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = selection.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let seen = cx
                .background_spawn(async move {
                    match std::fs::metadata(&path) {
                        // The core rejects large signatures anyway.
                        Ok(data) if data.len() > 8 * 1024 * 1024 => {
                            Err(mail_texts::too_big_for_signature(&name))
                        }
                        _ => std::fs::read(&path)
                            .map(|content| String::from_utf8_lossy(&content).into_owned())
                            .map_err(|f| mail_texts::file_reason(&name, f)),
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| match seen {
                Err(reason) => {
                    this.signature_form.hints = vec![reason];
                    cx.notify();
                }
                Ok(html) => this.signature_action(Action::Insert(html), window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Saves, pastes HTML or fetches foreign images. Afterwards the editor
    /// holds what the core saved.
    ///
    /// An account not created yet: pasted HTML is only sanitized and put into
    /// the editor; it is saved together with the account.
    fn signature_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let account_id = self
            .settings
            .as_ref()
            .and_then(|settings| settings.account_id.clone());
        if self.signature_form.running {
            return;
        }
        self.signature_form.kind = SignatureKind::Html;
        let Some(account_id) = account_id else {
            if let Action::Insert(html) = action {
                let inserted = mail_core::compose_document::insert_from_html(&html);
                let form = &mut self.signature_form;
                form.hints = inserted.hints;
                form.source_text_open = false;
                form.editor.update(cx, |field, cx| {
                    field.load(inserted.document, Vec::new(), cx);
                    field.images_as_new(inserted.images);
                });
            }
            cx.notify();
            return;
        };
        self.signature_form.running = true;
        let (document, images) = self.signature_form.to_save(cx);
        let back = images.clone();
        let insert = matches!(action, Action::Insert(_));
        let id = account_id.clone();
        cx.notify();
        self.in_core(
            window,
            cx,
            async move {
                let result: mail_core::Result<Signature> = match action {
                    Action::Save => core.set_signature_document(id, document, images).await,
                    Action::Insert(html) => core.set_html_signature(id, html).await,
                    Action::LoadImages => {
                        async {
                            // Save the state in the editor first, otherwise it
                            // would fetch the images for an older one.
                            let saved = core
                                .set_signature_document(id.clone(), document, images)
                                .await?;
                            let mut fetched = core.adopt_signature_images(id).await?;
                            fetched.hints.splice(0..0, saved.hints);
                            Ok(fetched)
                        }
                        .await
                    }
                };
                result.map_err(|f| f.to_string())
            },
            move |this, result, window, cx| {
                this.signature_form.running = false;
                match result {
                    Ok(signature) => {
                        if insert {
                            this.signature_form.source_text_open = false;
                        }
                        this.signature_stands(account_id, signature, true, window, cx)
                    }
                    Err(reason) => {
                        this.signature_form
                            .editor
                            .update(cx, |field, _| field.return_images(&back));
                        this.signature_form.hints = vec![reason];
                    }
                }
            },
        );
    }

    /// The signature at the quote boundary of the compose form (#11800):
    /// where it goes out, between the own text and the quote, with the
    /// switch whether it goes along. On a white sheet even in the dark,
    /// because that is how it arrives. Only for an HTML signature — a plain
    /// text signature stands in the text.
    fn signature_in_form(&self, mailbox: &WeakEntity<Mailbox>, cx: &App) -> AnyElement {
        let Some(compose_form) = self
            .compose
            .as_ref()
            .filter(|compose_form| compose_form.html_signature)
        else {
            return div().into_any_element();
        };
        let on = compose_form.with_signature;
        let toggle = {
            let mailbox = mailbox.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                mailbox
                    .update(cx, |this, cx| {
                        if let Some(compose_form) = this.compose.as_mut() {
                            compose_form.with_signature = !compose_form.with_signature;
                        }
                        this.draft_changed(window, cx);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let header = h_flex()
            .gap_2()
            .items_center()
            .child(
                quiet(
                    if on {
                        mail_texts::signature()
                    } else {
                        mail_texts::without_signature()
                    },
                    cx,
                )
                .text_xs(),
            )
            .child(
                Button::new("signatur-mit") // i18n: keep — element id
                    .ghost()
                    .xsmall()
                    .label(if on {
                        mail_texts::leave_out()
                    } else {
                        mail_texts::insert_signature()
                    })
                    .tooltip(if on {
                        mail_texts::send_without_signature()
                    } else {
                        mail_texts::send_with_account_signature()
                    })
                    .on_click(toggle),
            );
        let mut block = v_flex()
            .w_full()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(header);
        if on {
            // As wide as the text above it (Bastian, 24.12.2026).
            block = block.child(self.signature_preview(
                &compose_form.account_id,
                relative(1.0).into(),
                cx,
            ));
        }
        block.into_any_element()
    }
}

/// The signature as the boundary slot of the compose form's editor. Its own
/// view, so a new preview or the switch redraws only this and not the text.
pub(crate) struct SignaturePlace {
    mailbox: WeakEntity<Mailbox>,
    _watcher: Subscription,
}

impl SignaturePlace {
    pub(crate) fn new(mailbox: Entity<Mailbox>, cx: &mut Context<Self>) -> Self {
        let watcher = cx.observe(&mailbox, |_, _, cx| cx.notify());
        Self {
            mailbox: mailbox.downgrade(),
            _watcher: watcher,
        }
    }
}

impl Render for SignaturePlace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.mailbox.upgrade() {
            Some(mailbox) => mailbox.read(cx).signature_in_form(&self.mailbox, cx),
            None => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mail_core::{Core, CoreConfig, DraftFile};

    use crate::{ChannelListener, SystemKeyring, data_dir};

    /// Gives every account in the REAL data directory an HTML signature with a
    /// logo — the way one would paste it in the settings. A tool for
    /// screenshots: the file chooser for "Bild einfügen" needs a portal that a
    /// session without a screen does not have.
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support \
    ///     -- --ignored demo_signature --nocapture
    /// ```
    #[test]
    #[ignore = "changes the real data directory — by hand only"]
    fn set_demo_signature() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("core");
        let logo = include_bytes!("../../../crates/mail-core/tests/data/signature-logo.png");
        runtime.block_on(async {
            for account in core.accounts().await.expect("read") {
                let html = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;border-collapse:collapse"><tr><td style="padding:0 12px 0 0;border-right:2px solid #2E9C7A"><b style="font-size:14px;color:#1F2937">Test Benutzer</b><br><span style="font-size:12px;color:#6B7280">Postfach · RustyMail-Probe</span><br><a href="https://beispiel.example" style="font-size:12px;color:#2E9C7A">beispiel.example</a></td><td style="padding:0 0 0 12px;font-size:12px;color:#6B7280">Tel. 0421 123 456<br>Am Wall 1 · 28195 Bremen</td></tr></table><script>alert(1)</script>"#;
                let signature = core
                    .set_html_signature(account.id.clone(), html.into())
                    .await
                    .expect("set");
                println!("{}: {:?}", account.address, signature.hints);
                core.insert_signature_image(
                    account.id.clone(),
                    DraftFile {
                        file_name: "logo.png".into(),
                        media_type: None,
                        content: logo.to_vec(),
                    },
                )
                .await
                .expect("image");
            }
        });
    }
}
