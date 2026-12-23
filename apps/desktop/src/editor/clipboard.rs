//! Kopieren und Einfügen.
//!
//! Was der Editor kopiert, trägt neben dem Text das Dokument als HTML in den
//! Metadaten der Zwischenablage; innerhalb von RustyMail kommt es so mit
//! Formatierung wieder an. Von außen liest GPUI unter Wayland nur
//! `text/plain` — HTML aus dem Browser oder einem anderen Mailprogramm holt
//! `wl-paste`, mit Zeitgrenze und außerhalb des UI-Fadens. Fehlt es, bleibt
//! es still beim Text (einmal im Protokoll vermerkt).

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::*;
use mail_core::compose_document::{self as sd, delete, snippet};
use mail_core::{ComposeDocument, DraftFile};

use super::{ComposeEvent, ComposeField, Copy, Cut, Group, Paste, PasteAsText};

/// So lange darf `wl-paste` brauchen. Danach gilt, was GPUI als Text hat.
const TIME_LIMIT: Duration = Duration::from_millis(500);
/// Kennzeichen in den Metadaten: Das HTML stammt aus diesem Editor.
const OWN_TEXT: &str = "rustymail-dokument:";

static MISSING_REPORTED: AtomicBool = AtomicBool::new(false);

impl ComposeField {
    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.to_clipboard(cx);
    }

    pub(super) fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_selection() {
            return;
        }
        self.to_clipboard(cx);
        self.change(Group::Other, cx, delete);
    }

    fn to_clipboard(&mut self, cx: &mut Context<Self>) {
        if !self.has_selection() {
            return;
        }
        let (from, until) = self.ordered();
        let part = snippet(&self.document, from, until);
        let text = part.as_text();
        let html = sd::as_html_body(&part);
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            text,
            format!("{OWN_TEXT}{html}"),
        ));
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.from_clipboard(false, window, cx);
    }

    pub(super) fn paste_as_text(
        &mut self,
        _: &PasteAsText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.from_clipboard(true, window, cx);
    }

    fn from_clipboard(&mut self, plain_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = cx.read_from_clipboard() else {
            return;
        };
        // Aus diesem Editor: das Dokument aus den Metadaten.
        if !plain_text
            && !self.plain_text
            && let Some(html) = entry
                .metadata()
                .and_then(|data| data.strip_prefix(OWN_TEXT))
        {
            // Seine Bilder kennt dieser Editor schon; ihre Bytes stehen nicht
            // in der Zwischenablage.
            self.insert_document(sd::from_html(html), Vec::new(), cx);
            return;
        }
        let text = entry.text();
        let image = entry.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image.clone()),
            _ => None,
        });
        if plain_text || self.plain_text {
            if let Some(text) = text {
                self.insert_document(ComposeDocument::from_plain_text(&text), Vec::new(), cx);
            }
            return;
        }
        // Von außen: HTML, wenn es das gibt — sonst Bild oder Text.
        let html = cx.background_spawn(async move { read_html() });
        cx.spawn_in(window, async move |field, cx| {
            let html = html.await;
            field
                .update(cx, |field, cx| {
                    if let Some(html) = html.filter(|html| !html.trim().is_empty()) {
                        let insertion = sd::insert_from_html(&html);
                        for hint in insertion.hints {
                            cx.emit(ComposeEvent::Hint(hint));
                        }
                        field.insert_document(insertion.document, insertion.images, cx);
                    } else if let Some(image) = image {
                        field.image_from_clipboard(image, cx);
                    } else if let Some(text) = text {
                        field.insert_document(
                            ComposeDocument::from_plain_text(&text),
                            Vec::new(),
                            cx,
                        );
                    }
                })
                .ok();
        })
        .detach();
    }

    fn image_from_clipboard(&mut self, image: Image, cx: &mut Context<Self>) {
        let (extension, media_type) = match image.format() {
            ImageFormat::Png => ("png", "image/png"),
            ImageFormat::Jpeg => ("jpg", "image/jpeg"),
            ImageFormat::Gif => ("gif", "image/gif"),
            ImageFormat::Webp => ("webp", "image/webp"),
            ImageFormat::Bmp => ("bmp", "image/bmp"),
            _ => {
                cx.emit(ComposeEvent::Hint(
                    "Dieses Bildformat geht nicht in eine Mail.".into(),
                ));
                return;
            }
        };
        let file = DraftFile {
            file_name: format!("Bild.{extension}"),
            media_type: Some(media_type.into()),
            content: image.bytes().to_vec(),
        };
        match sd::prepare_image(file) {
            Ok(embedded) => self.insert_image(embedded, cx),
            Err(error) => cx.emit(ComposeEvent::Hint(error.to_string())),
        }
    }
}

/// Das HTML in der Zwischenablage, über `wl-paste`. `None`, wenn keins da
/// ist, das Programm fehlt oder es länger als `TIME_LIMIT` braucht.
fn read_html() -> Option<String> {
    std::env::var_os("WAYLAND_DISPLAY")?;
    let mut kind = match Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/html"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(kind) => kind,
        Err(error) => {
            if !MISSING_REPORTED.swap(true, Ordering::Relaxed) {
                tracing::info!(%error, "wl-paste fehlt — Einfügen nimmt nur Text und Bilder");
            }
            return None;
        }
    };
    let mut output = kind.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        output.read_to_end(&mut data).ok().map(|_| data)
    });
    let start = Instant::now();
    loop {
        match kind.try_wait() {
            Ok(Some(status)) => {
                let data = reader.join().ok().flatten()?;
                return status
                    .success()
                    .then(|| String::from_utf8_lossy(&data).into_owned());
            }
            Ok(None) if start.elapsed() < TIME_LIMIT => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = kind.kill();
                let _ = kind.wait();
                tracing::debug!("wl-paste brauchte zu lange — eingefügt wird der Text");
                return None;
            }
        }
    }
}
