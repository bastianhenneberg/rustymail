//! MIME zerlegen: aus einer Rohfassung werden Text, HTML und Anhänge.
//!
//! Die Regel, die hier alles bestimmt: **Was nach aussen zeigt, zeigt nicht
//! nach aussen.** Eine Mail darf nichts nachladen, nichts ausführen und
//! nichts verraten. Ein Bild von einem fremden Server ist kein Bild, sondern
//! eine Rückmeldung an den Absender, dass gelesen wurde — mit Zeitpunkt und
//! Adresse. Deshalb wird HTML hier bereinigt, bevor es überhaupt in die
//! Datenbank geht.

use mail_parser::{MessageParser, MessagePart};
use mail_proto::attachment::{Part, PartKind};

use crate::ansicht::{Adresse, AnhangAnsicht, Koerper};

pub struct Zerlegung {
    pub text: Option<String>,
    pub html: Option<String>,
    pub anhaenge: Vec<AnhangAnsicht>,
    /// Für die Büroklammer in der Liste (Regel: `mail_proto::anhang`).
    pub hat_anhang: bool,
    pub an: Vec<Adresse>,
    pub kopie: Vec<Adresse>,
}

pub fn zerlegen(rohdaten: &[u8], nachricht_id: &str) -> Option<Zerlegung> {
    let nachricht = MessageParser::default().parse(rohdaten)?;

    // NICHT `text_bodies()`/`html_bodies()` nehmen: Die rechnen ineinander um
    // — „text parts converted" steht so im Quelltext von mail-parser. Eine
    // reine Textmail liefert dort ein ERZEUGTES HTML, und wer das für echtes
    // HTML hält, zeigt am Ende den Text ohne seine Absätze. Genau das war am
    // 12.11.2026 im Fenster zu sehen.
    //
    // Hier wird deshalb der Teil selbst angesehen: Nur ein wirkliches
    // `text/html` gilt als HTML, nur ein wirkliches `text/plain` als Text.
    let html = nachricht
        .html_body()
        .next()
        .filter(|teil| ist_untertyp(teil, "html"))
        .and_then(|teil| teil.text())
        .map(|inhalt| bereinigen(&inhalt));

    let text = nachricht
        .text_body()
        .next()
        .filter(|teil| ist_untertyp(teil, "plain"))
        .and_then(|teil| teil.text())
        .map(|inhalt| inhalt.to_string());

    // Weder Text noch HTML gefunden: Vielleicht hat mail-parser den Text als
    // Anhang einsortiert, weil sein Typ ungültig ist (#1850).
    let ungueltig_als_text = if text.is_none() && html.is_none() {
        nachricht
            .attachments()
            .position(|teil| ist_ungueltig_getippter_text(&teil))
    } else {
        None
    };
    let text = text.or_else(|| {
        let teil = nachricht.attachments().nth(ungueltig_als_text?)?;
        Some(als_text(&teil))
    });

    let mut anhaenge = Vec::new();
    for (stelle, teil) in nachricht.attachments().enumerate() {
        // Seine Nummer behält jeder Anhang trotzdem: Unter ihr wird er
        // später wieder geholt.
        if Some(stelle) == ungueltig_als_text {
            continue;
        }
        let dateiname = teil
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Anhang-{}", stelle + 1));

        let medientyp = teil
            .content_type()
            .map(|typ| match typ.subtype() {
                Some(untertyp) => format!("{}/{}", typ.ctype(), untertyp),
                None => typ.ctype().to_owned(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned());

        let content_id = teil.content_id().map(|kennung| {
            kennung
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned()
        });

        // Ein eingebettetes Bild gehört in den Text, nicht in die Liste
        // darunter — sonst steht unter jeder Signatur mit Logo ein
        // „1 Anhang", den niemand geschickt hat.
        let inline = match teilart(&teil) {
            PartKind::Inline => true,
            PartKind::Body => teil.is_inline(),
            PartKind::Attachment | PartKind::Signature => false,
        };

        anhaenge.push(AnhangAnsicht {
            id: format!("{nachricht_id}/anhang/{stelle}"),
            dateiname,
            medientyp,
            groesse: teil.decoded_len() as u64,
            inline,
            content_id,
        });
    }

    Some(Zerlegung {
        text,
        html,
        anhaenge,
        hat_anhang: nachricht
            .root()
            .parts()
            .any(|teil| teilart(&teil) == PartKind::Attachment),
        an: adressen(nachricht.to()),
        kopie: adressen(nachricht.cc()),
    })
}

fn teilart(teil: &MessagePart<'_>) -> PartKind {
    let typ = teil.content_type();
    let disposition = teil.content_disposition();
    let rahmen = teil.parent();
    let rahmentyp = rahmen.as_ref().and_then(|rahmen| rahmen.content_type());
    Part {
        media_type: typ.as_ref().map_or("text", |typ| typ.ctype()),
        subtype: typ
            .as_ref()
            .map_or("plain", |typ| typ.subtype().unwrap_or_default()),
        disposition: disposition.as_ref().map_or("", |art| art.ctype()),
        named: teil.attachment_name().is_some_and(|name| !name.is_empty()),
        content_id: teil.content_id().is_some(),
        container: rahmentyp
            .as_ref()
            .and_then(|typ| typ.subtype())
            .unwrap_or_default(),
        first: rahmen.is_none_or(|rahmen| {
            rahmen
                .children()
                .next()
                .is_some_and(|erstes| erstes.id() == teil.id())
        }),
    }
    .kind()
}

/// Ein Teil, dessen `Content-Type` keinen Untertyp hat (`text` statt
/// `text/plain`, oder gleich Unsinn), ohne Dateinamen und nicht ausdrücklich
/// als Anhang gekennzeichnet. RFC 2045, 5.2: Ein ungültiger Typ gilt als
/// `text/plain; charset=us-ascii`. Ein Teil mit Dateinamen bleibt ein Anhang
/// — da hat jemand eine Datei gemeint, auch wenn der Typ kaputt ist.
fn ist_ungueltig_getippter_text(teil: &mail_parser::MessagePart<'_>) -> bool {
    let Some(typ) = teil.content_type() else {
        return false;
    };
    typ.subtype().is_none()
        && !typ.ctype().eq_ignore_ascii_case("multipart")
        && !typ.ctype().eq_ignore_ascii_case("message")
        && teil.attachment_name().is_none()
        && !teil
            .content_disposition()
            .is_some_and(|art| art.is_attachment())
}

/// Der Inhalt eines solchen Teils als Text: im angegebenen Zeichensatz,
/// sonst UTF-8 (das schliesst US-ASCII ein); was nicht passt, wird ersetzt.
fn als_text(teil: &mail_parser::MessagePart<'_>) -> String {
    if let Some(text) = teil.text() {
        return text.into_owned();
    }
    let inhalt = teil.decoded();
    teil.content_type()
        .and_then(|typ| typ.attribute("charset"))
        .and_then(|zeichensatz| {
            mail_parser::decoders::charsets::Charset::from_label(zeichensatz.as_bytes())
        })
        .map(|zeichensatz| zeichensatz.decode(&inhalt).into_owned())
        .unwrap_or_else(|| String::from_utf8_lossy(&inhalt).into_owned())
}

/// Ohne `Content-Type` gilt `text/plain` (RFC 2045, 5.2). Sonst bliebe die
/// Mail eines Skripts leer, in der Anzeige und in der Suche.
fn ist_untertyp(teil: &mail_parser::MessagePart<'_>, untertyp: &str) -> bool {
    let Some(typ) = teil.content_type() else {
        return untertyp == "plain";
    };
    typ.subtype()
        .is_some_and(|wert| wert.eq_ignore_ascii_case(untertyp))
}

pub(crate) fn adressen(liste: Option<mail_parser::AddressList<'_>>) -> Vec<Adresse> {
    let Some(liste) = liste else {
        return Vec::new();
    };

    // `mailboxes()` statt `iter()`: Eine Adressliste darf Gruppen enthalten
    // („Vertrieb: a@x, b@x;"), und `iter()` liefert die Gruppe als EINEN
    // Eintrag ohne Adresse. Die Empfänger darin fielen damit still weg.
    liste
        .mailboxes()
        .filter_map(|eintrag| {
            eintrag.address().map(|adresse| Adresse {
                name: eintrag.name().map(str::to_owned),
                adresse: adresse.to_owned(),
            })
        })
        .collect()
}

/// Was aus dem HTML entfernt wird, bevor es irgendwo landet.
///
/// Das ist der Riegel vor jeder Anzeige: Die gefährlichsten Elemente und
/// Attribute verschwinden schon beim Zerlegen, damit sie gar nicht erst in
/// die Datenbank kommen. Was in der Datenbank liegt, taucht sonst in einem
/// Jahr in einer Suche, einem Export oder einem Vorschautext wieder auf — an
/// einer Stelle, an die bei der Anzeige niemand gedacht hat.
///
/// Marken werden nach den Zuständen des HTML-Tokenizers gelesen (WHATWG
/// 13.2.5), nicht mit „bis zum ersten `>`“: Ein `>` in Anführungszeichen
/// beendet keine Marke, `/` trennt Attribute wie ein Leerzeichen, eine Marke
/// ohne Ende gilt nicht (#11524, Bug #1892). Wichtig ist, dass dieser Leser
/// an jeder Stelle dasselbe sieht wie der Browser, der das Ergebnis zeigt —
/// jede Abweichung ist eine Lücke. Deshalb fallen auch die Marken weg, hinter
/// denen ein Browser anders liest als hier: `<svg>` und `<math>` (dort ist
/// `<style>` kein Rohtext), `<noscript>` (mit Skripten Rohtext), `<xmp>`,
/// `<noembed>`, `<noframes>`, `<plaintext>`.
///
/// Kein Baum mit html5ever und Neuschreiben: Das schriebe jede Mail um
/// (Anführungszeichen, ergänzte `<html>`/`<body>`), und das Zurückschreiben
/// und erneute Zerlegen ist selbst eine bekannte Quelle für Lücken. So bleibt
/// jede Marke, an der nichts zu entfernen ist, Byte für Byte stehen.
pub(crate) fn bereinigen(html: &str) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        sauber.push_str(&rest[..start]);
        rest = &rest[start..];
        let bytes = rest.as_bytes();

        match bytes.get(1).copied() {
            // Kommentare fallen ganz weg: Ein Browser zeigt sie nicht, und
            // `<!--[if mso]>` gilt nur für Outlook unter Windows. Früher liefen
            // sie durch die Ereignis-Suche wie eine Marke bis zum ersten
            // `>` — „<!-- Outlook chokes on web fonts -->“ verlor dabei ab „ on“
            // alles samt dem `--`, der Kommentar blieb offen und verschluckte
            // die halbe Mail (#11523, Cerberus-Vorlagen). Wegwerfen ist die
            // sichere Richtung: Was fehlt, kann nichts ausführen.
            Some(b'!') if rest.starts_with("<!--") => {
                rest = &rest[kommentar_ende(rest)..];
            }
            // `<!DOCTYPE …>` und falsche Kommentare (`<!x`, `<![CDATA[`,
            // `<?x`, `</1`) enden für den Browser am ersten `>`, auch mitten in
            // Anführungszeichen. Nur der Doctype bleibt.
            Some(b'!' | b'?') => {
                let ende = rest.find('>').map(|stelle| stelle + 1);
                if let Some(ende) = ende
                    && bytes.len() >= 9
                    && bytes[2..9].eq_ignore_ascii_case(b"doctype")
                {
                    sauber.push_str(&rest[..ende]);
                }
                rest = &rest[ende.unwrap_or(rest.len())..];
            }
            Some(b'/') => match bytes.get(2).copied() {
                Some(zeichen) if zeichen.is_ascii_alphabetic() => {
                    rest = marke_bereinigen(rest, &mut sauber);
                }
                // `</>` übergeht der Browser.
                Some(b'>') => rest = &rest[3..],
                // `</` am Schluss ist Text.
                None => {
                    sauber.push_str("</");
                    rest = "";
                }
                Some(_) => {
                    let ende = rest.find('>').map_or(rest.len(), |stelle| stelle + 1);
                    rest = &rest[ende..];
                }
            },
            Some(zeichen) if zeichen.is_ascii_alphabetic() => {
                rest = marke_bereinigen(rest, &mut sauber);
            }
            // Ein einzelnes `<` ohne Element ist Text und darf stehen bleiben.
            _ => {
                sauber.push('<');
                rest = &rest[1..];
            }
        }
    }
    sauber.push_str(rest);
    sauber
}

/// Elemente, die samt Inhalt verschwinden. Ohne Schlussmarke wirft
/// `<script>` den ganzen Rest weg, die übrigen nur sich selbst.
const SAMT_INHALT: [&str; 6] = [
    "script", "iframe", "object", "frameset", "select", "textarea",
];

/// Leere Elemente, die eine fremde Adresse laden oder die Seite umlenken.
const LEER_UND_WEG: [&str; 5] = ["embed", "link", "meta", "base", "frame"];

/// Elemente, deren Marken wegfallen, deren Inhalt aber bleibt. Formulare:
/// Manche Vorlagen schliessen die ganze Mail in ein `<form>` ein; mit dem
/// Element verschwände der Text. Ein Feld oder Knopf in einer Mail dient nur
/// einem Zweck — etwas an einen Fremden zu schicken. Die übrigen sind die,
/// hinter denen ein Browser anders zerlegt als dieser Leser (siehe
/// [`bereinigen`]); ohne ihre Marke liest der Browser den Inhalt wie hier.
const NUR_MARKE: [&str; 10] = [
    "form",
    "input",
    "button",
    "svg",
    "math",
    "noscript",
    "xmp",
    "noembed",
    "noframes",
    "plaintext",
];

/// Elemente, deren Inhalt der Browser als Text liest, bis zur Schlussmarke.
/// Dort ist `<!--` kein Kommentar, sondern CSS-Text: Word und Outlook
/// wickeln ihr ganzes Stylesheet darin ein; fiele es als Kommentar weg,
/// verlöre die Mail jede Formatierung.
const ROHTEXT: [&str; 2] = ["style", "title"];

/// Eine Marke am Anfang von `rest` lesen, bereinigt an `sauber` hängen und
/// zurückgeben, was danach kommt.
fn marke_bereinigen<'a>(rest: &'a str, sauber: &mut String) -> &'a str {
    // Ohne `>` bis zum Schluss verwirft der Browser die Marke ganz.
    let Some(marke) = Marke::lesen(rest) else {
        return "";
    };
    let name = marke.name.to_ascii_lowercase();
    let danach = &rest[marke.ende..];

    if marke.schluss {
        if !(SAMT_INHALT.contains(&name.as_str())
            || LEER_UND_WEG.contains(&name.as_str())
            || NUR_MARKE.contains(&name.as_str()))
        {
            marke.schreiben(rest, sauber);
        }
        return danach;
    }

    if SAMT_INHALT.contains(&name.as_str()) {
        return match schlussmarke_finden(danach, &name) {
            Some(stelle) => {
                let schluss = &danach[stelle..];
                Marke::lesen(schluss).map_or("", |ende| &schluss[ende.ende..])
            }
            // Kein Schlusszeichen: Dann gehört der Rest zum Element. Lieber
            // zu viel wegwerfen als ein offenes `<script>` stehen lassen.
            None if name == "script" => "",
            None => danach,
        };
    }
    if LEER_UND_WEG.contains(&name.as_str()) || NUR_MARKE.contains(&name.as_str()) {
        return danach;
    }

    marke.schreiben(rest, sauber);
    if ROHTEXT.contains(&name.as_str()) {
        let stelle = schlussmarke_finden(danach, &name).unwrap_or(danach.len());
        sauber.push_str(&danach[..stelle]);
        return &danach[stelle..];
    }
    danach
}

/// Wo in `text` die Schlussmarke `</name` steht, so wie der Tokenizer sie
/// erkennt: Gross und klein gleich, danach Leerraum, `/` oder `>`.
fn schlussmarke_finden(text: &str, name: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let laenge = name.len();
    let mut ab = 0;
    while let Some(fund) = text[ab..].find("</") {
        let stelle = ab + fund;
        let nach = stelle + 2 + laenge;
        if bytes.len() > nach
            && bytes[stelle + 2..nach].eq_ignore_ascii_case(name.as_bytes())
            && (ist_leerraum(bytes[nach]) || bytes[nach] == b'/' || bytes[nach] == b'>')
        {
            return Some(stelle);
        }
        ab = stelle + 2;
    }
    None
}

/// Leerraum zwischen Attributen: Tab, Zeilenvorschub, Seitenvorschub,
/// Leerzeichen — und Wagenrücklauf, den der Browser vorher in einen
/// Zeilenvorschub verwandelt. Der senkrechte Tab gehört nicht dazu.
fn ist_leerraum(zeichen: u8) -> bool {
    matches!(zeichen, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

/// Eine gelesene Marke: Stellen in der Eingabe, nichts kopiert. Alle
/// Trennzeichen sind ASCII, deshalb liegt jede Stelle auf einer
/// Zeichengrenze.
struct Marke<'a> {
    schluss: bool,
    name: &'a str,
    /// Hinter dem Namen, vor dem ersten Attribut.
    name_ende: usize,
    attribute: Vec<Attribut<'a>>,
    /// Hinter dem `>`.
    ende: usize,
}

struct Attribut<'a> {
    name: &'a str,
    /// Der Wert, wie er in der Quelle steht (Entities nicht aufgelöst).
    wert: Option<&'a str>,
    von: usize,
    bis: usize,
}

impl<'a> Marke<'a> {
    /// Liest die Marke am Anfang von `text` (`<a…` oder `</a…`). `None`,
    /// wenn sie vor dem Schluss des Textes nicht endet.
    fn lesen(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
        let schluss = bytes.get(1) == Some(&b'/');
        let name_anfang = if schluss { 2 } else { 1 };
        let mut stelle = name_anfang;
        while stelle < bytes.len()
            && !ist_leerraum(bytes[stelle])
            && bytes[stelle] != b'/'
            && bytes[stelle] != b'>'
        {
            stelle += 1;
        }
        let name = &text[name_anfang..stelle];
        let name_ende = stelle;
        let mut attribute = Vec::new();

        loop {
            // Vor einem Attributnamen: `/` ohne folgendes `>` trennt wie
            // ein Leerzeichen.
            while stelle < bytes.len() && (ist_leerraum(bytes[stelle]) || bytes[stelle] == b'/') {
                stelle += 1;
            }
            match bytes.get(stelle) {
                None => return None,
                Some(b'>') => {
                    return Some(Marke {
                        schluss,
                        name,
                        name_ende,
                        attribute,
                        ende: stelle + 1,
                    });
                }
                Some(_) => {}
            }

            // Der Attributname: Das erste Zeichen gehört immer dazu, auch
            // ein `=`; `"`, `'` und `<` gehören ebenfalls zum Namen.
            let von = stelle;
            stelle += 1;
            while stelle < bytes.len()
                && !ist_leerraum(bytes[stelle])
                && !matches!(bytes[stelle], b'/' | b'>' | b'=')
            {
                stelle += 1;
            }
            let attributname = &text[von..stelle];
            let name_bis = stelle;

            let mut lauf = stelle;
            while lauf < bytes.len() && ist_leerraum(bytes[lauf]) {
                lauf += 1;
            }
            if bytes.get(lauf) != Some(&b'=') {
                attribute.push(Attribut {
                    name: attributname,
                    wert: None,
                    von,
                    bis: name_bis,
                });
                continue;
            }
            lauf += 1;
            while lauf < bytes.len() && ist_leerraum(bytes[lauf]) {
                lauf += 1;
            }
            match bytes.get(lauf).copied() {
                None => return None,
                Some(zeichen @ (b'"' | b'\'')) => {
                    let ende = lauf + 1 + text[lauf + 1..].find(zeichen as char)?;
                    attribute.push(Attribut {
                        name: attributname,
                        wert: Some(&text[lauf + 1..ende]),
                        von,
                        bis: ende + 1,
                    });
                    stelle = ende + 1;
                }
                // `a=>`: Der Wert fehlt, die Marke endet.
                Some(b'>') => {
                    attribute.push(Attribut {
                        name: attributname,
                        wert: Some(""),
                        von,
                        bis: name_bis,
                    });
                    stelle = lauf;
                }
                Some(_) => {
                    let mut ende = lauf;
                    while ende < bytes.len() && !ist_leerraum(bytes[ende]) && bytes[ende] != b'>' {
                        ende += 1;
                    }
                    attribute.push(Attribut {
                        name: attributname,
                        wert: Some(&text[lauf..ende]),
                        von,
                        bis: ende,
                    });
                    stelle = ende;
                }
            }
        }
    }

    /// Die Marke ohne gefährliche Attribute an `sauber` hängen. Fällt keins
    /// weg, steht sie unverändert da.
    fn schreiben(&self, text: &str, sauber: &mut String) {
        let bleibt: Vec<bool> = self.attribute.iter().map(Attribut::ist_harmlos).collect();
        if bleibt.iter().all(|&ja| ja) {
            sauber.push_str(&text[..self.ende]);
            return;
        }
        sauber.push_str(&text[..self.name_ende]);
        for (attribut, _) in self.attribute.iter().zip(&bleibt).filter(|(_, ja)| **ja) {
            sauber.push(' ');
            sauber.push_str(&text[attribut.von..attribut.bis]);
        }
        sauber.push('>');
    }
}

impl Attribut<'_> {
    fn ist_harmlos(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        // `onclick`, `onerror`, `onload` … — der Browser schreibt den Namen
        // klein, also hier auch.
        if name.starts_with("on") {
            return false;
        }
        let Some(wert) = self.wert else {
            return true;
        };
        let schema = adress_schema(wert);
        if ["javascript", "vbscript", "livescript"].contains(&schema.as_str()) {
            return false;
        }
        // `data:text/html` als Ziel eines Verweises öffnet eine Seite mit
        // Skript. Bilder mit `data:` bleiben.
        !(name == "href" && schema == "data")
    }
}

/// Das Schema einer Adresse, so wie der Browser es sieht: Entities
/// aufgelöst (`&#106;`, `&colon;`, `&Tab;` …), Tab und Zeilenumbruch
/// überall entfernt, Steuerzeichen und Leerzeichen am Anfang weg, klein
/// geschrieben. Leer, wenn es keins gibt. Im Zweifel wird eher zu viel
/// aufgelöst — das kostet höchstens ein harmloses Attribut.
fn adress_schema(wert: &str) -> String {
    let mut schema = String::new();
    let mut zeichen = wert.char_indices().peekable();
    let mut angefangen = false;

    while let Some((stelle, mut eines)) = zeichen.next() {
        if eines == '&'
            && let Some((aufgeloest, laenge)) = entitaet_lesen(&wert[stelle..])
        {
            eines = aufgeloest;
            // Das `&` ist schon gelesen.
            for _ in 1..laenge {
                zeichen.next();
            }
        }
        match eines {
            '\t' | '\n' | '\r' => continue,
            _ if !angefangen && eines <= ' ' => continue,
            ':' => return schema.to_ascii_lowercase(),
            _ if eines.is_ascii_alphanumeric() || matches!(eines, '+' | '-' | '.') => {
                angefangen = true;
                schema.push(eines);
            }
            _ => return String::new(),
        }
        // Längere Schemata gibt es nicht; das spart die Arbeit bei langen
        // Werten wie `style`.
        if schema.len() > 32 {
            return String::new();
        }
    }
    String::new()
}

/// Liest eine Entity am Anfang von `text` (`&#106;`, `&#x6A`, `&colon;` …)
/// und gibt das Zeichen und die Zahl der gelesenen Zeichen zurück. Nur die,
/// aus denen ein Schema entstehen kann; das Semikolon darf fehlen.
fn entitaet_lesen(text: &str) -> Option<(char, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(1) == Some(&b'#') {
        let hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        let anfang = if hex { 3 } else { 2 };
        let mut ende = anfang;
        while ende < bytes.len()
            && (if hex {
                bytes[ende].is_ascii_hexdigit()
            } else {
                bytes[ende].is_ascii_digit()
            })
        {
            ende += 1;
        }
        if ende == anfang {
            return None;
        }
        let ziffern = text[anfang..ende].trim_start_matches('0');
        // Mehr als acht Ziffern sind ohnehin kein gültiges Zeichen.
        let zeichen = (ziffern.len() <= 8)
            .then(|| u32::from_str_radix(ziffern, if hex { 16 } else { 10 }).unwrap_or(0))
            .and_then(char::from_u32)
            .unwrap_or('\u{fffd}');
        let laenge = ende + usize::from(bytes.get(ende) == Some(&b';'));
        return Some((zeichen, laenge));
    }
    for (name, zeichen) in [("colon", ':'), ("tab", '\t'), ("newline", '\n')] {
        if bytes.len() > name.len() && bytes[1..=name.len()].eq_ignore_ascii_case(name.as_bytes()) {
            let ende = 1 + name.len();
            return Some((zeichen, ende + usize::from(bytes.get(ende) == Some(&b';'))));
        }
    }
    None
}

/// Wo ein Kommentar endet, der am Anfang von `rest` beginnt — nach den
/// Regeln des HTML-Tokenizers, damit nichts als Kommentar wegfällt, was ein
/// Browser schon wieder als Markup liest, und umgekehrt: `<!-->` und
/// `<!--->` sind sofort zu Ende, sonst das erste `-->` oder `--!>`. Ohne
/// Ende reicht der Kommentar bis zum Schluss des Dokuments.
fn kommentar_ende(rest: &str) -> usize {
    let nach = &rest[4..];
    if nach.starts_with('>') {
        return 5;
    }
    if nach.starts_with("->") {
        return 6;
    }
    let regulaer = nach.find("-->").map(|stelle| stelle + 3);
    let mit_ausrufe = nach.find("--!>").map(|stelle| stelle + 4);
    let frueher = match (regulaer, mit_ausrufe) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    frueher.map_or(rest.len(), |ende| 4 + ende)
}

/// Aus HTML einen lesbaren Text gewinnen.
///
/// Notnagel für Nachrichten, die **nur** HTML mitbringen — und das sind
/// mehr, als man denkt: Fast jeder Newsletter und jede Software, die Mails
/// aus Vorlagen baut, lässt den Textteil weg. Ohne diesen Weg bliebe die
/// Anzeige dort leer.
pub fn text_aus_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 2);
    let mut in_marke = false;
    let mut letzter_war_leer = true;

    for zeichen in html.chars() {
        match zeichen {
            '<' => in_marke = true,
            '>' => {
                in_marke = false;
                // Eine Marke trennt Wörter — ohne das klebt „EndeAnfang"
                // zusammen.
                if !letzter_war_leer {
                    text.push(' ');
                    letzter_war_leer = true;
                }
            }
            _ if in_marke => {}
            zeichen if zeichen.is_whitespace() => {
                if !letzter_war_leer {
                    text.push(' ');
                    letzter_war_leer = true;
                }
            }
            zeichen => {
                text.push(zeichen);
                letzter_war_leer = false;
            }
        }
    }

    entitaeten(text.trim())
}

fn entitaeten(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Baut den Körper für die Anzeige.
pub fn als_koerper(text: Option<String>, html: Option<String>) -> Koerper {
    match (text, html) {
        // Liegt beides vor (multipart/alternative), gewinnt das HTML: Der
        // Textteil ist dort oft eine lieblose Kurzfassung. Der Ersatztext
        // wird trotzdem aus dem HTML gewonnen und nicht aus dem Textteil —
        // sonst zeigen zwei Oberflächen zwei verschiedene Inhalte.
        (_, Some(html)) => {
            // Noch einmal bereinigen, obwohl es beim Zerlegen schon geschah:
            // Was vor einer Verschärfung des Bereinigers in die Datenbank
            // kam, liegt dort in der alten Fassung. Doppelt bereinigen
            // ändert sauberes HTML nicht.
            let html = bereinigen(&html);
            let dokument = crate::dokument::aus_html(&html);
            // Der Ersatztext kommt aus dem DOKUMENT, nicht aus dem HTML:
            // Sonst zeigen Vorschau und geöffnete Mail zwei verschiedene
            // Inhalte, und niemand weiss, welcher stimmt.
            let text_ersatz = dokument.als_text();
            Koerper::Html {
                dokument,
                text_ersatz,
                html,
            }
        }
        (Some(text), None) => Koerper::Text { inhalt: text },
        (None, None) => Koerper::Text {
            inhalt: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skripte_verschwinden_samt_inhalt() {
        let roh = r#"<p>Hallo</p><script>alert('x')</script><p>Welt</p>"#;
        let sauber = bereinigen(roh);
        assert!(!sauber.to_lowercase().contains("script"), "{sauber}");
        assert!(
            !sauber.contains("alert"),
            "der Inhalt blieb stehen: {sauber}"
        );
        assert!(sauber.contains("Hallo") && sauber.contains("Welt"));
    }

    #[test]
    fn ein_unabgeschlossenes_skript_frisst_den_rest() {
        // Ohne Schlusszeichen ist nicht entscheidbar, wo das Skript endet.
        // Dann lieber den Rest wegwerfen, als ein offenes <script> stehen
        // zu lassen.
        let sauber = bereinigen("<p>Hallo</p><script>alert('x')");
        assert!(!sauber.contains("alert"), "{sauber}");
        assert!(sauber.contains("Hallo"));
    }

    #[test]
    fn rahmen_und_fremde_einbindungen_fliegen_raus() {
        for boese in [
            "<iframe src='https://fremd.de/zaehler'></iframe>",
            "<object data='x.swf'></object>",
            "<embed src='x'>",
            "<link rel='stylesheet' href='https://fremd.de/a.css'>",
            "<base href='https://fremd.de/'>",
            "<meta http-equiv='refresh' content='0;url=https://fremd.de'>",
        ] {
            let sauber = bereinigen(&format!("<p>Text</p>{boese}"));
            assert!(
                !sauber.to_lowercase().contains("fremd.de") && !sauber.contains("swf"),
                "blieb stehen: {boese} → {sauber}"
            );
            assert!(sauber.contains("Text"));
        }
    }

    #[test]
    fn formulare_verlieren_ihre_marken_aber_nicht_den_text() {
        let sauber = bereinigen(
            r#"<form action="https://fremd.de/abschicken" method="post"><p>Ihre Meinung</p><input type="text" name="x"><textarea>vorbelegt</textarea><select><option>a</option></select><button type="submit">Senden</button></form>"#,
        );
        let klein = sauber.to_lowercase();
        for weg in [
            "<form",
            "</form",
            "<input",
            "<textarea",
            "<select",
            "<button",
            "fremd.de",
            "vorbelegt",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        assert!(
            sauber.contains("Ihre Meinung") && sauber.contains("Senden"),
            "{sauber}"
        );
        // Bereinigen ist idempotent: Der Kern bereinigt beim Lesen noch
        // einmal, und sauberes HTML darf sich dabei nicht ändern.
        assert_eq!(bereinigen(&sauber), sauber);
    }

    #[test]
    fn das_html_im_koerper_ist_bereinigt() {
        // Auch HTML, das vor einer Verschärfung in die Datenbank kam.
        let koerper = als_koerper(
            None,
            Some(r#"<p>Hallo</p><form action="https://fremd.de"><input name="a"></form><script>x()</script>"#.to_owned()),
        );
        match koerper {
            Koerper::Html { html, .. } => {
                assert!(html.contains("Hallo"));
                for weg in ["<form", "<input", "<script", "fremd.de"] {
                    assert!(!html.contains(weg), "{weg}: {html}");
                }
            }
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }

    #[test]
    fn ereignis_attribute_werden_entfernt() {
        let sauber = bereinigen(r#"<img src="bild.png" onerror="stehlen()" alt="x">"#);
        assert!(!sauber.to_lowercase().contains("onerror"), "{sauber}");
        assert!(!sauber.contains("stehlen"), "{sauber}");
        // Der Rest der Marke bleibt — das Bild selbst ist nicht das Problem.
        assert!(
            sauber.contains("bild.png") && sauber.contains("alt="),
            "{sauber}"
        );
    }

    #[test]
    fn javascript_adressen_werden_entschaerft() {
        let sauber = bereinigen(r#"<a href="javascript:boese()">klick</a>"#);
        assert!(!sauber.contains("javascript:"), "{sauber}");
        assert!(sauber.contains("klick"));
    }

    /// #11523: Ein Kommentar mit „ on“ darin verlor sein `-->` und
    /// verschluckte alles bis zum nächsten Kommentarende (Cerberus-Vorlage:
    /// „Desktop Outlook chokes on web font references …“).
    #[test]
    fn kommentar_mit_on_verschluckt_nichts() {
        let roh = "<p>Davor</p><!-- Outlook chokes on web fonts --><p>Mitte</p><!-- zweiter --><p>Danach</p>";
        let sauber = bereinigen(roh);
        assert!(!sauber.contains("<!--"), "{sauber}");
        let text = crate::dokument::aus_html(&sauber).als_text();
        for teil in ["Davor", "Mitte", "Danach"] {
            assert!(text.contains(teil), "{teil} fehlt in {text:?}");
        }
    }

    /// Endet ein Kommentar für den Browser früher als gedacht, darf nichts
    /// dahinter als harmloser Kommentar durchrutschen.
    #[test]
    fn kommentare_enden_wie_im_browser() {
        for roh in [
            "<!--><script>alert(1)</script>-->",
            "<!---><script>alert(1)</script>-->",
            "<!-- x --!><script>alert(1)</script>-->",
        ] {
            let sauber = bereinigen(roh);
            assert!(!sauber.contains("alert"), "{roh} → {sauber}");
        }
        // Bedingte Kommentare: der Teil für alle ausser Outlook bleibt.
        let sauber = bereinigen(
            "<!--[if mso]><p>nur Outlook</p><![endif]--><!--[if !mso]><!--><p>alle</p><!--<![endif]-->",
        );
        assert_eq!(sauber, "<p>alle</p>");
    }

    /// Word und Outlook wickeln ihr Stylesheet in `<!-- … -->`. Dort ist es
    /// CSS, kein Kommentar — und „ only“ ist kein Ereignis-Attribut.
    #[test]
    fn stylesheet_im_kommentar_bleibt() {
        let roh = "<style><!--\n@media only screen and (max-width:600px) { p { margin:0 } }\np.MsoNormal { font-family:Calibri }\n--></style><p class=MsoNormal>Text</p>";
        let sauber = bereinigen(roh);
        assert_eq!(sauber, roh);
        // Nach dem Stylesheet gilt wieder: Kommentare fallen weg.
        let sauber = bereinigen(&format!("{roh}<!-- weg -->"));
        assert_eq!(sauber, roh);
    }

    /// Ein offenes `<!--` im Stylesheet darf das Ende des Stylesheets nicht
    /// verdecken: Hinter `</style>` wird wieder bereinigt, auch bei Marken
    /// in Grossbuchstaben.
    #[test]
    fn offener_kommentar_im_stylesheet_schuetzt_keine_ereignisse() {
        for stil in ["style", "STYLE", "Style"] {
            let roh = format!("<{stil}><!-- </{stil}><img src=x onerror=alert(1)><p>x</p>");
            let sauber = bereinigen(&roh);
            assert!(
                !sauber.to_ascii_lowercase().contains("onerror"),
                "{stil}: {sauber}"
            );
            assert!(sauber.contains("<p>x</p>"), "{stil}: {sauber}");
        }
    }

    #[test]
    fn gewoehnliches_html_bleibt_unangetastet() {
        // Der wichtigere Prüfpunkt: Ein Bereiniger, der zu viel wegnimmt,
        // macht Newsletter unlesbar — und das fällt niemandem als
        // Sicherheitsmassnahme auf, sondern als kaputte Anzeige.
        let roh = r#"<table width="100%"><tr><td style="color:#333">Angebot <b>1147</b></td></tr></table>"#;
        assert_eq!(bereinigen(roh), roh);
    }

    /// #11524 / Bug #1892: Ein `>` in einem Attributwert beendet die Marke
    /// nicht. Der alte Bereiniger schnitt dort ab und liess `onclick` stehen.
    #[test]
    fn spitze_klammer_in_anfuehrungszeichen_beendet_die_marke_nicht() {
        let sauber = bereinigen(r#"<a title="x>y" onclick="boese()">k</a>"#);
        assert!(!sauber.to_ascii_lowercase().contains("onclick"), "{sauber}");
        assert_eq!(sauber, r#"<a title="x>y">k</a>"#);
    }

    /// Was ein Browser aus dem bereinigten HTML macht: html5ever zerlegt es
    /// wie ein Browser, einmal mit und einmal ohne Skripte (mit Skripten
    /// ist `<noscript>` Rohtext, ohne nicht). Gezählt wird alles, was etwas
    /// ausführen könnte.
    fn ausfuehrbares(html: &str) -> Vec<String> {
        use html5ever::tendril::TendrilSink;
        use markup5ever_rcdom::{Handle, NodeData, RcDom};

        fn ist_ausfuehrbare_adresse(wert: &str) -> bool {
            let ohne: String = wert
                .chars()
                .filter(|zeichen| !matches!(zeichen, '\t' | '\n' | '\r'))
                .collect();
            let ohne = ohne
                .trim_start_matches(|zeichen: char| zeichen <= ' ')
                .to_ascii_lowercase();
            ["javascript:", "vbscript:", "livescript:"]
                .iter()
                .any(|schema| ohne.starts_with(schema))
        }

        fn ablaufen(knoten: &Handle, funde: &mut Vec<String>) {
            if let NodeData::Element {
                name,
                attrs,
                template_contents,
                ..
            } = &knoten.data
            {
                let element = name.local.to_ascii_lowercase().to_string();
                if &*name.ns != "http://www.w3.org/1999/xhtml" {
                    funde.push(format!("fremder Namensraum: {element}"));
                }
                if [
                    "script", "iframe", "object", "embed", "frame", "frameset", "base", "meta",
                    "link", "form", "input", "button", "textarea", "select", "svg", "math",
                ]
                .contains(&element.as_str())
                {
                    funde.push(format!("Element {element}"));
                }
                for attribut in attrs.borrow().iter() {
                    let attributname = attribut.name.local.to_ascii_lowercase().to_string();
                    if attributname.starts_with("on") {
                        funde.push(format!("{element} {attributname}={}", attribut.value));
                    }
                    if ist_ausfuehrbare_adresse(&attribut.value) {
                        funde.push(format!("{element} {attributname}={}", attribut.value));
                    }
                    if &*attributname == "href" && attribut.value.trim_start().starts_with("data:")
                    {
                        funde.push(format!("{element} href={}", attribut.value));
                    }
                }
                if let Some(inhalt) = template_contents.borrow().as_ref() {
                    ablaufen(inhalt, funde);
                }
            }
            for kind in knoten.children.borrow().iter() {
                ablaufen(kind, funde);
            }
        }

        let mut funde = Vec::new();
        for skripte in [false, true] {
            let einstellungen = html5ever::ParseOpts {
                tree_builder: html5ever::tree_builder::TreeBuilderOpts {
                    scripting_enabled: skripte,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dom = html5ever::parse_document(RcDom::default(), einstellungen)
                .from_utf8()
                .read_from(&mut html.as_bytes())
                .expect("aus dem Speicher lesen schlägt nicht fehl");
            ablaufen(&dom.document, &mut funde);
        }
        funde
    }

    /// Angriffe auf den Marken-Leser: Anführungszeichen, Trenner,
    /// Schreibweisen, Entities, Rohtext-Elemente, Kommentare, unbeendete
    /// Marken. Nach dem Bereinigen darf ein Browser darin nichts finden,
    /// das ausgeführt werden kann.
    #[test]
    fn angriffe_auf_den_markenleser_bleiben_wirkungslos() {
        let angriffe = [
            // `>` und `<` in Werten
            r#"<a title="x>y" onclick="boese()">k</a>"#,
            r#"<a title='x>y' onclick='boese()'>k</a>"#,
            r#"<a title=x>y onclick=boese()>k</a>"#,
            r#"<a title="x<y" onclick="boese()">k</a>"#,
            r#"<a title='x<y' onclick='boese()'>k</a>"#,
            r#"<a title=x<y onclick=boese()>k</a>"#,
            r#"<a title="a>b" href="https://ok.de" onmouseover='c' onfocus=d>k</a>"#,
            r#"<img alt="1 > 0" src="x" onerror="boese()">"#,
            // ohne Wert, Grossschreibung, `/` als Trenner
            r#"<img src=x onerror>"#,
            r#"<IMG SRC=x ONERROR=boese()>"#,
            r#"<img src=x OnErRoR=boese()>"#,
            r#"<img/onerror=boese() src=x>"#,
            r#"<img src="x"/onerror=boese()>"#,
            r#"<img src="x"onerror="boese()">"#,
            r#"<a onclick="boese()"href="https://ok.de">k</a>"#,
            r#"<a on/click=x onclick=boese()>k</a>"#,
            "<img\tsrc=x\tonerror=boese()>",
            "<img\nsrc=x\nonerror=boese()>",
            "<img\rsrc=x\ronerror=boese()>",
            "<img\x0csrc=x\x0conerror=boese()>",
            "<img src=x\x0bonerror=boese()>",
            "<img src=x onerror\n=\n\"boese()\">",
            // javascript: mit Entities, Leerzeichen, Schreibweisen
            r#"<a href="javascript:boese()">k</a>"#,
            r#"<a href="JaVaScRiPt:boese()">k</a>"#,
            r#"<a href=" javascript:boese()">k</a>"#,
            "<a href=\"\x01javascript:boese()\">k</a>",
            "<a href=\"java\tscript:boese()\">k</a>",
            "<a href=\"java\nscript:boese()\">k</a>",
            r#"<a href="java&#x09;script:boese()">k</a>"#,
            r#"<a href="java&Tab;script:boese()">k</a>"#,
            r#"<a href="java&NewLine;script:boese()">k</a>"#,
            r#"<a href="&#106;avascript:boese()">k</a>"#,
            r#"<a href="&#x6A;avascript:boese()">k</a>"#,
            r#"<a href="&#X6a;avascript:boese()">k</a>"#,
            r#"<a href="&#0000106avascript:boese()">k</a>"#,
            r#"<a href="javascript&colon;boese()">k</a>"#,
            r#"<a href="javascript&#58;boese()">k</a>"#,
            r#"<a href="javascript&#x3a;boese()">k</a>"#,
            r#"<a href=javascript:boese()>k</a>"#,
            r#"<a href="vbscript:boese()">k</a>"#,
            r#"<a href="data:text/html,<script>boese()</script>">k</a>"#,
            r##"<a href="#" HREF="javascript:boese()">k</a>"##,
            r#"<a title="x>y" href="javascript:boese()">k</a>"#,
            // SVG und MathML: dort ist <style> kein Rohtext
            r#"<svg onload=boese()>"#,
            r#"<svg/onload=boese()>"#,
            r#"<svg><script>boese()</script></svg>"#,
            r#"<svg><style><img src=x onerror=boese()></style></svg>"#,
            r#"<svg><a xlink:href="javascript:boese()"><text>k</text></a></svg>"#,
            r#"<math><mtext><table><mglyph><style><img src=x onerror=boese()>"#,
            r#"<math><mi xlink:href="javascript:boese()">k</mi></math>"#,
            // verschachtelte und verstellte Skripte
            r#"<scr<script>ipt>boese()</script>"#,
            r#"<scr<script>ipt>boese()</scr</script>ipt>"#,
            r#"<script>boese()</script ><p>x</p>"#,
            r#"<SCRIPT>boese()</SCRIPT>"#,
            r#"<script title=">">boese()</script>"#,
            r#"<script><!--<script></script><img src=x onerror=boese()>--></script>"#,
            "<p>\u{130}\u{130}\u{130}</p><script>boese()</script><img src=x onerror=boese()>",
            // unbeendete Marke am Ende
            r#"<p>a</p><img src=x onerror=boese()"#,
            r#"<p>a</p><img src=x onerror="boese()"#,
            r#"<p>a</p><a title="x>y" onclick=boese()"#,
            r#"<p>a</p><a href="javascript:boese()"#,
            // <style>, <title> und Kommentare
            r#"<style><!-- </style><img src=x onerror=boese()>"#,
            r#"<style>a{}</style ><img src=x onerror=boese()>"#,
            r#"<style>/*</style>*/<img src=x onerror=boese()></style>"#,
            r#"<style>a[title="</style><img src=x onerror=boese()>"]{}</style>"#,
            r#"<style><img src=x onerror=boese()></style>"#,
            r#"<STYLE><!--</STYLE><img src=x onerror=boese()>-->"#,
            r#"<title><p title="</title><img src=x onerror=boese()>"></title>"#,
            r#"<!-- <img src=x onerror=boese()> -->"#,
            r#"<!--><img src=x onerror=boese()>-->"#,
            r#"<!-- a --!><img src=x onerror=boese()>-->"#,
            r#"<!-- a -- ><img src=x onerror=boese()>-->"#,
            r#"<!--[if mso]><img src=x onerror=boese()><![endif]-->"#,
            r#"<![endif]--><img src=x onerror=boese()>"#,
            // Falsche Kommentare enden am ersten `>`, auch in Anführungszeichen
            r#"<!x title="><img src=x onerror=boese()>">"#,
            r#"<?x title="><img src=x onerror=boese()>">"#,
            r#"</1 title="><img src=x onerror=boese()>">"#,
            r#"<![CDATA[><img src=x onerror=boese()>]]>"#,
            r#"<!DOCTYPE html title="><img src=x onerror=boese()>">"#,
            r#"</a title="><img src=x onerror=boese()>">"#,
            r#"</a onclick=boese()>"#,
            // Rohtext-Elemente, die ein Browser anders liest
            r#"<noscript><p title="</noscript><img src=x onerror=boese()>"></noscript>"#,
            r#"<xmp><p title="</xmp><img src=x onerror=boese()>"></xmp>"#,
            r#"<noembed><p title="</noembed><img src=x onerror=boese()>"></noembed>"#,
            r#"<noframes><p title="</noframes><img src=x onerror=boese()>"></noframes>"#,
            r#"<iframe><p title="</iframe><img src=x onerror=boese()>"></iframe>"#,
            r#"<textarea><p title="</textarea><img src=x onerror=boese()>"></textarea>"#,
            r#"<plaintext><img src=x onerror=boese()>"#,
            r#"<template><img src=x onerror=boese()></template>"#,
            // Formulare und Einbindungen mit `>` in Werten
            r#"<form action="javascript:boese()"><button formaction="x>y" onclick=boese()>k</button></form>"#,
            r#"<input title=">" onfocus=boese() autofocus>"#,
            r#"<iframe title=">" src="javascript:boese()"></iframe>"#,
            r#"<object data="javascript:boese()"></object>"#,
            r#"<embed title=">" src="javascript:boese()">"#,
            r#"<meta title=">" http-equiv="refresh" content="0;url=javascript:boese()">"#,
            r#"<details open ontoggle=boese()>"#,
            r#"<a =onclick=boese()>k</a>"#,
        ];
        let mut fehler = Vec::new();
        for roh in angriffe {
            let sauber = bereinigen(roh);
            let funde = ausfuehrbares(&sauber);
            if !funde.is_empty() {
                fehler.push(format!("{roh:?}\n  → {sauber:?}\n  → {funde:?}"));
            }
            // Bereinigen ist idempotent: Der Kern bereinigt beim Lesen noch
            // einmal, und sauberes HTML darf sich dabei nicht ändern.
            if bereinigen(&sauber) != sauber {
                fehler.push(format!("nicht idempotent: {roh:?} → {sauber:?}"));
            }
        }
        assert!(fehler.is_empty(), "{}", fehler.join("\n"));
    }

    /// Die andere Hälfte: Was nichts ausführen kann, bleibt Byte für Byte,
    /// auch mit `>`, `<` und Anführungszeichen in Werten.
    #[test]
    fn harmlose_marken_bleiben_bytegleich() {
        for roh in [
            r#"<a title="x>y" href="https://beispiel.de/?a=1&amp;b=2">k</a>"#,
            r#"<a title='x<y' href='mailto:a@beispiel.de'>k</a>"#,
            r#"<p class=MsoNormal style='margin:0cm;font-family:"Calibri",sans-serif'>Text<o:p></o:p></p>"#,
            r#"<img src="cid:image001.png@01D" alt="Logo > Text" width=100 height="40" border=0>"#,
            r##"<a href="#oben">hoch</a> <a href="/relativ">r</a> <a href="tel:+49301234">t</a>"##,
            r#"<td valign="top"
    style="padding:0 10px"
    class="spalte">a</td>"#,
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\"><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Rechnung &amp; Lieferung</title><style type=\"text/css\">a[title=\"<b>\"] > b { color: red }</style></head><body><p>a < b, 3>2</p><br/><hr /></body></html>",
            "<p>Preis: 5 < 7 &lt; 9</p><p>x<3</p>",
            r#"<a title="Anmeldung onclick" href="https://online.de">on</a>"#,
            r#"<div data-only="1" class="online">online</div>"#,
        ] {
            assert_eq!(bereinigen(roh), roh);
        }
    }

    /// Eine Marke ohne `>` verwirft der Browser am Schluss des Dokuments —
    /// aber das bereinigte HTML bleibt nicht immer am Schluss: Ein Zitat in
    /// der Antwort oder eine Signatur dahinter schliesst die offene Marke,
    /// und ihr `onerror` gälte.
    #[test]
    fn eine_unbeendete_marke_verschwindet() {
        for roh in [
            r#"<p>a</p><img src=x onerror=boese()"#,
            r#"<p>a</p><img src=x onerror="boese()"#,
            r#"<p>a</p><a title="x>y" onclick=boese()"#,
        ] {
            let sauber = bereinigen(roh);
            assert_eq!(sauber, "<p>a</p>", "{roh}");
            for dahinter in [">", "\">", "<p>Zitat</p>"] {
                let zusammen = format!("{sauber}{dahinter}");
                assert!(ausfuehrbares(&zusammen).is_empty(), "{zusammen}");
            }
        }
    }

    #[test]
    fn aus_html_wird_lesbarer_text() {
        let text = text_aus_html("<p>Guten Tag,</p><p>anbei das <b>Angebot</b>.</p>");
        assert_eq!(text, "Guten Tag, anbei das Angebot .");
    }

    #[test]
    fn entitaeten_werden_aufgeloest() {
        assert_eq!(
            text_aus_html("<p>M&uuml;ller &amp; S&ouml;hne</p>").contains("&amp;"),
            false
        );
        assert!(text_aus_html("<p>a &lt; b</p>").contains("a < b"));
    }

    #[test]
    fn eine_reine_textmail_bleibt_text_und_behaelt_ihre_absaetze() {
        // Der Fehler, der im Fenster sichtbar war: mail-parser rechnet
        // Textteile in HTML um, wenn man `html_bodies()` fragt. Wer das für
        // echtes HTML hält, macht daraus wieder Text — und dabei werden aus
        // Absätzen Leerzeichen.
        let roh = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nGuten Tag,\r\n\r\nkoennen Sie das anpassen?\r\n\r\nViele Gruesse\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");

        assert!(
            zerlegung.html.is_none(),
            "erzeugtes HTML als echtes genommen"
        );
        let text = zerlegung.text.expect("Textteil");
        assert!(
            text.contains("\n\n") || text.matches('\n').count() >= 2,
            "die Absätze sind weg: {text:?}"
        );

        match als_koerper(Some(text), None) {
            Koerper::Text { inhalt } => assert!(inhalt.contains("Guten Tag")),
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }

    #[test]
    fn ohne_content_type_ist_es_eine_textmail() {
        // RFC 2045, 5.2: Fehlt die Kopfzeile, gilt text/plain in US-ASCII.
        // So schreiben cron, alte Geräte und viele Skripte.
        for roh in [
            "From: a@x\r\nSubject: x\r\n\r\nHallo Ziegel\r\n",
            // Ein Teil ganz ohne eigene Kopfzeilen.
            "From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\n\r\nHallo Ziegel\r\n--g--\r\n",
        ] {
            let zerlegung = zerlegen(roh.as_bytes(), "n1").expect("zerlegbar");
            assert!(zerlegung.html.is_none(), "erzeugtes HTML: {roh}");
            assert!(
                zerlegung
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Hallo Ziegel")),
                "kein Text: {roh}"
            );
            assert!(zerlegung.anhaenge.is_empty(), "als Anhang gezählt: {roh}");
            let (_, index) = crate::suche::indextext(&zerlegung);
            assert!(index.contains("Ziegel"), "nicht im Suchindex: {roh}");
        }
    }

    #[test]
    fn text_ohne_untertyp_ist_eine_textmail() {
        // #1850: `Content-Type: text` ist ungültig und gilt nach RFC 2045,
        // 5.2 als text/plain. mail-parser legt den Teil als Anhang ab.
        for roh in [
            "From: a@x\r\nContent-Type: text\r\n\r\nHallo Ziegel\r\n",
            "From: a@x\r\nContent-Type: TEXT; charset=utf-8\r\n\r\nHallo Ziegel \u{fc}ber\r\n",
            "From: a@x\r\nContent-Type: kaputt\r\n\r\nHallo Ziegel\r\n",
        ] {
            let zerlegung = zerlegen(roh.as_bytes(), "n1").expect("zerlegbar");
            let text = zerlegung.text.as_deref().unwrap_or_default();
            assert!(text.contains("Hallo Ziegel"), "kein Text: {text:?}");
            assert!(zerlegung.anhaenge.is_empty(), "als Anhang gezählt");
        }
        let roh = b"From: a@x\r\nContent-Type: text; charset=iso-8859-1\r\n\r\n\xfcber\r\n";
        let text = zerlegen(roh, "n1").and_then(|zerlegung| zerlegung.text);
        assert_eq!(text.as_deref().map(str::trim), Some("über"));
    }

    /// Gmail gibt jedem Anhang eine Content-ID. Bis #11665 galt er deshalb als
    /// eingebettet, und niemand sah ihn.
    #[test]
    fn ein_anhang_mit_content_id_bleibt_sichtbar_ein_logo_nicht() {
        let roh = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: multipart/related; boundary=h\r\n\r\n\
             --h\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:logo\">\r\n\
             --h\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <logo>\r\n\r\nx\r\n--h--\r\n\
             --g\r\nContent-Type: application/pdf; name=Rechnung.pdf\r\nContent-ID: <f_m1x>\r\n\
             Content-Disposition: attachment; filename=Rechnung.pdf\r\n\r\nx\r\n--g--\r\n";
        let zerlegung = zerlegen(roh.as_bytes(), "n1").expect("zerlegbar");
        let anhaenge: Vec<_> = zerlegung
            .anhaenge
            .iter()
            .map(|anhang| (anhang.dateiname.as_str(), anhang.inline))
            .collect();
        assert_eq!(anhaenge, [("logo.png", true), ("Rechnung.pdf", false)]);
        assert!(zerlegung.hat_anhang);
    }

    #[test]
    fn ein_benannter_teil_ohne_untertyp_bleibt_anhang() {
        let roh = b"From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: text/plain\r\n\r\nDer Text\r\n\
             --g\r\nContent-Type: text\r\nContent-Disposition: attachment; filename=\"notiz\"\r\n\r\nAnhang\r\n--g--\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");
        assert!(
            zerlegung
                .text
                .as_deref()
                .is_some_and(|t| t.contains("Der Text"))
        );
        assert_eq!(zerlegung.anhaenge.len(), 1);
        assert_eq!(zerlegung.anhaenge[0].dateiname, "notiz");
        assert_eq!(zerlegung.anhaenge[0].id, "n1/anhang/0");
    }

    #[test]
    fn echtes_html_wird_als_html_erkannt() {
        let roh = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <b>Welt</b></p>\r\n";
        let zerlegung = zerlegen(roh, "n1").expect("zerlegbar");
        assert!(zerlegung.html.is_some(), "echtes HTML nicht erkannt");
        assert!(zerlegung.html.unwrap().contains("<b>"));
    }

    #[test]
    fn ohne_textteil_traegt_das_html_den_text() {
        let koerper = als_koerper(None, Some("<p>Nur HTML</p>".to_owned()));
        match koerper {
            Koerper::Html { text_ersatz, .. } => assert!(text_ersatz.contains("Nur HTML")),
            andere => panic!("falscher Körper: {andere:?}"),
        }
    }
}
