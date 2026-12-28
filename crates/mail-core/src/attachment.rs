//! Fetching attachments and images from the stored raw message.
//!
//! The database knows only the name, type and size of an attachment. The
//! content sits in the raw message, and there it stays: a second copy of every
//! attachment in a table of its own doubles the storage without being able to
//! do anything the raw message cannot.

use mail_parser::{MessageParser, MessagePart};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AttachmentContent {
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// The id of an attachment is `{message}/anhang/{position}` — that is how
/// `body::parse` assigns it. Here it is split again.
pub(crate) fn split_id(attachment_id: &str) -> Option<(&str, usize)> {
    let (message, position) = attachment_id.rsplit_once("/anhang/")?;
    Some((message, position.parse().ok()?))
}

/// The attachment at `position`, counted as in `body::parse`: over ALL
/// attachments, inline images included.
pub(crate) fn at_position(raw_data: &[u8], position: usize) -> Option<AttachmentContent> {
    let message = MessageParser::default().parse(raw_data)?;
    let part = message.attachments().nth(position)?;
    Some(content(&part, position))
}

/// The inline image the body points to with `cid:…`.
///
/// The search covers ALL leaves of the mail, not only `attachments()`:
/// mail-parser files an inline image in `multipart/mixed` (Apple Mail) or
/// before the HTML of a related part into the text body, and the parts of a
/// forwarded `message/rfc822` are not there at all. The address is
/// percent-encoded per RFC 2392; Thunderbird compares the id case-insensitively
/// — an exact match still comes first.
pub(crate) fn by_content_id(raw_data: &[u8], content_id: &str) -> Option<AttachmentContent> {
    let address = content_id.trim();
    let address = match address.get(..4) {
        Some(schema) if schema.eq_ignore_ascii_case("cid:") => &address[4..],
        _ => address,
    };
    let wanted = clean_name(&percent_decode(address));
    let message = MessageParser::default().parse(raw_data)?;
    let leaves = || {
        message
            .parts()
            .filter(|part| !part.is_multipart() && !part.is_message() && !part.is_text())
            .enumerate()
    };
    let id = |part: &MessagePart<'_>| part.content_id().map(clean_name);
    leaves()
        .find(|(_, part)| id(part).as_deref() == Some(wanted.as_str()))
        .or_else(|| {
            leaves().find(|(_, part)| id(part).is_some_and(|own| own.eq_ignore_ascii_case(&wanted)))
        })
        .map(|(position, part)| {
            let mut image = content(&part, position);
            // Some programs attach a logo as `application/octet-stream`.
            if let Some(media_type) =
                mail_proto::image::media_type(&image.media_type, &image.content)
            {
                image.media_type = media_type;
            }
            image
        })
}

/// `%20` → space and so on; anything incomplete is left as it is.
fn percent_decode(address: &str) -> String {
    let bytes = address.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut position = 0;
    while position < bytes.len() {
        let digit = |offset: usize| {
            bytes
                .get(position + offset)
                .and_then(|&chars| (chars as char).to_digit(16))
        };
        match (bytes[position], digit(1), digit(2)) {
            (b'%', Some(high), Some(deep)) => {
                out.push((high * 16 + deep) as u8);
                position += 3;
            }
            (chars, _, _) => {
                out.push(chars);
                position += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn clean_name(id: &str) -> String {
    id.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_owned()
}

fn content(part: &MessagePart<'_>, position: usize) -> AttachmentContent {
    AttachmentContent {
        file_name: part
            .attachment_name()
            .map(safe_file_name)
            .unwrap_or_else(|| mail_texts::attachment_numbered(position as u64 + 1)),
        media_type: part
            .content_type()
            .map(|main_type| match main_type.subtype() {
                Some(subtype) => format!("{}/{}", main_type.ctype(), subtype),
                None => main_type.ctype().to_owned(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
        content: part.decoded().into_owned(),
    }
}

/// A file name from a foreign mail is input from outside. A
/// "../../.bashrc" must not lead out of the target folder when saving.
pub fn safe_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let without_control_characters: String =
        last.chars().filter(|chars| !chars.is_control()).collect();
    let sanitized = without_control_characters
        .trim()
        .trim_start_matches('.')
        .trim();
    if sanitized.is_empty() {
        mail_texts::attachment_fallback().to_owned()
    } else {
        sanitized.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &[u8] = b"From: a@beispiel.example\r\n\
To: b@beispiel.example\r\n\
Subject: Test\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/related; boundary=\"g\"\r\n\
\r\n\
--g\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Logo: <img src=\"cid:logo@x\"></p>\r\n\
--g\r\n\
Content-Type: image/png\r\n\
Content-ID: <logo@x>\r\n\
Content-Disposition: inline\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw0K\r\n\
--g\r\n\
Content-Type: text/csv\r\n\
Content-Disposition: attachment; filename=\"../../zahlen.csv\"\r\n\
\r\n\
a;b\r\n\
--g--\r\n";

    #[test]
    fn the_id_splits_into_message_and_position() {
        assert_eq!(split_id("abc/def/anhang/2"), Some(("abc/def", 2)));
        assert_eq!(split_id("kaputt"), None);
    }

    #[test]
    fn the_attachment_arrives_in_place_and_without_a_path() {
        let attachment = at_position(MAIL, 1).expect("present");
        assert_eq!(attachment.file_name, "zahlen.csv");
        assert_eq!(attachment.media_type, "text/csv");
        assert!(attachment.content.starts_with(b"a;b"));
    }

    #[test]
    fn the_inline_image_is_found_by_its_content_id() {
        let image = by_content_id(MAIL, "cid:logo@x").expect("present");
        assert_eq!(image.media_type, "image/png");
        assert_eq!(&image.content[..4], b"\x89PNG");
        assert!(by_content_id(MAIL, "cid:fehlt@x").is_none());
    }

    fn mail(header_and_parts: &str) -> Vec<u8> {
        format!("From: a@x\r\nTo: b@x\r\nSubject: P\r\nMIME-Version: 1.0\r\n{header_and_parts}")
            .into_bytes()
    }

    const IMAGE: &str = "Content-Type: image/png\r\nContent-Transfer-Encoding: base64\r\n";

    /// Thunderbird finds the image in each of these cases. Until #11546 the
    /// search found it only when mail-parser had filed the part under
    /// `attachments()` and the id was equal character for character.
    #[test]
    fn the_inline_image_is_also_found_in_the_usual_variants() {
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            (
                "Grossschreibung in der Content-ID",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{IMAGE}Content-ID: <IMAGE001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Inline-Bild in multipart/mixed nach dem HTML (Apple Mail)",
                mail(&format!(
                    "Content-Type: multipart/mixed; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{IMAGE}Content-Disposition: inline\r\nContent-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Prozentkodierte Adresse (RFC 2392)",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{IMAGE}Content-ID: <bild 001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:bild%20001.png@01DC",
            ),
            (
                "Bild vor dem HTML im related-Teil",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\n{IMAGE}Content-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Bild in einer als Anhang weitergeleiteten Mail",
                mail(&format!(
                    "Content-Type: multipart/mixed; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\nContent-Type: message/rfc822\r\n\r\nSubject: innen\r\nContent-Type: multipart/related; boundary=h\r\n\r\n--h\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:image001.png@01DC\">\r\n--h\r\n{IMAGE}Content-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--h--\r\n\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Content-ID ohne spitze Klammern",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{IMAGE}Content-ID: image001.png@01DC\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
        ];
        let missed: Vec<&str> = cases
            .iter()
            .filter(|(_, raw, cid)| {
                by_content_id(raw, cid).is_none_or(|image| !image.content.starts_with(b"\x89PNG"))
            })
            .map(|(name, _, _)| *name)
            .collect();
        assert!(missed.is_empty(), "not found: {missed:?}");
    }

    /// The apps show only `image/*`; the label of the part must not hide it.
    #[test]
    fn an_inline_image_labelled_as_a_file_is_an_image() {
        let part = |label: &str, content: &str| {
            mail(&format!(
                "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\nContent-Type: {label}\r\nContent-Transfer-Encoding: base64\r\nContent-ID: <logo@x>\r\n\r\n{content}\r\n--g--\r\n"
            ))
        };
        let kind = |raw: &[u8]| {
            by_content_id(raw, "cid:logo@x")
                .expect("present")
                .media_type
        };
        let png = "iVBORw0KGgoAAAANSUhEUg==";
        assert_eq!(kind(&part("application/octet-stream", png)), "image/png");
        // Counter-check: a file stays a file.
        assert_eq!(
            kind(&part("application/octet-stream", "UEsDBAoAAAAAAA==")),
            "application/octet-stream"
        );
    }

    /// A text or HTML part is not an image, even if it carries a Content-ID
    /// (as with some programs).
    #[test]
    fn search_returns_no_multipart_frame() {
        let raw = mail(
            "Content-Type: multipart/related; boundary=g\r\nContent-ID: <rahmen@x>\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g--\r\n",
        );
        assert!(by_content_id(&raw, "cid:rahmen@x").is_none());
    }

    #[test]
    fn a_file_name_does_not_lead_out_of_the_folder() {
        assert_eq!(safe_file_name("../../.bashrc"), "bashrc");
        assert_eq!(safe_file_name("C:\\Windows\\boese.exe"), "boese.exe");
        assert_eq!(safe_file_name(".."), "Anhang");
        assert_eq!(safe_file_name("Rechnung März.pdf"), "Rechnung März.pdf");
    }
}
