//! Copy and paste.
//!
//! What the editor copies carries, besides the text, the document as HTML in
//! the clipboard metadata; within RustyMail it arrives again with its
//! formatting. From outside, GPUI under Wayland only reads `text/plain` —
//! HTML from the browser or another mail program is fetched by `wl-paste`,
//! with a time limit and off the UI thread. If it is missing, pasting quietly
//! stays with the text (noted once in the log).
//!
//! Linux has a second clipboard, the primary selection: whatever is selected
//! goes in by itself, the middle mouse button inserts it. It takes the same
//! ways here (`Source`).

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::*;
use mail_core::compose_document::{self as sd, delete, snippet};
use mail_core::{ComposeDocument, DraftFile};

use super::{ComposeEvent, ComposeField, Copy, Cut, Group, Paste, PasteAsText};

/// How long `wl-paste` may take. After that, what GPUI has as text applies.
const TIME_LIMIT: Duration = Duration::from_millis(500);
/// Marker in the metadata: the HTML comes from this editor, or from a copy
/// in the reading view (`formatted_copy`).
pub(crate) const OWN_TEXT: &str = "rustymail-dokument:";

/// Which of the two clipboards.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Ctrl+C and Ctrl+V.
    Clipboard,
    /// Selecting and the middle mouse button.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    Primary,
}

impl Source {
    fn read(self, cx: &App) -> Option<ClipboardItem> {
        match self {
            Self::Clipboard => cx.read_from_clipboard(),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            Self::Primary => cx.read_from_primary(),
        }
    }
}

static MISSING_REPORTED: AtomicBool = AtomicBool::new(false);

impl ComposeField {
    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_to_clipboard(cx);
    }

    pub(super) fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.has_selection() {
            return;
        }
        self.copy_to_clipboard(cx);
        self.change(Group::Other, cx, delete);
    }

    fn copy_to_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.selection_as_entry() {
            cx.write_to_clipboard(entry);
        }
    }

    /// The selection as text, with the document in the metadata.
    fn selection_as_entry(&self) -> Option<ClipboardItem> {
        if !self.has_selection() {
            return None;
        }
        let (from, until) = self.ordered();
        let part = snippet(&self.document, from, until);
        let html = sd::as_html_body(&part);
        Some(ClipboardItem::new_string_with_metadata(
            part.as_text(),
            format!("{OWN_TEXT}{html}"),
        ))
    }

    /// Puts what was just selected into the primary selection (Linux). Only
    /// once the selection stands: after a drag, not during it.
    pub(super) fn offer_selection(&self, cx: &mut Context<Self>) {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(entry) = self.selection_as_entry() {
            cx.write_to_primary(entry);
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let _ = cx;
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    pub(super) fn paste_primary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_from(Source::Primary, false, window, cx);
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_from(Source::Clipboard, false, window, cx);
    }

    pub(super) fn paste_as_text(
        &mut self,
        _: &PasteAsText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_from(Source::Clipboard, true, window, cx);
    }

    fn paste_from(
        &mut self,
        source: Source,
        plain_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // `None` does not mean empty: GPUI only knows text and images, and
        // some programs offer nothing but HTML. That is fetched below.
        let entry = source.read(cx);
        // From this editor: the document from the metadata.
        if !plain_text
            && !self.plain_text
            && let Some(html) = entry
                .as_ref()
                .and_then(ClipboardItem::metadata)
                .and_then(|data| data.strip_prefix(OWN_TEXT))
        {
            // This editor already knows its images; their bytes are not in
            // the clipboard.
            self.insert_document(sd::from_html(html), Vec::new(), cx);
            return;
        }
        // A copy from the reading view that this app offers itself: GPUI reads
        // only its text.
        if !plain_text
            && !self.plain_text
            && source == Source::Clipboard
            && let Some(html) = crate::formatted_copy::own_body()
        {
            self.insert_document(sd::from_html(&html), Vec::new(), cx);
            return;
        }
        let text = entry.as_ref().and_then(ClipboardItem::text);
        let image = entry
            .iter()
            .flat_map(ClipboardItem::entries)
            .find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image.clone()),
                _ => None,
            });
        if plain_text || self.plain_text {
            if let Some(text) = text {
                self.insert_document(ComposeDocument::from_plain_text(&text), Vec::new(), cx);
            }
            return;
        }
        // From outside: HTML if there is any, otherwise an image or text.
        let html = cx.background_spawn(async move { read_html(source) });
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
                    mail_texts::image_format_not_for_mail().into(),
                ));
                return;
            }
        };
        let file = DraftFile {
            file_name: mail_texts::pasted_image_name(extension),
            media_type: Some(media_type.into()),
            content: image.bytes().to_vec(),
        };
        match sd::prepare_image(file) {
            Ok(embedded) => self.insert_image(embedded, cx),
            Err(error) => cx.emit(ComposeEvent::Hint(error.to_string())),
        }
    }
}

/// The HTML in one of the clipboards, via `wl-paste`. `None` if there is none, the
/// program is missing or it takes longer than `TIME_LIMIT`.
fn read_html(source: Source) -> Option<String> {
    std::env::var_os("WAYLAND_DISPLAY")?;
    let mut kind = match Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/html"])
        .args((source != Source::Clipboard).then_some("--primary"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(kind) => kind,
        Err(error) => {
            if !MISSING_REPORTED.swap(true, Ordering::Relaxed) {
                tracing::info!(%error, "wl-paste missing, pasting takes only text and images");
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
                tracing::debug!("wl-paste took too long, pasting the text");
                return None;
            }
        }
    }
}
