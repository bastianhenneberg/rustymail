//! What counts as an attachment (#11665) — ONE rule for three sources: the
//! structure from the IMAP server, the one from the JMAP server and the
//! loaded mail. Otherwise the paper clip would vanish on opening, or only
//! appear then.
//!
//! JMAP would have a ready-made `hasAttachment`, but there the server decides:
//! under RFC 8621 an S/MIME signature and every logo not explicitly called
//! `inline` count, and a PDF from Apple Mail (`inline` with a file name)
//! does not.

use async_imap::imap_proto::{BodyContentCommon, BodyParams, BodyStructure};
use serde_json::Value;

/// What a part of a mail is to the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    /// A file someone sent.
    Attachment,
    /// An image that sits in the text: signature logo, screenshot.
    Inline,
    /// S/MIME or PGP signature. A program attaches it, not a person.
    Signature,
    /// Text, invitation next to the text, delivery report.
    Body,
}

/// What the rule needs to know about a part.
#[derive(Debug, Clone, Copy, Default)]
pub struct Part<'a> {
    pub media_type: &'a str,
    pub subtype: &'a str,
    /// `attachment`, `inline` or empty.
    pub disposition: &'a str,
    pub named: bool,
    pub content_id: bool,
    /// Subtype of the `multipart/…` it sits in; empty otherwise.
    pub container: &'a str,
    /// The first part of its container, or the whole mail.
    pub first: bool,
}

impl Part<'_> {
    pub fn kind(&self) -> PartKind {
        let is = |value: &str, want: &str| value.eq_ignore_ascii_case(want);
        let attached = is(self.disposition, "attachment");
        // The enclosures of a `related` belong to its first part.
        let related_part = is(self.container, "related") && !self.first;

        if is(self.media_type, "application")
            && ["pkcs7-signature", "x-pkcs7-signature", "pgp-signature"]
                .iter()
                .any(|signature| is(self.subtype, signature))
        {
            return PartKind::Signature;
        }
        // A broken type without a name counts as text (RFC 2045, 5.2; #1850).
        let broken = self.subtype.is_empty() && !attached && !self.named;
        if broken || is(self.media_type, "multipart") {
            return PartKind::Body;
        }
        if is(self.media_type, "message") {
            let mail = is(self.subtype, "rfc822") || is(self.subtype, "global");
            return if mail || attached || self.named {
                PartKind::Attachment
            } else {
                PartKind::Body
            };
        }
        if is(self.media_type, "text") {
            let in_text = self.first || is(self.container, "alternative") || !self.named;
            return if attached || !in_text {
                PartKind::Attachment
            } else {
                PartKind::Body
            };
        }
        // A Content-ID alone means nothing: Gmail gives one to every
        // attachment. Inside `related`, on the other hand, some programs call
        // even a logo `attachment`.
        let is_inline = if is(self.media_type, "image") {
            (related_part && (self.content_id || !attached)) || (self.content_id && !attached)
        } else {
            related_part && self.content_id && !attached
        };
        if is_inline {
            PartKind::Inline
        } else if is(self.container, "alternative") && !attached && !self.named {
            PartKind::Body
        } else {
            PartKind::Attachment
        }
    }
}

/// The response to `BODYSTRUCTURE`. Nobody looks inside forwarded mails
/// (`message/rfc822`): they are the attachment themselves.
pub(crate) fn in_bodystructure(structure: &BodyStructure<'_>) -> bool {
    fn has_attachment(structure: &BodyStructure<'_>, container: &str, first: bool) -> bool {
        let (common, content_id) = match structure {
            BodyStructure::Multipart { common, bodies, .. } => {
                return bodies
                    .iter()
                    .enumerate()
                    .any(|(index, part)| has_attachment(part, &common.ty.subtype, index == 0));
            }
            BodyStructure::Basic { common, other, .. }
            | BodyStructure::Text { common, other, .. }
            | BodyStructure::Message { common, other, .. } => (common, other.id.is_some()),
        };
        Part {
            media_type: &common.ty.ty,
            subtype: &common.ty.subtype,
            disposition: common.disposition.as_ref().map_or("", |kind| &kind.ty),
            named: named(common),
            content_id,
            container,
            first,
        }
        .kind()
            == PartKind::Attachment
    }
    has_attachment(structure, "", true)
}

/// `filename`, `name` and their RFC 2231 forms (`filename*`,
/// `filename*0*`).
fn named(common: &BodyContentCommon<'_>) -> bool {
    let mentions = |details: &BodyParams<'_>, name: &str| {
        details.iter().flatten().any(|(key, value)| {
            let stem = key.split('*').next().unwrap_or_default();
            stem.eq_ignore_ascii_case(name) && !value.is_empty()
        })
    };
    mentions(&common.ty.params, "name")
        || common
            .disposition
            .as_ref()
            .is_some_and(|kind| mentions(&kind.params, "filename"))
}

/// What `in_jmap` needs from every part (`bodyProperties`).
pub(crate) const JMAP_PART_PROPERTIES: &[&str] =
    &["type", "name", "disposition", "cid", "subParts"];

/// The `bodyStructure` property of an Email.
pub(crate) fn in_jmap(structure: &Value) -> bool {
    fn has_attachment(part: &Value, container: &str, first: bool) -> bool {
        let field = |name: &str| part.get(name).and_then(Value::as_str).unwrap_or_default();
        let (media_type, subtype) = field("type").split_once('/').unwrap_or((field("type"), ""));
        if media_type.eq_ignore_ascii_case("multipart") {
            let children = part.get("subParts").and_then(Value::as_array);
            return children
                .into_iter()
                .flatten()
                .enumerate()
                .any(|(index, kind)| has_attachment(kind, subtype, index == 0));
        }
        Part {
            media_type,
            subtype,
            disposition: field("disposition"),
            named: !field("name").is_empty(),
            content_id: !field("cid").is_empty(),
            container,
            first,
        }
        .kind()
            == PartKind::Attachment
    }
    has_attachment(structure, "", true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kind(media_type: &str, rest: Part<'_>) -> PartKind {
        let (media_type, subtype) = media_type.split_once('/').expect("type");
        Part {
            media_type,
            subtype,
            ..rest
        }
        .kind()
    }

    #[test]
    fn the_rule_per_part() {
        use PartKind::*;
        let in_mixed = Part {
            container: "mixed",
            ..Part::default()
        };
        let in_related = Part {
            container: "RELATED",
            ..Part::default()
        };
        let attached = Part {
            disposition: "ATTACHMENT",
            named: true,
            ..in_mixed
        };
        let inline = Part {
            disposition: "inline",
            named: true,
            ..in_mixed
        };
        for (what, media_type, part, want) in [
            ("PDF", "application/pdf", attached, Attachment),
            ("PDF from Apple Mail", "application/pdf", inline, Attachment),
            (
                "PDF from Gmail, with Content-ID",
                "application/pdf",
                Part {
                    content_id: true,
                    ..attached
                },
                Attachment,
            ),
            (
                "photo from Gmail, with Content-ID",
                "image/jpeg",
                Part {
                    content_id: true,
                    ..attached
                },
                Attachment,
            ),
            ("photo without Content-ID", "image/jpeg", inline, Attachment),
            (
                "logo next to the text (Apple Mail)",
                "image/png",
                Part {
                    content_id: true,
                    ..inline
                },
                Inline,
            ),
            (
                "logo in related without disposition (Outlook)",
                "image/png",
                Part {
                    content_id: true,
                    named: true,
                    ..in_related
                },
                Inline,
            ),
            (
                "logo in related, called attachment",
                "image/png",
                Part {
                    content_id: true,
                    disposition: "attachment",
                    ..in_related
                },
                Inline,
            ),
            (
                "PDF in related",
                "application/pdf",
                Part {
                    container: "related",
                    ..attached
                },
                Attachment,
            ),
            ("forward", "message/rfc822", in_mixed, Attachment),
            ("delivery report", "message/delivery-status", in_mixed, Body),
            ("S/MIME", "application/pkcs7-signature", attached, Signature),
            (
                "S/MIME, old",
                "application/x-pkcs7-signature",
                attached,
                Signature,
            ),
            ("PGP", "application/pgp-signature", attached, Signature),
            (
                "Text",
                "text/plain",
                Part {
                    first: true,
                    ..in_mixed
                },
                Body,
            ),
            (
                "named text body",
                "text/html",
                Part {
                    first: true,
                    ..inline
                },
                Body,
            ),
            ("footer of a mailing list", "text/plain", in_mixed, Body),
            ("text file", "text/csv", inline, Attachment),
            (
                "invitation next to the text",
                "text/calendar",
                Part {
                    container: "alternative",
                    ..inline
                },
                Body,
            ),
            (
                "invitation as a file",
                "application/ics",
                attached,
                Attachment,
            ),
        ] {
            assert_eq!(kind(media_type, part), want, "{what}");
        }
    }

    #[test]
    fn jmap_structure() {
        let text = json!({ "type": "text/plain", "name": null, "disposition": null, "cid": null });
        let logo =
            json!({ "type": "image/png", "name": "logo.png", "disposition": null, "cid": "l" });
        let pdf =
            json!({ "type": "application/pdf", "name": "a.pdf", "disposition": "attachment" });
        let container = |kind: &str, parts: &[&Value]| json!({ "type": format!("multipart/{kind}"), "subParts": parts });
        let with_logo = container("related", &[&text, &logo]);
        assert!(!in_jmap(&text));
        assert!(!in_jmap(&with_logo));
        assert!(in_jmap(&pdf), "the whole mail is the PDF");
        assert!(in_jmap(&container("mixed", &[&with_logo, &pdf])));
        assert!(!in_jmap(&Value::Null));
    }
}
