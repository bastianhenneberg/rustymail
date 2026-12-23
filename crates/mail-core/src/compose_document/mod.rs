//! Formatiert schreiben (#11452): das **Schreibdokument**.
//!
//! Wer eine Mail formatiert schreibt, schreibt in dieses Dokument — auf dem
//! Desktop direkt, auf iOS und Android über die Umwandlungen hier. Es ist
//! nicht dasselbe wie das Lese-`Dokument` (`crate::dokument`): Jenes muss
//! jede fremde Mail irgendwie zeigen, dieses muss jede Änderung verlustfrei
//! zurückgeben. Darum kennt es weniger, aber das genau.
//!
//! **Warum im Kern und nicht in den Plattform-Editoren.** Compose hat keinen
//! HTML-Export, `NSAttributedString` erzeugt ein ganzes Dokument mit
//! CSS-Klassen und Times-Schrift, je iOS-Fassung anders. Drei Ausgaben, drei
//! Textfassungen, drei Leser für einen Entwurf vom Server — oder eine hier.
//!
//! **Flach**, wie das Lese-Dokument: eine Folge von Blöcken mit Läufen. Eine
//! Liste ist eine Folge von Punkten mit Ebene, ein Zitat eine Tiefe am Block.
//! Die FFI-Grenze trägt keine Rekursion, und ein Editor rechnet mit
//! „Block 7, Byte 12" leichter als mit einem Pfad durch einen Baum.
//!
//! **Bilder** stehen als eigener Lauf mit dem Zeichen U+FFFC im Text — so
//! zählt auch gpui-base ein eingebettetes Objekt, und eine Stelle im Block
//! ist überall dieselbe Byte-Zahl.
//!
//! **Was der Editor nicht abbilden kann** (Tabellen, Layout einer
//! Outlook-Signatur), bleibt als `Blockart::Bewahrt` erhalten: bereinigtes
//! HTML, nicht editierbar, als Ganzes zu löschen. Eine importierte Signatur
//! wird nicht still zerlegt.

mod edit;
mod html;

pub use edit::*;
#[allow(unused_imports)]
pub(crate) use html::{FORMATTED_MARKER, blocks_as_html, html_frame};
pub use html::{
    Insertion, as_html, as_html_body, compose_document_insert, from_html, insert_from_html,
};

/// So beginnen die Content-IDs der Bilder im eigenen Text. Signaturbilder
/// beginnen mit `signatur.` — beim Wiederöffnen eines Entwurfs gehören die
/// einen zum Text, die anderen zur Signatur.
pub(crate) const CID_IMAGE: &str = "bild.";

/// So breit wird ein eingefügtes Bild höchstens gezeigt. Breitere (Fotos,
/// Bildschirmfotos) bekommen eine kleinere Anzeigegröße; die Datei bleibt.
pub const MAX_IMAGE_DISPLAY: u32 = 600;

/// Höchstens so groß darf ein Bild im Text sein. Größere gehören als Anhang
/// an die Mail, nicht in den Text.
pub const MAX_IMAGE: usize = 10 * 1024 * 1024;

/// Ein Bild mit seinen Bytes — im Text einer Mail oder in der Signatur.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeImage {
    /// Ohne spitze Klammern, so wie es nach `cid:` steht.
    pub content_id: String,
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// Ein Bild, fertig zum Einsetzen: die Bytes und der Lauf dafür.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EmbeddedImage {
    pub image: ComposeImage,
    pub inline: InlineImage,
}

/// Prüft eine Bilddatei für den Text (PNG, JPEG, GIF — die zeigen alle
/// Mailprogramme), vergibt eine Content-ID und rechnet die Anzeigegröße aus.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn prepare_image(file: crate::compose::DraftFile) -> crate::Result<EmbeddedImage> {
    let file_name = crate::attachment::safe_file_name(&file.file_name);
    if file.content.len() > MAX_IMAGE {
        return Err(crate::CoreError::InvalidInput {
            reason: format!(
                "„{file_name}“ ist {} MB groß. Ein Bild im Text darf höchstens {} MB haben — \
                 größere bitte als Anhang.",
                file.content.len() / (1024 * 1024),
                MAX_IMAGE / (1024 * 1024)
            ),
        });
    }
    let Some((media_type, width, height)) = crate::signature::image_dimensions(&file.content)
    else {
        return Err(crate::CoreError::InvalidInput {
            reason: format!(
                "„{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate zeigen \
                 viele Mailprogramme nicht."
            ),
        });
    };
    let (width, height) = display_size(width, height);
    let content_id = format!("{CID_IMAGE}{}@rustymail", uuid::Uuid::new_v4().simple());
    let old = file_name
        .rsplit_once('.')
        .map_or(file_name.as_str(), |(name, _)| name)
        .to_owned();
    Ok(EmbeddedImage {
        inline: InlineImage {
            content_id: content_id.clone(),
            width,
            height,
            old,
        },
        image: ComposeImage {
            content_id,
            file_name,
            media_type: media_type.to_owned(),
            content: file.content,
        },
    })
}

/// Die Anzeigegröße: höchstens `BILD_ANZEIGE_HOECHSTENS` breit, Seiten
/// im Verhältnis.
pub fn display_size(width: u32, height: u32) -> (u32, u32) {
    if width > MAX_IMAGE_DISPLAY {
        let new =
            (u64::from(height) * u64::from(MAX_IMAGE_DISPLAY) / u64::from(width.max(1))) as u32;
        (MAX_IMAGE_DISPLAY, new.max(1))
    } else {
        (width, height)
    }
}

/// Das Zeichen, das ein Bild im Text eines Blocks vertritt.
pub const IMAGE_CHAR: char = '\u{FFFC}';
const IMAGE_CHAR_TEXT: &str = "\u{FFFC}";

/// Tiefer verschachtelt keine Liste. Mehr braucht keine Mail, und jede Ebene
/// rückt um eine Daumenbreite ein.
pub const LIST_LEVEL_MAX: u32 = 5;

/// Tiefer verschachtelt kein Zitat, das man selbst setzt. Beim Zitieren
/// eines Verlaufs kann es tiefer werden; das bleibt dann so.
pub const QUOTE_LEVEL_MAX: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum BlockKind {
    Paragraph,
    /// Stufe 1 bis 3.
    Heading {
        level: u32,
    },
    /// Ein Punkt einer Aufzählung. Ebene 0 ist die äußerste.
    Bullet {
        depth: u32,
    },
    /// Ein Punkt einer nummerierten Liste. Die Nummer ergibt sich aus den
    /// Nachbarn (`nummern`), sie steht nicht im Block.
    Numbered {
        depth: u32,
    },
    /// Etwas, das der Editor nicht abbilden kann — eine Tabelle, das Layout
    /// einer Signatur. Bereinigtes HTML, nicht editierbar.
    Preserved {
        html: String,
    },
}

impl BlockKind {
    pub fn is_list(&self) -> bool {
        matches!(self, BlockKind::Bullet { .. } | BlockKind::Numbered { .. })
    }

    pub fn list_level(&self) -> Option<u32> {
        match self {
            BlockKind::Bullet { depth } | BlockKind::Numbered { depth } => Some(*depth),
            _ => None,
        }
    }
}

/// Schriftgröße eines Absatzes. Je Absatz und nicht je Zeichen: gpui-base
/// kann innerhalb einer Zeile keine zweite Größe setzen, und eine Mail
/// braucht die Größe für Kleingedrucktes oder eine Ansage — beides Absätze.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FontSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl FontSize {
    /// Die Größe in Pixeln, wie sie im HTML steht. `None` für Normal: Dort
    /// gilt, was das Programm des Empfängers für Fließtext nimmt.
    pub fn pixel(self) -> Option<u32> {
        match self {
            FontSize::Small => Some(12),
            FontSize::Normal => None,
            FontSize::Large => Some(18),
        }
    }
}

/// Ausrichtung eines Blocks. Vor allem für Signaturen (zentrierte Logos,
/// Grußzeilen); im HTML `text-align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    /// Der Wert für `text-align`; `None` für Links, das ohnehin gilt.
    pub fn css(self) -> Option<&'static str> {
        match self {
            TextAlign::Left => None,
            TextAlign::Center => Some("center"),
            TextAlign::Right => Some("right"),
        }
    }
}

/// Ein Bild im Text. Die Bytes liegen beim Entwurf (`Kern::entwurf_bild_einfuegen`)
/// oder bei der Signatur; hier steht nur, worauf es zeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct InlineImage {
    /// Ohne spitze Klammern, so wie es nach `cid:` steht.
    pub content_id: String,
    /// So groß wird es gezeigt, in CSS-Pixeln.
    pub width: u32,
    pub height: u32,
    pub old: String,
}

/// Ein Stück Text mit derselben Auszeichnung — oder ein Bild.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Run {
    /// Bei einem Bild genau `BILDZEICHEN`. Ein Zeilenumbruch innerhalb eines
    /// Absatzes (Umschalt+Eingabe) steht als `\n` im Text.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// `#rrggbb`, klein geschrieben.
    pub color: Option<String>,
    pub link: Option<String>,
    pub image: Option<InlineImage>,
}

impl Run {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn image(image: InlineImage) -> Self {
        Self {
            text: IMAGE_CHAR_TEXT.to_owned(),
            image: Some(image),
            ..Self::default()
        }
    }

    /// Die Auszeichnung ohne Text und Bild.
    pub fn style(&self) -> TextStyle {
        TextStyle {
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
            color: self.color.clone(),
            link: self.link.clone(),
        }
    }

    fn with(text: String, style: &TextStyle) -> Self {
        Self {
            text,
            bold: style.bold,
            italic: style.italic,
            underline: style.underline,
            strikethrough: style.strikethrough,
            color: style.color.clone(),
            link: style.link.clone(),
            image: None,
        }
    }

    fn same_style(&self, other: &Run) -> bool {
        self.image.is_none() && other.image.is_none() && self.style() == other.style()
    }
}

/// Wie ein Stück Text ausgezeichnet ist — ohne den Text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeBlock {
    pub kind: BlockKind,
    /// Wie tief zitiert; 0 ist eigener Text.
    pub quote: u32,
    pub size: FontSize,
    pub align: TextAlign,
    /// Leer bei einem leeren Absatz und bei `Bewahrt`.
    pub runs: Vec<Run>,
}

impl ComposeBlock {
    pub fn paragraph(runs: Vec<Run>) -> Self {
        Self {
            kind: BlockKind::Paragraph,
            quote: 0,
            size: FontSize::Normal,
            align: TextAlign::Left,
            runs,
        }
    }

    pub fn empty() -> Self {
        Self::paragraph(Vec::new())
    }

    /// Der Text des Blocks, Bilder als `BILDZEICHEN`. Stellen im Block sind
    /// Byte-Stellen in diesem Text.
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    pub fn length(&self) -> usize {
        self.runs.iter().map(|run| run.text.len()).sum()
    }

    pub fn is_preserved(&self) -> bool {
        matches!(self.kind, BlockKind::Preserved { .. })
    }

    /// Ohne Text, ohne Bild. Ein bewahrter Block ist nie leer.
    pub fn is_empty(&self) -> bool {
        !self.is_preserved() && self.runs.iter().all(|run| run.text.is_empty())
    }

    /// Gleich ausgezeichnete Nachbarn zusammenfassen, leere Läufe weg. Nach
    /// jeder Änderung: Sonst zerfällt ein Absatz beim Tippen in hundert Läufe.
    pub fn normalize(&mut self) {
        let mut new: Vec<Run> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if run.text.is_empty() {
                continue;
            }
            match new.last_mut() {
                Some(last) if last.same_style(&run) => {
                    last.text.push_str(&run.text);
                }
                _ => new.push(run),
            }
        }
        self.runs = new;
    }

    /// Der Text als Folge von (Lauf, Byte-Anfang im Block).
    pub fn runs_with_start(&self) -> impl Iterator<Item = (usize, &Run)> {
        let mut start = 0;
        self.runs.iter().map(move |run| {
            let here = start;
            start += run.text.len();
            (here, run)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeDocument {
    /// Nie leer: Ein Dokument ohne Text hat einen leeren Absatz.
    pub blocks: Vec<ComposeBlock>,
}

impl Default for ComposeDocument {
    fn default() -> Self {
        Self {
            blocks: vec![ComposeBlock::empty()],
        }
    }
}

impl ComposeDocument {
    /// Ohne eigenen Inhalt: nur leere Absätze.
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(ComposeBlock::is_empty)
    }

    /// Hält die Zusicherung: mindestens ein Block, Läufe geordnet.
    pub fn normalize(&mut self) {
        for block in &mut self.blocks {
            block.normalize();
        }
        if self.blocks.is_empty() {
            self.blocks.push(ComposeBlock::empty());
        }
    }

    /// Die Inline-Bilder, auf die das Dokument zeigt, in ihrer Reihenfolge.
    pub fn images(&self) -> Vec<&InlineImage> {
        self.blocks
            .iter()
            .flat_map(|block| block.runs.iter())
            .filter_map(|run| run.image.as_ref())
            .collect()
    }

    /// Die Nummer jedes Blocks in einer nummerierten Liste (sonst `None`).
    /// Gezählt wird je Zitattiefe und Ebene; ein Block, der kein Listenpunkt
    /// ist, beendet die Liste, ein flacherer Punkt beginnt die tieferen neu.
    pub fn numbers(&self) -> Vec<Option<u32>> {
        let mut counter: Vec<(u32, u32, bool, u32)> = Vec::new(); // (zitat, ebene, nummeriert, zahl)
        let mut out = Vec::with_capacity(self.blocks.len());
        for block in &self.blocks {
            let Some(depth) = block.kind.list_level() else {
                counter.clear();
                out.push(None);
                continue;
            };
            let numbered = matches!(block.kind, BlockKind::Numbered { .. });
            counter.retain(|(quote, e, _, _)| *quote == block.quote && *e <= depth);
            match counter.iter_mut().find(|(_, e, _, _)| *e == depth) {
                Some(entry) if entry.2 == numbered => entry.3 += 1,
                Some(entry) => *entry = (block.quote, depth, numbered, 1),
                None => counter.push((block.quote, depth, numbered, 1)),
            }
            let number = counter
                .iter()
                .find(|(_, e, _, _)| *e == depth)
                .map_or(1, |entry| entry.3);
            out.push(numbered.then_some(number));
        }
        out
    }

    /// Die Textfassung für `text/plain`: Listen als „- “ und „1. “, Verweise
    /// als „Text <url>“, Zitate mit „> “, Bilder als „[Alt-Text]“.
    pub fn as_text(&self) -> String {
        let numbers = self.numbers();
        let mut rows: Vec<String> = Vec::new();
        for (block, number) in self.blocks.iter().zip(numbers) {
            let quote = ">".repeat(block.quote as usize);
            let quote = if quote.is_empty() {
                String::new()
            } else {
                format!("{quote} ")
            };
            if let BlockKind::Preserved { html } = &block.kind {
                for row in crate::signature::text_version(html).lines() {
                    rows.push(format!("{quote}{row}").trim_end().to_owned());
                }
                continue;
            }
            let mut content = String::new();
            for run in &block.runs {
                if let Some(image) = &run.image {
                    let old = image.old.trim();
                    content.push_str(&format!("[{}]", if old.is_empty() { "Bild" } else { old }));
                    continue;
                }
                content.push_str(&run.text);
                if let Some(target) = &run.link {
                    let without = target.strip_prefix("mailto:").unwrap_or(target);
                    if run.text.trim() != target && run.text.trim() != without {
                        content.push_str(&format!(" <{target}>"));
                    }
                }
            }
            let (first, following) = match &block.kind {
                BlockKind::Bullet { depth } => {
                    let indent = "  ".repeat(*depth as usize);
                    (format!("{indent}- "), format!("{indent}  "))
                }
                BlockKind::Numbered { depth } => {
                    let indent = "  ".repeat(*depth as usize);
                    let marker = format!("{}. ", number.unwrap_or(1));
                    let next = " ".repeat(marker.len());
                    (format!("{indent}{marker}"), format!("{indent}{next}"))
                }
                _ => (String::new(), String::new()),
            };
            for (position, row) in content.split('\n').enumerate() {
                let front = if position == 0 { &first } else { &following };
                rows.push(format!("{quote}{front}{row}").trim_end().to_owned());
            }
        }
        // Leere Zeilen am Ende tragen nichts.
        while rows.last().is_some_and(|row| row.trim().is_empty()) {
            rows.pop();
        }
        rows.join("\n")
    }

    /// Ein Dokument aus Klartext: jede Zeile ein Absatz, mit „>“ eingerückte
    /// Zeilen als Zitat. Für ein Original ohne HTML und für einen Entwurf,
    /// der als „Nur Text“ begonnen wurde.
    pub fn from_text(text: &str) -> Self {
        let mut blocks = Vec::new();
        for row in text.replace("\r\n", "\n").split('\n') {
            let mut quote = 0;
            let mut rest = row;
            while let Some(next) = rest.strip_prefix('>') {
                quote += 1;
                rest = next.strip_prefix(' ').unwrap_or(next);
            }
            let mut block = ComposeBlock::paragraph(vec![Run::text(rest)]);
            block.quote = quote;
            block.normalize();
            blocks.push(block);
        }
        let mut document = Self { blocks };
        document.normalize();
        document
    }

    /// Klartext, wie er eingefügt wird: jede Zeile ein Absatz, sonst nichts.
    /// „>“ am Zeilenanfang bleibt Text.
    pub fn from_plain_text(text: &str) -> Self {
        let blocks = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(|row| {
                let mut block = ComposeBlock::paragraph(vec![Run::text(row.replace('\t', "    "))]);
                block.normalize();
                block
            })
            .collect();
        let mut document = Self { blocks };
        document.normalize();
        document
    }

    /// Wo das Zitat beginnt — darüber gehört eine HTML-Signatur. Dieselbe
    /// Regel wie `signatur::zitat_beginn` am Text: der Kopf einer
    /// Weiterleitung, sonst der Block zitierter Absätze am Ende samt der
    /// Einleitung davor, wenn sie auf „:“ endet. Ohne Zitat die Länge.
    pub fn quote_start(&self) -> usize {
        if let Some(position) = self
            .blocks
            .iter()
            .position(|block| block.text().trim() == FORWARD)
        {
            return position;
        }
        let mut first = self.blocks.len();
        let mut quoted = false;
        while first > 0 {
            let block = &self.blocks[first - 1];
            if block.quote > 0 {
                quoted = true;
            } else if !block.is_empty() {
                break;
            }
            first -= 1;
        }
        if !quoted {
            return self.blocks.len();
        }
        while first < self.blocks.len() && self.blocks[first].is_empty() {
            first += 1;
        }
        if first > 0 && self.blocks[first - 1].text().trim_end().ends_with(':') {
            first -= 1;
        }
        first
    }
}

/// Die Zeile über einer weitergeleiteten Nachricht. Dieselbe, die beide
/// Oberflächen im Klartext schreiben.
pub const FORWARD: &str = "---------- Weitergeleitete Nachricht ----------";

/// Das Dokument, mit dem eine Antwort oder Weiterleitung beginnt: eine leere
/// Zeile zum Schreiben, die Signatur (Klartext, falls das Konto eine hat), die
/// Einleitung und das Original — beim Antworten eine Zitatebene tiefer.
///
/// Die Einleitung („Am 15.12.2026 um 10:00 schrieb …:“ oder der Kopf einer
/// Weiterleitung) baut die Oberfläche, weil sie das Datum mit eigenen Mitteln
/// formatiert. Hier kommt sie zeilenweise an.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn quote_document(
    response: bool,
    signature: Option<String>,
    attribution: String,
    original: ComposeDocument,
) -> ComposeDocument {
    let mut blocks = vec![ComposeBlock::empty()];
    if let Some(signature) = signature.filter(|text| !text.trim().is_empty()) {
        blocks.push(ComposeBlock::empty());
        for row in signature.split('\n') {
            blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
        }
    }
    blocks.push(ComposeBlock::empty());
    for row in attribution.trim_end_matches('\n').split('\n') {
        blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
    }
    if !response {
        blocks.push(ComposeBlock::empty());
    }
    // Leere Absätze am Anfang und Ende des Originals tragen nichts.
    let mut original = original.blocks;
    while original.last().is_some_and(ComposeBlock::is_empty) {
        original.pop();
    }
    let start = original
        .iter()
        .position(|b| !b.is_empty())
        .unwrap_or(original.len());
    for mut block in original.into_iter().skip(start) {
        if response {
            block.quote += 1;
        }
        blocks.push(block);
    }
    let mut document = ComposeDocument { blocks };
    document.normalize();
    document
}

/// Die Klartext-Signatur samt Trenner als Zeilen, wie `zitat_dokument` sie
/// erwartet — oder für eine neue Mail.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn new_document(signature: Option<String>) -> ComposeDocument {
    let mut blocks = vec![ComposeBlock::empty()];
    if let Some(signature) = signature.filter(|text| !text.trim().is_empty()) {
        blocks.push(ComposeBlock::empty());
        for row in signature.split('\n') {
            blocks.push(ComposeBlock::paragraph(vec![Run::text(row)]));
        }
    }
    let mut document = ComposeDocument { blocks };
    document.normalize();
    document
}

/// Für die Oberflächen: HTML (eingefügt oder aus einem Entwurf) als Dokument.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_from_html(html: String) -> ComposeDocument {
    from_html(&html)
}

/// Für die Oberflächen: das Dokument als HTML (Körper, ohne Rahmen).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_to_html(document: ComposeDocument) -> String {
    as_html_body(&document)
}

/// Für die Oberflächen: die Textfassung.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_to_text(document: ComposeDocument) -> String {
    document.as_text()
}

/// Für die Oberflächen: Klartext als Dokument („>“ wird Zitat).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn compose_document_from_text(text: String) -> ComposeDocument {
    ComposeDocument::from_text(&text)
}

#[cfg(test)]
mod tests;
