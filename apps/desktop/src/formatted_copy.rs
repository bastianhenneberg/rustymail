//! Copying from the reading view with its formatting (#11971).
//!
//! Whoever copies from a mail and pastes into a word processor, another mail
//! program or the own editor expects bold, italic, links, lists and
//! paragraphs to come along; a terminal or a text editor takes the plain
//! text. A clipboard does that by offering one entry in several MIME types,
//! and every program picks what it understands.
//!
//! GPUI (gpui-pre 0.3.16) offers only text under Wayland and X11. So under
//! Linux this module offers the entry itself, in whichever way the desktop
//! has (`offering`): over Wayland's data-control protocol, or as the owner
//! of the X11 selection. Where neither works, GPUI writes the text as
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
    if !copied.body.is_empty() && offering::offer(&copied).is_some() {
        return;
    }
    cx.write_to_clipboard(copied.clipboard_item());
}

/// The formatting of the own copy, as long as it is what the clipboard holds.
/// The own editor takes it from here: GPUI reads only the text of an entry
/// it did not write itself.
pub(crate) fn own_body() -> Option<String> {
    #[cfg(target_os = "linux")]
    return offering::own_body();
    #[cfg(not(target_os = "linux"))]
    None
}

#[cfg(target_os = "linux")]
mod offering;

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
