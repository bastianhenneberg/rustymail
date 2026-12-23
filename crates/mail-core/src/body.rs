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

use crate::info::{Address, AttachmentInfo, Body};

pub struct Parsed {
    pub text: Option<String>,
    pub html: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    /// Für die Büroklammer in der Liste (Regel: `mail_proto::anhang`).
    pub has_attachment: bool,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
}

pub fn parse(raw_data: &[u8], local_id: &str) -> Option<Parsed> {
    let message = MessageParser::default().parse(raw_data)?;

    // NICHT `text_bodies()`/`html_bodies()` nehmen: Die rechnen ineinander um
    // — „text parts converted" steht so im Quelltext von mail-parser. Eine
    // reine Textmail liefert dort ein ERZEUGTES HTML, und wer das für echtes
    // HTML hält, zeigt am Ende den Text ohne seine Absätze. Genau das war am
    // 12.11.2026 im Fenster zu sehen.
    //
    // Hier wird deshalb der Teil selbst angesehen: Nur ein wirkliches
    // `text/html` gilt als HTML, nur ein wirkliches `text/plain` als Text.
    let html = message
        .html_body()
        .next()
        .filter(|part| is_subtype(part, "html"))
        .and_then(|part| part.text())
        .map(|content| sanitize(&content));

    let text = message
        .text_body()
        .next()
        .filter(|part| is_subtype(part, "plain"))
        .and_then(|part| part.text())
        .map(|content| content.to_string());

    // Weder Text noch HTML gefunden: Vielleicht hat mail-parser den Text als
    // Anhang einsortiert, weil sein Typ ungültig ist (#1850).
    let invalid_as_text = if text.is_none() && html.is_none() {
        message
            .attachments()
            .position(|part| is_invalidly_typed_text(&part))
    } else {
        None
    };
    let text = text.or_else(|| {
        let part = message.attachments().nth(invalid_as_text?)?;
        Some(as_text(&part))
    });

    let mut attachments = Vec::new();
    for (position, part) in message.attachments().enumerate() {
        // Seine Nummer behält jeder Anhang trotzdem: Unter ihr wird er
        // später wieder geholt.
        if Some(position) == invalid_as_text {
            continue;
        }
        let file_name = part
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Anhang-{}", position + 1));

        let media_type = part
            .content_type()
            .map(|main_type| match main_type.subtype() {
                Some(subtype) => format!("{}/{}", main_type.ctype(), subtype),
                None => main_type.ctype().to_owned(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned());

        let content_id = part.content_id().map(|id| {
            id.trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned()
        });

        // Ein eingebettetes Bild gehört in den Text, nicht in die Liste
        // darunter — sonst steht unter jeder Signatur mit Logo ein
        // „1 Anhang", den niemand geschickt hat.
        let inline = match part_kind(&part) {
            PartKind::Inline => true,
            PartKind::Body => part.is_inline(),
            PartKind::Attachment | PartKind::Signature => false,
        };

        attachments.push(AttachmentInfo {
            id: format!("{local_id}/anhang/{position}"),
            file_name,
            media_type,
            size: part.decoded_len() as u64,
            inline,
            content_id,
        });
    }

    Some(Parsed {
        text,
        html,
        attachments,
        has_attachment: message
            .root()
            .parts()
            .any(|part| part_kind(&part) == PartKind::Attachment),
        to: addresses(message.to()),
        cc: addresses(message.cc()),
    })
}

fn part_kind(part: &MessagePart<'_>) -> PartKind {
    let main_type = part.content_type();
    let disposition = part.content_disposition();
    let frame = part.parent();
    let frame_kind = frame.as_ref().and_then(|frame| frame.content_type());
    Part {
        media_type: main_type
            .as_ref()
            .map_or("text", |main_type| main_type.ctype()),
        subtype: main_type
            .as_ref()
            .map_or("plain", |main_type| main_type.subtype().unwrap_or_default()),
        disposition: disposition.as_ref().map_or("", |kind| kind.ctype()),
        named: part.attachment_name().is_some_and(|name| !name.is_empty()),
        content_id: part.content_id().is_some(),
        container: frame_kind
            .as_ref()
            .and_then(|main_type| main_type.subtype())
            .unwrap_or_default(),
        first: frame.is_none_or(|frame| {
            frame
                .children()
                .next()
                .is_some_and(|first| first.id() == part.id())
        }),
    }
    .kind()
}

/// Ein Teil, dessen `Content-Type` keinen Untertyp hat (`text` statt
/// `text/plain`, oder gleich Unsinn), ohne Dateinamen und nicht ausdrücklich
/// als Anhang gekennzeichnet. RFC 2045, 5.2: Ein ungültiger Typ gilt als
/// `text/plain; charset=us-ascii`. Ein Teil mit Dateinamen bleibt ein Anhang
/// — da hat jemand eine Datei gemeint, auch wenn der Typ kaputt ist.
fn is_invalidly_typed_text(part: &mail_parser::MessagePart<'_>) -> bool {
    let Some(main_type) = part.content_type() else {
        return false;
    };
    main_type.subtype().is_none()
        && !main_type.ctype().eq_ignore_ascii_case("multipart")
        && !main_type.ctype().eq_ignore_ascii_case("message")
        && part.attachment_name().is_none()
        && !part
            .content_disposition()
            .is_some_and(|kind| kind.is_attachment())
}

/// Der Inhalt eines solchen Teils als Text: im angegebenen Zeichensatz,
/// sonst UTF-8 (das schliesst US-ASCII ein); was nicht passt, wird ersetzt.
fn as_text(part: &mail_parser::MessagePart<'_>) -> String {
    if let Some(text) = part.text() {
        return text.into_owned();
    }
    let content = part.decoded();
    part.content_type()
        .and_then(|main_type| main_type.attribute("charset"))
        .and_then(|charset| {
            mail_parser::decoders::charsets::Charset::from_label(charset.as_bytes())
        })
        .map(|charset| charset.decode(&content).into_owned())
        .unwrap_or_else(|| String::from_utf8_lossy(&content).into_owned())
}

/// Ohne `Content-Type` gilt `text/plain` (RFC 2045, 5.2). Sonst bliebe die
/// Mail eines Skripts leer, in der Anzeige und in der Suche.
fn is_subtype(part: &mail_parser::MessagePart<'_>, subtype: &str) -> bool {
    let Some(main_type) = part.content_type() else {
        return subtype == "plain";
    };
    main_type
        .subtype()
        .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
}

pub(crate) fn addresses(list: Option<mail_parser::AddressList<'_>>) -> Vec<Address> {
    let Some(list) = list else {
        return Vec::new();
    };

    // `mailboxes()` statt `iter()`: Eine Adressliste darf Gruppen enthalten
    // („Vertrieb: a@x, b@x;"), und `iter()` liefert die Gruppe als EINEN
    // Eintrag ohne Adresse. Die Empfänger darin fielen damit still weg.
    list.mailboxes()
        .filter_map(|entry| {
            entry.address().map(|address| Address {
                name: entry.name().map(str::to_owned),
                address: address.to_owned(),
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
pub(crate) fn sanitize(html: &str) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        clean_name.push_str(&rest[..start]);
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
                rest = &rest[comment_end(rest)..];
            }
            // `<!DOCTYPE …>` und falsche Kommentare (`<!x`, `<![CDATA[`,
            // `<?x`, `</1`) enden für den Browser am ersten `>`, auch mitten in
            // Anführungszeichen. Nur der Doctype bleibt.
            Some(b'!' | b'?') => {
                let end = rest.find('>').map(|position| position + 1);
                if let Some(end) = end
                    && bytes.len() >= 9
                    && bytes[2..9].eq_ignore_ascii_case(b"doctype")
                {
                    clean_name.push_str(&rest[..end]);
                }
                rest = &rest[end.unwrap_or(rest.len())..];
            }
            Some(b'/') => match bytes.get(2).copied() {
                Some(chars) if chars.is_ascii_alphabetic() => {
                    rest = sanitize_tag(rest, &mut clean_name);
                }
                // `</>` übergeht der Browser.
                Some(b'>') => rest = &rest[3..],
                // `</` am Schluss ist Text.
                None => {
                    clean_name.push_str("</");
                    rest = "";
                }
                Some(_) => {
                    let end = rest.find('>').map_or(rest.len(), |position| position + 1);
                    rest = &rest[end..];
                }
            },
            Some(chars) if chars.is_ascii_alphabetic() => {
                rest = sanitize_tag(rest, &mut clean_name);
            }
            // Ein einzelnes `<` ohne Element ist Text und darf stehen bleiben.
            _ => {
                clean_name.push('<');
                rest = &rest[1..];
            }
        }
    }
    clean_name.push_str(rest);
    clean_name
}

/// Elemente, die samt Inhalt verschwinden. Ohne Schlussmarke wirft
/// `<script>` den ganzen Rest weg, die übrigen nur sich selbst.
const WITH_CONTENT: [&str; 6] = [
    "script", "iframe", "object", "frameset", "select", "textarea",
];

/// Leere Elemente, die eine fremde Adresse laden oder die Seite umlenken.
const VOID_AND_AWAY: [&str; 5] = ["embed", "link", "meta", "base", "frame"];

/// Elemente, deren Marken wegfallen, deren Inhalt aber bleibt. Formulare:
/// Manche Vorlagen schliessen die ganze Mail in ein `<form>` ein; mit dem
/// Element verschwände der Text. Ein Feld oder Knopf in einer Mail dient nur
/// einem Zweck — etwas an einen Fremden zu schicken. Die übrigen sind die,
/// hinter denen ein Browser anders zerlegt als dieser Leser (siehe
/// [`bereinigen`]); ohne ihre Marke liest der Browser den Inhalt wie hier.
const TAG_ONLY: [&str; 10] = [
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
const RAW_TEXT: [&str; 2] = ["style", "title"];

/// Eine Marke am Anfang von `rest` lesen, bereinigt an `sauber` hängen und
/// zurückgeben, was danach kommt.
fn sanitize_tag<'a>(rest: &'a str, clean_name: &mut String) -> &'a str {
    // Ohne `>` bis zum Schluss verwirft der Browser die Marke ganz.
    let Some(marker) = Marker::read(rest) else {
        return "";
    };
    let name = marker.name.to_ascii_lowercase();
    let after = &rest[marker.end..];

    if marker.closing {
        if !(WITH_CONTENT.contains(&name.as_str())
            || VOID_AND_AWAY.contains(&name.as_str())
            || TAG_ONLY.contains(&name.as_str()))
        {
            marker.compose(rest, clean_name);
        }
        return after;
    }

    if WITH_CONTENT.contains(&name.as_str()) {
        return match find_closing_tag(after, &name) {
            Some(position) => {
                let closing = &after[position..];
                Marker::read(closing).map_or("", |end| &closing[end.end..])
            }
            // Kein Schlusszeichen: Dann gehört der Rest zum Element. Lieber
            // zu viel wegwerfen als ein offenes `<script>` stehen lassen.
            None if name == "script" => "",
            None => after,
        };
    }
    if VOID_AND_AWAY.contains(&name.as_str()) || TAG_ONLY.contains(&name.as_str()) {
        return after;
    }

    marker.compose(rest, clean_name);
    if RAW_TEXT.contains(&name.as_str()) {
        let position = find_closing_tag(after, &name).unwrap_or(after.len());
        clean_name.push_str(&after[..position]);
        return &after[position..];
    }
    after
}

/// Wo in `text` die Schlussmarke `</name` steht, so wie der Tokenizer sie
/// erkennt: Gross und klein gleich, danach Leerraum, `/` oder `>`.
fn find_closing_tag(text: &str, name: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let length = name.len();
    let mut since = 0;
    while let Some(hit) = text[since..].find("</") {
        let position = since + hit;
        let to = position + 2 + length;
        if bytes.len() > to
            && bytes[position + 2..to].eq_ignore_ascii_case(name.as_bytes())
            && (is_whitespace(bytes[to]) || bytes[to] == b'/' || bytes[to] == b'>')
        {
            return Some(position);
        }
        since = position + 2;
    }
    None
}

/// Leerraum zwischen Attributen: Tab, Zeilenvorschub, Seitenvorschub,
/// Leerzeichen — und Wagenrücklauf, den der Browser vorher in einen
/// Zeilenvorschub verwandelt. Der senkrechte Tab gehört nicht dazu.
fn is_whitespace(chars: u8) -> bool {
    matches!(chars, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

/// Eine gelesene Marke: Stellen in der Eingabe, nichts kopiert. Alle
/// Trennzeichen sind ASCII, deshalb liegt jede Stelle auf einer
/// Zeichengrenze.
struct Marker<'a> {
    closing: bool,
    name: &'a str,
    /// Hinter dem Namen, vor dem ersten Attribut.
    name_end: usize,
    attribute: Vec<Attribute<'a>>,
    /// Hinter dem `>`.
    end: usize,
}

struct Attribute<'a> {
    name: &'a str,
    /// Der Wert, wie er in der Quelle steht (Entities nicht aufgelöst).
    value: Option<&'a str>,
    from: usize,
    until: usize,
}

impl<'a> Marker<'a> {
    /// Liest die Marke am Anfang von `text` (`<a…` oder `</a…`). `None`,
    /// wenn sie vor dem Schluss des Textes nicht endet.
    fn read(text: &'a str) -> Option<Self> {
        let bytes = text.as_bytes();
        let closing = bytes.get(1) == Some(&b'/');
        let name_start = if closing { 2 } else { 1 };
        let mut position = name_start;
        while position < bytes.len()
            && !is_whitespace(bytes[position])
            && bytes[position] != b'/'
            && bytes[position] != b'>'
        {
            position += 1;
        }
        let name = &text[name_start..position];
        let name_end = position;
        let mut attribute = Vec::new();

        loop {
            // Vor einem Attributnamen: `/` ohne folgendes `>` trennt wie
            // ein Leerzeichen.
            while position < bytes.len()
                && (is_whitespace(bytes[position]) || bytes[position] == b'/')
            {
                position += 1;
            }
            match bytes.get(position) {
                None => return None,
                Some(b'>') => {
                    return Some(Marker {
                        closing,
                        name,
                        name_end,
                        attribute,
                        end: position + 1,
                    });
                }
                Some(_) => {}
            }

            // Der Attributname: Das erste Zeichen gehört immer dazu, auch
            // ein `=`; `"`, `'` und `<` gehören ebenfalls zum Namen.
            let from = position;
            position += 1;
            while position < bytes.len()
                && !is_whitespace(bytes[position])
                && !matches!(bytes[position], b'/' | b'>' | b'=')
            {
                position += 1;
            }
            let attribute_name = &text[from..position];
            let name_until = position;

            let mut run = position;
            while run < bytes.len() && is_whitespace(bytes[run]) {
                run += 1;
            }
            if bytes.get(run) != Some(&b'=') {
                attribute.push(Attribute {
                    name: attribute_name,
                    value: None,
                    from,
                    until: name_until,
                });
                continue;
            }
            run += 1;
            while run < bytes.len() && is_whitespace(bytes[run]) {
                run += 1;
            }
            match bytes.get(run).copied() {
                None => return None,
                Some(chars @ (b'"' | b'\'')) => {
                    let end = run + 1 + text[run + 1..].find(chars as char)?;
                    attribute.push(Attribute {
                        name: attribute_name,
                        value: Some(&text[run + 1..end]),
                        from,
                        until: end + 1,
                    });
                    position = end + 1;
                }
                // `a=>`: Der Wert fehlt, die Marke endet.
                Some(b'>') => {
                    attribute.push(Attribute {
                        name: attribute_name,
                        value: Some(""),
                        from,
                        until: name_until,
                    });
                    position = run;
                }
                Some(_) => {
                    let mut end = run;
                    while end < bytes.len() && !is_whitespace(bytes[end]) && bytes[end] != b'>' {
                        end += 1;
                    }
                    attribute.push(Attribute {
                        name: attribute_name,
                        value: Some(&text[run..end]),
                        from,
                        until: end,
                    });
                    position = end;
                }
            }
        }
    }

    /// Die Marke ohne gefährliche Attribute an `sauber` hängen. Fällt keins
    /// weg, steht sie unverändert da.
    fn compose(&self, text: &str, clean_name: &mut String) {
        let stays: Vec<bool> = self.attribute.iter().map(Attribute::is_harmless).collect();
        if stays.iter().all(|&granted| granted) {
            clean_name.push_str(&text[..self.end]);
            return;
        }
        clean_name.push_str(&text[..self.name_end]);
        for (attribute, _) in self
            .attribute
            .iter()
            .zip(&stays)
            .filter(|(_, granted)| **granted)
        {
            clean_name.push(' ');
            clean_name.push_str(&text[attribute.from..attribute.until]);
        }
        clean_name.push('>');
    }
}

impl Attribute<'_> {
    fn is_harmless(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        // `onclick`, `onerror`, `onload` … — der Browser schreibt den Namen
        // klein, also hier auch.
        if name.starts_with("on") {
            return false;
        }
        let Some(value) = self.value else {
            return true;
        };
        let schema = address_scheme(value);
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
fn address_scheme(value: &str) -> String {
    let mut schema = String::new();
    let mut chars = value.char_indices().peekable();
    let mut started = false;

    while let Some((position, mut one)) = chars.next() {
        if one == '&'
            && let Some((resolved, length)) = read_entity(&value[position..])
        {
            one = resolved;
            // Das `&` ist schon gelesen.
            for _ in 1..length {
                chars.next();
            }
        }
        match one {
            '\t' | '\n' | '\r' => continue,
            _ if !started && one <= ' ' => continue,
            ':' => return schema.to_ascii_lowercase(),
            _ if one.is_ascii_alphanumeric() || matches!(one, '+' | '-' | '.') => {
                started = true;
                schema.push(one);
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
fn read_entity(text: &str) -> Option<(char, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(1) == Some(&b'#') {
        let hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        let start = if hex { 3 } else { 2 };
        let mut end = start;
        while end < bytes.len()
            && (if hex {
                bytes[end].is_ascii_hexdigit()
            } else {
                bytes[end].is_ascii_digit()
            })
        {
            end += 1;
        }
        if end == start {
            return None;
        }
        let digits = text[start..end].trim_start_matches('0');
        // Mehr als acht Ziffern sind ohnehin kein gültiges Zeichen.
        let chars = (digits.len() <= 8)
            .then(|| u32::from_str_radix(digits, if hex { 16 } else { 10 }).unwrap_or(0))
            .and_then(char::from_u32)
            .unwrap_or('\u{fffd}');
        let length = end + usize::from(bytes.get(end) == Some(&b';'));
        return Some((chars, length));
    }
    for (name, chars) in [("colon", ':'), ("tab", '\t'), ("newline", '\n')] {
        if bytes.len() > name.len() && bytes[1..=name.len()].eq_ignore_ascii_case(name.as_bytes()) {
            let end = 1 + name.len();
            return Some((chars, end + usize::from(bytes.get(end) == Some(&b';'))));
        }
    }
    None
}

/// Wo ein Kommentar endet, der am Anfang von `rest` beginnt — nach den
/// Regeln des HTML-Tokenizers, damit nichts als Kommentar wegfällt, was ein
/// Browser schon wieder als Markup liest, und umgekehrt: `<!-->` und
/// `<!--->` sind sofort zu Ende, sonst das erste `-->` oder `--!>`. Ohne
/// Ende reicht der Kommentar bis zum Schluss des Dokuments.
fn comment_end(rest: &str) -> usize {
    let to = &rest[4..];
    if to.starts_with('>') {
        return 5;
    }
    if to.starts_with("->") {
        return 6;
    }
    let regular = to.find("-->").map(|position| position + 3);
    let with_bang = to.find("--!>").map(|position| position + 4);
    let earlier = match (regular, with_bang) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    earlier.map_or(rest.len(), |end| 4 + end)
}

/// Aus HTML einen lesbaren Text gewinnen.
///
/// Notnagel für Nachrichten, die **nur** HTML mitbringen — und das sind
/// mehr, als man denkt: Fast jeder Newsletter und jede Software, die Mails
/// aus Vorlagen baut, lässt den Textteil weg. Ohne diesen Weg bliebe die
/// Anzeige dort leer.
pub fn text_from_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut last_was_empty = true;

    for chars in html.chars() {
        match chars {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                // Eine Marke trennt Wörter — ohne das klebt „EndeAnfang"
                // zusammen.
                if !last_was_empty {
                    text.push(' ');
                    last_was_empty = true;
                }
            }
            _ if in_tag => {}
            chars if chars.is_whitespace() => {
                if !last_was_empty {
                    text.push(' ');
                    last_was_empty = true;
                }
            }
            chars => {
                text.push(chars);
                last_was_empty = false;
            }
        }
    }

    entities(text.trim())
}

fn entities(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Baut den Körper für die Anzeige.
pub fn as_body(text: Option<String>, html: Option<String>) -> Body {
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
            let html = sanitize(&html);
            let document = crate::document::from_html(&html);
            // Der Ersatztext kommt aus dem DOKUMENT, nicht aus dem HTML:
            // Sonst zeigen Vorschau und geöffnete Mail zwei verschiedene
            // Inhalte, und niemand weiss, welcher stimmt.
            let text_fallback = document.as_text();
            Body::Html {
                document,
                text_fallback,
                html,
            }
        }
        (Some(text), None) => Body::Text { content: text },
        (None, None) => Body::Text {
            content: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_disappear_with_their_content() {
        let raw = r#"<p>Hallo</p><script>alert('x')</script><p>Welt</p>"#;
        let clean_name = sanitize(raw);
        assert!(
            !clean_name.to_lowercase().contains("script"),
            "{clean_name}"
        );
        assert!(
            !clean_name.contains("alert"),
            "der Inhalt blieb stehen: {clean_name}"
        );
        assert!(clean_name.contains("Hallo") && clean_name.contains("Welt"));
    }

    #[test]
    fn an_unclosed_script_eats_the_rest() {
        // Ohne Schlusszeichen ist nicht entscheidbar, wo das Skript endet.
        // Dann lieber den Rest wegwerfen, als ein offenes <script> stehen
        // zu lassen.
        let clean_name = sanitize("<p>Hallo</p><script>alert('x')");
        assert!(!clean_name.contains("alert"), "{clean_name}");
        assert!(clean_name.contains("Hallo"));
    }

    #[test]
    fn frames_and_foreign_embeds_are_removed() {
        for evil in [
            "<iframe src='https://fremd.de/zaehler'></iframe>",
            "<object data='x.swf'></object>",
            "<embed src='x'>",
            "<link rel='stylesheet' href='https://fremd.de/a.css'>",
            "<base href='https://fremd.de/'>",
            "<meta http-equiv='refresh' content='0;url=https://fremd.de'>",
        ] {
            let clean_name = sanitize(&format!("<p>Text</p>{evil}"));
            assert!(
                !clean_name.to_lowercase().contains("fremd.de") && !clean_name.contains("swf"),
                "blieb stehen: {evil} → {clean_name}"
            );
            assert!(clean_name.contains("Text"));
        }
    }

    #[test]
    fn forms_lose_their_tags_but_not_the_text() {
        let clean_name = sanitize(
            r#"<form action="https://fremd.de/abschicken" method="post"><p>Ihre Meinung</p><input type="text" name="x"><textarea>vorbelegt</textarea><select><option>a</option></select><button type="submit">Senden</button></form>"#,
        );
        let lower = clean_name.to_lowercase();
        for gone in [
            "<form",
            "</form",
            "<input",
            "<textarea",
            "<select",
            "<button",
            "fremd.de",
            "vorbelegt",
        ] {
            assert!(!lower.contains(gone), "{gone} blieb stehen: {clean_name}");
        }
        assert!(
            clean_name.contains("Ihre Meinung") && clean_name.contains("Senden"),
            "{clean_name}"
        );
        // Bereinigen ist idempotent: Der Kern bereinigt beim Lesen noch
        // einmal, und sauberes HTML darf sich dabei nicht ändern.
        assert_eq!(sanitize(&clean_name), clean_name);
    }

    #[test]
    fn the_html_in_the_body_is_sanitized() {
        // Auch HTML, das vor einer Verschärfung in die Datenbank kam.
        let body = as_body(
            None,
            Some(r#"<p>Hallo</p><form action="https://fremd.de"><input name="a"></form><script>x()</script>"#.to_owned()),
        );
        match body {
            Body::Html { html, .. } => {
                assert!(html.contains("Hallo"));
                for gone in ["<form", "<input", "<script", "fremd.de"] {
                    assert!(!html.contains(gone), "{gone}: {html}");
                }
            }
            other => panic!("falscher Körper: {other:?}"),
        }
    }

    #[test]
    fn event_attributes_are_removed() {
        let clean_name = sanitize(r#"<img src="bild.png" onerror="stehlen()" alt="x">"#);
        assert!(
            !clean_name.to_lowercase().contains("onerror"),
            "{clean_name}"
        );
        assert!(!clean_name.contains("stehlen"), "{clean_name}");
        // Der Rest der Marke bleibt — das Bild selbst ist nicht das Problem.
        assert!(
            clean_name.contains("bild.png") && clean_name.contains("alt="),
            "{clean_name}"
        );
    }

    #[test]
    fn javascript_addresses_are_defused() {
        let clean_name = sanitize(r#"<a href="javascript:boese()">klick</a>"#);
        assert!(!clean_name.contains("javascript:"), "{clean_name}");
        assert!(clean_name.contains("klick"));
    }

    /// #11523: Ein Kommentar mit „ on“ darin verlor sein `-->` und
    /// verschluckte alles bis zum nächsten Kommentarende (Cerberus-Vorlage:
    /// „Desktop Outlook chokes on web font references …“).
    #[test]
    fn comment_with_on_swallows_nothing() {
        let raw = "<p>Davor</p><!-- Outlook chokes on web fonts --><p>Mitte</p><!-- zweiter --><p>Danach</p>";
        let clean_name = sanitize(raw);
        assert!(!clean_name.contains("<!--"), "{clean_name}");
        let text = crate::document::from_html(&clean_name).as_text();
        for part in ["Davor", "Mitte", "Danach"] {
            assert!(text.contains(part), "{part} fehlt in {text:?}");
        }
    }

    /// Endet ein Kommentar für den Browser früher als gedacht, darf nichts
    /// dahinter als harmloser Kommentar durchrutschen.
    #[test]
    fn comments_end_like_in_the_browser() {
        for raw in [
            "<!--><script>alert(1)</script>-->",
            "<!---><script>alert(1)</script>-->",
            "<!-- x --!><script>alert(1)</script>-->",
        ] {
            let clean_name = sanitize(raw);
            assert!(!clean_name.contains("alert"), "{raw} → {clean_name}");
        }
        // Bedingte Kommentare: der Teil für alle ausser Outlook bleibt.
        let clean_name = sanitize(
            "<!--[if mso]><p>nur Outlook</p><![endif]--><!--[if !mso]><!--><p>alle</p><!--<![endif]-->",
        );
        assert_eq!(clean_name, "<p>alle</p>");
    }

    /// Word und Outlook wickeln ihr Stylesheet in `<!-- … -->`. Dort ist es
    /// CSS, kein Kommentar — und „ only“ ist kein Ereignis-Attribut.
    #[test]
    fn stylesheet_in_a_comment_stays() {
        let raw = "<style><!--\n@media only screen and (max-width:600px) { p { margin:0 } }\np.MsoNormal { font-family:Calibri }\n--></style><p class=MsoNormal>Text</p>";
        let clean_name = sanitize(raw);
        assert_eq!(clean_name, raw);
        // Nach dem Stylesheet gilt wieder: Kommentare fallen weg.
        let clean_name = sanitize(&format!("{raw}<!-- weg -->"));
        assert_eq!(clean_name, raw);
    }

    /// Ein offenes `<!--` im Stylesheet darf das Ende des Stylesheets nicht
    /// verdecken: Hinter `</style>` wird wieder bereinigt, auch bei Marken
    /// in Grossbuchstaben.
    #[test]
    fn an_open_comment_in_the_stylesheet_protects_no_event_handlers() {
        for style in ["style", "STYLE", "Style"] {
            let raw = format!("<{style}><!-- </{style}><img src=x onerror=alert(1)><p>x</p>");
            let clean_name = sanitize(&raw);
            assert!(
                !clean_name.to_ascii_lowercase().contains("onerror"),
                "{style}: {clean_name}"
            );
            assert!(clean_name.contains("<p>x</p>"), "{style}: {clean_name}");
        }
    }

    #[test]
    fn ordinary_html_stays_untouched() {
        // Der wichtigere Prüfpunkt: Ein Bereiniger, der zu viel wegnimmt,
        // macht Newsletter unlesbar — und das fällt niemandem als
        // Sicherheitsmassnahme auf, sondern als kaputte Anzeige.
        let raw = r#"<table width="100%"><tr><td style="color:#333">Angebot <b>1147</b></td></tr></table>"#;
        assert_eq!(sanitize(raw), raw);
    }

    /// #11524 / Bug #1892: Ein `>` in einem Attributwert beendet die Marke
    /// nicht. Der alte Bereiniger schnitt dort ab und liess `onclick` stehen.
    #[test]
    fn angle_bracket_in_quotes_does_not_end_the_tag() {
        let clean_name = sanitize(r#"<a title="x>y" onclick="boese()">k</a>"#);
        assert!(
            !clean_name.to_ascii_lowercase().contains("onclick"),
            "{clean_name}"
        );
        assert_eq!(clean_name, r#"<a title="x>y">k</a>"#);
    }

    /// Was ein Browser aus dem bereinigten HTML macht: html5ever zerlegt es
    /// wie ein Browser, einmal mit und einmal ohne Skripte (mit Skripten
    /// ist `<noscript>` Rohtext, ohne nicht). Gezählt wird alles, was etwas
    /// ausführen könnte.
    fn executable(html: &str) -> Vec<String> {
        use html5ever::tendril::TendrilSink;
        use markup5ever_rcdom::{Handle, NodeData, RcDom};

        fn is_executable_address(value: &str) -> bool {
            let without: String = value
                .chars()
                .filter(|chars| !matches!(chars, '\t' | '\n' | '\r'))
                .collect();
            let without = without
                .trim_start_matches(|chars: char| chars <= ' ')
                .to_ascii_lowercase();
            ["javascript:", "vbscript:", "livescript:"]
                .iter()
                .any(|schema| without.starts_with(schema))
        }

        fn walk(node: &Handle, hits: &mut Vec<String>) {
            if let NodeData::Element {
                name,
                attrs,
                template_contents,
                ..
            } = &node.data
            {
                let element = name.local.to_ascii_lowercase().to_string();
                if &*name.ns != "http://www.w3.org/1999/xhtml" {
                    hits.push(format!("fremder Namensraum: {element}"));
                }
                if [
                    "script", "iframe", "object", "embed", "frame", "frameset", "base", "meta",
                    "link", "form", "input", "button", "textarea", "select", "svg", "math",
                ]
                .contains(&element.as_str())
                {
                    hits.push(format!("Element {element}"));
                }
                for attribute in attrs.borrow().iter() {
                    let attribute_name = attribute.name.local.to_ascii_lowercase().to_string();
                    if attribute_name.starts_with("on") {
                        hits.push(format!("{element} {attribute_name}={}", attribute.value));
                    }
                    if is_executable_address(&attribute.value) {
                        hits.push(format!("{element} {attribute_name}={}", attribute.value));
                    }
                    if &*attribute_name == "href"
                        && attribute.value.trim_start().starts_with("data:")
                    {
                        hits.push(format!("{element} href={}", attribute.value));
                    }
                }
                if let Some(content) = template_contents.borrow().as_ref() {
                    walk(content, hits);
                }
            }
            for kind in node.children.borrow().iter() {
                walk(kind, hits);
            }
        }

        let mut hits = Vec::new();
        for scripts in [false, true] {
            let settings = html5ever::ParseOpts {
                tree_builder: html5ever::tree_builder::TreeBuilderOpts {
                    scripting_enabled: scripts,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dom = html5ever::parse_document(RcDom::default(), settings)
                .from_utf8()
                .read_from(&mut html.as_bytes())
                .expect("aus dem Speicher lesen schlägt nicht fehl");
            walk(&dom.document, &mut hits);
        }
        hits
    }

    /// Angriffe auf den Marken-Leser: Anführungszeichen, Trenner,
    /// Schreibweisen, Entities, Rohtext-Elemente, Kommentare, unbeendete
    /// Marken. Nach dem Bereinigen darf ein Browser darin nichts finden,
    /// das ausgeführt werden kann.
    #[test]
    fn attacks_on_the_tag_reader_have_no_effect() {
        let attacks = [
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
        let mut error = Vec::new();
        for raw in attacks {
            let clean_name = sanitize(raw);
            let hits = executable(&clean_name);
            if !hits.is_empty() {
                error.push(format!("{raw:?}\n  → {clean_name:?}\n  → {hits:?}"));
            }
            // Bereinigen ist idempotent: Der Kern bereinigt beim Lesen noch
            // einmal, und sauberes HTML darf sich dabei nicht ändern.
            if sanitize(&clean_name) != clean_name {
                error.push(format!("nicht idempotent: {raw:?} → {clean_name:?}"));
            }
        }
        assert!(error.is_empty(), "{}", error.join("\n"));
    }

    /// Die andere Hälfte: Was nichts ausführen kann, bleibt Byte für Byte,
    /// auch mit `>`, `<` und Anführungszeichen in Werten.
    #[test]
    fn harmless_tags_stay_byte_identical() {
        for raw in [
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
            assert_eq!(sanitize(raw), raw);
        }
    }

    /// Eine Marke ohne `>` verwirft der Browser am Schluss des Dokuments —
    /// aber das bereinigte HTML bleibt nicht immer am Schluss: Ein Zitat in
    /// der Antwort oder eine Signatur dahinter schliesst die offene Marke,
    /// und ihr `onerror` gälte.
    #[test]
    fn an_unclosed_tag_disappears() {
        for raw in [
            r#"<p>a</p><img src=x onerror=boese()"#,
            r#"<p>a</p><img src=x onerror="boese()"#,
            r#"<p>a</p><a title="x>y" onclick=boese()"#,
        ] {
            let clean_name = sanitize(raw);
            assert_eq!(clean_name, "<p>a</p>", "{raw}");
            for after in [">", "\">", "<p>Zitat</p>"] {
                let together = format!("{clean_name}{after}");
                assert!(executable(&together).is_empty(), "{together}");
            }
        }
    }

    #[test]
    fn html_becomes_readable_text() {
        let text = text_from_html("<p>Guten Tag,</p><p>anbei das <b>Angebot</b>.</p>");
        assert_eq!(text, "Guten Tag, anbei das Angebot .");
    }

    #[test]
    fn entities_are_resolved() {
        assert_eq!(
            text_from_html("<p>M&uuml;ller &amp; S&ouml;hne</p>").contains("&amp;"),
            false
        );
        assert!(text_from_html("<p>a &lt; b</p>").contains("a < b"));
    }

    #[test]
    fn a_plain_text_mail_stays_text_and_keeps_its_paragraphs() {
        // Der Fehler, der im Fenster sichtbar war: mail-parser rechnet
        // Textteile in HTML um, wenn man `html_bodies()` fragt. Wer das für
        // echtes HTML hält, macht daraus wieder Text — und dabei werden aus
        // Absätzen Leerzeichen.
        let raw = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nGuten Tag,\r\n\r\nkoennen Sie das anpassen?\r\n\r\nViele Gruesse\r\n";
        let parsed = parse(raw, "n1").expect("zerlegbar");

        assert!(parsed.html.is_none(), "erzeugtes HTML als echtes genommen");
        let text = parsed.text.expect("Textteil");
        assert!(
            text.contains("\n\n") || text.matches('\n').count() >= 2,
            "die Absätze sind weg: {text:?}"
        );

        match as_body(Some(text), None) {
            Body::Text { content } => assert!(content.contains("Guten Tag")),
            other => panic!("falscher Körper: {other:?}"),
        }
    }

    #[test]
    fn without_content_type_it_is_a_text_mail() {
        // RFC 2045, 5.2: Fehlt die Kopfzeile, gilt text/plain in US-ASCII.
        // So schreiben cron, alte Geräte und viele Skripte.
        for raw in [
            "From: a@x\r\nSubject: x\r\n\r\nHallo Ziegel\r\n",
            // Ein Teil ganz ohne eigene Kopfzeilen.
            "From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\n\r\nHallo Ziegel\r\n--g--\r\n",
        ] {
            let parsed = parse(raw.as_bytes(), "n1").expect("zerlegbar");
            assert!(parsed.html.is_none(), "erzeugtes HTML: {raw}");
            assert!(
                parsed
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Hallo Ziegel")),
                "kein Text: {raw}"
            );
            assert!(parsed.attachments.is_empty(), "als Anhang gezählt: {raw}");
            let (_, index) = crate::search::index_text(&parsed);
            assert!(index.contains("Ziegel"), "nicht im Suchindex: {raw}");
        }
    }

    #[test]
    fn text_without_subtype_is_a_text_mail() {
        // #1850: `Content-Type: text` ist ungültig und gilt nach RFC 2045,
        // 5.2 als text/plain. mail-parser legt den Teil als Anhang ab.
        for raw in [
            "From: a@x\r\nContent-Type: text\r\n\r\nHallo Ziegel\r\n",
            "From: a@x\r\nContent-Type: TEXT; charset=utf-8\r\n\r\nHallo Ziegel \u{fc}ber\r\n",
            "From: a@x\r\nContent-Type: kaputt\r\n\r\nHallo Ziegel\r\n",
        ] {
            let parsed = parse(raw.as_bytes(), "n1").expect("zerlegbar");
            let text = parsed.text.as_deref().unwrap_or_default();
            assert!(text.contains("Hallo Ziegel"), "kein Text: {text:?}");
            assert!(parsed.attachments.is_empty(), "als Anhang gezählt");
        }
        let raw = b"From: a@x\r\nContent-Type: text; charset=iso-8859-1\r\n\r\n\xfcber\r\n";
        let text = parse(raw, "n1").and_then(|parsed| parsed.text);
        assert_eq!(text.as_deref().map(str::trim), Some("über"));
    }

    /// Gmail gibt jedem Anhang eine Content-ID. Bis #11665 galt er deshalb als
    /// eingebettet, und niemand sah ihn.
    #[test]
    fn an_attachment_with_content_id_stays_visible_a_logo_does_not() {
        let raw = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: multipart/related; boundary=h\r\n\r\n\
             --h\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:logo\">\r\n\
             --h\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <logo>\r\n\r\nx\r\n--h--\r\n\
             --g\r\nContent-Type: application/pdf; name=Rechnung.pdf\r\nContent-ID: <f_m1x>\r\n\
             Content-Disposition: attachment; filename=Rechnung.pdf\r\n\r\nx\r\n--g--\r\n";
        let parsed = parse(raw.as_bytes(), "n1").expect("zerlegbar");
        let attachments: Vec<_> = parsed
            .attachments
            .iter()
            .map(|attachment| (attachment.file_name.as_str(), attachment.inline))
            .collect();
        assert_eq!(attachments, [("logo.png", true), ("Rechnung.pdf", false)]);
        assert!(parsed.has_attachment);
    }

    #[test]
    fn a_named_part_without_subtype_stays_an_attachment() {
        let raw = b"From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: text/plain\r\n\r\nDer Text\r\n\
             --g\r\nContent-Type: text\r\nContent-Disposition: attachment; filename=\"notiz\"\r\n\r\nAnhang\r\n--g--\r\n";
        let parsed = parse(raw, "n1").expect("zerlegbar");
        assert!(
            parsed
                .text
                .as_deref()
                .is_some_and(|t| t.contains("Der Text"))
        );
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].file_name, "notiz");
        assert_eq!(parsed.attachments[0].id, "n1/anhang/0");
    }

    #[test]
    fn real_html_is_recognised_as_html() {
        let raw = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <b>Welt</b></p>\r\n";
        let parsed = parse(raw, "n1").expect("zerlegbar");
        assert!(parsed.html.is_some(), "echtes HTML nicht erkannt");
        assert!(parsed.html.unwrap().contains("<b>"));
    }

    #[test]
    fn without_a_text_part_the_html_carries_the_text() {
        let body = as_body(None, Some("<p>Nur HTML</p>".to_owned()));
        match body {
            Body::Html { text_fallback, .. } => assert!(text_fallback.contains("Nur HTML")),
            other => panic!("falscher Körper: {other:?}"),
        }
    }
}
