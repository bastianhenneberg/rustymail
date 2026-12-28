//! Parsing MIME: a raw message becomes text, HTML and attachments.
//!
//! The rule that governs everything here: **What points outside does not
//! point outside.** A mail may load nothing, run nothing and give nothing
//! away. An image from a foreign server is not an image but a report to the
//! sender that the mail was read — with timestamp and address. That is why
//! HTML is sanitized here before it even goes into the database.

use mail_parser::{MessageParser, MessagePart};
use mail_proto::attachment::{Part, PartKind};

use crate::info::{Address, AttachmentInfo, Body};

pub struct Parsed {
    pub text: Option<String>,
    pub html: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    /// For the paper clip in the list (rule: `mail_proto::attachment`).
    pub has_attachment: bool,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
}

pub fn parse(raw_data: &[u8], local_id: &str) -> Option<Parsed> {
    let message = MessageParser::default().parse(raw_data)?;

    // Do NOT use `text_bodies()`/`html_bodies()`: they convert into each
    // other — "text parts converted" is what mail-parser's source says. A
    // plain text mail yields a GENERATED HTML there, and whoever takes that
    // for real HTML ends up showing the text without its paragraphs. Exactly
    // that could be seen in the window on 2026-11-12.
    //
    // So here the part itself is looked at: only a real `text/html` counts
    // as HTML, only a real `text/plain` as text.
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

    // Neither text nor HTML found: maybe mail-parser filed the text as an
    // attachment because its type is invalid (#1850).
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
        // Every attachment keeps its number all the same: it is fetched again
        // later under it.
        if Some(position) == invalid_as_text {
            continue;
        }
        let file_name = part
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| mail_texts::attachment_numbered(position as u64 + 1));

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

        // An embedded image belongs in the text, not in the list below it —
        // otherwise every signature with a logo gets a "1 Anhang" below it
        // that nobody sent.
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

/// A part whose `Content-Type` has no subtype (`text` instead of
/// `text/plain`, or plain nonsense), without a file name and not explicitly
/// marked as an attachment. RFC 2045, 5.2: an invalid type counts as
/// `text/plain; charset=us-ascii`. A part with a file name stays an
/// attachment — someone meant a file there, even if the type is broken.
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

/// The content of such a part as text: in the given charset, otherwise
/// UTF-8 (which includes US-ASCII); whatever does not fit is replaced.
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

/// Without `Content-Type`, `text/plain` applies (RFC 2045, 5.2). Otherwise a
/// script's mail would stay empty, in the display and in the search.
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

    // `mailboxes()` instead of `iter()`: an address list may contain groups
    // ("Vertrieb: a@x, b@x;"), and `iter()` yields the group as ONE entry
    // without an address. The recipients in it would silently drop out.
    list.mailboxes()
        .filter_map(|entry| {
            entry.address().map(|address| Address {
                name: entry.name().map(str::to_owned),
                address: address.to_owned(),
            })
        })
        .collect()
}

/// What is removed from the HTML before it lands anywhere.
///
/// This is the bolt in front of every display: the most dangerous elements
/// and attributes disappear already while parsing, so they never even get
/// into the database. Whatever is in the database otherwise turns up again
/// a year later in a search, an export or a preview text — in a place nobody
/// thought of when displaying.
///
/// Tags are read following the states of the HTML tokenizer (WHATWG
/// 13.2.5), not "up to the first `>`": a `>` in quotes does not end a tag,
/// `/` separates attributes like a space, a tag without an end does not
/// count (#11524, bug #1892). What matters is that this reader sees the same
/// thing at every position as the browser that shows the result — every
/// deviation is a hole. That is why the tags behind which a browser reads
/// differently from here are dropped too: `<svg>` and `<math>` (there
/// `<style>` is not raw text), `<noscript>` (raw text with scripts), `<xmp>`,
/// `<noembed>`, `<noframes>`, `<plaintext>`.
///
/// No tree with html5ever and rewriting: that would rewrite every mail
/// (quotes, added `<html>`/`<body>`), and writing back and parsing again is
/// itself a known source of holes. This way every tag with nothing to remove
/// stays byte for byte.
pub(crate) fn sanitize(html: &str) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        clean_name.push_str(&rest[..start]);
        rest = &rest[start..];
        let bytes = rest.as_bytes();

        match bytes.get(1).copied() {
            // Comments are dropped entirely: a browser does not show them, and
            // `<!--[if mso]>` only applies to Outlook on Windows. They used to
            // go through the event search like a tag up to the first `>` —
            // "<!-- Outlook chokes on web fonts -->" lost everything from
            // " on" including the `--`, the comment stayed open and swallowed
            // half the mail (#11523, Cerberus templates). Throwing away is the
            // safe direction: what is missing cannot run anything.
            Some(b'!') if rest.starts_with("<!--") => {
                rest = &rest[comment_end(rest)..];
            }
            // `<!DOCTYPE …>` and bogus comments (`<!x`, `<![CDATA[`, `<?x`,
            // `</1`) end at the first `>` for the browser, even in the middle
            // of quotes. Only the doctype stays.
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
                // The browser skips `</>`.
                Some(b'>') => rest = &rest[3..],
                // `</` at the very end is text.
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
            // A lone `<` without an element is text and may stay.
            _ => {
                clean_name.push('<');
                rest = &rest[1..];
            }
        }
    }
    clean_name.push_str(rest);
    clean_name
}

/// Elements that disappear together with their content. Without a closing
/// tag, `<script>` throws away the whole rest, the others only themselves.
const WITH_CONTENT: [&str; 6] = [
    "script", "iframe", "object", "frameset", "select", "textarea",
];

/// Void elements that load a foreign address or redirect the page.
const VOID_AND_AWAY: [&str; 5] = ["embed", "link", "meta", "base", "frame"];

/// Elements whose tags are dropped but whose content stays. Forms: some
/// templates wrap the whole mail in a `<form>`; with the element the text
/// would disappear. A field or button in a mail serves only one purpose — to
/// send something to a stranger. The others are those behind which a browser
/// parses differently from this reader (see [`sanitize`]); without their tag
/// the browser reads the content as it is read here.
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

/// Elements whose content the browser reads as text, up to the closing tag.
/// There `<!--` is not a comment but CSS text: Word and Outlook wrap their
/// whole stylesheet in it; if it were dropped as a comment, the mail would
/// lose all formatting.
const RAW_TEXT: [&str; 2] = ["style", "title"];

/// Read a tag at the start of `rest`, append it sanitized to `clean_name`
/// and return what comes after it.
fn sanitize_tag<'a>(rest: &'a str, clean_name: &mut String) -> &'a str {
    // Without a `>` up to the end, the browser discards the tag entirely.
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
            // No closing tag: then the rest belongs to the element. Better to
            // throw away too much than to leave an open `<script>` standing.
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

/// Where in `text` the closing tag `</name` is, as the tokenizer recognises
/// it: case-insensitive, followed by whitespace, `/` or `>`.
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

/// Whitespace between attributes: tab, line feed, form feed, space — and
/// carriage return, which the browser turns into a line feed beforehand.
/// The vertical tab is not part of it.
fn is_whitespace(chars: u8) -> bool {
    matches!(chars, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

/// A tag that has been read: offsets into the input, nothing copied. All
/// delimiters are ASCII, so every offset lies on a character boundary.
struct Marker<'a> {
    closing: bool,
    name: &'a str,
    /// After the name, before the first attribute.
    name_end: usize,
    attribute: Vec<Attribute<'a>>,
    /// After the `>`.
    end: usize,
}

struct Attribute<'a> {
    name: &'a str,
    /// The value as it is in the source (entities not resolved).
    value: Option<&'a str>,
    from: usize,
    until: usize,
}

impl<'a> Marker<'a> {
    /// Reads the tag at the start of `text` (`<a…` or `</a…`). `None` if it
    /// does not end before the end of the text.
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
            // Before an attribute name: `/` without a following `>` separates
            // like a space.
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

            // The attribute name: the first character always belongs to it,
            // even a `=`; `"`, `'` and `<` belong to the name as well.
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
                // `a=>`: the value is missing, the tag ends.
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

    /// Append the tag without dangerous attributes to `clean_name`. If none
    /// is dropped, it stays unchanged. Image addresses without a scheme get
    /// theirs, see [`Attribute::is_relative_image`].
    fn compose(&self, text: &str, clean_name: &mut String) {
        let stays: Vec<bool> = self.attribute.iter().map(Attribute::is_harmless).collect();
        let relative = self.attribute.iter().any(Attribute::is_relative_image);
        if !relative && stays.iter().all(|&granted| granted) {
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
            let source = &text[attribute.from..attribute.until];
            if attribute.is_relative_image() {
                // The first `//` is that of the value, a name has no `/`.
                clean_name.push_str(&source.replacen("//", "https://", 1));
            } else {
                clean_name.push_str(source);
            }
        }
        clean_name.push('>');
    }
}

impl Attribute<'_> {
    /// `src="//cdn.example/logo.png"` takes the scheme of the page. A mail has
    /// none, so no app recognised it as a remote image and offered to load it
    /// (#12048).
    fn is_relative_image(&self) -> bool {
        ["src", "background", "poster"]
            .iter()
            .any(|name| self.name.eq_ignore_ascii_case(name))
            && self
                .value
                .is_some_and(|value| value.trim_start().starts_with("//"))
    }

    fn is_harmless(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        // `onclick`, `onerror`, `onload` … — the browser lowercases the name,
        // so here too.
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
        // `data:text/html` as the target of a link opens a page with a
        // script. Images with `data:` stay.
        !(name == "href" && schema == "data")
    }
}

/// The scheme of an address as the browser sees it: entities resolved
/// (`&#106;`, `&colon;`, `&Tab;` …), tab and line break removed everywhere,
/// control characters and spaces at the start gone, lowercased. Empty if
/// there is none. When in doubt, rather too much is resolved — that costs at
/// most a harmless attribute.
fn address_scheme(value: &str) -> String {
    let mut schema = String::new();
    let mut chars = value.char_indices().peekable();
    let mut started = false;

    while let Some((position, mut one)) = chars.next() {
        if one == '&'
            && let Some((resolved, length)) = read_entity(&value[position..])
        {
            one = resolved;
            // The `&` has already been read.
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
        // Longer schemes do not exist; this saves the work for long values
        // like `style`.
        if schema.len() > 32 {
            return String::new();
        }
    }
    String::new()
}

/// Reads an entity at the start of `text` (`&#106;`, `&#x6A`, `&colon;` …)
/// and returns the character and the number of characters read. Only those
/// a scheme can be made of; the semicolon may be missing.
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
        // More than eight digits are not a valid character anyway.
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

/// Where a comment that begins at the start of `rest` ends — by the rules of
/// the HTML tokenizer, so that nothing is dropped as a comment that a
/// browser already reads as markup again, and vice versa: `<!-->` and
/// `<!--->` end at once, otherwise the first `-->` or `--!>`. Without an
/// end, the comment reaches to the end of the document.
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

/// Derive a readable text from HTML.
///
/// Last resort for messages that bring **only** HTML — and there are more of
/// those than one thinks: almost every newsletter and every piece of
/// software that builds mails from templates leaves out the text part.
/// Without this path the display would stay empty there.
pub fn text_from_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut last_was_empty = true;

    for chars in html.chars() {
        match chars {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                // A tag separates words — without this "EndeAnfang" sticks
                // together.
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

/// Builds the body for display.
pub fn as_body(text: Option<String>, html: Option<String>) -> Body {
    match (text, html) {
        // If both are present (multipart/alternative), the HTML wins: the
        // text part there is often a careless short version. The fallback
        // text is still derived from the HTML and not from the text part —
        // otherwise two UIs show two different contents.
        (_, Some(html)) => {
            // Sanitize once more, although it already happened while parsing:
            // whatever got into the database before the sanitizer was
            // tightened is there in the old version. Sanitizing twice does
            // not change clean HTML.
            let html = sanitize(&html);
            let document = crate::document::from_html(&html);
            // The fallback text comes from the DOCUMENT, not from the HTML:
            // otherwise preview and opened mail show two different contents,
            // and nobody knows which one is right.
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
            "the content stayed: {clean_name}"
        );
        assert!(clean_name.contains("Hallo") && clean_name.contains("Welt"));
    }

    #[test]
    fn an_unclosed_script_eats_the_rest() {
        // Without a closing tag it cannot be decided where the script ends.
        // Then better throw away the rest than leave an open <script>
        // standing.
        let clean_name = sanitize("<p>Hallo</p><script>alert('x')");
        assert!(!clean_name.contains("alert"), "{clean_name}");
        assert!(clean_name.contains("Hallo"));
    }

    #[test]
    fn frames_and_foreign_embeds_are_removed() {
        for evil in [
            "<iframe src='https://fremd.example/zaehler'></iframe>",
            "<object data='x.swf'></object>",
            "<embed src='x'>",
            "<link rel='stylesheet' href='https://fremd.example/a.css'>",
            "<base href='https://fremd.example/'>",
            "<meta http-equiv='refresh' content='0;url=https://fremd.example'>",
        ] {
            let clean_name = sanitize(&format!("<p>Text</p>{evil}"));
            assert!(
                !clean_name.to_lowercase().contains("fremd.example") && !clean_name.contains("swf"),
                "stayed: {evil} → {clean_name}"
            );
            assert!(clean_name.contains("Text"));
        }
    }

    #[test]
    fn forms_lose_their_tags_but_not_the_text() {
        let clean_name = sanitize(
            r#"<form action="https://fremd.example/abschicken" method="post"><p>Ihre Meinung</p><input type="text" name="x"><textarea>vorbelegt</textarea><select><option>a</option></select><button type="submit">Senden</button></form>"#,
        );
        let lower = clean_name.to_lowercase();
        for gone in [
            "<form",
            "</form",
            "<input",
            "<textarea",
            "<select",
            "<button",
            "fremd.example",
            "vorbelegt",
        ] {
            assert!(!lower.contains(gone), "{gone} stayed: {clean_name}");
        }
        assert!(
            clean_name.contains("Ihre Meinung") && clean_name.contains("Senden"),
            "{clean_name}"
        );
        // Sanitizing is idempotent: the core sanitizes once more when reading,
        // and clean HTML must not change in the process.
        assert_eq!(sanitize(&clean_name), clean_name);
    }

    #[test]
    fn the_html_in_the_body_is_sanitized() {
        // Also HTML that got into the database before a tightening.
        let body = as_body(
            None,
            Some(r#"<p>Hallo</p><form action="https://fremd.example"><input name="a"></form><script>x()</script>"#.to_owned()),
        );
        match body {
            Body::Html { html, .. } => {
                assert!(html.contains("Hallo"));
                for gone in ["<form", "<input", "<script", "fremd.example"] {
                    assert!(!html.contains(gone), "{gone}: {html}");
                }
            }
            other => panic!("wrong body: {other:?}"),
        }
    }

    #[test]
    fn an_image_address_without_a_scheme_gets_one() {
        for (raw, clean) in [
            (
                r#"<img alt="a//b" src="//cdn.example/a.png">"#,
                r#"<img alt="a//b" src="https://cdn.example/a.png">"#,
            ),
            (
                "<TD BACKGROUND=//cdn.example/a.png>",
                "<TD BACKGROUND=https://cdn.example/a.png>",
            ),
            (
                "<img src=' //cdn.example/a//b.png' onload=x()>",
                "<img src=' https://cdn.example/a//b.png'>",
            ),
        ] {
            assert_eq!(sanitize(raw), clean);
            assert_eq!(sanitize(clean), clean);
        }
        // Everything else stays byte for byte, links included.
        for raw in [
            r#"<img src="/a.png">"#,
            r#"<img  src="https://x.example//a.png">"#,
            r#"<a href="//x.example">x</a>"#,
        ] {
            assert_eq!(sanitize(raw), raw);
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
        // The rest of the tag stays — the image itself is not the problem.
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

    /// #11523: a comment with " on" in it lost its `-->` and swallowed
    /// everything up to the next comment end (Cerberus template: "Desktop
    /// Outlook chokes on web font references …").
    #[test]
    fn comment_with_on_swallows_nothing() {
        let raw = "<p>Davor</p><!-- Outlook chokes on web fonts --><p>Mitte</p><!-- zweiter --><p>Danach</p>";
        let clean_name = sanitize(raw);
        assert!(!clean_name.contains("<!--"), "{clean_name}");
        let text = crate::document::from_html(&clean_name).as_text();
        for part in ["Davor", "Mitte", "Danach"] {
            assert!(text.contains(part), "{part} missing in {text:?}");
        }
    }

    /// If a comment ends earlier for the browser than expected, nothing
    /// behind it may slip through as a harmless comment.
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
        // Conditional comments: the part for everyone except Outlook stays.
        let clean_name = sanitize(
            "<!--[if mso]><p>nur Outlook</p><![endif]--><!--[if !mso]><!--><p>alle</p><!--<![endif]-->",
        );
        assert_eq!(clean_name, "<p>alle</p>");
    }

    /// Word and Outlook wrap their stylesheet in `<!-- … -->`. There it is
    /// CSS, not a comment — and " only" is not an event attribute.
    #[test]
    fn stylesheet_in_a_comment_stays() {
        let raw = "<style><!--\n@media only screen and (max-width:600px) { p { margin:0 } }\np.MsoNormal { font-family:Calibri }\n--></style><p class=MsoNormal>Text</p>";
        let clean_name = sanitize(raw);
        assert_eq!(clean_name, raw);
        // After the stylesheet the rule applies again: comments are dropped.
        let clean_name = sanitize(&format!("{raw}<!-- weg -->"));
        assert_eq!(clean_name, raw);
    }

    /// An open `<!--` in the stylesheet must not hide the end of the
    /// stylesheet: after `</style>` sanitizing resumes, also for tags in
    /// upper case.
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
        // The more important check: a sanitizer that removes too much makes
        // newsletters unreadable — and nobody notices that as a security
        // measure, but as a broken display.
        let raw = r#"<table width="100%"><tr><td style="color:#333">Angebot <b>1147</b></td></tr></table>"#;
        assert_eq!(sanitize(raw), raw);
    }

    /// #11524 / bug #1892: a `>` in an attribute value does not end the tag.
    /// The old sanitizer cut off there and left `onclick` standing.
    #[test]
    fn angle_bracket_in_quotes_does_not_end_the_tag() {
        let clean_name = sanitize(r#"<a title="x>y" onclick="boese()">k</a>"#);
        assert!(
            !clean_name.to_ascii_lowercase().contains("onclick"),
            "{clean_name}"
        );
        assert_eq!(clean_name, r#"<a title="x>y">k</a>"#);
    }

    /// What a browser makes of the sanitized HTML: html5ever parses it like
    /// a browser, once with and once without scripts (with scripts
    /// `<noscript>` is raw text, without it is not). Everything that could
    /// run something is counted.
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
                .expect("reading from memory does not fail");
            walk(&dom.document, &mut hits);
        }
        hits
    }

    /// Attacks on the tag reader: quotes, separators, spellings, entities,
    /// raw-text elements, comments, unterminated tags. After sanitizing, a
    /// browser must find nothing in it that can be run.
    #[test]
    fn attacks_on_the_tag_reader_have_no_effect() {
        let attacks = [
            // `>` and `<` in values
            r#"<a title="x>y" onclick="boese()">k</a>"#,
            r#"<a title='x>y' onclick='boese()'>k</a>"#,
            r#"<a title=x>y onclick=boese()>k</a>"#,
            r#"<a title="x<y" onclick="boese()">k</a>"#,
            r#"<a title='x<y' onclick='boese()'>k</a>"#,
            r#"<a title=x<y onclick=boese()>k</a>"#,
            r#"<a title="a>b" href="https://ok.example" onmouseover='c' onfocus=d>k</a>"#,
            r#"<img alt="1 > 0" src="x" onerror="boese()">"#,
            // without value, upper case, `/` as separator
            r#"<img src=x onerror>"#,
            r#"<IMG SRC=x ONERROR=boese()>"#,
            r#"<img src=x OnErRoR=boese()>"#,
            r#"<img/onerror=boese() src=x>"#,
            r#"<img src="x"/onerror=boese()>"#,
            r#"<img src="x"onerror="boese()">"#,
            r#"<a onclick="boese()"href="https://ok.example">k</a>"#,
            r#"<a on/click=x onclick=boese()>k</a>"#,
            "<img\tsrc=x\tonerror=boese()>",
            "<img\nsrc=x\nonerror=boese()>",
            "<img\rsrc=x\ronerror=boese()>",
            "<img\x0csrc=x\x0conerror=boese()>",
            "<img src=x\x0bonerror=boese()>",
            "<img src=x onerror\n=\n\"boese()\">",
            // javascript: with entities, spaces, spellings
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
            // SVG and MathML: there <style> is not raw text
            r#"<svg onload=boese()>"#,
            r#"<svg/onload=boese()>"#,
            r#"<svg><script>boese()</script></svg>"#,
            r#"<svg><style><img src=x onerror=boese()></style></svg>"#,
            r#"<svg><a xlink:href="javascript:boese()"><text>k</text></a></svg>"#,
            r#"<math><mtext><table><mglyph><style><img src=x onerror=boese()>"#,
            r#"<math><mi xlink:href="javascript:boese()">k</mi></math>"#,
            // nested and disguised scripts
            r#"<scr<script>ipt>boese()</script>"#,
            r#"<scr<script>ipt>boese()</scr</script>ipt>"#,
            r#"<script>boese()</script ><p>x</p>"#,
            r#"<SCRIPT>boese()</SCRIPT>"#,
            r#"<script title=">">boese()</script>"#,
            r#"<script><!--<script></script><img src=x onerror=boese()>--></script>"#,
            "<p>\u{130}\u{130}\u{130}</p><script>boese()</script><img src=x onerror=boese()>",
            // unterminated tag at the end
            r#"<p>a</p><img src=x onerror=boese()"#,
            r#"<p>a</p><img src=x onerror="boese()"#,
            r#"<p>a</p><a title="x>y" onclick=boese()"#,
            r#"<p>a</p><a href="javascript:boese()"#,
            // <style>, <title> and comments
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
            // Bogus comments end at the first `>`, even in quotes
            r#"<!x title="><img src=x onerror=boese()>">"#,
            r#"<?x title="><img src=x onerror=boese()>">"#,
            r#"</1 title="><img src=x onerror=boese()>">"#,
            r#"<![CDATA[><img src=x onerror=boese()>]]>"#,
            r#"<!DOCTYPE html title="><img src=x onerror=boese()>">"#,
            r#"</a title="><img src=x onerror=boese()>">"#,
            r#"</a onclick=boese()>"#,
            // Raw-text elements that a browser reads differently
            r#"<noscript><p title="</noscript><img src=x onerror=boese()>"></noscript>"#,
            r#"<xmp><p title="</xmp><img src=x onerror=boese()>"></xmp>"#,
            r#"<noembed><p title="</noembed><img src=x onerror=boese()>"></noembed>"#,
            r#"<noframes><p title="</noframes><img src=x onerror=boese()>"></noframes>"#,
            r#"<iframe><p title="</iframe><img src=x onerror=boese()>"></iframe>"#,
            r#"<textarea><p title="</textarea><img src=x onerror=boese()>"></textarea>"#,
            r#"<plaintext><img src=x onerror=boese()>"#,
            r#"<template><img src=x onerror=boese()></template>"#,
            // Forms and embeds with `>` in values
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
            // Sanitizing is idempotent: the core sanitizes once more when
            // reading, and clean HTML must not change in the process.
            if sanitize(&clean_name) != clean_name {
                error.push(format!("nicht idempotent: {raw:?} → {clean_name:?}"));
            }
        }
        assert!(error.is_empty(), "{}", error.join("\n"));
    }

    /// The other half: what cannot run anything stays byte for byte, even
    /// with `>`, `<` and quotes in values.
    #[test]
    fn harmless_tags_stay_byte_identical() {
        for raw in [
            r#"<a title="x>y" href="https://beispiel.example/?a=1&amp;b=2">k</a>"#,
            r#"<a title='x<y' href='mailto:a@beispiel.example'>k</a>"#,
            r#"<p class=MsoNormal style='margin:0cm;font-family:"Calibri",sans-serif'>Text<o:p></o:p></p>"#,
            r#"<img src="cid:image001.png@01D" alt="Logo > Text" width=100 height="40" border=0>"#,
            r##"<a href="#oben">hoch</a> <a href="/relativ">r</a> <a href="tel:+49301234">t</a>"##,
            r#"<td valign="top"
    style="padding:0 10px"
    class="spalte">a</td>"#,
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\"><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Rechnung &amp; Lieferung</title><style type=\"text/css\">a[title=\"<b>\"] > b { color: red }</style></head><body><p>a < b, 3>2</p><br/><hr /></body></html>",
            "<p>Preis: 5 < 7 &lt; 9</p><p>x<3</p>",
            r#"<a title="Anmeldung onclick" href="https://online.example">on</a>"#,
            r#"<div data-only="1" class="online">online</div>"#,
        ] {
            assert_eq!(sanitize(raw), raw);
        }
    }

    /// The browser discards a tag without `>` at the end of the document —
    /// but the sanitized HTML does not always stay at the end: a quote in
    /// the reply or a signature after it closes the open tag, and its
    /// `onerror` would apply.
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
        // The bug that was visible in the window: mail-parser converts text
        // parts to HTML when asked for `html_bodies()`. Whoever takes that
        // for real HTML turns it back into text — and paragraphs become
        // spaces on the way.
        let raw = b"From: a@x\r\nTo: b@x\r\nSubject: Test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nGuten Tag,\r\n\r\nkoennen Sie das anpassen?\r\n\r\nViele Gruesse\r\n";
        let parsed = parse(raw, "n1").expect("parsable");

        assert!(parsed.html.is_none(), "generated HTML taken as real");
        let text = parsed.text.expect("text part");
        assert!(
            text.contains("\n\n") || text.matches('\n').count() >= 2,
            "the paragraphs are gone: {text:?}"
        );

        match as_body(Some(text), None) {
            Body::Text { content } => assert!(content.contains("Guten Tag")),
            other => panic!("wrong body: {other:?}"),
        }
    }

    #[test]
    fn without_content_type_it_is_a_text_mail() {
        // RFC 2045, 5.2: if the header line is missing, text/plain in
        // US-ASCII applies. That is how cron, old devices and many scripts
        // write.
        for raw in [
            "From: a@x\r\nSubject: x\r\n\r\nHallo Ziegel\r\n",
            // A part entirely without header lines of its own.
            "From: a@x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\n\r\nHallo Ziegel\r\n--g--\r\n",
        ] {
            let parsed = parse(raw.as_bytes(), "n1").expect("parsable");
            assert!(parsed.html.is_none(), "generated HTML: {raw}");
            assert!(
                parsed
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Hallo Ziegel")),
                "no text: {raw}"
            );
            assert!(
                parsed.attachments.is_empty(),
                "counted as attachment: {raw}"
            );
            let (_, index) = crate::search::index_text(&parsed);
            assert!(index.contains("Ziegel"), "not in the search index: {raw}");
        }
    }

    #[test]
    fn text_without_subtype_is_a_text_mail() {
        // #1850: `Content-Type: text` is invalid and counts as text/plain per
        // RFC 2045, 5.2. mail-parser files the part as an attachment.
        for raw in [
            "From: a@x\r\nContent-Type: text\r\n\r\nHallo Ziegel\r\n",
            "From: a@x\r\nContent-Type: TEXT; charset=utf-8\r\n\r\nHallo Ziegel \u{fc}ber\r\n",
            "From: a@x\r\nContent-Type: kaputt\r\n\r\nHallo Ziegel\r\n",
        ] {
            let parsed = parse(raw.as_bytes(), "n1").expect("parsable");
            let text = parsed.text.as_deref().unwrap_or_default();
            assert!(text.contains("Hallo Ziegel"), "no text: {text:?}");
            assert!(parsed.attachments.is_empty(), "counted as attachment");
        }
        let raw = b"From: a@x\r\nContent-Type: text; charset=iso-8859-1\r\n\r\n\xfcber\r\n";
        let text = parse(raw, "n1").and_then(|parsed| parsed.text);
        assert_eq!(text.as_deref().map(str::trim), Some("über"));
    }

    /// Gmail gives every attachment a Content-ID. Until #11665 it therefore
    /// counted as inline, and nobody saw it.
    #[test]
    fn an_attachment_with_content_id_stays_visible_a_logo_does_not() {
        let raw = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=g\r\n\r\n\
             --g\r\nContent-Type: multipart/related; boundary=h\r\n\r\n\
             --h\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:logo\">\r\n\
             --h\r\nContent-Type: image/png; name=logo.png\r\nContent-ID: <logo>\r\n\r\nx\r\n--h--\r\n\
             --g\r\nContent-Type: application/pdf; name=Rechnung.pdf\r\nContent-ID: <f_m1x>\r\n\
             Content-Disposition: attachment; filename=Rechnung.pdf\r\n\r\nx\r\n--g--\r\n";
        let parsed = parse(raw.as_bytes(), "n1").expect("parsable");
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
        let parsed = parse(raw, "n1").expect("parsable");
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
        let parsed = parse(raw, "n1").expect("parsable");
        assert!(parsed.html.is_some(), "real HTML not recognised");
        assert!(parsed.html.unwrap().contains("<b>"));
    }

    #[test]
    fn without_a_text_part_the_html_carries_the_text() {
        let body = as_body(None, Some("<p>Nur HTML</p>".to_owned()));
        match body {
            Body::Html { text_fallback, .. } => assert!(text_fallback.contains("Nur HTML")),
            other => panic!("wrong body: {other:?}"),
        }
    }
}
