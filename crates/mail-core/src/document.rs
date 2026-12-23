//! Aus HTML wird ein **Dokument** — und das zeichnet jede Plattform selbst.
//!
//! Der Schnitt ist die eigentliche Entscheidung hinter Aufgabe #9869. Die
//! naheliegenden Wege waren eine eingebettete WebView (ausdrücklich nicht
//! gewollt: Skript-Laufzeit und eigener Netzzugang in der Anzeige fremder
//! Post) oder eine vollständige HTML-Maschine wie Blitz (ein zweites grosses
//! Stück Software, dessen Ausgabe trotzdem nicht in eine native Liste passt).
//!
//! Stattdessen: Der Kern macht aus dem bereinigten HTML eine **flache Folge
//! von Blöcken** mit Textabschnitten. Die trägt alles, was eine Mail
//! braucht — Absätze, Überschriften, Listen, Zitate, Links, Tabellenzeilen —
//! und nichts, was sie nicht braucht. Gezeichnet wird sie mit den
//! Bordmitteln der jeweiligen Plattform: Iced auf dem Desktop, SwiftUI auf
//! iOS, Compose auf Android. Drei Darstellungen, eine Lesart.
//!
//! **Flach und nicht verschachtelt** aus zwei Gründen: Eine Liste zeichnet
//! sich leichter, wenn sie eine Folge von Punkten mit Ebene ist statt eines
//! Baums; und die FFI-Grenze trägt keine rekursiven Aufzählungen ohne
//! Umschweife.

use std::rc::Rc;

use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom};

/// Ein Stück Text mit seiner Auszeichnung.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextSection {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// Zieladresse, falls der Abschnitt ein Verweis ist.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Block {
    Paragraph {
        sections: Vec<TextSection>,
        /// Wie tief zitiert. Mail-Verläufe stapeln das gern vierfach.
        quote_level: u32,
    },
    Heading {
        level: u32,
        sections: Vec<TextSection>,
    },
    ListItem {
        sections: Vec<TextSection>,
        depth: u32,
        /// Bei nummerierten Listen die Nummer, sonst leer.
        number: Option<u32>,
    },
    Divider,
    ComposeImage {
        /// `cid:…` für Inline-Bilder, sonst die ursprüngliche Adresse.
        source: String,
        old: String,
    },
    TableRow {
        cells: Vec<String>,
        header_line: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MailDocument {
    pub blocks: Vec<Block>,
}

impl MailDocument {
    /// Der reine Text des Dokuments — für Vorschauzeilen und die Suche.
    pub fn as_text(&self) -> String {
        let mut rows = Vec::new();
        for block in &self.blocks {
            match block {
                Block::Paragraph { sections, .. } | Block::Heading { sections, .. } => {
                    rows.push(merge_adjacent(sections));
                }
                Block::ListItem { sections, .. } => {
                    rows.push(format!("• {}", merge_adjacent(sections)));
                }
                Block::TableRow { cells, .. } => rows.push(cells.join(" | ")),
                Block::ComposeImage { old, .. } if !old.is_empty() => rows.push(format!("[{old}]")),
                Block::ComposeImage { .. } | Block::Divider => {}
            }
        }
        rows.retain(|row| !row.trim().is_empty());
        rows.join("\n")
    }
}

fn merge_adjacent(sections: &[TextSection]) -> String {
    sections
        .iter()
        .map(|section| section.text.as_str())
        .collect::<String>()
        .trim()
        .to_owned()
}

/// [`aus_html`] für iOS und Android: Die gefalteten Fassungen (`faden.rs`)
/// kommen als HTML, die schlichte Ansicht zeichnet aber ein Dokument. Eine
/// freie Funktion, keine Methode des Kerns — die Apps implementieren dessen
/// Schnittstelle selbst.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn document_from_html(html: String) -> MailDocument {
    from_html(&html)
}

/// Wandelt (bereits bereinigtes) HTML in ein Dokument.
pub fn from_html(html: &str) -> MailDocument {
    let dom = html5ever::parse_document(RcDom::default(), Default::default())
        .from_utf8()
        .read_from(&mut html.as_bytes())
        .unwrap_or_else(|_| {
            html5ever::parse_document(RcDom::default(), Default::default())
                .from_utf8()
                .read_from(&mut "".as_bytes())
                .expect("leeres Dokument")
        });

    let mut builder = Builder::default();
    builder.node(&dom.document, Style::default());
    builder.finish_paragraph();
    MailDocument {
        blocks: builder.blocks,
    }
}

#[derive(Debug, Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    link: Option<String>,
    list_level: u32,
    /// Nummer des nächsten Punkts, falls in einer nummerierten Liste.
    number: Option<u32>,
    /// In `<pre>` bleiben Leerzeichen und Umbrüche stehen.
    preformatted: bool,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    pending: Vec<TextSection>,
    quote_level: u32,
}

impl Builder {
    fn append_text(&mut self, text: &str, style: &Style) {
        if style.preformatted {
            self.append_piece(text.to_owned(), style);
            return;
        }

        // Leerraum zusammenziehen wie HTML es tut — aber führenden und
        // folgenden getrennt behandeln. Wer beides mit `trim` wegwirft, klebt
        // `Das ist` und `wichtig` zusammen, sobald zwischen ihnen eine
        // Auszeichnung steht. Das sieht man erst im fertigen Text, und dann
        // sucht man es im Zeichner statt hier.
        let leading = text.starts_with(char::is_whitespace);
        let trailing = text.ends_with(char::is_whitespace);
        let core = text.split_whitespace().collect::<Vec<_>>().join(" ");

        if core.is_empty() {
            // Reiner Leerraum zwischen zwei Marken: genau ein Leerzeichen,
            // und nur wenn davor schon etwas steht.
            if (leading || trailing) && self.ends_with_char() {
                self.append_piece(" ".to_owned(), style);
            }
            return;
        }

        let mut composed = String::with_capacity(core.len() + 2);
        if leading && self.ends_with_char() {
            composed.push(' ');
        }
        composed.push_str(&core);
        if trailing {
            composed.push(' ');
        }

        self.append_piece(composed, style);
    }

    /// Steht am Ende des bisher Gesammelten ein Zeichen, das kein Leerraum
    /// ist? Nur dann ist ein trennendes Leerzeichen sinnvoll.
    fn ends_with_char(&self) -> bool {
        self.pending
            .last()
            .and_then(|section| section.text.chars().last())
            .is_some_and(|chars| !chars.is_whitespace())
    }

    fn append_piece(&mut self, text: String, style: &Style) {
        if text.is_empty() {
            return;
        }

        // Gleich ausgezeichnete Nachbarn zusammenfassen: Sonst entsteht aus
        // `<b>Hallo</b><b> Welt</b>` zweimal dasselbe, und die Darstellung
        // bekommt doppelt so viele Stücke wie nötig.
        if let Some(last) = self.pending.last_mut() {
            if last.bold == style.bold && last.italic == style.italic && last.link == style.link {
                last.text.push_str(&text);
                return;
            }
        }

        self.pending.push(TextSection {
            text,
            bold: style.bold,
            italic: style.italic,
            link: style.link.clone(),
        });
    }

    fn finish_paragraph(&mut self) {
        if self
            .pending
            .iter()
            .all(|section| section.text.trim().is_empty())
        {
            self.pending.clear();
            return;
        }
        let sections = std::mem::take(&mut self.pending);
        let quote_level = self.quote_level;
        self.blocks.push(Block::Paragraph {
            sections,
            quote_level,
        });
    }

    fn finish_block(&mut self, block: Block) {
        self.finish_paragraph();
        self.blocks.push(block);
    }

    fn node(&mut self, node: &Handle, style: Style) {
        match &node.data {
            NodeData::Text { contents } => {
                let text = contents.borrow().to_string();
                self.append_text(&text, &style);
            }
            NodeData::Element { name, attrs, .. } => {
                let marker = name.local.to_ascii_lowercase().to_string();
                let attribute = |wanted: &str| -> Option<String> {
                    attrs
                        .borrow()
                        .iter()
                        .find(|attribute| &*attribute.name.local == wanted)
                        .map(|attribute| attribute.value.to_string())
                };

                match marker.as_str() {
                    // Was im Kopf steht, gehört nicht in den Text. `<style>`
                    // und `<title>` sind Textknoten — ohne diese Zeile stünde
                    // das Stylesheet mitten in der Mail.
                    "head" | "style" | "title" | "script" => return,

                    "br" => {
                        self.finish_paragraph();
                        return;
                    }
                    "hr" => {
                        self.finish_block(Block::Divider);
                        return;
                    }
                    "img" => {
                        let source = attribute("src").unwrap_or_default();
                        let old = attribute("alt").unwrap_or_default();
                        if !source.is_empty() || !old.is_empty() {
                            self.finish_block(Block::ComposeImage { source, old });
                        }
                        return;
                    }

                    "p" | "div" => self.finish_paragraph(),

                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        self.finish_paragraph();
                        let level = marker[1..].parse::<u32>().unwrap_or(1);
                        for kind in node.children.borrow().iter() {
                            self.node(kind, style.clone());
                        }
                        let sections = std::mem::take(&mut self.pending);
                        if !sections.is_empty() {
                            self.blocks.push(Block::Heading { level, sections });
                        }
                        return;
                    }

                    "blockquote" => {
                        self.finish_paragraph();
                        self.quote_level += 1;
                        for kind in node.children.borrow().iter() {
                            self.node(kind, style.clone());
                        }
                        self.finish_paragraph();
                        self.quote_level = self.quote_level.saturating_sub(1);
                        return;
                    }

                    "ul" | "ol" => {
                        self.finish_paragraph();
                        let mut inner = style.clone();
                        inner.list_level += 1;
                        inner.number = (marker == "ol").then_some(1);
                        for kind in node.children.borrow().iter() {
                            self.node(kind, inner.clone());
                            if let Some(number) = inner.number.as_mut() {
                                if is_tag(kind, "li") {
                                    *number += 1;
                                }
                            }
                        }
                        return;
                    }

                    "li" => {
                        self.finish_paragraph();
                        for kind in node.children.borrow().iter() {
                            self.node(kind, style.clone());
                        }
                        let sections = std::mem::take(&mut self.pending);
                        if !sections.is_empty() {
                            self.blocks.push(Block::ListItem {
                                sections,
                                depth: style.list_level.max(1),
                                number: style.number,
                            });
                        }
                        return;
                    }

                    "tr" => {
                        self.finish_paragraph();
                        let mut cells = Vec::new();
                        let mut header_line = false;
                        for kind in node.children.borrow().iter() {
                            if is_tag(kind, "td") || is_tag(kind, "th") {
                                if is_tag(kind, "th") {
                                    header_line = true;
                                }
                                let mut cell_builder = Builder::default();
                                cell_builder.node(kind, style.clone());
                                cell_builder.finish_paragraph();
                                cells.push(
                                    MailDocument {
                                        blocks: cell_builder.blocks,
                                    }
                                    .as_text(),
                                );
                            }
                        }
                        if cells.iter().any(|cell| !cell.trim().is_empty()) {
                            self.blocks.push(Block::TableRow { cells, header_line });
                        }
                        return;
                    }

                    _ => {}
                }

                let mut inner = style.clone();
                match marker.as_str() {
                    "b" | "strong" => inner.bold = true,
                    "i" | "em" => inner.italic = true,
                    "pre" | "code" => inner.preformatted = true,
                    "a" => inner.link = attribute("href"),
                    _ => {}
                }

                for kind in node.children.borrow().iter() {
                    self.node(kind, inner.clone());
                }

                if matches!(marker.as_str(), "p" | "div") {
                    self.finish_paragraph();
                }
            }
            NodeData::Document => {
                for kind in node.children.borrow().iter() {
                    self.node(kind, style.clone());
                }
            }
            _ => {
                for kind in node.children.borrow().iter() {
                    self.node(kind, style.clone());
                }
            }
        }
    }
}

fn is_tag(node: &Rc<markup5ever_rcdom::Node>, wanted: &str) -> bool {
    matches!(&node.data, NodeData::Element { name, .. }
        if name.local.to_ascii_lowercase().as_ref() as &str == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(block: &Block) -> String {
        match block {
            Block::Paragraph { sections, .. }
            | Block::Heading { sections, .. }
            | Block::ListItem { sections, .. } => merge_adjacent(sections),
            Block::TableRow { cells, .. } => cells.join(" | "),
            Block::ComposeImage { old, .. } => old.clone(),
            Block::Divider => "—".to_owned(),
        }
    }

    /// Was über die Grenze zu iOS und Android geht, liest sich wie am
    /// Desktop: gefaltetes HTML wird dasselbe Dokument.
    #[test]
    fn the_free_function_returns_the_same_document() {
        let html = "<p>Passt <b>so</b>.</p><blockquote><p>Alt</p></blockquote>";
        let document = document_from_html(html.to_owned());
        assert_eq!(document, from_html(html));
        assert_eq!(text_of(&document.blocks[0]), "Passt so.");
        assert_eq!(document.blocks.len(), 2);
    }

    #[test]
    fn paragraphs_stay_paragraphs() {
        let document = from_html("<p>Guten Tag,</p><p>anbei das Angebot.</p>");
        assert_eq!(document.blocks.len(), 2);
        assert_eq!(text_of(&document.blocks[0]), "Guten Tag,");
        assert_eq!(text_of(&document.blocks[1]), "anbei das Angebot.");
    }

    #[test]
    fn bold_and_italic_arrive_as_style() {
        let document = from_html("<p>Das ist <b>wichtig</b> und <i>schräg</i>.</p>");
        let Block::Paragraph { sections, .. } = &document.blocks[0] else {
            panic!("kein Absatz");
        };

        let bold = sections.iter().find(|a| a.bold).expect("nichts fett");
        assert_eq!(bold.text, "wichtig");
        let italic = sections.iter().find(|a| a.italic).expect("nichts kursiv");
        assert_eq!(italic.text, "schräg");
        // Und der Text bleibt vollständig.
        assert_eq!(merge_adjacent(sections), "Das ist wichtig und schräg.");
    }

    #[test]
    fn a_link_carries_its_target() {
        let document =
            from_html(r#"<p>Siehe <a href="https://beispiel.de/angebot">Angebot</a>.</p>"#);
        let Block::Paragraph { sections, .. } = &document.blocks[0] else {
            panic!("kein Absatz");
        };
        let link = sections
            .iter()
            .find(|a| a.link.is_some())
            .expect("kein Verweis");
        assert_eq!(link.text, "Angebot");
        assert_eq!(link.link.as_deref(), Some("https://beispiel.de/angebot"));
    }

    #[test]
    fn headings_keep_their_level() {
        let document = from_html("<h1>Gross</h1><h3>Kleiner</h3>");
        assert!(matches!(
            document.blocks[0],
            Block::Heading { level: 1, .. }
        ));
        assert!(matches!(
            document.blocks[1],
            Block::Heading { level: 3, .. }
        ));
    }

    #[test]
    fn lists_become_items_with_level_and_number() {
        let document = from_html("<ul><li>eins</li><li>zwei</li></ul>");
        let items: Vec<&Block> = document
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::ListItem { .. }))
            .collect();
        assert_eq!(items.len(), 2);
        assert_eq!(text_of(items[0]), "eins");

        let numbered = from_html("<ol><li>erstens</li><li>zweitens</li></ol>");
        let numbers: Vec<Option<u32>> = numbered
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::ListItem { number, .. } => Some(*number),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, vec![Some(1), Some(2)]);
    }

    #[test]
    fn a_quote_carries_its_level() {
        let document = from_html("<p>Ich schrieb:</p><blockquote><p>Hallo</p></blockquote>");
        let levels: Vec<u32> = document
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { quote_level, .. } => Some(*quote_level),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![0, 1], "Zitatebene nicht erkannt");
    }

    #[test]
    fn table_rows_stay_rows() {
        let document = from_html(
            "<table><tr><th>Posten</th><th>Preis</th></tr><tr><td>Pflege</td><td>120 €</td></tr></table>",
        );
        let rows: Vec<&Block> = document
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::TableRow { .. }))
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(matches!(
            rows[0],
            Block::TableRow {
                header_line: true,
                ..
            }
        ));
        assert_eq!(text_of(rows[1]), "Pflege | 120 €");
    }

    #[test]
    fn the_stylesheet_does_not_end_up_in_the_text() {
        // Der Fehler, den fast jede selbstgebaute HTML-zu-Text-Umwandlung
        // macht: `<style>` ist ein Textknoten, und sein Inhalt steht dann
        // mitten in der Mail.
        let document = from_html(
            "<html><head><style>.a{color:red}</style><title>Egal</title></head>\
             <body><p>Guten Tag</p></body></html>",
        );
        let text = document.as_text();
        assert!(!text.contains("color"), "Stylesheet im Text: {text:?}");
        assert!(!text.contains("Egal"), "Titel im Text: {text:?}");
        assert_eq!(text, "Guten Tag");
    }

    #[test]
    fn broken_html_does_not_break() {
        // Mail-HTML ist regelmässig kaputt. Nichts davon darf zu einer
        // Panik führen — ein Absturz beim Öffnen einer Mail ist das
        // Schlimmste, was ein Mailprogramm tun kann.
        for broken in [
            "<p>offen",
            "<b><i>verschachtelt falsch</b></i>",
            "<table><tr><td>ohne Ende",
            "<<<>>>",
            "",
            "<div><div><div><p>tief</p>",
        ] {
            let document = from_html(broken);
            let _ = document.as_text();
        }
    }

    #[test]
    fn whitespace_is_collapsed_but_not_swallowed() {
        let document = from_html("<p>Guten   Tag,\n   wie geht es?</p>");
        assert_eq!(text_of(&document.blocks[0]), "Guten Tag, wie geht es?");

        // Zwischen zwei Auszeichnungen darf das Leerzeichen nicht wegfallen.
        let with_style = from_html("<p><b>Angebot</b> <i>1147</i></p>");
        assert_eq!(text_of(&with_style.blocks[0]), "Angebot 1147");
    }

    #[test]
    fn an_image_becomes_its_own_block() {
        let document = from_html(r#"<p>Logo:</p><img src="cid:logo@firma" alt="Firmenlogo">"#);
        let image = document
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::ComposeImage { source, old } => Some((source.clone(), old.clone())),
                _ => None,
            })
            .expect("kein Bild");
        assert_eq!(image.0, "cid:logo@firma");
        assert_eq!(image.1, "Firmenlogo");
    }

    #[test]
    fn br_splits_lines() {
        let document = from_html("<p>Erste Zeile<br>Zweite Zeile</p>");
        assert_eq!(document.as_text(), "Erste Zeile\nZweite Zeile");
    }
}
