//! Anhänge und Bilder aus der abgelegten Rohfassung holen.
//!
//! Die Datenbank kennt von einem Anhang nur Name, Typ und Grösse. Der Inhalt
//! steckt in der Rohfassung, und dort bleibt er: Eine zweite Kopie jedes
//! Anhangs in einer eigenen Tabelle verdoppelt den Speicher, ohne etwas zu
//! können, was die Rohfassung nicht kann.

use mail_parser::{MessageParser, MessagePart};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AttachmentContent {
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// Die Kennung eines Anhangs ist `{nachricht}/anhang/{stelle}` — so vergibt
/// sie `koerper::zerlegen`. Hier wird sie wieder zerlegt.
pub(crate) fn split_id(attachment_id: &str) -> Option<(&str, usize)> {
    let (message, position) = attachment_id.rsplit_once("/anhang/")?;
    Some((message, position.parse().ok()?))
}

/// Der Anhang an Stelle `stelle`, gezählt wie in `koerper::zerlegen`: über
/// ALLE Anhänge, Inline-Bilder eingeschlossen.
pub(crate) fn at_position(raw_data: &[u8], position: usize) -> Option<AttachmentContent> {
    let message = MessageParser::default().parse(raw_data)?;
    let part = message.attachments().nth(position)?;
    Some(content(&part, position))
}

/// Das Inline-Bild, auf das der Körper mit `cid:…` verweist.
///
/// Gesucht wird über ALLE Blätter der Mail, nicht nur über
/// `attachments()`: mail-parser sortiert ein Inline-Bild in
/// `multipart/mixed` (Apple Mail) oder vor dem HTML eines related-Teils in
/// den Textkörper, und die Teile einer weitergeleiteten `message/rfc822`
/// stehen dort gar nicht. Die Adresse ist nach RFC 2392 prozentkodiert; die
/// Kennung vergleicht Thunderbird ohne Rücksicht auf Gross/Klein — eine
/// genaue Übereinstimmung geht trotzdem vor.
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
        .map(|(position, part)| content(&part, position))
}

/// `%20` → Leerzeichen und so fort; Unvollständiges bleibt stehen.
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
            .unwrap_or_else(|| format!("Anhang-{}", position + 1)),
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

/// Ein Dateiname aus einer fremden Mail ist eine Eingabe von aussen. Ein
/// „../../.bashrc" darf beim Speichern nicht aus dem Zielordner führen.
pub fn safe_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let without_control_characters: String =
        last.chars().filter(|chars| !chars.is_control()).collect();
    let sanitized = without_control_characters
        .trim()
        .trim_start_matches('.')
        .trim();
    if sanitized.is_empty() {
        "Anhang".to_owned()
    } else {
        sanitized.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &[u8] = b"From: a@beispiel.de\r\n\
To: b@beispiel.de\r\n\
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
        let attachment = at_position(MAIL, 1).expect("da");
        assert_eq!(attachment.file_name, "zahlen.csv");
        assert_eq!(attachment.media_type, "text/csv");
        assert!(attachment.content.starts_with(b"a;b"));
    }

    #[test]
    fn the_inline_image_is_found_by_its_content_id() {
        let image = by_content_id(MAIL, "cid:logo@x").expect("da");
        assert_eq!(image.media_type, "image/png");
        assert_eq!(&image.content[..4], b"\x89PNG");
        assert!(by_content_id(MAIL, "cid:fehlt@x").is_none());
    }

    fn mail(header_and_parts: &str) -> Vec<u8> {
        format!("From: a@x\r\nTo: b@x\r\nSubject: P\r\nMIME-Version: 1.0\r\n{header_and_parts}")
            .into_bytes()
    }

    const IMAGE: &str = "Content-Type: image/png\r\nContent-Transfer-Encoding: base64\r\n";

    /// Thunderbird findet das Bild in jedem dieser Fälle. Bis #11546 fand
    /// die Suche es nur, wenn mail-parser den Teil unter `attachments()`
    /// einsortiert hatte und die Kennung Zeichen für Zeichen gleich war.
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
        assert!(missed.is_empty(), "nicht gefunden: {missed:?}");
    }

    /// Ein Text- oder HTML-Teil ist kein Bild, auch wenn er (wie bei
    /// manchen Programmen) eine Content-ID trägt.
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
