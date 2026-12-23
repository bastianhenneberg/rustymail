//! Ein Gespräch ruhig lesen: zitierter Verlauf und wiederholte Signaturen
//! werden eingeklappt — aber nur, wo das nachweislich nichts verschweigt.
//!
//! Eine Antwort trägt meist die ganze Vorgeschichte als Zitat mit, und jede
//! Nachricht desselben Absenders dieselbe Signatur samt Logo. Im Gespräch
//! stehen die zitierten Nachrichten aber ohnehin oben. Gezeigt werden soll
//! deshalb, was in DIESER Nachricht neu ist.
//!
//! Die Gefahr ist die umgekehrte: Ein falsch erkanntes Zitat lässt Inhalt
//! verschwinden, den es sonst nirgends gibt. Deshalb gilt:
//!
//! - **Nur der Schwanz.** Abgeschnitten wird ab dem Beginn des Verlaufs bis
//!   zum Ende, nie in der Mitte. Steht nach einem markierten Zitat noch
//!   eigener Text (Antworten zwischen den Zeilen), bleibt alles stehen.
//! - **Nur, was belegt doppelt ist.** Der Verlauf wird mit den übrigen
//!   Nachrichten des Gesprächs verglichen. Kommt er dort nicht vor — das
//!   Original liegt woanders, oder es ist gar keines —, bleibt er stehen.
//! - **Weiterleitungen bleiben ganz.** Bei „WG:“ ist das Zitat der Inhalt.
//! - **Nie ein leerer Rest.** Bleibt vor dem Verlauf kein Text, bleibt alles.
//! - **Die Signatur nur, wenn derselbe Absender sie im Gespräch schon
//!   einmal gezeigt hat.** Die erste bleibt ganz.
//!
//! Was hier gekürzt wird, ist eine Anzeige. Gespeichert wird nichts anders,
//! und die Oberfläche bietet beides mit einem Klick wieder an.

use std::collections::HashSet;
use std::rc::Rc;

use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};

use crate::info::{Body, MessageInfo};

/// Was an einer Nachricht eingeklappt werden darf. Die Fassungen stehen im
/// Format des Körpers: HTML bei `Koerper::Html`, sonst Text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct QuoteFold {
    /// Die Nachricht ohne den zitierten Verlauf. `None`: Es gibt keinen,
    /// oder er ist nicht belegt — dann zeigt die Oberfläche alles.
    pub without_quote: Option<String>,
    /// Wie viele Nachrichten der Verlauf zitiert (gezählte Köpfe), für den
    /// Hinweis am Knopf. 0 ohne Verlauf.
    pub quoted_count: u32,
    /// Zusätzlich ohne die Signatur, die derselbe Absender im Gespräch schon
    /// gezeigt hat. `None`: keine wiederholte Signatur.
    pub without_signature: Option<String>,
    /// Die gekürzte Signatur in einer Zeile („Name · Funktion · Firma“).
    pub signature_line: Option<String>,
}

/// Faltet ein Gespräch. Die Reihenfolge ist die der Anzeige (älteste
/// zuerst); „schon einmal gezeigt“ heisst: weiter oben.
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

        // 1. Der Verlauf.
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

        // 2. Die Signatur — nur am Ende dessen, was stehen bleibt. Gibt es
        //    einen Verlauf, der stehen bleibt, ist die Signatur nicht das
        //    Ende; dort wird nichts gekürzt.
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

/// „WG:“, „Fwd:“ … — dort ist das Zitat der Inhalt.
fn is_forward(subject: &str) -> bool {
    let lower = subject.trim_start().to_lowercase();
    ["wg:", "fw:", "fwd:", "wtr:", "tr:", "weitergeleitet:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

// ---------------------------------------------------------------------------
// Zeilen
// ---------------------------------------------------------------------------

/// Eine Zeile, wie ein Leser sie sieht, und wo sie im Körper beginnt: bei
/// HTML der Knoten (Vorordnungs-Nummer), bei Text die Zeilennummer.
#[derive(Debug, Clone)]
struct Line {
    text: String,
    start: usize,
    /// In einem markierten Zitat (`blockquote`, „> …“).
    in_quote: bool,
}

/// Wo ein Verlauf beginnen kann.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// Ein markiertes Zitat (`blockquote type=cite`, Gmail, „> …“). Danach
    /// darf kein eigener Text mehr kommen.
    Quote,
    /// Ein Kopf, nach dem per Konvention alles Zitat ist (Outlook
    /// „Von:/Gesendet:“, „-----Ursprüngliche Nachricht-----“).
    Header,
    /// „Weitergeleitete Nachricht“ — nie einklappen.
    Forward,
}

/// Eine Nachricht, zerlegt in Zeilen, mit dem Beginn ihres Verlaufs.
struct ParsedMessage {
    form: Form,
    rows: Vec<Line>,
    /// Kandidaten in Körperreihenfolge.
    markers: Vec<(usize, Marker)>,
    /// Der Beginn des Verlaufs, falls einer am Schwanz steht.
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

    /// Die erste Marke, ab der bis zum Ende nur noch Verlauf steht.
    fn tail(&self) -> Option<usize> {
        let (start, marker) = *self.markers.first()?;
        match marker {
            Marker::Forward => None,
            Marker::Header => Some(start),
            Marker::Quote => {
                // Kommt nach dem ersten markierten Zitat noch Text, der in
                // keinem Zitat steht und kein weiterer Kopf ist, antwortet
                // jemand zwischen den Zeilen: nichts abschneiden.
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

    /// Steht vor dem Verlauf etwas zu lesen?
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

    /// Der Verlauf als Abschnitte von Wörtern. Köpfe und Einleitungen
    /// trennen Abschnitte, statt herausgeschnitten zu werden: Sonst entstünden
    /// über die Lücke Wortfolgen, die es nirgends gibt.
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

    /// Wie viele Nachrichten der Verlauf zitiert: gezählte Köpfe und
    /// Einleitungen.
    fn headers_from(&self, start: usize) -> u32 {
        let mut headers = 0;
        let mut previous_was_header = false;
        for row in self.rows.iter().filter(|row| row.start >= start) {
            let lower = row.text.trim_start_matches(['>', ' ']).to_lowercase();
            let is_header = lower.starts_with("von:")
                || lower.starts_with("from:")
                || is_attribution(&row.text)
                || is_original_separator(&row.text);
            // „-----Original-----“ und das „Von:“ darunter sind ein Kopf.
            if is_header && !previous_was_header {
                headers += 1;
            }
            previous_was_header = is_header && is_original_separator(&row.text);
        }
        headers
    }

    /// Der Körper bis vor `ende` (Knoten bzw. Zeile), im Format des Körpers.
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

/// „Am 14.12.2026 um 09:12 schrieb Jana Albrecht:“, „On … wrote:“.
fn is_attribution(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    lower.ends_with(':')
        && lower.len() < 300
        && (lower.contains(" schrieb") || lower.contains(" wrote") || lower.contains(" a écrit"))
}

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

/// Eine Zeile eines Mailkopfs im Zitat („Von: …“, „Betreff: …“).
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

/// „Von:“ bzw. „From:“, und in den nächsten Zeilen ein „Gesendet:“/„Date:“.
fn is_outlook_header(rows: &[&str]) -> bool {
    let Some(first) = rows.first() else {
        return false;
    };
    let first = first.trim_start_matches(['>', ' ']).to_lowercase();
    if !(first.starts_with("von:") || first.starts_with("from:")) {
        return false;
    }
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
        // Leerzeilen sind wie bei HTML keine Zeilen: Die vor einem Zitat
        // beendete sonst den Vergleich der Signaturen, der hinten beginnt.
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
        .expect("aus dem Speicher lesen schlägt nicht fehl")
}

/// Elemente, die eine Zeile beenden.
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
/// Elemente, deren Inhalt niemand liest.
const SILENT: &[&str] = &["head", "style", "script", "title", "template", "noscript"];

struct Reader {
    number: usize,
    rows: Vec<Line>,
    row: String,
    line_start: Option<usize>,
    line_in_quote: bool,
    quote_depth: usize,
    markers: Vec<(usize, Marker)>,
    /// Nur Text sammeln, keine Marken suchen — für den Blick in einen
    /// Teilbaum, der selbst gerade als Marke geprüft wird.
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
                    // Nummern trotzdem vergeben, damit sie zu `html_bis` passen.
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

/// Wie viele Knoten ein Teilbaum hat (er selbst eingeschlossen).
fn count_rows(node: &Handle) -> usize {
    1 + node.children.borrow().iter().map(count_rows).sum::<usize>()
}

/// Der Text eines Teilbaums mit Zeilenumbrüchen an Blockgrenzen.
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

    // Köpfe, die nur als Text dastehen: „-----Ursprüngliche Nachricht-----“,
    // ein „Von:/Gesendet:“ ohne Rahmen, „Am … schrieb …:“ vor einem Zitat,
    // „Weitergeleitete Nachricht“.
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

/// Das HTML bis vor den Knoten mit der Vorordnungs-Nummer `ende`: Er und
/// alles, was danach kommt, fällt weg; was davor steht, bleibt mit seinen
/// Eltern stehen. Eltern, in denen nichts mehr steht, fallen mit.
fn html_until(html: &str, end: usize) -> String {
    let dom = dom(html);
    if let Some(node) = find(&dom.document, end, &mut 0) {
        truncate(&node);
    }
    let mut output = Vec::new();
    let root: SerializableHandle = dom.document.clone().into();
    html5ever::serialize(&mut output, &root, Default::default())
        .expect("in den Speicher schreiben schlägt nicht fehl");
    String::from_utf8(output).unwrap_or_default()
}

/// Den Knoten mit der Nummer `ziel` in Vorordnung, gezählt wie im `Leser`.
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

/// Entfernt den Knoten, seine folgenden Geschwister und auf jeder Ebene
/// darüber die folgenden Geschwister der Vorfahren. Ein Vorfahr, in dem
/// danach nichts mehr zu sehen ist, geht mit: Von einer Signatur in einer
/// Tabelle bliebe sonst der leere Rahmen mit seiner Linie.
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

/// Ein Element, das nur umschliesst — nicht das Gerüst des Dokuments.
fn is_wrapper(node: &Handle) -> bool {
    matches!(&node.data, NodeData::Element { name, .. }
        if !matches!(&*name.local, "html" | "body"))
}

/// Elemente, die auch ohne Text etwas zeigen.
const VISIBLE: &[&str] = &[
    "img", "svg", "picture", "video", "audio", "canvas", "object", "embed", "iframe", "hr",
    "input", "button",
];

/// Steht in dem Teilbaum noch etwas? Auch der Text eines `<style>` zählt: Er
/// formt, was davor steht.
fn has_content(node: &Handle) -> bool {
    match &node.data {
        NodeData::Text { contents } => !contents.borrow().trim().is_empty(),
        NodeData::Element { name, .. } if VISIBLE.contains(&&*name.local) => true,
        _ => node.children.borrow().iter().any(has_content),
    }
}

// ---------------------------------------------------------------------------
// Beleg: Steht der Verlauf im Gespräch?
// ---------------------------------------------------------------------------

/// Kleingeschriebene Wörter, ohne Satzzeichen und Zitatzeichen.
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

/// Ob der Verlauf im übrigen Gespräch vorkommt. Gezählt werden Folgen von
/// vier Wörtern je Abschnitt: Zeilenumbrüche, Zitatzeichen und andere
/// Formatierung ändern daran nichts, eine fremde Mail aber fast alles. 90 %
/// lassen Platz für Kleinigkeiten (ein umbrochenes Datum, eine
/// „[cid:…]“-Marke), nicht für einen Absatz, den es sonst nirgends gibt.
/// Abschnitte unter vier Wörtern zählen Wort für Wort.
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
    // Nichts zu vergleichen heisst: nichts, was verloren gehen könnte.
    all == 0 || found * 10 >= all * 9
}

// ---------------------------------------------------------------------------
// Wiederholte Signatur
// ---------------------------------------------------------------------------

struct Signature {
    /// Wo sie beginnt (Knoten bzw. Zeile).
    start: usize,
    row: String,
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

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

/// Der gemeinsame Schluss mit früheren Nachrichten desselben Absenders, ohne
/// Gruss und Namen darüber — die gehören zur Nachricht.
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
        // Gruss und die Zeile mit dem Namen bleiben stehen.
        start += (closing + 2).min(range.len());
    }
    let signature = &own[start..];
    let readable: Vec<&str> = signature
        .iter()
        .map(|row| row.text.trim())
        .filter(|text| *text != "--" && has_letters(text))
        .collect();
    let chars: usize = readable.iter().map(|text| text.chars().count()).sum();
    // Zu wenig, um es eine Signatur zu nennen — und davor muss etwas
    // bleiben, das kein Gruss ist.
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
