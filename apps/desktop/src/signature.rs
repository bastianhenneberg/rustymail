//! Die HTML-Signatur am Desktop (#11448): Einstellungen je Konto und die
//! Vorschau in der Schreibmaske.
//!
//! Geschrieben wird sie im selben Editor wie Mails (#11452). HTML, wie es
//! aus Outlook, einem Generator oder vom Webdesigner kommt, lässt sich
//! weiter einsetzen oder aus einer Datei laden; der Kern bereinigt es, und
//! danach steht es im Editor. Was der Editor nicht darstellen kann (Tabellen,
//! Layout), bleibt unverändert als Block erhalten — sichtbar umrandet, als
//! Ganzes löschbar, nie still zerlegt. Was ankommt, zeigt die Vorschau,
//! gezeichnet mit derselben Originalansicht wie gelesene Mails (`mail_html`)
//! und immer hell: So sieht sie bei den allermeisten Empfängern aus.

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

/// So breit wird die Vorschau gezeichnet — etwa die Spalte eines
/// Mailprogramms.
const PREVIEW_WIDTH: f32 = 560.0;

/// Was der Desktop von den Signaturen weiss.
#[derive(Default)]
pub(crate) struct Signatures {
    /// Der letzte Stand aus dem Kern, je Konto.
    state: HashMap<String, Signature>,
    /// Die gezeichnete Vorschau, je Konto.
    preview: HashMap<String, Preview>,
}

struct Preview {
    /// Für welches HTML und welche Skala gezeichnet.
    for_: (String, u32),
    drawn: Option<Drawn>,
}

/// Was in den Einstellungen zur Signatur gehört und nicht im Formular steht.
pub(crate) struct SignatureForm {
    pub kind: SignatureKind,
    /// Die HTML-Signatur im Editor (#11452).
    pub editor: Entity<ComposeField>,
    /// HTML-Quelltext zum Einsetzen; offen nach „HTML einfügen …“.
    pub source_text: Entity<TextareaState>,
    pub source_text_open: bool,
    /// Neue Mails dieses Kontos beginnen formatiert (sonst „Nur Text“).
    pub formatted: bool,
    pub running: bool,
    pub hints: Vec<String>,
}

impl SignatureForm {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Mailbox>) -> Self {
        let editor = cx.new(|cx| {
            ComposeField::new(ComposeDocument::default(), Vec::new(), false, window, cx)
                .placeholder("Viele Grüße …")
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
                TextareaState::new(window, cx)
                    .placeholder("<table>…</table> — HTML der Signatur hier einfügen")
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

    /// Was beim Speichern in den Kern geht: das Dokument und die Bilder, die
    /// seit dem letzten Laden dazukamen.
    pub(crate) fn to_save(&self, cx: &mut App) -> (ComposeDocument, Vec<ComposeImage>) {
        self.editor.update(cx, |field, _| {
            (field.document().clone(), field.take_new_images())
        })
    }
}

/// Was eine Aktion in den Einstellungen mit dem Kern tut.
enum Action {
    /// Das Dokument aus dem Editor speichern.
    Save,
    /// HTML (eingesetzt oder aus einer Datei) bereinigen lassen und danach
    /// im Editor zeigen.
    Insert(String),
    /// Fremde Bilder holen und einbetten.
    LoadImages,
}

impl Mailbox {
    /// Holt die Signatur eines Kontos aus dem Kern. Danach stehen Formular,
    /// Vorschau und eine offene Schreibmaske auf dem neuen Stand.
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
                Err(error) => tracing::warn!(%error, "Signatur nicht gelesen"),
            },
        );
    }

    /// Ein neuer Stand aus dem Kern. `form`: auch das HTML-Feld der
    /// Einstellungen setzen (nach dem Laden und nach dem Übernehmen — dann
    /// steht dort die bereinigte Fassung).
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

    /// Zeichnet die Vorschau, wenn sich HTML oder Skala geändert haben.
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
                // Wie beim Empfänger: fast überall hell.
                dark: false,
                // Die Vorschau hat ihren eigenen Rahmen.
                margin: 0.0,
                // Die Vorschau nennt ihre Schrift selbst.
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
                    // Überholt: inzwischen ein anderes HTML.
                    _ => allow_images(Some(drawn), window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Die gezeichnete Vorschau auf einem weissen Blatt.
    fn signature_preview(&self, account_id: &str, cx: &App) -> AnyElement {
        let sheet = div()
            .w(px(PREVIEW_WIDTH + 24.0))
            .max_w_full()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(gpui_kit::rgb(0xffffff))
            // Schmaler als die Signatur (die Einstellungen sind es): seitlich
            // schieben statt abschneiden — sichtbar soll sein, was ankommt.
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
                        .child("Wird gezeichnet …"),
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

    /// Der Signaturteil der Einstellungen: wie neue Mails beginnen, dann die
    /// Signatur — Text oder formatiert, formatiert im Editor mit Import und
    /// Vorschau.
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
            .child(quiet("Neue Mails schreiben", cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(compose_format(
                        "schreibweise-formatiert",
                        "Formatiert",
                        true,
                    ))
                    .child(compose_format("schreibweise-text", "Nur Text", false)),
            )
            .child(div().h(px(6.0)))
            .child(quiet("Signatur (steht unter jeder neuen Mail)", cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(kind_button("signatur-text", "Text", SignatureKind::Text))
                    .child(kind_button(
                        "signatur-html",
                        "Formatiert",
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
                            Button::new("signatur-speichern")
                                .small()
                                .primary()
                                .label("Signatur speichern")
                                .disabled(form.running)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.signature_action(Action::Save, window, cx)
                                })),
                        )
                    })
                    .child(
                        button("signatur-einfuegen", "HTML einfügen …".into()).on_click(
                            cx.listener(|this, _, window, cx| {
                                let form = &mut this.signature_form;
                                form.source_text_open = !form.source_text_open;
                                if form.source_text_open {
                                    form.source_text
                                        .update(cx, |field, cx| field.focus(window, cx));
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        button("signatur-datei", "Aus Datei laden …".into()).on_click(cx.listener(
                            |this, _, window, cx| this.choose_signature_file(window, cx),
                        )),
                    )
                    .when(foreign > 0, |bar| {
                        bar.child(
                            button(
                                "signatur-bilder-holen",
                                format!("Bilder übernehmen ({foreign})"),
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
                .child(quiet(
                    "HTML aus Outlook, einem Generator oder vom Webdesigner. Skripte, \
                     Formulare und fremdes CSS entfernt RustyMail; danach steht es oben \
                     im Editor und lässt sich weiter bearbeiten.",
                    cx,
                ))
                .child(Textarea::new(&form.source_text).h(px(120.0)))
                .child(h_flex().gap_1().child(
                    button("signatur-quelltext-ok", "Einsetzen".into()).on_click(cx.listener(
                        |this, _, window, cx| {
                            let html = this.signature_form.source_text.read(cx).value().to_string();
                            this.signature_action(Action::Insert(html), window, cx)
                        },
                    )),
                ));
        }
        if preserved > 0 {
            block = block.child(quiet(
                format!(
                    "{preserved} Teil(e) mit Tabellen oder Layout bleiben genau so erhalten, \
                     wie sie eingesetzt wurden (gestrichelt umrandet). Der Editor ändert \
                     sie nicht; markieren und löschen entfernt sie als Ganzes."
                ),
                cx,
            ));
        }
        if foreign > 0 {
            block = block.child(quiet(
                "Diese Signatur lädt Bilder von einem fremden Server. Viele Empfänger \
                 blockieren das — „Bilder übernehmen“ holt sie einmal und bettet sie ein.",
                cx,
            ));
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
                .child(quiet(
                    "So sieht sie beim Empfänger aus (gespeicherter Stand):",
                    cx,
                ))
                .child(self.signature_preview(id, cx));
        }
        block.into_any_element()
    }

    /// Wählt eine HTML-Datei und setzt sie ein.
    fn choose_signature_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("HTML laden".into()),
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
                        // Der Kern lehnt grosse Signaturen ohnehin ab.
                        Ok(data) if data.len() > 8 * 1024 * 1024 => {
                            Err(format!("„{name}“ ist zu groß für eine Signatur."))
                        }
                        _ => std::fs::read(&path)
                            .map(|content| String::from_utf8_lossy(&content).into_owned())
                            .map_err(|f| format!("„{name}“: {f}")),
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

    /// Speichert, setzt HTML ein oder holt fremde Bilder. Danach steht im
    /// Editor, was der Kern gespeichert hat.
    ///
    /// Ein noch nicht angelegtes Konto: Eingesetztes HTML wird nur bereinigt
    /// und in den Editor gestellt; gespeichert wird mit dem Konto.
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
                            // Erst den Stand im Editor sichern, sonst holte es die
                            // Bilder zu einem älteren.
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
            .child(quiet(if on { "Signatur" } else { "Ohne Signatur" }, cx).text_xs())
            .child(
                Button::new("signatur-mit")
                    .ghost()
                    .xsmall()
                    .label(if on {
                        "Weglassen"
                    } else {
                        "Signatur einfügen"
                    })
                    .tooltip(if on {
                        "Diese Mail ohne Signatur senden"
                    } else {
                        "Die Signatur des Kontos mitsenden"
                    })
                    .on_click(toggle),
            );
        let mut block = v_flex()
            .gap_1()
            .pt_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(header);
        if on {
            block = block.child(self.signature_preview(&compose_form.account_id, cx));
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

    /// Gibt jedem Konto im ECHTEN Datenverzeichnis eine HTML-Signatur mit
    /// Logo — so, wie man sie in den Einstellungen einsetzen würde. Ein
    /// Werkzeug für Bildschirmfotos: Die Dateiauswahl für „Bild einfügen“
    /// braucht ein Portal, das eine Sitzung ohne Bildschirm nicht hat.
    ///
    /// ```sh
    /// cargo test -p rustymail-desktop --features test-support \
    ///     -- --ignored demo_signatur --nocapture
    /// ```
    #[test]
    #[ignore = "ändert das echte Datenverzeichnis — nur von Hand"]
    fn set_demo_signature() {
        let runtime = tokio::runtime::Runtime::new().expect("Laufzeit");
        let core = Core::new(
            CoreConfig {
                data_dir: data_dir(),
            },
            Arc::new(SystemKeyring),
            Arc::new(ChannelListener(tokio::sync::mpsc::unbounded_channel().0)),
        )
        .expect("Kern");
        let logo = include_bytes!("../../../crates/mail-core/tests/data/signature-logo.png");
        runtime.block_on(async {
            for account in core.accounts().await.expect("lesen") {
                let html = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;border-collapse:collapse"><tr><td style="padding:0 12px 0 0;border-right:2px solid #2E9C7A"><b style="font-size:14px;color:#1F2937">Test Benutzer</b><br><span style="font-size:12px;color:#6B7280">Postfach · RustyMail-Probe</span><br><a href="https://beispiel.de" style="font-size:12px;color:#2E9C7A">beispiel.de</a></td><td style="padding:0 0 0 12px;font-size:12px;color:#6B7280">Tel. 0421 123 456<br>Am Wall 1 · 28195 Bremen</td></tr></table><script>alert(1)</script>"#;
                let signature = core
                    .set_html_signature(account.id.clone(), html.into())
                    .await
                    .expect("setzen");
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
                .expect("Bild");
            }
        });
    }
}
