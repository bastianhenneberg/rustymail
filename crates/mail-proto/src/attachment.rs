//! Was als Anhang zählt (#11665) — EINE Regel für drei Quellen: die Struktur
//! vom IMAP-Server, die vom JMAP-Server und die geladene Mail. Sonst
//! verschwände die Büroklammer beim Öffnen oder erschiene erst dann.
//!
//! JMAP hätte ein fertiges `hasAttachment`, aber dort entscheidet der Server:
//! Nach RFC 8621 zählt eine S/MIME-Signatur und jedes Logo, das nicht
//! ausdrücklich `inline` heisst, und ein PDF aus Apple Mail (`inline` mit
//! Dateinamen) zählt nicht.

use async_imap::imap_proto::{BodyContentCommon, BodyParams, BodyStructure};
use serde_json::Value;

/// Was ein Teil einer Mail für den Leser ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    /// Eine Datei, die jemand geschickt hat.
    Attachment,
    /// Ein Bild, das im Text steht: Logo der Signatur, Bildschirmfoto.
    Inline,
    /// S/MIME- oder PGP-Signatur. Die hängt ein Programm an, kein Mensch.
    Signature,
    /// Text, Einladung neben dem Text, Zustellbericht.
    Body,
}

/// Was die Regel von einem Teil wissen muss.
#[derive(Debug, Clone, Copy, Default)]
pub struct Part<'a> {
    pub media_type: &'a str,
    pub subtype: &'a str,
    /// `attachment`, `inline` oder leer.
    pub disposition: &'a str,
    pub named: bool,
    pub content_id: bool,
    /// Untertyp des `multipart/…`, in dem er steht; sonst leer.
    pub container: &'a str,
    /// Der erste Teil seines Rahmens, oder die ganze Mail.
    pub first: bool,
}

impl Part<'_> {
    pub fn kind(&self) -> PartKind {
        let is = |value: &str, want: &str| value.eq_ignore_ascii_case(want);
        let attached = is(self.disposition, "attachment");
        // Die Beilagen eines `related` gehören zu seinem ersten Teil.
        let related_part = is(self.container, "related") && !self.first;

        if is(self.media_type, "application")
            && ["pkcs7-signature", "x-pkcs7-signature", "pgp-signature"]
                .iter()
                .any(|signature| is(self.subtype, signature))
        {
            return PartKind::Signature;
        }
        // Ein kaputter Typ ohne Namen gilt als Text (RFC 2045, 5.2; #1850).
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
        // Eine Content-ID allein heisst nichts: Gmail gibt sie jedem Anhang.
        // Im `related` dagegen nennen manche Programme auch ein Logo
        // `attachment`.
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

/// Die Antwort auf `BODYSTRUCTURE`. In weitergeleitete Mails
/// (`message/rfc822`) schaut niemand hinein: Sie sind selbst der Anhang.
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

/// `filename`, `name` und ihre Formen nach RFC 2231 (`filename*`,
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

/// Was `in_jmap` von jedem Teil braucht (`bodyProperties`).
pub(crate) const JMAP_PART_PROPERTIES: &[&str] =
    &["type", "name", "disposition", "cid", "subParts"];

/// Die Eigenschaft `bodyStructure` einer Email.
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
        let (media_type, subtype) = media_type.split_once('/').expect("Typ");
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
            ("PDF aus Apple Mail", "application/pdf", inline, Attachment),
            (
                "PDF aus Gmail, mit Content-ID",
                "application/pdf",
                Part {
                    content_id: true,
                    ..attached
                },
                Attachment,
            ),
            (
                "Foto aus Gmail, mit Content-ID",
                "image/jpeg",
                Part {
                    content_id: true,
                    ..attached
                },
                Attachment,
            ),
            ("Foto ohne Content-ID", "image/jpeg", inline, Attachment),
            (
                "Logo neben dem Text (Apple Mail)",
                "image/png",
                Part {
                    content_id: true,
                    ..inline
                },
                Inline,
            ),
            (
                "Logo im related ohne Disposition (Outlook)",
                "image/png",
                Part {
                    content_id: true,
                    named: true,
                    ..in_related
                },
                Inline,
            ),
            (
                "Logo im related, attachment genannt",
                "image/png",
                Part {
                    content_id: true,
                    disposition: "attachment",
                    ..in_related
                },
                Inline,
            ),
            (
                "PDF im related",
                "application/pdf",
                Part {
                    container: "related",
                    ..attached
                },
                Attachment,
            ),
            ("Weiterleitung", "message/rfc822", in_mixed, Attachment),
            ("Zustellbericht", "message/delivery-status", in_mixed, Body),
            ("S/MIME", "application/pkcs7-signature", attached, Signature),
            (
                "S/MIME, alt",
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
                "benannter Textkörper",
                "text/html",
                Part {
                    first: true,
                    ..inline
                },
                Body,
            ),
            ("Fusszeile einer Liste", "text/plain", in_mixed, Body),
            ("Textdatei", "text/csv", inline, Attachment),
            (
                "Einladung neben dem Text",
                "text/calendar",
                Part {
                    container: "alternative",
                    ..inline
                },
                Body,
            ),
            (
                "Einladung als Datei",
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
        assert!(in_jmap(&pdf), "die ganze Mail ist das PDF");
        assert!(in_jmap(&container("mixed", &[&with_logo, &pdf])));
        assert!(!in_jmap(&Value::Null));
    }
}
