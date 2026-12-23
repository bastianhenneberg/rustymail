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

use super::{
    AlsTextEinfuegen, Ausschneiden, Einfuegen, Gruppe, Kopieren, Schreibereignis, Schreibfeld,
};

/// So lange darf `wl-paste` brauchen. Danach gilt, was GPUI als Text hat.
const ZEITGRENZE: Duration = Duration::from_millis(500);
/// Kennzeichen in den Metadaten: Das HTML stammt aus diesem Editor.
const EIGENES: &str = "rustymail-dokument:";

static FEHLT_GEMELDET: AtomicBool = AtomicBool::new(false);

impl Schreibfeld {
    pub(super) fn kopieren(&mut self, _: &Kopieren, _: &mut Window, cx: &mut Context<Self>) {
        self.in_ablage(cx);
    }

    pub(super) fn ausschneiden(
        &mut self,
        _: &Ausschneiden,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.hat_auswahl() {
            return;
        }
        self.in_ablage(cx);
        self.aendern(Gruppe::Sonst, cx, delete);
    }

    fn in_ablage(&mut self, cx: &mut Context<Self>) {
        if !self.hat_auswahl() {
            return;
        }
        let (von, bis) = self.geordnet();
        let teil = snippet(&self.dokument, von, bis);
        let text = teil.as_text();
        let html = sd::as_html_body(&teil);
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            text,
            format!("{EIGENES}{html}"),
        ));
    }

    pub(super) fn einfuegen(&mut self, _: &Einfuegen, window: &mut Window, cx: &mut Context<Self>) {
        self.aus_ablage(false, window, cx);
    }

    pub(super) fn als_text_einfuegen(
        &mut self,
        _: &AlsTextEinfuegen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.aus_ablage(true, window, cx);
    }

    fn aus_ablage(&mut self, nur_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(eintrag) = cx.read_from_clipboard() else {
            return;
        };
        // Aus diesem Editor: das Dokument aus den Metadaten.
        if !nur_text
            && !self.nur_text
            && let Some(html) = eintrag
                .metadata()
                .and_then(|daten| daten.strip_prefix(EIGENES))
        {
            // Seine Bilder kennt dieser Editor schon; ihre Bytes stehen nicht
            // in der Zwischenablage.
            self.dokument_einsetzen(sd::from_html(html), Vec::new(), cx);
            return;
        }
        let text = eintrag.text();
        let bild = eintrag.entries().iter().find_map(|eintrag| match eintrag {
            ClipboardEntry::Image(bild) => Some(bild.clone()),
            _ => None,
        });
        if nur_text || self.nur_text {
            if let Some(text) = text {
                self.dokument_einsetzen(ComposeDocument::from_plain_text(&text), Vec::new(), cx);
            }
            return;
        }
        // Von außen: HTML, wenn es das gibt — sonst Bild oder Text.
        let html = cx.background_spawn(async move { html_lesen() });
        cx.spawn_in(window, async move |feld, cx| {
            let html = html.await;
            feld.update(cx, |feld, cx| {
                if let Some(html) = html.filter(|html| !html.trim().is_empty()) {
                    let einfuegung = sd::insert_from_html(&html);
                    for hinweis in einfuegung.hints {
                        cx.emit(Schreibereignis::Hinweis(hinweis));
                    }
                    feld.dokument_einsetzen(einfuegung.document, einfuegung.images, cx);
                } else if let Some(bild) = bild {
                    feld.bild_aus_ablage(bild, cx);
                } else if let Some(text) = text {
                    feld.dokument_einsetzen(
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

    fn bild_aus_ablage(&mut self, bild: Image, cx: &mut Context<Self>) {
        let (endung, medientyp) = match bild.format() {
            ImageFormat::Png => ("png", "image/png"),
            ImageFormat::Jpeg => ("jpg", "image/jpeg"),
            ImageFormat::Gif => ("gif", "image/gif"),
            ImageFormat::Webp => ("webp", "image/webp"),
            ImageFormat::Bmp => ("bmp", "image/bmp"),
            _ => {
                cx.emit(Schreibereignis::Hinweis(
                    "Dieses Bildformat geht nicht in eine Mail.".into(),
                ));
                return;
            }
        };
        let datei = DraftFile {
            file_name: format!("Bild.{endung}"),
            media_type: Some(medientyp.into()),
            content: bild.bytes().to_vec(),
        };
        match sd::prepare_image(datei) {
            Ok(eingebettet) => self.bild_einsetzen(eingebettet, cx),
            Err(fehler) => cx.emit(Schreibereignis::Hinweis(fehler.to_string())),
        }
    }
}

/// Das HTML in der Zwischenablage, über `wl-paste`. `None`, wenn keins da
/// ist, das Programm fehlt oder es länger als `ZEITGRENZE` braucht.
fn html_lesen() -> Option<String> {
    std::env::var_os("WAYLAND_DISPLAY")?;
    let mut kind = match Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/html"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(kind) => kind,
        Err(fehler) => {
            if !FEHLT_GEMELDET.swap(true, Ordering::Relaxed) {
                tracing::info!(%fehler, "wl-paste fehlt — Einfügen nimmt nur Text und Bilder");
            }
            return None;
        }
    };
    let mut ausgabe = kind.stdout.take()?;
    let leser = std::thread::spawn(move || {
        let mut daten = Vec::new();
        ausgabe.read_to_end(&mut daten).ok().map(|_| daten)
    });
    let start = Instant::now();
    loop {
        match kind.try_wait() {
            Ok(Some(status)) => {
                let daten = leser.join().ok().flatten()?;
                return status
                    .success()
                    .then(|| String::from_utf8_lossy(&daten).into_owned());
            }
            Ok(None) if start.elapsed() < ZEITGRENZE => {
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
