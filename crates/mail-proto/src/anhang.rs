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
pub enum Teilart {
    /// Eine Datei, die jemand geschickt hat.
    Anhang,
    /// Ein Bild, das im Text steht: Logo der Signatur, Bildschirmfoto.
    Eingebettet,
    /// S/MIME- oder PGP-Signatur. Die hängt ein Programm an, kein Mensch.
    Signatur,
    /// Text, Einladung neben dem Text, Zustellbericht.
    Koerper,
}

/// Was die Regel von einem Teil wissen muss.
#[derive(Debug, Clone, Copy, Default)]
pub struct Teil<'a> {
    pub typ: &'a str,
    pub untertyp: &'a str,
    /// `attachment`, `inline` oder leer.
    pub disposition: &'a str,
    pub benannt: bool,
    pub content_id: bool,
    /// Untertyp des `multipart/…`, in dem er steht; sonst leer.
    pub rahmen: &'a str,
    /// Der erste Teil seines Rahmens, oder die ganze Mail.
    pub erster: bool,
}

impl Teil<'_> {
    pub fn art(&self) -> Teilart {
        let ist = |wert: &str, soll: &str| wert.eq_ignore_ascii_case(soll);
        let angehaengt = ist(self.disposition, "attachment");
        // Die Beilagen eines `related` gehören zu seinem ersten Teil.
        let beilage = ist(self.rahmen, "related") && !self.erster;

        if ist(self.typ, "application")
            && ["pkcs7-signature", "x-pkcs7-signature", "pgp-signature"]
                .iter()
                .any(|signatur| ist(self.untertyp, signatur))
        {
            return Teilart::Signatur;
        }
        // Ein kaputter Typ ohne Namen gilt als Text (RFC 2045, 5.2; #1850).
        let kaputt = self.untertyp.is_empty() && !angehaengt && !self.benannt;
        if kaputt || ist(self.typ, "multipart") {
            return Teilart::Koerper;
        }
        if ist(self.typ, "message") {
            let mail = ist(self.untertyp, "rfc822") || ist(self.untertyp, "global");
            return if mail || angehaengt || self.benannt {
                Teilart::Anhang
            } else {
                Teilart::Koerper
            };
        }
        if ist(self.typ, "text") {
            let im_text = self.erster || ist(self.rahmen, "alternative") || !self.benannt;
            return if angehaengt || !im_text {
                Teilart::Anhang
            } else {
                Teilart::Koerper
            };
        }
        // Eine Content-ID allein heisst nichts: Gmail gibt sie jedem Anhang.
        // Im `related` dagegen nennen manche Programme auch ein Logo
        // `attachment`.
        let eingebettet = if ist(self.typ, "image") {
            (beilage && (self.content_id || !angehaengt)) || (self.content_id && !angehaengt)
        } else {
            beilage && self.content_id && !angehaengt
        };
        if eingebettet {
            Teilart::Eingebettet
        } else if ist(self.rahmen, "alternative") && !angehaengt && !self.benannt {
            Teilart::Koerper
        } else {
            Teilart::Anhang
        }
    }
}

/// Die Antwort auf `BODYSTRUCTURE`. In weitergeleitete Mails
/// (`message/rfc822`) schaut niemand hinein: Sie sind selbst der Anhang.
pub(crate) fn in_bodystructure(struktur: &BodyStructure<'_>) -> bool {
    fn hat_anhang(struktur: &BodyStructure<'_>, rahmen: &str, erster: bool) -> bool {
        let (common, content_id) = match struktur {
            BodyStructure::Multipart { common, bodies, .. } => {
                return bodies
                    .iter()
                    .enumerate()
                    .any(|(stelle, teil)| hat_anhang(teil, &common.ty.subtype, stelle == 0));
            }
            BodyStructure::Basic { common, other, .. }
            | BodyStructure::Text { common, other, .. }
            | BodyStructure::Message { common, other, .. } => (common, other.id.is_some()),
        };
        Teil {
            typ: &common.ty.ty,
            untertyp: &common.ty.subtype,
            disposition: common.disposition.as_ref().map_or("", |art| &art.ty),
            benannt: benannt(common),
            content_id,
            rahmen,
            erster,
        }
        .art()
            == Teilart::Anhang
    }
    hat_anhang(struktur, "", true)
}

/// `filename`, `name` und ihre Formen nach RFC 2231 (`filename*`,
/// `filename*0*`).
fn benannt(common: &BodyContentCommon<'_>) -> bool {
    let nennt = |angaben: &BodyParams<'_>, name: &str| {
        angaben.iter().flatten().any(|(schluessel, wert)| {
            let stamm = schluessel.split('*').next().unwrap_or_default();
            stamm.eq_ignore_ascii_case(name) && !wert.is_empty()
        })
    };
    nennt(&common.ty.params, "name")
        || common
            .disposition
            .as_ref()
            .is_some_and(|art| nennt(&art.params, "filename"))
}

/// Was `in_jmap` von jedem Teil braucht (`bodyProperties`).
pub(crate) const JMAP_TEIL: &[&str] = &["type", "name", "disposition", "cid", "subParts"];

/// Die Eigenschaft `bodyStructure` einer Email.
pub(crate) fn in_jmap(struktur: &Value) -> bool {
    fn hat_anhang(teil: &Value, rahmen: &str, erster: bool) -> bool {
        let feld = |name: &str| teil.get(name).and_then(Value::as_str).unwrap_or_default();
        let (typ, untertyp) = feld("type").split_once('/').unwrap_or((feld("type"), ""));
        if typ.eq_ignore_ascii_case("multipart") {
            let kinder = teil.get("subParts").and_then(Value::as_array);
            return kinder
                .into_iter()
                .flatten()
                .enumerate()
                .any(|(stelle, kind)| hat_anhang(kind, untertyp, stelle == 0));
        }
        Teil {
            typ,
            untertyp,
            disposition: feld("disposition"),
            benannt: !feld("name").is_empty(),
            content_id: !feld("cid").is_empty(),
            rahmen,
            erster,
        }
        .art()
            == Teilart::Anhang
    }
    hat_anhang(struktur, "", true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn art(typ: &str, rest: Teil<'_>) -> Teilart {
        let (typ, untertyp) = typ.split_once('/').expect("Typ");
        Teil {
            typ,
            untertyp,
            ..rest
        }
        .art()
    }

    #[test]
    fn die_regel_je_teil() {
        use Teilart::*;
        let in_mixed = Teil {
            rahmen: "mixed",
            ..Teil::default()
        };
        let in_related = Teil {
            rahmen: "RELATED",
            ..Teil::default()
        };
        let angehaengt = Teil {
            disposition: "ATTACHMENT",
            benannt: true,
            ..in_mixed
        };
        let inline = Teil {
            disposition: "inline",
            benannt: true,
            ..in_mixed
        };
        for (was, typ, teil, soll) in [
            ("PDF", "application/pdf", angehaengt, Anhang),
            ("PDF aus Apple Mail", "application/pdf", inline, Anhang),
            (
                "PDF aus Gmail, mit Content-ID",
                "application/pdf",
                Teil {
                    content_id: true,
                    ..angehaengt
                },
                Anhang,
            ),
            (
                "Foto aus Gmail, mit Content-ID",
                "image/jpeg",
                Teil {
                    content_id: true,
                    ..angehaengt
                },
                Anhang,
            ),
            ("Foto ohne Content-ID", "image/jpeg", inline, Anhang),
            (
                "Logo neben dem Text (Apple Mail)",
                "image/png",
                Teil {
                    content_id: true,
                    ..inline
                },
                Eingebettet,
            ),
            (
                "Logo im related ohne Disposition (Outlook)",
                "image/png",
                Teil {
                    content_id: true,
                    benannt: true,
                    ..in_related
                },
                Eingebettet,
            ),
            (
                "Logo im related, attachment genannt",
                "image/png",
                Teil {
                    content_id: true,
                    disposition: "attachment",
                    ..in_related
                },
                Eingebettet,
            ),
            (
                "PDF im related",
                "application/pdf",
                Teil {
                    rahmen: "related",
                    ..angehaengt
                },
                Anhang,
            ),
            ("Weiterleitung", "message/rfc822", in_mixed, Anhang),
            (
                "Zustellbericht",
                "message/delivery-status",
                in_mixed,
                Koerper,
            ),
            (
                "S/MIME",
                "application/pkcs7-signature",
                angehaengt,
                Signatur,
            ),
            (
                "S/MIME, alt",
                "application/x-pkcs7-signature",
                angehaengt,
                Signatur,
            ),
            ("PGP", "application/pgp-signature", angehaengt, Signatur),
            (
                "Text",
                "text/plain",
                Teil {
                    erster: true,
                    ..in_mixed
                },
                Koerper,
            ),
            (
                "benannter Textkörper",
                "text/html",
                Teil {
                    erster: true,
                    ..inline
                },
                Koerper,
            ),
            ("Fusszeile einer Liste", "text/plain", in_mixed, Koerper),
            ("Textdatei", "text/csv", inline, Anhang),
            (
                "Einladung neben dem Text",
                "text/calendar",
                Teil {
                    rahmen: "alternative",
                    ..inline
                },
                Koerper,
            ),
            ("Einladung als Datei", "application/ics", angehaengt, Anhang),
        ] {
            assert_eq!(art(typ, teil), soll, "{was}");
        }
    }

    #[test]
    fn jmap_struktur() {
        let text = json!({ "type": "text/plain", "name": null, "disposition": null, "cid": null });
        let logo =
            json!({ "type": "image/png", "name": "logo.png", "disposition": null, "cid": "l" });
        let pdf =
            json!({ "type": "application/pdf", "name": "a.pdf", "disposition": "attachment" });
        let rahmen = |art: &str, teile: &[&Value]| json!({ "type": format!("multipart/{art}"), "subParts": teile });
        let mit_logo = rahmen("related", &[&text, &logo]);
        assert!(!in_jmap(&text));
        assert!(!in_jmap(&mit_logo));
        assert!(in_jmap(&pdf), "die ganze Mail ist das PDF");
        assert!(in_jmap(&rahmen("mixed", &[&mit_logo, &pdf])));
        assert!(!in_jmap(&Value::Null));
    }
}
