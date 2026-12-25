//! Copying from the reading view with its formatting (#11971).
//!
//! Whoever copies from a mail and pastes into a word processor, another mail
//! program or the own editor expects bold, italic, links, lists and
//! paragraphs to come along; a terminal or a text editor takes the plain
//! text. A clipboard does that by offering one entry in several MIME types,
//! and every program picks what it understands.
//!
//! GPUI (gpui-pre 0.3.16) offers only text under Wayland and X11. So under
//! Wayland this module offers the entry itself, over the data-control
//! protocol (`zwlr_data_control_manager_v1`, the way `wl-copy` does it):
//! one source with `text/html` and the text types, served from a thread of
//! its own until another program takes the clipboard over. Without the
//! protocol (GNOME's Mutter has none) or under X11, GPUI writes the text as
//! before, with the HTML in its metadata: pasted into the own editor, the
//! formatting still arrives.
//!
//! The HTML goes through the core first (`insert_from_html`: the sanitizer
//! of pasted HTML, then the editor's own plain form). What it lets through
//! has no script, no styles, no images and no link target that runs
//! something. The primary selection (middle click) stays plain text.

use gpui_kit::{App, ClipboardItem};
use mail_core::compose_document as sd;

use crate::editor::OWN_TEXT;

/// The MIME types of the text, the way GPUI offers them.
const TEXT_TYPES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// What a copy puts into the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Copied {
    /// The plain text, paragraphs on lines of their own.
    pub text: String,
    /// The sanitized formatting: only the content of `<body>`.
    pub body: String,
}

impl Copied {
    /// From what the original view has selected.
    pub(crate) fn from_selection(selected: mail_html::Selected) -> Self {
        let mut document = sd::insert_from_html(&selected.html).document;
        // An image of the mail (`cid:`) points nowhere in another program,
        // and the original view hands over no image anyway.
        for block in &mut document.blocks {
            block.runs.retain(|run| run.image.is_none());
        }
        document.normalize();
        let body = if document.as_text().trim().is_empty() {
            String::new()
        } else {
            sd::as_html_body(&document)
        };
        Copied {
            text: selected.text,
            body,
        }
    }

    /// The whole HTML document for other programs. With the character set:
    /// LibreOffice reads a fragment without it as Latin-1.
    pub(crate) fn html(&self) -> String {
        format!(
            "<html><head><meta charset=\"utf-8\"></head><body>{}</body></html>",
            self.body
        )
    }

    /// Every MIME type offered, with its bytes. Without formatting, only
    /// the text.
    pub(crate) fn offers(&self) -> Vec<(&'static str, Vec<u8>)> {
        let mut offers = Vec::new();
        if !self.body.is_empty() {
            offers.push(("text/html", self.html().into_bytes()));
        }
        for mime_type in TEXT_TYPES {
            offers.push((mime_type, self.text.clone().into_bytes()));
        }
        offers
    }

    /// The entry for GPUI's clipboard: the text, and for the own editor the
    /// formatting in the metadata.
    pub(crate) fn clipboard_item(&self) -> ClipboardItem {
        if self.body.is_empty() {
            return ClipboardItem::new_string(self.text.clone());
        }
        ClipboardItem::new_string_with_metadata(
            self.text.clone(),
            format!("{OWN_TEXT}{}", self.body),
        )
    }
}

/// Into the clipboard (Ctrl+C), with formatting where the system allows it.
pub(crate) fn write(copied: Copied, cx: &mut App) {
    #[cfg(target_os = "linux")]
    if !copied.body.is_empty() && wayland::offer(&copied) {
        return;
    }
    cx.write_to_clipboard(copied.clipboard_item());
}

#[cfg(target_os = "linux")]
mod wayland {
    //! One clipboard entry in several MIME types, over the data-control
    //! protocol. A connection and a thread of its own per copy: GPUI's
    //! connection belongs to GPUI, and the entry lives exactly as long as
    //! nobody else has copied anything (then the compositor cancels the
    //! source, and the thread ends).

    use std::io::Write as _;
    use std::sync::{Arc, OnceLock, mpsc};
    use std::time::Duration;

    use wayland_client::protocol::{wl_registry, wl_seat};
    use wayland_client::{
        Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child,
    };
    use wayland_protocols_wlr::data_control::v1::client::{
        zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
        zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
        zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
        zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
    };

    use super::Copied;

    /// How long the UI waits for the compositor to take the entry. A
    /// roundtrip on the own machine takes a millisecond or two.
    const TIME_LIMIT: Duration = Duration::from_millis(300);

    /// Whether the compositor has data-control at all: asked once, and
    /// without it no thread is started again.
    static AVAILABLE: OnceLock<bool> = OnceLock::new();

    /// Offers the entry. `false` if that is not possible here — then GPUI
    /// writes the text.
    pub(super) fn offer(copied: &Copied) -> bool {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() || AVAILABLE.get() == Some(&false) {
            return false;
        }
        let offers = Arc::new(copied.offers());
        let (ready, taken) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || serve(offers, ready));
        if started.is_err() {
            return false;
        }
        let ok = taken.recv_timeout(TIME_LIMIT).unwrap_or(false);
        let _ = AVAILABLE.set(ok);
        if !ok {
            tracing::info!("no data-control in the compositor, copying only the text");
        }
        ok
    }

    #[derive(Default)]
    struct State {
        manager: Option<ZwlrDataControlManagerV1>,
        seat: Option<wl_seat::WlSeat>,
        offers: Arc<Vec<(&'static str, Vec<u8>)>>,
        cancelled: bool,
    }

    fn serve(offers: Arc<Vec<(&'static str, Vec<u8>)>>, ready: mpsc::Sender<bool>) {
        let Some((mut queue, mut state)) = set_selection(offers) else {
            let _ = ready.send(false);
            return;
        };
        let _ = ready.send(true);
        while !state.cancelled {
            if let Err(error) = queue.blocking_dispatch(&mut state) {
                tracing::debug!(%error, "clipboard connection ended");
                return;
            }
        }
    }

    /// Connects, finds the protocol and the seat, and makes the source the
    /// clipboard's content.
    fn set_selection(
        offers: Arc<Vec<(&'static str, Vec<u8>)>>,
    ) -> Option<(EventQueue<State>, State)> {
        let connection = Connection::connect_to_env().ok()?;
        let mut queue = connection.new_event_queue();
        let handle = queue.handle();
        connection.display().get_registry(&handle, ());
        let mut state = State {
            offers,
            ..State::default()
        };
        queue.roundtrip(&mut state).ok()?;
        let manager = state.manager.clone()?;
        let seat = state.seat.clone()?;
        let source = manager.create_data_source(&handle, ());
        for (mime_type, _) in state.offers.iter() {
            source.offer((*mime_type).to_owned());
        }
        let device = manager.get_data_device(&seat, &handle, ());
        device.set_selection(Some(&source));
        queue.roundtrip(&mut state).ok()?;
        (!state.cancelled).then_some((queue, state))
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for State {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            handle: &QueueHandle<Self>,
        ) {
            let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = event
            else {
                return;
            };
            if interface == ZwlrDataControlManagerV1::interface().name && state.manager.is_none() {
                state.manager = Some(registry.bind(name, version.min(2), handle, ()));
            } else if interface == wl_seat::WlSeat::interface().name && state.seat.is_none() {
                state.seat = Some(registry.bind(name, version.min(1), handle, ()));
            }
        }
    }

    impl Dispatch<ZwlrDataControlSourceV1, ()> for State {
        fn event(
            state: &mut Self,
            source: &ZwlrDataControlSourceV1,
            event: zwlr_data_control_source_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                    let Some((_, bytes)) = state.offers.iter().find(|(own, _)| *own == mime_type)
                    else {
                        return;
                    };
                    let bytes = bytes.clone();
                    // A slow reader must not hold up the next request.
                    std::thread::spawn(move || {
                        let mut file = std::fs::File::from(fd);
                        let _ = file.write_all(&bytes);
                    });
                }
                zwlr_data_control_source_v1::Event::Cancelled => {
                    source.destroy();
                    state.cancelled = true;
                }
                _ => {}
            }
        }
    }

    impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
        fn event(
            state: &mut Self,
            device: &ZwlrDataControlDeviceV1,
            event: zwlr_data_control_device_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                // What others offer is of no interest here; dropped at once.
                zwlr_data_control_device_v1::Event::Selection { id: Some(offer) }
                | zwlr_data_control_device_v1::Event::PrimarySelection { id: Some(offer) } => {
                    offer.destroy();
                }
                zwlr_data_control_device_v1::Event::Finished => {
                    device.destroy();
                    state.cancelled = true;
                }
                _ => {}
            }
        }

        event_created_child!(State, ZwlrDataControlDeviceV1, [
            zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
        ]);
    }

    impl Dispatch<ZwlrDataControlOfferV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ZwlrDataControlOfferV1,
            _: <ZwlrDataControlOfferV1 as Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ZwlrDataControlManagerV1, ()> for State {
        fn event(
            _: &mut Self,
            _: &ZwlrDataControlManagerV1,
            _: <ZwlrDataControlManagerV1 as Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for State {
        fn event(
            _: &mut Self,
            _: &wl_seat::WlSeat,
            _: wl_seat::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A selection over bold, a link and a list, the way the original view
    /// hands it over (`mail_html::Selected`).
    fn selected() -> mail_html::Selected {
        mail_html::Selected {
            text: "Ein fetter Satz mit Verweis.\nErster Punkt\nZweiter Punkt".into(),
            html: "<p>Ein <b>fetter</b> Satz mit <a href=\"https://example.org/x?a=1&amp;b=2\">\
                   Verweis</a>.</p><ul><li>Erster Punkt</li><li>Zweiter Punkt</li></ul>"
                .into(),
        }
    }

    /// #11971: both MIME types, each with what belongs in it.
    #[test]
    fn clipboard_offers_html_and_plain_text() {
        let copied = Copied::from_selection(selected());
        let offers = copied.offers();
        let types: Vec<_> = offers.iter().map(|(mime_type, _)| *mime_type).collect();
        assert_eq!(
            types,
            [
                "text/html",
                "text/plain;charset=utf-8",
                "UTF8_STRING",
                "text/plain"
            ]
        );
        let html = String::from_utf8(offers[0].1.clone()).unwrap();
        assert!(html.starts_with("<html><head><meta charset=\"utf-8\"></head><body>"));
        assert!(html.contains("<b>fetter</b>"), "{html}");
        assert!(
            html.contains("<a href=\"https://example.org/x?a=1&amp;b=2\">Verweis</a>"),
            "{html}"
        );
        // The list in the editor's plain form (`as_html_body`).
        let list = html.find("<ul").expect("list");
        assert!(
            html[list..].contains("<li>Erster Punkt</li>\n<li>Zweiter Punkt</li></ul>"),
            "{html}"
        );
        for (_, bytes) in &offers[1..] {
            assert_eq!(
                String::from_utf8(bytes.clone()).unwrap(),
                "Ein fetter Satz mit Verweis.\nErster Punkt\nZweiter Punkt"
            );
        }
        // For the own editor, without data-control: the same formatting.
        let item = copied.clipboard_item();
        assert_eq!(
            item.metadata().map(String::as_str),
            Some(format!("{OWN_TEXT}{}", copied.body).as_str())
        );
        assert_eq!(item.text().as_deref(), Some(copied.text.as_str()));
    }

    /// What does not belong in another program does not get there: no script,
    /// no images (neither remote nor `cid:`), no link target that runs code.
    #[test]
    fn copied_html_is_sanitized() {
        let copied = Copied::from_selection(mail_html::Selected {
            text: "Hallo Welt".into(),
            html: "<p>Hallo <script>alert(1)</script><img src=\"https://tracker.example/p.gif\">\
                   <img src=\"cid:bild1\"><a href=\"javascript:alert(2)\">Welt</a></p>"
                .into(),
        });
        let html = copied.html();
        for bad in ["script", "alert", "<img", "tracker", "cid:", "javascript"] {
            assert!(!html.contains(bad), "{bad} in {html}");
        }
        assert!(html.contains("Hallo"), "{html}");
        assert!(html.contains("Welt"), "{html}");
    }

    /// Nothing formatted left after sanitizing: only the text is offered.
    #[test]
    fn without_formatting_only_text() {
        let copied = Copied::from_selection(mail_html::Selected {
            text: "x".into(),
            html: "<script>x</script>".into(),
        });
        let types: Vec<_> = copied.offers().iter().map(|(t, _)| *t).collect();
        assert!(!types.contains(&"text/html"));
        assert_eq!(copied.clipboard_item().metadata(), None);
    }
}
