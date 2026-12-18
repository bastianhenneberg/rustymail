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
///
/// Gesucht wird über ALLE Blätter der Mail, nicht nur über
/// `attachments()`: mail-parser sortiert ein Inline-Bild in
/// `multipart/mixed` (Apple Mail) oder vor dem HTML eines related-Teils in
/// den Textkörper, und die Teile einer weitergeleiteten `message/rfc822`
/// stehen dort gar nicht. Die Adresse ist nach RFC 2392 prozentkodiert; die
/// Kennung vergleicht Thunderbird ohne Rücksicht auf Gross/Klein — eine
/// genaue Übereinstimmung geht trotzdem vor.
pub(crate) fn nach_content_id(rohdaten: &[u8], content_id: &str) -> Option<Anhanginhalt> {
    let adresse = content_id.trim();
    let adresse = match adresse.get(..4) {
        Some(schema) if schema.eq_ignore_ascii_case("cid:") => &adresse[4..],
        _ => adresse,
    };
    let gesucht = sauber(&prozent_dekodieren(adresse));
    let nachricht = MessageParser::default().parse(rohdaten)?;
    let blaetter = || {
        nachricht
            .parts()
            .filter(|teil| !teil.is_multipart() && !teil.is_message() && !teil.is_text())
            .enumerate()
    };
    let kennung = |teil: &MessagePart<'_>| teil.content_id().map(sauber);
    blaetter()
        .find(|(_, teil)| kennung(teil).as_deref() == Some(gesucht.as_str()))
        .or_else(|| {
            blaetter().find(|(_, teil)| {
                kennung(teil).is_some_and(|eigene| eigene.eq_ignore_ascii_case(&gesucht))
            })
        })
        .map(|(stelle, teil)| inhalt(&teil, stelle))
}

/// `%20` → Leerzeichen und so fort; Unvollständiges bleibt stehen.
fn prozent_dekodieren(adresse: &str) -> String {
    let bytes = adresse.as_bytes();
    let mut aus = Vec::with_capacity(bytes.len());
    let mut stelle = 0;
    while stelle < bytes.len() {
        let ziffer = |versatz: usize| {
            bytes
                .get(stelle + versatz)
                .and_then(|&zeichen| (zeichen as char).to_digit(16))
        };
        match (bytes[stelle], ziffer(1), ziffer(2)) {
            (b'%', Some(hoch), Some(tief)) => {
                aus.push((hoch * 16 + tief) as u8);
                stelle += 3;
            }
            (zeichen, _, _) => {
                aus.push(zeichen);
                stelle += 1;
            }
        }
    }
    String::from_utf8_lossy(&aus).into_owned()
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

    fn mail(kopf_und_teile: &str) -> Vec<u8> {
        format!("From: a@x\r\nTo: b@x\r\nSubject: P\r\nMIME-Version: 1.0\r\n{kopf_und_teile}")
            .into_bytes()
    }

    const BILD: &str = "Content-Type: image/png\r\nContent-Transfer-Encoding: base64\r\n";

    /// Thunderbird findet das Bild in jedem dieser Fälle. Bis #11546 fand
    /// die Suche es nur, wenn mail-parser den Teil unter `attachments()`
    /// einsortiert hatte und die Kennung Zeichen für Zeichen gleich war.
    #[test]
    fn das_inline_bild_wird_auch_in_den_ueblichen_abweichungen_gefunden() {
        let faelle: Vec<(&str, Vec<u8>, &str)> = vec![
            (
                "Grossschreibung in der Content-ID",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{BILD}Content-ID: <IMAGE001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Inline-Bild in multipart/mixed nach dem HTML (Apple Mail)",
                mail(&format!(
                    "Content-Type: multipart/mixed; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{BILD}Content-Disposition: inline\r\nContent-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Prozentkodierte Adresse (RFC 2392)",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{BILD}Content-ID: <bild 001.png@01DC>\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:bild%20001.png@01DC",
            ),
            (
                "Bild vor dem HTML im related-Teil",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\n{BILD}Content-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Bild in einer als Anhang weitergeleiteten Mail",
                mail(&format!(
                    "Content-Type: multipart/mixed; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\nContent-Type: message/rfc822\r\n\r\nSubject: innen\r\nContent-Type: multipart/related; boundary=h\r\n\r\n--h\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:image001.png@01DC\">\r\n--h\r\n{BILD}Content-ID: <image001.png@01DC>\r\n\r\niVBORw0K\r\n--h--\r\n\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
            (
                "Content-ID ohne spitze Klammern",
                mail(&format!(
                    "Content-Type: multipart/related; boundary=g\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g\r\n{BILD}Content-ID: image001.png@01DC\r\n\r\niVBORw0K\r\n--g--\r\n"
                )),
                "cid:image001.png@01DC",
            ),
        ];
        let verfehlt: Vec<&str> = faelle
            .iter()
            .filter(|(_, roh, cid)| {
                nach_content_id(roh, cid).is_none_or(|bild| !bild.inhalt.starts_with(b"\x89PNG"))
            })
            .map(|(name, _, _)| *name)
            .collect();
        assert!(verfehlt.is_empty(), "nicht gefunden: {verfehlt:?}");
    }

    /// Ein Text- oder HTML-Teil ist kein Bild, auch wenn er (wie bei
    /// manchen Programmen) eine Content-ID trägt.
    #[test]
    fn die_suche_liefert_keinen_mehrteiligen_rahmen() {
        let roh = mail(
            "Content-Type: multipart/related; boundary=g\r\nContent-ID: <rahmen@x>\r\n\r\n--g\r\nContent-Type: text/html\r\n\r\nx\r\n--g--\r\n",
        );
        assert!(nach_content_id(&roh, "cid:rahmen@x").is_none());
    }

    #[test]
    fn ein_dateiname_fuehrt_nicht_aus_dem_ordner() {
        assert_eq!(dateiname_sicher("../../.bashrc"), "bashrc");
        assert_eq!(dateiname_sicher("C:\\Windows\\boese.exe"), "boese.exe");
        assert_eq!(dateiname_sicher(".."), "Anhang");
        assert_eq!(dateiname_sicher("Rechnung März.pdf"), "Rechnung März.pdf");
    }
}
