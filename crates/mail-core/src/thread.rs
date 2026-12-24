//! Reading a thread in peace: quoted history and repeated signatures are
//! folded — but only where that demonstrably hides nothing.
//!
//! A reply usually carries the whole prior history as a quote, and every
//! message from the same sender carries the same signature including the
//! logo. In the thread, though, the quoted messages stand above anyway. So
//! what should be shown is what is new in THIS message.
//!
//! The danger is the reverse: a wrongly detected quote makes content vanish
//! that exists nowhere else. Hence:
//!
//! - **Only the tail.** Cutting goes from the start of the history to the
//!   end, never in the middle. If own text follows a marked quote (replies
//!   between the lines), everything stays.
//! - **Only what is proven to be a duplicate.** The history is compared with
//!   the other messages of the thread. If it does not occur there — the
//!   original is elsewhere, or there is none at all —, it stays.
//! - **Forwards stay whole.** With "WG:" the quote is the content.
//! - **Never an empty remainder.** If no text is left before the history,
//!   everything stays.
//! - **The signature only if the same sender has already shown it once in
//!   the thread.** The first one stays whole.
//!
//! What is shortened here is a display. Nothing is stored differently, and
//! the UI offers both again with one click.

use std::collections::HashSet;
use std::rc::Rc;

use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};

use crate::info::{Body, MessageInfo};

/// What of a message may be folded. The versions are in the body's format:
/// HTML for `Body::Html`, otherwise text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct QuoteFold {
    /// The message without the quoted history. `None`: there is none, or it
    /// is not backed — then the UI shows everything.
    pub without_quote: Option<String>,
    /// How many messages the history quotes (counted headers), for the hint
    /// on the button. 0 without history.
    pub quoted_count: u32,
    /// Additionally without the signature the same sender has already shown
    /// in the thread. `None`: no repeated signature.
    pub without_signature: Option<String>,
    /// The shortened signature in one line ("Name · Funktion · Firma").
    pub signature_line: Option<String>,
}

/// Folds a thread. The order is that of the display (oldest first);
/// "already shown once" means: further up.
pub fn fold(messages: &[MessageInfo]) -> Vec<QuoteFold> {
    let parts: Vec<ParsedMessage> = messages.iter().map(ParsedMessage::from_message).collect();
    let word_lists: Vec<Vec<String>> = messages
        .iter()
        .map(|message| words(&message.body_text()))
        .collect();

    let mut result = Vec::with_capacity(messages.len());
    for (position, message) in messages.iter().enumerate() {
        let part = &parts[position];
        let mut quote_fold = QuoteFold::default();

        // 1. The history.
        let mut cut = None;
        if let Some(start) = part.history
            && !is_forward(&message.subject)
            && part.own_text_before(start)
        {
            let others = || {
                word_lists
                    .iter()
                    .enumerate()
                    .filter(move |(other, _)| *other != position)
                    .map(|(_, list)| list)
            };
            let shingle_set: HashSet<Vec<&str>> =
                others().flat_map(|list| shingles(list)).collect();
            let word_set: HashSet<&str> = others().flatten().map(String::as_str).collect();
            if backed(&part.history_sections(start), &shingle_set, &word_set) {
                cut = Some(start);
                quote_fold.quoted_count = part.headers_from(start).max(1);
                quote_fold.without_quote = Some(part.until(start));
            }
        }

        // 2. The signature — only at the end of what stays. If there is a
        //    history that stays, the signature is not the end; nothing is
        //    shortened there.
        if cut.is_some() || part.history.is_none() {
            let own = part.lines_until(cut.or(part.history));
            let earlier = messages[..position]
                .iter()
                .enumerate()
                .filter(|(_, old)| old.from.address.eq_ignore_ascii_case(&message.from.address))
                .map(|(other, _)| parts[other].lines_until(parts[other].history));
            if let Some(signature) = repeated_signature(&own, earlier) {
                quote_fold.signature_line = Some(signature.row);
                quote_fold.without_signature = Some(part.until(signature.start));
            }
        }
        result.push(quote_fold);
    }
    result
}

/// The text of a message in two parts: what its sender wrote, and what stands
/// quoted or forwarded below it. `None` where the two cannot be told apart
/// for certain: nothing quoted, replies between the lines, or nothing written
/// above the quote.
///
/// Unlike [`fold`] this hides nothing, so it needs no proof and also takes
/// forwards: both parts together are always the whole [`MessageInfo::body_text`].
pub(crate) fn split_quoted(message: &MessageInfo) -> Option<(String, String)> {
    let part = ParsedMessage::from_message(message);
    let start = part.history.or_else(|| {
        part.markers
            .first()
            .filter(|(_, marker)| *marker == Marker::Forward)
            .map(|(start, _)| *start)
    })?;
    if !part.own_text_before(start) {
        return None;
    }
    let above = part.until(start);
    let own = match &message.body {
        Body::Html { .. } => crate::body::as_body(None, Some(above)).text(),
        Body::Text { .. } => above,
    };
    let own = own.trim_end();
    // Taken from the whole text instead of read a second time: this way no
    // line can get lost between the two.
    let whole = message.body_text();
    let quoted = whole.strip_prefix(own)?.trim();
    (!own.trim().is_empty() && !quoted.is_empty())
        .then(|| (own.trim_start().to_owned(), quoted.to_owned()))
}

/// "WG:", "Fwd:" … — there the quote is the content.
pub(crate) fn is_forward(subject: &str) -> bool {
    let lower = subject.trim_start().to_lowercase();
    ["wg:", "fw:", "fwd:", "wtr:", "tr:", "weitergeleitet:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

// ---------------------------------------------------------------------------
// Lines
// ---------------------------------------------------------------------------

/// A line as a reader sees it, and where it starts in the body: for HTML the
/// node (pre-order number), for text the line number.
#[derive(Debug, Clone)]
struct Line {
    text: String,
    start: usize,
    /// Inside a marked quote (`blockquote`, "> …").
    in_quote: bool,
}

/// Where a history can start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// A marked quote (`blockquote type=cite`, Gmail, "> …"). After it no
    /// own text may follow.
    Quote,
    /// A header after which, by convention, everything is quote (Outlook
    /// "Von:/Gesendet:", "-----Ursprüngliche Nachricht-----").
    Header,
    /// "Weitergeleitete Nachricht" — never fold.
    Forward,
}

/// A message split into lines, with the start of its history.
struct ParsedMessage {
    form: Form,
    rows: Vec<Line>,
    /// Candidates in body order.
    markers: Vec<(usize, Marker)>,
    /// The start of the history, if one stands at the tail.
    history: Option<usize>,
}

enum Form {
    Html(String),
    Text(String),
}

impl ParsedMessage {
    fn from_message(message: &MessageInfo) -> Self {
        let (form, rows, markers) = match &message.body {
            Body::Html { html, .. } => {
                let (rows, markers) = read_html(html);
                (Form::Html(html.clone()), rows, markers)
            }
            Body::Text { content } => {
                let (rows, markers) = read_text(content);
                (Form::Text(content.clone()), rows, markers)
            }
        };
        let mut read = ParsedMessage {
            form,
            rows,
            markers,
            history: None,
        };
        read.history = read.tail();
        read
    }

    /// The first marker from which only history follows up to the end.
    fn tail(&self) -> Option<usize> {
        let (start, marker) = *self.markers.first()?;
        match marker {
            Marker::Forward => None,
            Marker::Header => Some(start),
            Marker::Quote => {
                // If after the first marked quote there is still text that is
                // in no quote and is not another header, someone is replying
                // between the lines: cut nothing.
                let own_after = self.rows.iter().any(|row| {
                    row.start >= start
                        && !row.in_quote
                        && has_letters(&row.text)
                        && !is_attribution(&row.text)
                        && !is_header_line(&row.text)
                });
                (!own_after).then_some(start)
            }
        }
    }

    /// Is there anything to read before the history?
    fn own_text_before(&self, start: usize) -> bool {
        self.rows
            .iter()
            .any(|row| row.start < start && has_letters(&row.text))
    }

    fn lines_until(&self, end: Option<usize>) -> Vec<&Line> {
        self.rows
            .iter()
            .filter(|row| end.is_none_or(|end| row.start < end))
            .collect()
    }

    /// The history as sections of words. Headers and attributions separate
    /// sections instead of being cut out: otherwise word sequences would form
    /// across the gap that exist nowhere.
    fn history_sections(&self, start: usize) -> Vec<Vec<String>> {
        let mut sections = vec![Vec::new()];
        for row in self.rows.iter().filter(|row| row.start >= start) {
            if is_header_line(&row.text) || is_attribution(&row.text) {
                sections.push(Vec::new());
            } else if let Some(last) = sections.last_mut() {
                last.extend(words(&row.text));
            }
        }
        sections.retain(|section| !section.is_empty());
        sections
    }

    /// How many messages the history quotes: counted headers and
    /// attributions.
    fn headers_from(&self, start: usize) -> u32 {
        let mut headers = 0;
        let mut previous_was_header = false;
        for row in self.rows.iter().filter(|row| row.start >= start) {
            let lower = row.text.trim_start_matches(['>', ' ']).to_lowercase();
            // i18n: keep-start — header patterns in foreign mail
            let is_header = lower.starts_with("von:")
                || lower.starts_with("from:")
                || is_attribution(&row.text)
                || is_original_separator(&row.text);
            // i18n: keep-end
            // "-----Original-----" and the "Von:" below it are one header.
            if is_header && !previous_was_header {
                headers += 1;
            }
            previous_was_header = is_header && is_original_separator(&row.text);
        }
        headers
    }

    /// The body up to before `end` (node or line), in the body's format.
    fn until(&self, end: usize) -> String {
        match &self.form {
            Form::Html(html) => html_until(html, end),
            Form::Text(text) => text
                .lines()
                .take(end)
                .collect::<Vec<_>>()
                .join("\n")
                .trim_end()
                .to_owned(),
        }
    }
}

fn has_letters(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// "Am 14.12.2026 um 09:12 schrieb Jana Albrecht:", "On … wrote:".
fn is_attribution(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.ends_with(':')
        && lower.len() < 300
        && (lower.contains(" schrieb") || lower.contains(" wrote") || lower.contains(" a écrit"))
}

// i18n: keep-start — patterns that recognise headers and greetings in foreign mail
fn is_original_separator(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.starts_with("-----")
        && (lower.contains("ursprüngliche nachricht")
            || lower.contains("original message")
            || lower.contains("originalnachricht"))
}

fn is_forward_header(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.contains("weitergeleitete nachricht")
        || lower.contains("forwarded message")
        || lower.contains("begin forwarded message")
        || lower.contains("anfang der weitergeleiteten")
}

/// A line of a mail header in the quote ("Von: …", "Betreff: …").
fn is_header_line(text: &str) -> bool {
    let lower = text.trim_start_matches(['>', ' ']).trim().to_lowercase();
    [
        "von:",
        "from:",
        "gesendet:",
        "sent:",
        "datum:",
        "date:",
        "an:",
        "to:",
        "cc:",
        "kopie:",
        "betreff:",
        "subject:",
    ]
    .iter()
    .any(|field| lower.starts_with(field))
        || is_original_separator(text)
}

/// "Von:" or "From:", and in the next lines a "Gesendet:"/"Date:".
fn is_outlook_header(rows: &[&str]) -> bool {
    let Some(first) = rows.first() else {
        return false;
    };
    let first = first.trim_start_matches(['>', ' ']).to_lowercase();
    if !(first.starts_with("von:") || first.starts_with("from:")) {
        return false;
    }
    // i18n: keep-end
    rows.iter().skip(1).take(4).any(|row| {
        let lower = row.trim_start_matches(['>', ' ']).to_lowercase();
        ["gesendet:", "sent:", "datum:", "date:"]
            .iter()
            .any(|field| lower.starts_with(field))
    })
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

fn read_text(text: &str) -> (Vec<Line>, Vec<(usize, Marker)>) {
    let raw: Vec<&str> = text.lines().collect();
    let rows: Vec<Line> = raw
        .iter()
        .enumerate()
        .map(|(number, row)| Line {
            text: row.trim().to_owned(),
            start: number,
            in_quote: row.trim_start().starts_with('>'),
        })
        // Blank lines, as with HTML, are not lines: the one before a quote
        // would otherwise end the comparison of signatures, which starts at
        // the back.
        .filter(|row| !row.text.is_empty())
        .collect();
    let mut markers = Vec::new();
    for (number, row) in raw.iter().enumerate() {
        let next_quoted = raw[number + 1..]
            .iter()
            .find(|following| !following.trim().is_empty())
            .is_some_and(|following| following.trim_start().starts_with('>'));
        if is_forward_header(row) {
            markers.push((number, Marker::Forward));
        } else if is_original_separator(row) || is_outlook_header(&raw[number..]) {
            markers.push((number, Marker::Header));
        } else if (is_attribution(row) && next_quoted)
            || (row.trim_start().starts_with('>')
                && !markers
                    .last()
                    .is_some_and(|(_, marker)| *marker == Marker::Quote))
        {
            markers.push((number, Marker::Quote));
        }
    }
    (rows, markers)
}

// ---------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------

fn dom(html: &str) -> RcDom {
    html5ever::parse_document(RcDom::default(), Default::default())
        .from_utf8()
        .read_from(&mut html.as_bytes())
        .expect("reading from memory does not fail")
}

/// Elements that end a line.
const BLOCK: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "tr",
    "table",
    "tbody",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "hr",
    "section",
    "article",
    "header",
    "footer",
    "td",
    "dl",
    "dt",
    "dd",
];
/// Elements whose content nobody reads.
const SILENT: &[&str] = &["head", "style", "script", "title", "template", "noscript"];

struct Reader {
    number: usize,
    rows: Vec<Line>,
    row: String,
    line_start: Option<usize>,
    line_in_quote: bool,
    quote_depth: usize,
    markers: Vec<(usize, Marker)>,
    /// Only collect text, do not look for markers — for looking into a
    /// subtree that is itself being checked as a marker.
    text_only: bool,
}

impl Reader {
    fn new(text_only: bool) -> Self {
        Reader {
            number: 0,
            rows: Vec::new(),
            row: String::new(),
            line_start: None,
            line_in_quote: false,
            quote_depth: 0,
            markers: Vec::new(),
            text_only,
        }
    }

    fn line_break(&mut self) {
        let text = self.row.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(start) = self.line_start.take()
            && !text.is_empty()
        {
            self.rows.push(Line {
                text,
                start,
                in_quote: self.line_in_quote,
            });
        }
        self.row.clear();
    }

    fn read(&mut self, node: &Handle) {
        let number = self.number;
        self.number += 1;
        match &node.data {
            NodeData::Text { contents } => {
                let content = contents.borrow();
                if !content.trim().is_empty() && self.line_start.is_none() {
                    self.line_start = Some(number);
                    self.line_in_quote = self.quote_depth > 0;
                }
                self.row.push_str(&content);
            }
            NodeData::Element { name, attrs, .. } => {
                let element = name.local.to_ascii_lowercase();
                if SILENT.contains(&&*element) {
                    // Assign numbers anyway, so they match `html_until`.
                    self.number += count_rows(node) - 1;
                    return;
                }
                let attrs = attrs.borrow();
                let value = |key: &str| {
                    attrs
                        .iter()
                        .find(|attr| &*attr.name.local == key)
                        .map(|attr| attr.value.to_string())
                        .unwrap_or_default()
                };
                let class_name = value("class").to_lowercase();
                let id = value("id").to_lowercase();
                let is_quote = (&*element == "blockquote"
                    && (value("type").eq_ignore_ascii_case("cite") || self.quote_depth == 0))
                    || class_name.split_whitespace().any(|class_name| {
                        matches!(
                            class_name,
                            "gmail_quote"
                                | "gmail_quote_container"
                                | "yahoo_quoted"
                                | "moz-cite-prefix"
                                | "gmail_attr"
                        )
                    });
                let is_header = !self.text_only
                    && (id == "divrplyfwdmsg"
                        || id == "appendonsend"
                        || (value("style").to_lowercase().contains("border-top")
                            && is_outlook_header(
                                &text_of(node)
                                    .lines()
                                    .map(str::trim)
                                    .filter(|row| !row.is_empty())
                                    .take(5)
                                    .collect::<Vec<_>>(),
                            )));
                if is_header {
                    self.markers.push((number, Marker::Header));
                } else if is_quote && !self.text_only {
                    self.markers.push((number, Marker::Quote));
                }
                let block = BLOCK.contains(&&*element);
                if block {
                    self.line_break();
                }
                let quote = &*element == "blockquote" || class_name.contains("gmail_quote");
                if quote {
                    self.quote_depth += 1;
                }
                drop(attrs);
                for kind in node.children.borrow().iter() {
                    self.read(kind);
                }
                if quote {
                    self.quote_depth -= 1;
                }
                if block {
                    self.line_break();
                }
            }
            _ => {
                for kind in node.children.borrow().iter() {
                    self.read(kind);
                }
            }
        }
    }
}

/// How many nodes a subtree has (itself included).
fn count_rows(node: &Handle) -> usize {
    1 + node.children.borrow().iter().map(count_rows).sum::<usize>()
}

/// The text of a subtree with line breaks at block boundaries.
fn text_of(node: &Handle) -> String {
    let mut reader = Reader::new(true);
    reader.read(node);
    reader.line_break();
    reader
        .rows
        .into_iter()
        .map(|row| row.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn read_html(html: &str) -> (Vec<Line>, Vec<(usize, Marker)>) {
    let dom = dom(html);
    let mut reader = Reader::new(false);
    reader.read(&dom.document);
    reader.line_break();

    // Headers that stand only as text: "-----Ursprüngliche Nachricht-----",
    // a "Von:/Gesendet:" without a frame, "Am … schrieb …:" before a quote,
    // "Weitergeleitete Nachricht".
    let texts: Vec<&str> = reader.rows.iter().map(|row| row.text.as_str()).collect();
    for (position, row) in reader.rows.iter().enumerate() {
        let quote_after = reader
            .rows
            .get(position + 1)
            .is_some_and(|following| following.in_quote);
        let marker = if is_forward_header(&row.text) {
            Some(Marker::Forward)
        } else if !row.in_quote
            && (is_original_separator(&row.text) || is_outlook_header(&texts[position..]))
        {
            Some(Marker::Header)
        } else if !row.in_quote && is_attribution(&row.text) && quote_after {
            Some(Marker::Quote)
        } else {
            None
        };
        if let Some(marker) = marker {
            reader.markers.push((row.start, marker));
        }
    }
    reader.markers.sort_by_key(|(start, _)| *start);
    (reader.rows, reader.markers)
}

/// The HTML up to before the node with the pre-order number `end`: it and
/// everything after it is dropped; what stands before it stays with its
/// parents. Parents with nothing left in them are dropped too.
fn html_until(html: &str, end: usize) -> String {
    let dom = dom(html);
    if let Some(node) = find(&dom.document, end, &mut 0) {
        truncate(&node);
    }
    let mut output = Vec::new();
    let root: SerializableHandle = dom.document.clone().into();
    html5ever::serialize(&mut output, &root, Default::default())
        .expect("writing to memory does not fail");
    String::from_utf8(output).unwrap_or_default()
}

/// The node with the number `target` in pre-order, counted as in `Reader`.
fn find(node: &Handle, target: usize, number: &mut usize) -> Option<Handle> {
    if *number == target {
        return Some(node.clone());
    }
    *number += 1;
    if let NodeData::Element { name, .. } = &node.data
        && SILENT.contains(&&*name.local.to_ascii_lowercase())
    {
        *number += count_rows(node) - 1;
        return None;
    }
    for kind in node.children.borrow().iter() {
        if let Some(hit) = find(kind, target, number) {
            return Some(hit);
        }
    }
    None
}

/// Removes the node, its following siblings and, on every level above, the
/// following siblings of the ancestors. An ancestor in which nothing is
/// visible afterwards goes too: of a signature in a table, the empty frame
/// with its line would otherwise remain.
fn truncate(node: &Handle) {
    let mut current = node.clone();
    let mut including_self = true;
    loop {
        let weak = current.parent.take();
        let parents = weak.as_ref().and_then(std::rc::Weak::upgrade);
        current.parent.set(weak);
        let Some(parents) = parents else {
            break;
        };
        {
            let mut children = parents.children.borrow_mut();
            if let Some(position) = children.iter().position(|kind| Rc::ptr_eq(kind, &current)) {
                children.truncate(if including_self {
                    position
                } else {
                    position + 1
                });
            }
        }
        including_self = is_wrapper(&parents) && !has_content(&parents);
        current = parents;
    }
}

/// An element that only wraps — not the skeleton of the document.
fn is_wrapper(node: &Handle) -> bool {
    matches!(&node.data, NodeData::Element { name, .. }
        if !matches!(&*name.local, "html" | "body"))
}

/// Elements that show something even without text.
const VISIBLE: &[&str] = &[
    "img", "svg", "picture", "video", "audio", "canvas", "object", "embed", "iframe", "hr",
    "input", "button",
];

/// Is there still something in the subtree? The text of a `<style>` counts
/// too: it shapes what stands before it.
fn has_content(node: &Handle) -> bool {
    match &node.data {
        NodeData::Text { contents } => !contents.borrow().trim().is_empty(),
        NodeData::Element { name, .. } if VISIBLE.contains(&&*name.local) => true,
        _ => node.children.borrow().iter().any(has_content),
    }
}

// ---------------------------------------------------------------------------
// Evidence: is the history in the thread?
// ---------------------------------------------------------------------------

/// Lowercased words, without punctuation and quote marks.
fn words(text: &str) -> Vec<String> {
    text.split(|chars: char| !chars.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

const SHINGLE: usize = 4;

fn shingles(words: &[String]) -> impl Iterator<Item = Vec<&str>> {
    words
        .windows(SHINGLE)
        .map(|window| window.iter().map(String::as_str).collect())
}

/// Whether the history occurs in the rest of the thread. Counted are
/// sequences of four words per section: line breaks, quote marks and other
/// formatting change nothing about that, a foreign mail almost everything.
/// 90 % leaves room for small things (a wrapped date, a "[cid:…]" marker),
/// not for a paragraph that exists nowhere else. Sections of fewer than four
/// words count word by word.
fn backed(
    sections: &[Vec<String>],
    shingle_set: &HashSet<Vec<&str>>,
    word_set: &HashSet<&str>,
) -> bool {
    let mut all = 0usize;
    let mut found = 0usize;
    for section in sections {
        if section.len() < SHINGLE {
            all += section.len();
            found += section
                .iter()
                .filter(|word| word_set.contains(word.as_str()))
                .count();
        } else {
            for shingle in shingles(section) {
                all += 1;
                found += usize::from(shingle_set.contains(&shingle));
            }
        }
    }
    // Nothing to compare means: nothing that could be lost.
    all == 0 || found * 10 >= all * 9
}

// ---------------------------------------------------------------------------
// Repeated signature
// ---------------------------------------------------------------------------

struct Signature {
    /// Where it starts (node or line).
    start: usize,
    row: String,
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

// i18n: keep-start — patterns that recognise headers and greetings in foreign mail
fn is_closing(text: &str) -> bool {
    let lower = normal(text);
    let lower = lower.trim_end_matches([',', '!', '.']);
    lower.chars().count() <= 40
        && [
            "viele grüße",
            "viele grüsse",
            "beste grüße",
            "beste grüsse",
            "liebe grüße",
            "liebe grüsse",
            "freundliche grüße",
            "freundliche grüsse",
            "mit freundlichen grüßen",
            "mit freundlichen grüssen",
            "herzliche grüße",
            "herzliche grüsse",
            "schöne grüße",
            "grüße",
            "grüsse",
            "gruß",
            "gruss",
            "mfg",
            "lg",
            "vg",
            "best regards",
            "kind regards",
            "regards",
            "best",
            "cheers",
            "thanks",
            "danke",
            "herzlichst",
        ]
        .iter()
        .any(|closing| lower == *closing || lower.starts_with(&format!("{closing} ")))
}
// i18n: keep-end

/// The ending shared with earlier messages of the same sender, without the
/// closing and name above it — those belong to the message.
fn repeated_signature<'a>(
    own: &[&'a Line],
    earlier: impl Iterator<Item = Vec<&'a Line>>,
) -> Option<Signature> {
    let mut longest = 0;
    for old in earlier {
        let common = own
            .iter()
            .rev()
            .zip(old.iter().rev())
            .take_while(|(a, b)| normal(&a.text) == normal(&b.text))
            .count();
        longest = longest.max(common);
    }
    if longest == 0 {
        return None;
    }
    let mut start = own.len() - longest;
    let range = &own[start..];
    if let Some(delimiter) = range.iter().position(|row| row.text.trim() == "--") {
        start += delimiter;
    } else if let Some(closing) = range.iter().rposition(|row| is_closing(&row.text)) {
        // The closing and the line with the name stay.
        start += (closing + 2).min(range.len());
    }
    let signature = &own[start..];
    let readable: Vec<&str> = signature
        .iter()
        .map(|row| row.text.trim())
        .filter(|text| *text != "--" && has_letters(text))
        .collect();
    let chars: usize = readable.iter().map(|text| text.chars().count()).sum();
    // Too little to call it a signature — and something that is not a
    // closing must remain before it.
    if readable.len() < 2 || chars < 30 {
        return None;
    }
    if !own[..start]
        .iter()
        .any(|row| has_letters(&row.text) && !is_closing(&row.text))
    {
        return None;
    }
    let mut row = readable
        .iter()
        .take(3)
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    if row.chars().count() > 140 {
        row = row.chars().take(139).collect::<String>() + "…";
    }
    Some(Signature {
        start: signature.first()?.start,
        row,
    })
}

#[cfg(test)]
mod tests;
