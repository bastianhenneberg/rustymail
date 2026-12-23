//! Schreibdokument ↔ HTML.
//!
//! **Hinaus** geht eine feste, schlichte Form, die jedes Mailprogramm zeigt:
//! `<div>` je Absatz (wie Gmail und Apple Mail, ohne Abstand dazwischen —
//! eine leere Zeile ist ein leerer Absatz), Listen als `<ul>`/`<ol>`,
//! Zitate als `<blockquote type="cite">`, Auszeichnung als `<b>`, `<i>`,
//! `<u>`, `<s>`, Farbe als `<span style="color:…">`, Größe am Absatz. Keine
//! Klassen, kein `<style>`-Block: Gmail wirft beides teils weg.
//!
//! **Herein** kommt jedes HTML — das eigene zurück (Entwurf), ein Original
//! zum Zitieren, Eingefügtes aus dem Browser. Bereinigt wird vorher
//! (`koerper::bereinigen`, beim Einfügen `signatur_bereinigen`); hier fällt
//! zusätzlich weg, was ein Verweisziel sein könnte und keines sein darf
//! (`javascript:`, `data:`). Was sich nicht abbilden lässt (Tabellen),
//! bleibt als `Blockart::Bewahrt` — dessen HTML wird herein und hinaus
//! noch einmal mit `koerper::bereinigen` gefasst (#11537).
//!
//! Zusicherung, von den Tests gehalten: Dokument → HTML → Dokument ergibt
//! dasselbe Dokument.

use std::rc::Rc;

use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};

use super::{BlockKind, ComposeBlock, ComposeDocument, FontSize, InlineImage, Run, TextAlign};

// ─── Hinaus ────────────────────────────────────────────────────────────────

/// Das ganze HTML-Dokument einer Mail.
pub fn as_html(document: &ComposeDocument) -> String {
    html_frame(&as_html_body(document))
}

/// Steht am `<body>` jeder formatiert gebauten Mail. Daran erkennt der
/// Kern einen eigenen Entwurf vom Server als formatiert wieder — auch wenn
/// er eine HTML-Signatur trägt wie ein Klartext-Entwurf mit Signatur.
pub(crate) const FORMATTED_MARKER: &str = "data-rustymail-formatiert";

pub(crate) fn html_frame(body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head>\
         <body style=\"font-family:sans-serif\" {FORMATTED_MARKER}=\"1\">\n{body}</body></html>\n"
    )
}

/// Nur der Inhalt von `<body>`.
pub fn as_html_body(document: &ComposeDocument) -> String {
    blocks_as_html(&document.blocks)
}

pub(crate) const QUOTE_START: &str = "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:2px solid #ccc;padding-left:1ex\">";

/// Eine Folge von Blöcken als HTML. Eigene Funktion, weil beim Bauen einer
/// Mail die Signatur zwischen eigenen Text und Zitat kommt.
pub(crate) fn blocks_as_html(blocks: &[ComposeBlock]) -> String {
    let mut out = String::with_capacity(blocks.len() * 48);
    let mut quote_depth = 0u32;
    // Offene Listen von außen nach innen: (nummeriert, Punkt offen).
    let mut lists: Vec<(bool, bool)> = Vec::new();

    fn close_lists(out: &mut String, lists: &mut Vec<(bool, bool)>, until: usize) {
        while lists.len() > until {
            let (numbered, item_open) = lists.pop().unwrap_or_default();
            if item_open {
                out.push_str("</li>");
            }
            out.push_str(if numbered { "</ol>\n" } else { "</ul>\n" });
        }
    }

    for block in blocks {
        if block.quote != quote_depth || !block.kind.is_list() {
            close_lists(&mut out, &mut lists, 0);
        }
        while quote_depth > block.quote {
            out.push_str("</blockquote>\n");
            quote_depth -= 1;
        }
        while quote_depth < block.quote {
            out.push_str(QUOTE_START);
            out.push('\n');
            quote_depth += 1;
        }
        let size = block_style(block, "");
        match &block.kind {
            BlockKind::Paragraph => {
                out.push_str(&format!("<div{size}>"));
                runs_as_html(&block.runs, &mut out);
                out.push_str("</div>\n");
            }
            BlockKind::Heading { level } => {
                let level = (*level).clamp(1, 3);
                let style = block_style(block, "margin:0");
                out.push_str(&format!("<h{level}{style}>"));
                runs_as_html(&block.runs, &mut out);
                out.push_str(&format!("</h{level}>\n"));
            }
            BlockKind::Bullet { depth } | BlockKind::Numbered { depth } => {
                let numbered = matches!(block.kind, BlockKind::Numbered { .. });
                let target = *depth as usize + 1;
                if lists.len() > target {
                    close_lists(&mut out, &mut lists, target);
                }
                if lists.len() == target && lists.last().is_some_and(|l| l.0 != numbered) {
                    close_lists(&mut out, &mut lists, target - 1);
                }
                if lists.len() == target
                    && let Some(upper) = lists.last_mut()
                    && upper.1
                {
                    out.push_str("</li>\n");
                    upper.1 = false;
                }
                while lists.len() < target {
                    out.push_str(if numbered {
                        "<ol style=\"margin:0;padding-left:1.5em\">\n"
                    } else {
                        "<ul style=\"margin:0;padding-left:1.5em\">\n"
                    });
                    lists.push((numbered, false));
                }
                out.push_str(&format!("<li{size}>"));
                runs_as_html(&block.runs, &mut out);
                if let Some(upper) = lists.last_mut() {
                    upper.1 = true;
                }
            }
            BlockKind::Preserved { html } => {
                // Noch einmal bereinigen, obwohl es beim Hereinkommen schon
                // geschah: Ein gespeicherter Entwurf kann von einem älteren,
                // nachgiebigeren Bereiniger stammen, und über die FFI-Grenze
                // kommt jedes Dokument. Was hinausgeht, geht an fremde
                // Mailprogramme (#11537). Harmloses bleibt bytegleich.
                out.push_str(crate::body::sanitize(html.trim()).trim());
                out.push('\n');
            }
        }
    }
    close_lists(&mut out, &mut lists, 0);
    while quote_depth > 0 {
        out.push_str("</blockquote>\n");
        quote_depth -= 1;
    }
    out
}

/// Das `style`-Attribut eines Blocks: `vorweg`, Größe und Ausrichtung.
fn block_style(block: &ComposeBlock, prefix: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !prefix.is_empty() {
        parts.push(prefix.to_owned());
    }
    if let Some(px) = block.size.pixel() {
        parts.push(format!("font-size:{px}px"));
    }
    if let Some(value) = block.align.css() {
        parts.push(format!("text-align:{value}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", parts.join(";"))
    }
}

fn runs_as_html(runs: &[Run], out: &mut String) {
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    if text.is_empty() {
        // Ohne `<br>` hat ein leerer Absatz keine Höhe.
        out.push_str("<br>");
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut position = 0usize; // Zeichen-Stelle im ganzen Block
    for run in runs {
        if let Some(image) = &run.image {
            out.push_str(&image_tag(image, run.link.as_deref()));
            position += run.text.chars().count();
            continue;
        }
        let mut opening = String::new();
        let mut closing: Vec<&str> = Vec::new();
        if let Some(target) = &run.link {
            opening.push_str(&format!("<a href=\"{}\">", escape_attribute(target)));
            closing.push("</a>");
        }
        if let Some(color) = &run.color {
            opening.push_str(&format!("<span style=\"color:{color}\">"));
            closing.push("</span>");
        }
        for (to, opening_tag, closing_tag) in [
            (run.bold, "<b>", "</b>"),
            (run.italic, "<i>", "</i>"),
            (run.underline, "<u>", "</u>"),
            (run.strikethrough, "<s>", "</s>"),
        ] {
            if to {
                opening.push_str(opening_tag);
                closing.push(closing_tag);
            }
        }
        out.push_str(&opening);
        for char_here in run.text.chars() {
            let before = position.checked_sub(1).map(|i| chars[i]);
            let after = chars.get(position + 1).copied();
            match char_here {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\n' => out.push_str("<br>"),
                '\t' => out.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
                ' ' => {
                    // HTML zieht Leerraum zusammen und wirft ihn am Rand
                    // einer Zeile weg. Wo ein Leerzeichen sonst verschwände,
                    // steht ein festes.
                    let at_edge =
                        matches!(before, None | Some('\n')) || matches!(after, None | Some('\n'));
                    if at_edge || before == Some(' ') {
                        out.push_str("&nbsp;");
                    } else {
                        out.push(' ');
                    }
                }
                other => out.push(other),
            }
            position += 1;
        }
        for closing_tag in closing.iter().rev() {
            out.push_str(closing_tag);
        }
    }
    // Ein Umbruch am Ende braucht ein zweites `<br>`, sonst sieht man ihn nicht.
    if text.ends_with('\n') {
        out.push_str("<br>");
    }
}

fn image_tag(image: &InlineImage, link: Option<&str>) -> String {
    let size = if image.width > 0 && image.height > 0 {
        format!(" width=\"{}\" height=\"{}\"", image.width, image.height)
    } else {
        String::new()
    };
    let marker = format!(
        "<img src=\"cid:{}\" alt=\"{}\"{size} style=\"max-width:100%;height:auto\">",
        escape_attribute(&image.content_id),
        escape_attribute(&image.old),
    );
    match link {
        Some(target) => format!("<a href=\"{}\">{marker}</a>", escape_attribute(target)),
        None => marker,
    }
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ─── Herein ────────────────────────────────────────────────────────────────

/// Liest (bereits bereinigtes) HTML als Schreibdokument. Die eingesetzte
/// HTML-Signatur (Marke `data-rustymail-signatur`) fällt weg: Sie kommt beim
/// Bauen der Mail wieder hinzu und stünde sonst doppelt da.
pub fn from_html(html: &str) -> ComposeDocument {
    let dom = match html5ever::parse_document(RcDom::default(), Default::default())
        .from_utf8()
        .read_from(&mut html.as_bytes())
    {
        Ok(dom) => dom,
        Err(_) => return ComposeDocument::default(),
    };
    let mut reader = Reader::default();
    reader.node(&dom.document, &Style::default());
    reader.finish();
    let mut document = ComposeDocument {
        blocks: reader.blocks,
    };
    // Leere Absätze am Ende sind Reste von `<br>` und Rahmen.
    while document.blocks.len() > 1 && document.blocks.last().is_some_and(ComposeBlock::is_empty) {
        document.blocks.pop();
    }
    document.normalize();
    document
}

/// Was eingefügtes HTML ergab.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Insertion {
    pub document: ComposeDocument,
    /// Eingebettete (`data:`) Bilder. Die Oberfläche legt sie beim Entwurf
    /// ab (`Kern::entwurf_bilder_ablegen`), bevor sie das Dokument speichert.
    pub images: Vec<super::ComposeImage>,
    pub hints: Vec<String>,
}

/// Eingefügtes HTML (aus dem Browser, einem anderen Mailprogramm): erst
/// bereinigt wie eine Signatur, `data:`-Bilder werden eigene Bilder, fremde
/// Bilder fallen weg — der Editor holt nichts aus dem Netz.
pub fn insert_from_html(html: &str) -> Insertion {
    let mut hints = Vec::new();
    let clean_name = crate::signature::sanitize_signature(html, &mut hints);
    let (clean_name, images) =
        crate::signature::extract_data_images_with(&clean_name, &mut hints, super::CID_IMAGE);
    let others = crate::signature::img_sources(&clean_name)
        .iter()
        .filter(|source| !source.trim().to_ascii_lowercase().starts_with("cid:"))
        .count();
    if others > 0 {
        hints.push(format!(
            "{others} Bild(er) von fremden Servern nicht übernommen — bitte als Datei einfügen."
        ));
    }
    let mut document = from_html(&clean_name);
    // Was schon ein Absatz ohne Inhalt war, bleibt nicht als Rest stehen.
    while document.blocks.len() > 1 && document.blocks[0].is_empty() {
        document.blocks.remove(0);
    }
    let images = images
        .into_iter()
        .map(|image| super::ComposeImage {
            content_id: image.content_id,
            file_name: image.file_name,
            media_type: image.media_type,
            content: image.content,
        })
        .collect();
    Insertion {
        document,
        images,
        hints,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_insert(html: String) -> Insertion {
    insert_from_html(&html)
}

#[derive(Debug, Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    color: Option<String>,
    link: Option<String>,
    quote: u32,
    /// Offene Listen von außen nach innen: nummeriert?
    lists: Vec<bool>,
    /// Die Art, die ein hier beginnender Block bekommt.
    kind: Option<BlockKind>,
    size: FontSize,
    align: TextAlign,
    preformatted: bool,
}

#[derive(Default)]
struct Reader {
    blocks: Vec<ComposeBlock>,
    /// Der Block, der gerade entsteht.
    pending: Option<ComposeBlock>,
    /// Ein `<p>` hat einen Abstand danach; vor dem nächsten Block steht dann
    /// ein leerer Absatz.
    spacing: bool,
}

impl Reader {
    fn begin_block(&mut self, style: &Style) -> &mut ComposeBlock {
        if self.pending.is_none() {
            if self.spacing && self.blocks.last().is_some_and(|last| !last.is_empty()) {
                let mut empty = ComposeBlock::empty();
                empty.quote = self.blocks.last().map_or(0, |b| b.quote);
                self.blocks.push(empty);
            }
            self.spacing = false;
            self.pending = Some(ComposeBlock {
                kind: style.kind.clone().unwrap_or(BlockKind::Paragraph),
                quote: style.quote,
                size: style.size,
                align: style.align,
                runs: Vec::new(),
            });
        }
        self.pending.as_mut().expect("eben angelegt")
    }

    /// Schliesst den offenen Block. Ein Umbruch am Ende (`<br>` vor `</div>`)
    /// zählt nicht — außer er ist alles, dann ist es ein leerer Absatz.
    fn finish(&mut self) {
        let Some(mut block) = self.pending.take() else {
            return;
        };
        if let Some(last) = block.runs.last_mut()
            && last.image.is_none()
            && last.text.ends_with('\n')
        {
            last.text.pop();
        }
        block.normalize();
        self.blocks.push(block);
    }

    fn text(&mut self, text: &str, style: &Style) {
        let text = if style.preformatted {
            text.replace("\r\n", "\n")
        } else {
            // Leerraum zusammenziehen wie HTML, aber nur ASCII-Leerraum:
            // ein festes Leerzeichen bleibt eines (und wird ein normales).
            let mut out = String::with_capacity(text.len());
            let mut empty = false;
            for chars in text.chars() {
                if matches!(chars, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                    if !empty {
                        out.push(' ');
                    }
                    empty = true;
                } else {
                    out.push(chars);
                    empty = false;
                }
            }
            // Am Anfang einer Zeile trägt Leerraum nichts.
            let before = self
                .pending
                .as_ref()
                .and_then(|block| block.runs.last())
                .and_then(|run| run.text.chars().last());
            if matches!(before, None | Some(' ') | Some('\n')) {
                out = out.trim_start_matches(' ').to_owned();
            }
            if out.is_empty() {
                return;
            }
            out.replace('\u{a0}', " ")
        };
        if text.is_empty() {
            return;
        }
        let run = Run {
            text,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strikethrough: style.strikethrough,
            color: style.color.clone(),
            link: style.link.clone(),
            image: None,
        };
        self.begin_block(style).runs.push(run);
    }

    fn node(&mut self, node: &Handle, style: &Style) {
        match &node.data {
            NodeData::Document => self.children(node, style),
            NodeData::Text { contents } => {
                let text = contents.borrow().to_string();
                self.text(&text, style);
            }
            NodeData::Element { name, attrs, .. } => {
                let marker = name.local.to_ascii_lowercase().to_string();
                let attribute = |wanted: &str| -> Option<String> {
                    attrs
                        .borrow()
                        .iter()
                        .find(|attribute| (*attribute.name.local).eq_ignore_ascii_case(wanted))
                        .map(|attribute| attribute.value.to_string())
                };
                if attribute(crate::signature::MARKER).is_some() {
                    return;
                }
                let mut style = style.clone();
                if marker == "center" {
                    style.align = TextAlign::Center;
                } else if marker != "img"
                    && let Some(align) = attribute("align").and_then(|w| read_align(&w))
                {
                    style.align = align;
                }
                if let Some(css) = attribute("style") {
                    read_style(&css, &mut style);
                }
                match marker.as_str() {
                    "head" | "style" | "title" | "script" | "template" => {}
                    "br" => {
                        let block = self.begin_block(&style);
                        block.runs.push(Run {
                            text: "\n".into(),
                            ..Run::default()
                        });
                    }
                    "img" => {
                        let source = attribute("src").unwrap_or_default();
                        let Some(content_id) = source
                            .trim()
                            .get(..4)
                            .filter(|start| start.eq_ignore_ascii_case("cid:"))
                            .map(|_| source.trim()[4..].to_owned())
                        else {
                            return;
                        };
                        let number = |name: &str| {
                            attribute(name)
                                .and_then(|value| {
                                    value.trim().trim_end_matches("px").parse::<u32>().ok()
                                })
                                .unwrap_or(0)
                        };
                        let image = InlineImage {
                            content_id,
                            width: number("width"),
                            height: number("height"),
                            old: attribute("alt").unwrap_or_default(),
                        };
                        let mut run = Run::image(image);
                        run.link = style.link.clone();
                        self.begin_block(&style).runs.push(run);
                    }
                    "table" | "hr" | "svg" | "video" | "audio" | "iframe" | "object" | "math" => {
                        self.finish();
                        // Das Zurückschreiben aus dem Baum liest anders als
                        // der Bereiniger davor; also danach bereinigen. Was
                        // zu Recht bleibt, ändert sich dabei nicht.
                        let html = crate::body::sanitize(&serialize(node));
                        if !html.trim().is_empty() {
                            self.blocks.push(ComposeBlock {
                                kind: BlockKind::Preserved { html },
                                quote: style.quote,
                                size: FontSize::Normal,
                                align: TextAlign::Left,
                                runs: Vec::new(),
                            });
                        }
                    }
                    "blockquote" => {
                        self.finish();
                        style.quote = (style.quote + 1).min(64);
                        style.kind = None;
                        self.children(node, &style);
                        self.finish();
                    }
                    "ul" | "ol" | "menu" | "dir" => {
                        self.finish();
                        style.lists.push(marker == "ol");
                        style.kind = None;
                        self.children(node, &style);
                        self.finish();
                    }
                    "li" => {
                        self.finish();
                        let depth = (style.lists.len().max(1) - 1) as u32;
                        let depth = depth.min(super::LIST_LEVEL_MAX);
                        style.kind = Some(if style.lists.last().copied().unwrap_or(false) {
                            BlockKind::Numbered { depth }
                        } else {
                            BlockKind::Bullet { depth }
                        });
                        self.children(node, &style);
                        self.finish();
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        self.finish();
                        let level = marker[1..].parse::<u32>().unwrap_or(1).min(3);
                        style.kind = Some(BlockKind::Heading { level });
                        style.bold = false;
                        self.children(node, &style);
                        self.finish();
                    }
                    "pre" => {
                        self.finish();
                        style.preformatted = true;
                        self.children(node, &style);
                        self.finish();
                    }
                    "p" | "div" | "center" | "section" | "article" | "header" | "footer"
                    | "address" | "dd" | "dt" | "dl" | "figure" | "figcaption" | "main" | "nav"
                    | "aside" | "body" | "html" | "form" | "fieldset" | "details" | "summary" => {
                        self.finish();
                        self.children(node, &style);
                        self.finish();
                        // `<p>` hat in jedem Programm einen Abstand darunter,
                        // außer der Absender hat ihn abgestellt (Outlook:
                        // `margin:0`).
                        if marker == "p"
                            && style.lists.is_empty()
                            && !attribute("style")
                                .is_some_and(|css| css.to_ascii_lowercase().contains("margin"))
                        {
                            self.spacing = true;
                        }
                    }
                    other => {
                        match other {
                            "b" | "strong" => style.bold = true,
                            "i" | "em" | "cite" | "dfn" | "var" => style.italic = true,
                            "u" | "ins" => style.underline = true,
                            "s" | "strike" | "del" => style.strikethrough = true,
                            "a" => {
                                style.link =
                                    attribute("href").and_then(|target| link_target(&target));
                            }
                            "font" => {
                                if let Some(color) = attribute("color").and_then(|f| read_color(&f))
                                {
                                    style.color = Some(color);
                                }
                                if let Some(size) = attribute("size") {
                                    style.size = match size.trim() {
                                        "1" | "2" | "-1" | "-2" => FontSize::Small,
                                        "4" | "5" | "6" | "7" | "+1" | "+2" | "+3" => {
                                            FontSize::Large
                                        }
                                        _ => style.size,
                                    };
                                }
                            }
                            _ => {}
                        }
                        self.children(node, &style);
                    }
                }
            }
            _ => {}
        }
    }

    fn children(&mut self, node: &Handle, style: &Style) {
        for kind in node.children.borrow().iter() {
            self.node(kind, style);
        }
    }
}

fn serialize(node: &Rc<markup5ever_rcdom::Node>) -> String {
    let mut out = Vec::new();
    let handle: SerializableHandle = node.clone().into();
    let options = html5ever::serialize::SerializeOpts {
        traversal_scope: html5ever::serialize::TraversalScope::IncludeNode,
        create_missing_parent: true,
        ..Default::default()
    };
    if html5ever::serialize::serialize(&mut out, &handle, options).is_err() {
        return String::new();
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Was ein `style`-Attribut zur Auszeichnung beiträgt.
fn read_style(css: &str, style: &mut Style) {
    for declaration in css.split(';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        let value = value.trim_end_matches("!important").trim();
        match name.as_str() {
            "font-weight" => {
                style.bold = match value {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    number => number.parse::<u32>().map_or(style.bold, |z| z >= 600),
                };
            }
            "font-style" => style.italic = value.contains("italic") || value.contains("oblique"),
            "text-decoration" | "text-decoration-line" => {
                if value.contains("underline") {
                    style.underline = true;
                }
                if value.contains("line-through") {
                    style.strikethrough = true;
                }
                if value == "none" {
                    style.underline = false;
                    style.strikethrough = false;
                }
            }
            "color" => {
                if let Some(color) = read_color(value) {
                    style.color = Some(color);
                }
            }
            "font-size" => style.size = read_size(value).unwrap_or(style.size),
            "text-align" => style.align = read_align(value).unwrap_or(style.align),
            _ => {}
        }
    }
}

fn read_align(value: &str) -> Option<TextAlign> {
    match value.trim().to_ascii_lowercase().as_str() {
        "center" | "middle" | "-webkit-center" | "-moz-center" => Some(TextAlign::Center),
        "right" | "end" | "-webkit-right" => Some(TextAlign::Right),
        "left" | "start" | "justify" | "-webkit-left" => Some(TextAlign::Left),
        _ => None,
    }
}

fn read_size(value: &str) -> Option<FontSize> {
    let value = value.trim();
    match value {
        "xx-small" | "x-small" | "small" | "smaller" => return Some(FontSize::Small),
        "medium" => return Some(FontSize::Normal),
        "large" | "x-large" | "xx-large" | "larger" => return Some(FontSize::Large),
        _ => {}
    }
    let (number, unit) = value.split_at(
        value
            .find(|c: char| c.is_ascii_alphabetic() || c == '%')
            .unwrap_or(value.len()),
    );
    let number: f32 = number.trim().parse().ok()?;
    let px = match unit {
        "px" | "" => number,
        "pt" => number * 4.0 / 3.0,
        "em" | "rem" => number * 16.0,
        "%" => number * 16.0 / 100.0,
        _ => return None,
    };
    Some(if px <= 13.0 {
        FontSize::Small
    } else if px >= 17.0 {
        FontSize::Large
    } else {
        FontSize::Normal
    })
}

/// Eine Farbe als `#rrggbb`, oder `None`, wenn sie nicht zu lesen ist.
pub(crate) fn read_color(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        let full = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 => hex.to_owned(),
            _ => return None,
        };
        if full.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(format!("#{full}"));
        }
        return None;
    }
    if let Some(inner) = value
        .strip_prefix("rgb(")
        .or_else(|| value.strip_prefix("rgba("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<u8> = inner
            .split([',', ' ', '/'])
            .filter(|part| !part.trim().is_empty())
            .take(3)
            .filter_map(|part| part.trim().parse::<f32>().ok())
            .map(|number| number.clamp(0.0, 255.0) as u8)
            .collect();
        if parts.len() == 3 {
            return Some(format!("#{:02x}{:02x}{:02x}", parts[0], parts[1], parts[2]));
        }
        return None;
    }
    let name = match value.as_str() {
        "black" => "#000000",
        "white" => "#ffffff",
        "red" => "#ff0000",
        "green" => "#008000",
        "blue" => "#0000ff",
        "gray" | "grey" => "#808080",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "navy" => "#000080",
        "maroon" => "#800000",
        "teal" => "#008080",
        _ => return None,
    };
    Some(name.to_owned())
}

/// Nur Ziele, die ein Empfänger gefahrlos öffnen kann.
pub(crate) fn link_target(target: &str) -> Option<String> {
    let target = target.trim();
    let lower = target.to_ascii_lowercase();
    let allowed = ["http://", "https://", "mailto:", "tel:", "ftp://"]
        .iter()
        .any(|start| lower.starts_with(start));
    (allowed && target.len() > 4).then(|| target.to_owned())
}
