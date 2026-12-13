//! Anhänge und Bilder aus der abgelegten Rohfassung holen.
//!
//! Die Datenbank kennt von einem Anhang nur Name, Typ und Grösse. Der Inhalt
//! steckt in der Rohfassung, und dort bleibt er: Eine zweite Kopie jedes
//! Anhangs in einer eigenen Tabelle verdoppelt den Speicher, ohne etwas zu
//! können, was die Rohfassung nicht kann.

use mail_parser::{MessageParser, MessagePart};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Anhanginhalt {
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

/// Die Kennung eines Anhangs ist `{nachricht}/anhang/{stelle}` — so vergibt
/// sie `koerper::zerlegen`. Hier wird sie wieder zerlegt.
pub(crate) fn kennung_zerlegen(anhang_id: &str) -> Option<(&str, usize)> {
    let (nachricht, stelle) = anhang_id.rsplit_once("/anhang/")?;
    Some((nachricht, stelle.parse().ok()?))
}

/// Der Anhang an Stelle `stelle`, gezählt wie in `koerper::zerlegen`: über
/// ALLE Anhänge, Inline-Bilder eingeschlossen.
pub(crate) fn an_stelle(rohdaten: &[u8], stelle: usize) -> Option<Anhanginhalt> {
    let nachricht = MessageParser::default().parse(rohdaten)?;
    let teil = nachricht.attachments().nth(stelle)?;
    Some(inhalt(&teil, stelle))
}

/// Das Inline-Bild, auf das der Körper mit `cid:…` verweist.
pub(crate) fn nach_content_id(rohdaten: &[u8], content_id: &str) -> Option<Anhanginhalt> {
    let gesucht = sauber(content_id.trim_start_matches("cid:"));
    let nachricht = MessageParser::default().parse(rohdaten)?;
    nachricht
        .attachments()
        .enumerate()
        .find(|(_, teil)| teil.content_id().map(sauber).as_deref() == Some(gesucht.as_str()))
        .map(|(stelle, teil)| inhalt(&teil, stelle))
}

fn sauber(kennung: &str) -> String {
    kennung.trim().trim_start_matches('<').trim_end_matches('>').to_owned()
}

fn inhalt(teil: &MessagePart<'_>, stelle: usize) -> Anhanginhalt {
    Anhanginhalt {
        dateiname: teil
            .attachment_name()
            .map(dateiname_sicher)
            .unwrap_or_else(|| format!("Anhang-{}", stelle + 1)),
        medientyp: teil
            .content_type()
            .map(|typ| match typ.subtype() {
                Some(untertyp) => format!("{}/{}", typ.ctype(), untertyp),
                None => typ.ctype().to_owned(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
        inhalt: teil.decoded().into_owned(),
    }
}

/// Ein Dateiname aus einer fremden Mail ist eine Eingabe von aussen. Ein
/// „../../.bashrc" darf beim Speichern nicht aus dem Zielordner führen.
pub fn dateiname_sicher(name: &str) -> String {
    let letzter = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let ohne_steuerzeichen: String =
        letzter.chars().filter(|zeichen| !zeichen.is_control()).collect();
    let bereinigt = ohne_steuerzeichen.trim().trim_start_matches('.').trim();
    if bereinigt.is_empty() {
        "Anhang".to_owned()
    } else {
        bereinigt.to_owned()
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
    fn die_kennung_zerfaellt_in_nachricht_und_stelle() {
        assert_eq!(kennung_zerlegen("abc/def/anhang/2"), Some(("abc/def", 2)));
        assert_eq!(kennung_zerlegen("kaputt"), None);
    }

    #[test]
    fn der_anhang_kommt_an_seiner_stelle_und_ohne_pfad() {
        let anhang = an_stelle(MAIL, 1).expect("da");
        assert_eq!(anhang.dateiname, "zahlen.csv");
        assert_eq!(anhang.medientyp, "text/csv");
        assert!(anhang.inhalt.starts_with(b"a;b"));
    }

    #[test]
    fn das_inline_bild_wird_ueber_die_content_id_gefunden() {
        let bild = nach_content_id(MAIL, "cid:logo@x").expect("da");
        assert_eq!(bild.medientyp, "image/png");
        assert_eq!(&bild.inhalt[..4], b"\x89PNG");
        assert!(nach_content_id(MAIL, "cid:fehlt@x").is_none());
    }

    #[test]
    fn ein_dateiname_fuehrt_nicht_aus_dem_ordner() {
        assert_eq!(dateiname_sicher("../../.bashrc"), "bashrc");
        assert_eq!(dateiname_sicher("C:\\Windows\\boese.exe"), "boese.exe");
        assert_eq!(dateiname_sicher(".."), "Anhang");
        assert_eq!(dateiname_sicher("Rechnung März.pdf"), "Rechnung März.pdf");
    }
}
