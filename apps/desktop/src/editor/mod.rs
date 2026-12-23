//! Formatiert schreiben (#11452): der Editor für Mails und Signaturen.
//!
//! Das Dokument ist `mail_core::Schreibdokument` — dasselbe Modell, das
//! Android und iOS bekommen. Bearbeitet wird es mit den reinen Funktionen
//! aus `mail_core::schreibdokument::bearbeiten`; hier steht nur, was eine
//! Oberfläche selbst wissen muss: wo die Schreibmarke steht, wie Tasten und
//! Maus darauf wirken, was zurückgenommen werden kann, und wie das Dokument
//! auf den Schirm kommt.
//!
//! Gezeichnet wird mit dem Editor-Zugang von gpui-base (`editor_host`): Jeder
//! Absatz geht als `BlockNode` mit einem eigenen Schlüssel hinein, zurück
//! kommt je Absatz die Geometrie für Treffertest, Schreibmarke und Auswahl.
//! Listenzeichen und Zitatbalken zeichnet der Editor selbst, damit jede
//! Zeile genau einem Block des Dokuments entspricht.

mod ablage;
mod boundary;
mod flaeche;
mod leiste;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::text::editor_host::{
    BlockNode, Caret, CaretAffinity, FlowPosition, ImageNode, InlineNode, LeafGeometry, LinkMark,
    Paragraph, RenderContext, TextMark,
};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::compose_document::{
    self as sd, ParagraphFormat, Position, StyleFlag, backspace_at_start, clamp, delete, end,
    insert_document, insert_image, length, remove_at_end, replace, split, typing_style,
};
use mail_core::{
    BlockKind, ComposeBlock, ComposeDocument, ComposeImage, FontSize, TextAlign, TextStyle,
};

pub(crate) use leiste::Ausklapp;

// Symbole der Werkzeugleiste. Ausgewählt, nicht der ganze Katalog.
gpui_kit::assets::icon_assets!(
    EditorSymbole,
    [
        Bold,
        Italic,
        Underline,
        Strikethrough,
        Heading,
        List,
        ListOrdered,
        ListIndentDecrease,
        ListIndentIncrease,
        TextQuote,
        Link,
        ALargeSmall,
        Palette,
        TextAlignStart,
        TextAlignCenter,
        TextAlignEnd,
        RemoveFormatting,
        Image,
        Undo,
        Redo
    ]
);

/// Die Symbole der Werkzeugleiste für die Bestandsquelle der App.
pub(crate) struct Symbole;

impl AssetSource for Symbole {
    fn load(&self, pfad: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        EditorSymbole.load(pfad)
    }

    fn list(&self, pfad: &str) -> Result<Vec<SharedString>> {
        EditorSymbole.list(pfad)
    }
}

actions!(
    schreibfeld,
    [
        Links,
        Rechts,
        Hoch,
        Runter,
        WortLinks,
        WortRechts,
        Zeilenanfang,
        Zeilenende,
        Anfang,
        Ende,
        SeiteHoch,
        SeiteRunter,
        AuswahlLinks,
        AuswahlRechts,
        AuswahlHoch,
        AuswahlRunter,
        AuswahlWortLinks,
        AuswahlWortRechts,
        AuswahlZeilenanfang,
        AuswahlZeilenende,
        AuswahlAnfang,
        AuswahlEnde,
        AllesAuswaehlen,
        Rueckschritt,
        Entfernen,
        WortRueckschritt,
        WortEntfernen,
        Eingabe,
        Zeilenumbruch,
        Einruecken,
        Ausruecken,
        Kopieren,
        Ausschneiden,
        Einfuegen,
        AlsTextEinfuegen,
        Zuruecknehmen,
        Wiederholen,
        Fett,
        Kursiv,
        Unterstrichen,
        Verweis,
        Schliessen
    ]
);

const KONTEXT: &str = "Schreibfeld";

/// Die Tasten des Editors. Einmal beim Start (`main`).
pub(crate) fn tasten_binden(cx: &mut App) {
    cx.bind_keys(tasten());
}

/// Die Belegung als Liste. Ohne `App`, damit ein gewöhnlicher Test jede
/// Bindung einmal erzeugt: `KeyBinding::new` bricht bei einem Kürzel ab,
/// das GPUI nicht kennt, und zwar erst beim Start der App.
pub(crate) fn tasten() -> Vec<KeyBinding> {
    let k = Some(KONTEXT);
    #[allow(unused_mut)]
    let mut tasten = vec![
        KeyBinding::new("left", Links, k),
        KeyBinding::new("right", Rechts, k),
        KeyBinding::new("up", Hoch, k),
        KeyBinding::new("down", Runter, k),
        KeyBinding::new("ctrl-left", WortLinks, k),
        KeyBinding::new("ctrl-right", WortRechts, k),
        KeyBinding::new("home", Zeilenanfang, k),
        KeyBinding::new("end", Zeilenende, k),
        KeyBinding::new("ctrl-home", Anfang, k),
        KeyBinding::new("ctrl-end", Ende, k),
        KeyBinding::new("pageup", SeiteHoch, k),
        KeyBinding::new("pagedown", SeiteRunter, k),
        KeyBinding::new("shift-left", AuswahlLinks, k),
        KeyBinding::new("shift-right", AuswahlRechts, k),
        KeyBinding::new("shift-up", AuswahlHoch, k),
        KeyBinding::new("shift-down", AuswahlRunter, k),
        KeyBinding::new("ctrl-shift-left", AuswahlWortLinks, k),
        KeyBinding::new("ctrl-shift-right", AuswahlWortRechts, k),
        KeyBinding::new("shift-home", AuswahlZeilenanfang, k),
        KeyBinding::new("shift-end", AuswahlZeilenende, k),
        KeyBinding::new("ctrl-shift-home", AuswahlAnfang, k),
        KeyBinding::new("ctrl-shift-end", AuswahlEnde, k),
        KeyBinding::new(strg!("a"), AllesAuswaehlen, k),
        KeyBinding::new("backspace", Rueckschritt, k),
        KeyBinding::new("shift-backspace", Rueckschritt, k),
        KeyBinding::new("delete", Entfernen, k),
        KeyBinding::new("ctrl-backspace", WortRueckschritt, k),
        KeyBinding::new("ctrl-delete", WortEntfernen, k),
        KeyBinding::new("enter", Eingabe, k),
        KeyBinding::new("shift-enter", Zeilenumbruch, k),
        KeyBinding::new("tab", Einruecken, k),
        KeyBinding::new("shift-tab", Ausruecken, k),
        KeyBinding::new(strg!("c"), Kopieren, k),
        KeyBinding::new("ctrl-insert", Kopieren, k),
        KeyBinding::new(strg!("x"), Ausschneiden, k),
        KeyBinding::new("shift-delete", Ausschneiden, k),
        KeyBinding::new(strg!("v"), Einfuegen, k),
        KeyBinding::new("shift-insert", Einfuegen, k),
        KeyBinding::new(strg!("shift-v"), AlsTextEinfuegen, k),
        KeyBinding::new(strg!("z"), Zuruecknehmen, k),
        KeyBinding::new(strg!("shift-z"), Wiederholen, k),
        KeyBinding::new(strg!("y"), Wiederholen, k),
        KeyBinding::new(strg!("b"), Fett, k),
        KeyBinding::new(strg!("i"), Kursiv, k),
        KeyBinding::new(strg!("u"), Unterstrichen, k),
        KeyBinding::new(strg!("k"), Verweis, k),
        KeyBinding::new("escape", Schliessen, Some("Schreibrahmen && Ausklapp")),
    ];
    // Auf dem Mac springt man mit Wahl (⌥) über Wörter und mit Befehl (⌘)
    // an Zeilen- und Textenden. Die Strg-Tasten oben bleiben dort zusätzlich
    // gültig; was mit `strg!` gebunden ist, ist auf dem Mac schon ⌘.
    #[cfg(target_os = "macos")]
    tasten.extend([
        KeyBinding::new("alt-left", WortLinks, k),
        KeyBinding::new("alt-right", WortRechts, k),
        KeyBinding::new("cmd-left", Zeilenanfang, k),
        KeyBinding::new("cmd-right", Zeilenende, k),
        KeyBinding::new("cmd-up", Anfang, k),
        KeyBinding::new("cmd-down", Ende, k),
        KeyBinding::new("alt-shift-left", AuswahlWortLinks, k),
        KeyBinding::new("alt-shift-right", AuswahlWortRechts, k),
        KeyBinding::new("cmd-shift-left", AuswahlZeilenanfang, k),
        KeyBinding::new("cmd-shift-right", AuswahlZeilenende, k),
        KeyBinding::new("cmd-shift-up", AuswahlAnfang, k),
        KeyBinding::new("cmd-shift-down", AuswahlEnde, k),
        KeyBinding::new("alt-backspace", WortRueckschritt, k),
        KeyBinding::new("alt-delete", WortEntfernen, k),
    ]);
    tasten
}

/// Was der Editor nach außen meldet.
pub(crate) enum Schreibereignis {
    /// Das Dokument hat sich geändert (nicht die Auswahl).
    Geaendert,
    /// Etwas beim Einfügen ging nicht ganz auf (fremde Bilder, Skripte …).
    Hinweis(String),
}

impl EventEmitter<Schreibereignis> for Schreibfeld {}

/// Größe des Fließtexts im Editor, wie die Mail sie beim Empfänger meist
/// bekommt. Klein und Groß haben ihre Pixel aus dem Kern.
const NORMAL: f32 = 14.0;
/// So weit rückt eine Listenebene ein.
const EINZUG: f32 = 22.0;
/// So viele Stände nimmt „Zurück" höchstens zurück.
const VERLAUF_HOECHSTENS: usize = 200;
/// Getipptes innerhalb dieser Zeit ist ein Schritt beim Zurücknehmen.
const TIPPGRUPPE: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq)]
struct Stand {
    dokument: ComposeDocument,
    anker: Position,
    kopf: Position,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gruppe {
    Tippen,
    Loeschen,
    Sonst,
}

#[derive(Default)]
struct Verlauf {
    zurueck: Vec<Stand>,
    vor: Vec<Stand>,
    letzte: Option<(Gruppe, Instant, Position)>,
}

impl Verlauf {
    /// Merkt sich `vorher`, bevor sich etwas ändert — außer es setzt nur das
    /// Tippen an derselben Stelle fort.
    fn merken(&mut self, vorher: &Stand, gruppe: Gruppe) {
        let jetzt = Instant::now();
        let fortsetzung = matches!(
            self.letzte,
            Some((letzte, wann, wo)) if letzte == gruppe
                && gruppe != Gruppe::Sonst
                && jetzt.duration_since(wann) < TIPPGRUPPE
                && wo == vorher.kopf
                && vorher.anker == vorher.kopf
        );
        if !fortsetzung {
            self.zurueck.push(vorher.clone());
            if self.zurueck.len() > VERLAUF_HOECHSTENS {
                self.zurueck.remove(0);
            }
        }
        self.vor.clear();
        self.letzte = Some((gruppe, jetzt, vorher.kopf));
    }

    fn nachher(&mut self, kopf: Position) {
        if let Some((_, _, wo)) = self.letzte.as_mut() {
            *wo = kopf;
        }
    }

    fn unterbrechen(&mut self) {
        self.letzte = None;
    }
}

/// Wo was auf dem Schirm stand, aus dem letzten Bild.
#[derive(Default)]
pub(super) struct Geometrie {
    /// Je Textblock (Schlüssel: Blocknummer) die Lage seiner Zeichen.
    blaetter: HashMap<u64, LeafGeometry>,
    /// Je Block die Zeile, die er einnimmt.
    zeilen: Vec<Bounds<Pixels>>,
}

/// Ein gerenderter Block, solange er sich nicht ändert.
struct Knoten {
    block: ComposeBlock,
    knoten: BlockNode,
}

/// Ein Bild im Text samt Bytes und dem, was GPUI zeichnet.
#[derive(Clone)]
struct Bilddaten {
    bild: ComposeImage,
    zeichnung: Arc<Image>,
}

pub(crate) struct Schreibfeld {
    dokument: ComposeDocument,
    anker: Position,
    kopf: Position,
    /// Auf welcher Seite eines weichen Umbruchs die Marke steht.
    seite: CaretAffinity,
    /// So wird als Nächstes getippt (nach Strg+B ohne Auswahl).
    tipp: Option<TextStyle>,
    /// Wann die letzte Eingabe kam — für die Messung „Tastendruck bis
    /// gezeichnet“ (Protokoll `rustymail::editor`, Ebene debug).
    pub(super) eingabe_seit: Option<Instant>,
    /// Wann das Zeichnen nach dieser Eingabe begann.
    pub(super) zeichnen_seit: Option<Instant>,
    /// Was die Eingabemethode gerade zusammensetzt.
    markiert: Option<(Position, Position)>,
    verlauf: Verlauf,
    bilder: HashMap<String, Bilddaten>,
    /// Content-IDs, die der Gastgeber noch nicht abgelegt hat.
    neu: Vec<String>,
    /// Die Bilder als Zuordnung für den Zeichner; neu, wenn sich etwas ändert.
    bildquelle: Arc<HashMap<String, Arc<Image>>>,
    geometrie: Rc<RefCell<Geometrie>>,
    knoten: RefCell<Vec<Option<Knoten>>>,
    fokus: FocusHandle,
    scroll: ScrollHandle,
    /// Senkrechte Bewegung hält die Spalte, auch über kurze Zeilen.
    spalte: Option<Pixels>,
    /// Beim nächsten Bild die Marke in Sicht bringen.
    zeigen: bool,
    /// Die Maus zieht eine Auswahl auf.
    ziehen: bool,
    nur_text: bool,
    platzhalter: SharedString,
    pub(crate) ausklapp: Option<Ausklapp>,
    /// The second toolbar row ("Aa"): the formats one needs now and then.
    pub(crate) more_formats: bool,
    /// Shown at the quote boundary: the signature in the compose form.
    boundary_slot: Option<AnyView>,
    /// The quote below the boundary is folded away.
    quote_folded: bool,
    verweisfeld: Entity<InputState>,
    _abos: Vec<Subscription>,
}

impl Schreibfeld {
    pub(crate) fn new(
        dokument: ComposeDocument,
        bilder: Vec<ComposeImage>,
        nur_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let verweisfeld =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://… oder name@…"));
        let abos = vec![cx.subscribe_in(&verweisfeld, window, leiste::verweisfeld_ereignis)];
        let mut feld = Self {
            dokument: ComposeDocument::default(),
            anker: Position::default(),
            kopf: Position::default(),
            seite: CaretAffinity::Downstream,
            tipp: None,
            eingabe_seit: None,
            zeichnen_seit: None,
            markiert: None,
            verlauf: Verlauf::default(),
            bilder: HashMap::new(),
            neu: Vec::new(),
            bildquelle: Arc::default(),
            geometrie: Rc::default(),
            knoten: RefCell::default(),
            fokus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            spalte: None,
            zeigen: false,
            ziehen: false,
            nur_text,
            platzhalter: "Nachricht".into(),
            ausklapp: None,
            more_formats: false,
            boundary_slot: None,
            quote_folded: false,
            verweisfeld,
            _abos: abos,
        };
        feld.bilder_dazu(bilder, false);
        feld.dokument_setzen(dokument, cx);
        feld
    }

    pub(crate) fn platzhalter(mut self, text: impl Into<SharedString>) -> Self {
        self.platzhalter = text.into();
        self
    }

    pub(crate) fn dokument(&self) -> &ComposeDocument {
        &self.dokument
    }

    /// Ersetzt das Dokument; der Verlauf beginnt neu, die Marke steht oben.
    pub(crate) fn dokument_setzen(
        &mut self,
        mut dokument: ComposeDocument,
        cx: &mut Context<Self>,
    ) {
        if dokument.blocks.is_empty() {
            dokument = ComposeDocument::default();
        }
        if self.nur_text {
            dokument = klartext(&dokument);
        }
        self.dokument = dokument;
        self.anker = Position::default();
        self.kopf = Position::default();
        self.verlauf = Verlauf::default();
        self.knoten.borrow_mut().clear();
        self.markiert = None;
        self.tipp = None;
        cx.notify();
    }

    pub(crate) fn ist_nur_text(&self) -> bool {
        self.nur_text
    }

    /// „Nur Text": Formatierung, Listen und Bilder fallen weg, „>" bleibt
    /// als Zeichen stehen. Zurück zu „Formatiert" wird aus „>" wieder ein
    /// Zitat. Lässt sich zurücknehmen.
    pub(crate) fn nur_text_setzen(&mut self, nur_text: bool, cx: &mut Context<Self>) {
        if self.nur_text == nur_text {
            return;
        }
        self.verlauf.merken(&self.stand(), Gruppe::Sonst);
        self.nur_text = nur_text;
        self.dokument = if nur_text {
            klartext(&self.dokument)
        } else {
            ComposeDocument::from_text(&self.dokument.as_text())
        };
        self.anker = Position::default();
        self.kopf = Position::default();
        self.ausklapp = None;
        self.knoten.borrow_mut().clear();
        cx.emit(Schreibereignis::Geaendert);
        cx.notify();
    }

    /// Bilder, die eingefügt und noch nicht beim Entwurf oder der Signatur
    /// abgelegt sind. Danach gelten sie als abgelegt.
    pub(crate) fn neue_bilder_nehmen(&mut self) -> Vec<ComposeImage> {
        std::mem::take(&mut self.neu)
            .into_iter()
            .filter_map(|cid| self.bilder.get(&cid).map(|daten| daten.bild.clone()))
            .collect()
    }

    /// Ablegen ging schief: beim nächsten Mal noch einmal.
    pub(crate) fn bilder_zurueckgeben(&mut self, bilder: &[ComposeImage]) {
        for bild in bilder {
            if !self.neu.contains(&bild.content_id) {
                self.neu.push(bild.content_id.clone());
            }
        }
    }

    pub(crate) fn fokussieren(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.fokus, cx);
    }

    /// Lädt ein gespeichertes Dokument samt seiner Bilder — sie gelten als
    /// schon abgelegt.
    pub(crate) fn laden(
        &mut self,
        dokument: ComposeDocument,
        bilder: Vec<ComposeImage>,
        cx: &mut Context<Self>,
    ) {
        self.neu.clear();
        self.bilder.clear();
        self.bildquelle = Arc::default();
        self.bilder_dazu(bilder, false);
        self.dokument_setzen(dokument, cx);
    }

    /// Bilder, die noch nirgends abgelegt sind (aus eingesetztem HTML).
    pub(crate) fn bilder_als_neu(&mut self, bilder: Vec<ComposeImage>) {
        self.bilder_dazu(bilder, true);
    }

    fn bilder_dazu(&mut self, bilder: Vec<ComposeImage>, neu: bool) {
        if bilder.is_empty() {
            return;
        }
        for bild in bilder {
            let Some(format) = bildformat(&bild.media_type) else {
                continue;
            };
            let zeichnung = Arc::new(Image::from_bytes(format, bild.content.clone()));
            if neu && !self.neu.contains(&bild.content_id) {
                self.neu.push(bild.content_id.clone());
            }
            self.bilder
                .insert(bild.content_id.clone(), Bilddaten { bild, zeichnung });
        }
        self.bildquelle = Arc::new(
            self.bilder
                .iter()
                .map(|(cid, daten)| (cid.clone(), daten.zeichnung.clone()))
                .collect(),
        );
    }

    // ----- Auswahl -------------------------------------------------------

    fn stand(&self) -> Stand {
        Stand {
            dokument: self.dokument.clone(),
            anker: self.anker,
            kopf: self.kopf,
        }
    }

    fn geordnet(&self) -> (Position, Position) {
        if self.anker <= self.kopf {
            (self.anker, self.kopf)
        } else {
            (self.kopf, self.anker)
        }
    }

    fn hat_auswahl(&self) -> bool {
        self.anker != self.kopf
    }

    fn auswahl_setzen(&mut self, anker: Position, kopf: Position, cx: &mut Context<Self>) {
        self.anker = clamp(&self.dokument, anker);
        self.kopf = clamp(&self.dokument, kopf);
        self.unfold_for(self.anker.block.max(self.kopf.block));
        self.tipp = None;
        self.markiert = None;
        self.zeigen = true;
        self.verlauf.unterbrechen();
        cx.notify();
    }

    fn bewegen(&mut self, ziel: Position, auswaehlen: bool, cx: &mut Context<Self>) {
        let anker = if auswaehlen { self.anker } else { ziel };
        self.seite = CaretAffinity::Downstream;
        self.auswahl_setzen(anker, ziel, cx);
    }

    // ----- Ändern --------------------------------------------------------

    /// Ändert das Dokument: merkt den Stand vorher, setzt die Marke auf das,
    /// was `aendern` zurückgibt, und meldet die Änderung.
    fn aendern(
        &mut self,
        gruppe: Gruppe,
        cx: &mut Context<Self>,
        aendern: impl FnOnce(&mut ComposeDocument, Position, Position) -> Position,
    ) {
        let vorher = self.stand();
        let (von, bis) = self.geordnet();
        let stelle = aendern(&mut self.dokument, von, bis);
        if self.dokument == vorher.dokument {
            // Nichts geändert (Rückschritt am Anfang): nur die Marke.
            self.auswahl_setzen(stelle, stelle, cx);
            return;
        }
        if self.dokument.blocks.is_empty() {
            self.dokument = ComposeDocument::default();
        }
        self.verlauf.merken(&vorher, gruppe);
        let stelle = clamp(&self.dokument, stelle);
        self.anker = stelle;
        self.kopf = stelle;
        self.verlauf.nachher(stelle);
        self.markiert = None;
        self.spalte = None;
        self.zeigen = true;
        cx.emit(Schreibereignis::Geaendert);
        cx.notify();
    }

    /// Ändert die Form der Auswahl (Fett, Liste …); die Auswahl bleibt.
    fn formen(
        &mut self,
        cx: &mut Context<Self>,
        formen: impl FnOnce(&mut ComposeDocument, Position, Position),
    ) {
        if self.nur_text {
            return;
        }
        let vorher = self.stand();
        let (von, bis) = self.geordnet();
        formen(&mut self.dokument, von, bis);
        if self.dokument == vorher.dokument {
            return;
        }
        self.verlauf.merken(&vorher, Gruppe::Sonst);
        self.anker = clamp(&self.dokument, self.anker);
        self.kopf = clamp(&self.dokument, self.kopf);
        cx.emit(Schreibereignis::Geaendert);
        cx.notify();
    }

    /// Text an die Stelle der Auswahl; Zeilenumbrüche teilen den Absatz.
    fn tippen(&mut self, text: &str, cx: &mut Context<Self>) {
        let auszeichnung = match &self.tipp {
            Some(tipp) => tipp.clone(),
            None => typing_style(&self.dokument, self.geordnet().0),
        };
        let tipp = self.tipp.take();
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.aendern(Gruppe::Tippen, cx, |dokument, von, bis| {
            let mut stelle = delete(dokument, von, bis);
            for (nummer, zeile) in text.split('\n').enumerate() {
                if nummer > 0 {
                    stelle = split(dokument, stelle);
                }
                stelle = replace(dokument, stelle, stelle, zeile, &auszeichnung);
            }
            stelle
        });
        // Wer nach Strg+B ohne Auswahl tippt, tippt fett weiter — bis zur
        // nächsten Bewegung.
        if text.is_empty() {
            self.tipp = tipp;
        }
    }

    pub(crate) fn merkmal(&mut self, merkmal: StyleFlag, cx: &mut Context<Self>) {
        if self.nur_text {
            return;
        }
        if !self.hat_auswahl() {
            let mut tipp = self
                .tipp
                .clone()
                .unwrap_or_else(|| typing_style(&self.dokument, self.kopf));
            let wert = !merkmal.to(&tipp);
            merkmal.set(&mut tipp, wert);
            self.tipp = Some(tipp);
            cx.notify();
            return;
        }
        self.formen(cx, |dokument, von, bis| {
            sd::toggle_style_flag(dokument, von, bis, merkmal);
        });
    }

    /// Ist das Merkmal an — für die Werkzeugleiste.
    pub(crate) fn merkmal_an(&self, merkmal: StyleFlag) -> bool {
        if !self.hat_auswahl() {
            let tipp = self
                .tipp
                .clone()
                .unwrap_or_else(|| typing_style(&self.dokument, self.kopf));
            return merkmal.to(&tipp);
        }
        let (von, bis) = self.geordnet();
        sd::style_flag_everywhere(&self.dokument, von, bis, merkmal)
    }

    pub(crate) fn absatzform(&self) -> Option<ParagraphFormat> {
        let (von, bis) = self.geordnet();
        sd::paragraph_format(&self.dokument, von, bis)
    }

    pub(crate) fn absatzform_setzen(&mut self, form: ParagraphFormat, cx: &mut Context<Self>) {
        self.formen(cx, |dokument, von, bis| {
            sd::set_paragraph_format(dokument, von, bis, form)
        });
    }

    pub(crate) fn einruecken(&mut self, richtung: i32, cx: &mut Context<Self>) -> bool {
        let mut geaendert = false;
        self.formen(cx, |dokument, von, bis| {
            geaendert = sd::indent(dokument, von, bis, richtung);
        });
        geaendert
    }

    pub(crate) fn zitat_umschalten(&mut self, cx: &mut Context<Self>) {
        self.formen(cx, sd::toggle_quote);
    }

    pub(crate) fn im_zitat(&self) -> bool {
        self.dokument
            .blocks
            .get(self.kopf.block)
            .is_some_and(|block| block.quote > 0)
    }

    pub(crate) fn groesse(&self) -> FontSize {
        self.dokument
            .blocks
            .get(self.kopf.block)
            .map_or(FontSize::Normal, |block| block.size)
    }

    pub(crate) fn groesse_setzen(&mut self, groesse: FontSize, cx: &mut Context<Self>) {
        self.formen(cx, |dokument, von, bis| {
            sd::set_size(dokument, von, bis, groesse)
        });
    }

    pub(crate) fn ausrichtung(&self) -> TextAlign {
        self.dokument
            .blocks
            .get(self.kopf.block)
            .map_or(TextAlign::Left, |block| block.align)
    }

    pub(crate) fn ausrichtung_setzen(&mut self, ausrichtung: TextAlign, cx: &mut Context<Self>) {
        self.formen(cx, |dokument, von, bis| {
            sd::set_align(dokument, von, bis, ausrichtung)
        });
    }

    pub(crate) fn farbe_setzen(&mut self, farbe: Option<String>, cx: &mut Context<Self>) {
        if !self.hat_auswahl() {
            if self.nur_text {
                return;
            }
            let mut tipp = self
                .tipp
                .clone()
                .unwrap_or_else(|| typing_style(&self.dokument, self.kopf));
            tipp.color = farbe;
            self.tipp = Some(tipp);
            cx.notify();
            return;
        }
        self.formen(cx, |dokument, von, bis| {
            sd::set_color(dokument, von, bis, farbe)
        });
    }

    pub(crate) fn formatierung_entfernen(&mut self, cx: &mut Context<Self>) {
        self.tipp = None;
        self.formen(cx, sd::clear_formatting);
    }

    pub(crate) fn kann_zuruecknehmen(&self) -> bool {
        !self.verlauf.zurueck.is_empty()
    }

    pub(crate) fn kann_wiederholen(&self) -> bool {
        !self.verlauf.vor.is_empty()
    }

    pub(crate) fn zuruecknehmen(&mut self, cx: &mut Context<Self>) {
        let Some(stand) = self.verlauf.zurueck.pop() else {
            return;
        };
        self.verlauf.vor.push(self.stand());
        self.stand_setzen(stand, cx);
    }

    pub(crate) fn wiederholen(&mut self, cx: &mut Context<Self>) {
        let Some(stand) = self.verlauf.vor.pop() else {
            return;
        };
        self.verlauf.zurueck.push(self.stand());
        self.stand_setzen(stand, cx);
    }

    fn stand_setzen(&mut self, stand: Stand, cx: &mut Context<Self>) {
        self.dokument = stand.dokument;
        self.anker = clamp(&self.dokument, stand.anker);
        self.kopf = clamp(&self.dokument, stand.kopf);
        self.verlauf.unterbrechen();
        self.markiert = None;
        self.tipp = None;
        self.zeigen = true;
        cx.emit(Schreibereignis::Geaendert);
        cx.notify();
    }

    /// Ein Bild an die Stelle der Auswahl.
    pub(crate) fn bild_einsetzen(
        &mut self,
        eingebettet: sd::EmbeddedImage,
        cx: &mut Context<Self>,
    ) {
        if self.nur_text {
            return;
        }
        let inline = eingebettet.inline.clone();
        self.bilder_dazu(vec![eingebettet.image], true);
        self.aendern(Gruppe::Sonst, cx, |dokument, von, bis| {
            insert_image(dokument, von, bis, inline)
        });
    }

    /// Ein ganzes Dokument (aus der Zwischenablage) an die Stelle der Auswahl.
    fn dokument_einsetzen(
        &mut self,
        mut einfuegen: ComposeDocument,
        bilder: Vec<ComposeImage>,
        cx: &mut Context<Self>,
    ) {
        if self.nur_text {
            einfuegen = klartext(&einfuegen);
        } else {
            self.bilder_dazu(bilder, true);
        }
        if einfuegen.blocks.is_empty() {
            return;
        }
        self.aendern(Gruppe::Sonst, cx, |dokument, von, bis| {
            insert_document(dokument, von, bis, einfuegen)
        });
    }

    /// Der Verweis an der Marke oder um die Auswahl.
    pub(crate) fn verweis_hier(&self) -> Option<String> {
        let (von, bis) = self.geordnet();
        if von == bis {
            return sd::link_range(&self.dokument, von).map(|(_, _, ziel)| ziel);
        }
        let auszeichnung = sd::style_at(&self.dokument, bis);
        auszeichnung.link
    }

    /// Setzt (oder mit `None` entfernt) den Verweis. Ohne Auswahl gilt er
    /// für den Verweis an der Marke — oder das Ziel wird selbst eingefügt.
    pub(crate) fn verweis_setzen(&mut self, ziel: Option<String>, cx: &mut Context<Self>) -> bool {
        if self.nur_text {
            return false;
        }
        let (mut von, mut bis) = self.geordnet();
        if von == bis
            && let Some((a, b, _)) = sd::link_range(&self.dokument, von)
        {
            von = a;
            bis = b;
        }
        if von == bis {
            let Some(ziel) = ziel.as_deref().and_then(sd::complete_link) else {
                return ziel.is_none();
            };
            let text = ziel.strip_prefix("mailto:").unwrap_or(&ziel).to_owned();
            let auszeichnung = TextStyle {
                link: Some(ziel.clone()),
                ..typing_style(&self.dokument, von)
            };
            self.aendern(Gruppe::Sonst, cx, |dokument, a, b| {
                replace(dokument, a, b, &text, &auszeichnung)
            });
            return true;
        }
        let mut gesetzt = true;
        self.anker = von;
        self.kopf = bis;
        self.formen(cx, |dokument, von, bis| {
            gesetzt = sd::set_link(dokument, von, bis, ziel);
        });
        gesetzt
    }

    // ----- Bewegung ------------------------------------------------------

    fn block_text(&self, block: usize) -> Option<&ComposeBlock> {
        self.dokument.blocks.get(block)
    }

    fn naechste(&self, stelle: Position) -> Position {
        let Some(block) = self.block_text(stelle.block) else {
            return stelle;
        };
        let laenge = length(block);
        if stelle.byte < laenge {
            if block.is_preserved() {
                return Position::new(stelle.block, 1);
            }
            let text = block.text();
            let weiter = text[stelle.byte..]
                .chars()
                .next()
                .map_or(laenge, |zeichen| stelle.byte + zeichen.len_utf8());
            return Position::new(stelle.block, weiter);
        }
        if stelle.block + 1 < self.dokument.blocks.len() {
            Position::new(stelle.block + 1, 0)
        } else {
            stelle
        }
    }

    fn vorige(&self, stelle: Position) -> Position {
        if stelle.byte > 0 {
            let Some(block) = self.block_text(stelle.block) else {
                return stelle;
            };
            if block.is_preserved() {
                return Position::new(stelle.block, 0);
            }
            let text = block.text();
            let zurueck = text[..stelle.byte.min(text.len())]
                .chars()
                .next_back()
                .map_or(0, |zeichen| stelle.byte - zeichen.len_utf8());
            return Position::new(stelle.block, zurueck);
        }
        if stelle.block > 0 {
            let block = stelle.block - 1;
            Position::new(block, length(&self.dokument.blocks[block]))
        } else {
            stelle
        }
    }

    fn wort_rechts(&self, stelle: Position) -> Position {
        let Some(block) = self.block_text(stelle.block) else {
            return stelle;
        };
        if block.is_preserved() || stelle.byte >= length(block) {
            return self.naechste(stelle);
        }
        let text = block.text();
        let rest = &text[stelle.byte..];
        let mut stellen = rest.char_indices().peekable();
        // Erst über Trenner, dann über das Wort.
        while let Some((_, zeichen)) = stellen.peek() {
            if ist_wortzeichen(*zeichen) {
                break;
            }
            stellen.next();
        }
        while let Some((_, zeichen)) = stellen.peek() {
            if !ist_wortzeichen(*zeichen) {
                break;
            }
            stellen.next();
        }
        let weiter = stellen.peek().map_or(rest.len(), |(i, _)| *i);
        Position::new(stelle.block, stelle.byte + weiter)
    }

    fn wort_links(&self, stelle: Position) -> Position {
        let Some(block) = self.block_text(stelle.block) else {
            return stelle;
        };
        if block.is_preserved() || stelle.byte == 0 {
            return self.vorige(stelle);
        }
        let text = block.text();
        let davor = &text[..stelle.byte.min(text.len())];
        let mut stellen = davor.char_indices().rev().peekable();
        while let Some((_, zeichen)) = stellen.peek() {
            if ist_wortzeichen(*zeichen) {
                break;
            }
            stellen.next();
        }
        let mut anfang = 0;
        while let Some((i, zeichen)) = stellen.peek() {
            if !ist_wortzeichen(*zeichen) {
                anfang = i + zeichen.len_utf8();
                break;
            }
            anfang = *i;
            stellen.next();
        }
        Position::new(stelle.block, anfang)
    }

    /// Das Wort um die Stelle (Doppelklick).
    fn wort_um(&self, stelle: Position) -> (Position, Position) {
        let Some(block) = self.block_text(stelle.block) else {
            return (stelle, stelle);
        };
        if block.is_preserved() {
            return (
                Position::new(stelle.block, 0),
                Position::new(stelle.block, 1),
            );
        }
        let text = block.text();
        let byte = stelle.byte.min(text.len());
        let anfang = text[..byte]
            .char_indices()
            .rev()
            .take_while(|(_, zeichen)| ist_wortzeichen(*zeichen))
            .last()
            .map_or(byte, |(i, _)| i);
        let schluss = text[byte..]
            .char_indices()
            .take_while(|(_, zeichen)| ist_wortzeichen(*zeichen))
            .last()
            .map_or(byte, |(i, zeichen)| byte + i + zeichen.len_utf8());
        (
            Position::new(stelle.block, anfang),
            Position::new(stelle.block, schluss),
        )
    }

    /// Wo die Marke auf dem Schirm steht: oben links und Höhe.
    fn markenort(&self, stelle: Position) -> Option<(Point<Pixels>, Pixels)> {
        let geometrie = self.geometrie.borrow();
        let block = self.dokument.blocks.get(stelle.block)?;
        if block.is_preserved() {
            let zeile = *geometrie.zeilen.get(stelle.block)?;
            let x = if stelle.byte == 0 {
                zeile.left()
            } else {
                zeile.right()
            };
            return Some((point(x, zeile.top()), zeile.size.height));
        }
        match geometrie.blaetter.get(&(stelle.block as u64)) {
            Some(blatt) => {
                let caret = Caret {
                    index: stelle.byte.min(blatt.len()),
                    affinity: self.seite,
                };
                // Die Schrift steht in der Zeile mittig; ist die Zeile höher
                // (ein Bild darin), stünde die Marke sonst über dem Text.
                let hoehe = blatt.caret_height();
                let ort = blatt.position_for_caret(caret);
                let luft = ((blatt.line_height() - hoehe) / 2.0).max(px(0.0));
                Some((point(ort.x, ort.y + luft), hoehe))
            }
            None => {
                let zeile = *geometrie.zeilen.get(stelle.block)?;
                Some((zeile.origin, px(NORMAL * 1.2)))
            }
        }
    }

    /// Die Stelle unter einem Punkt im Fenster.
    fn stelle_bei(&self, punkt: Point<Pixels>) -> Position {
        let geometrie = self.geometrie.borrow();
        let anzahl = self.dokument.blocks.len().min(geometrie.zeilen.len());
        if anzahl == 0 {
            return Position::default();
        }
        let block = geometrie.zeilen[..anzahl]
            .iter()
            .position(|zeile| punkt.y < zeile.bottom())
            .unwrap_or(anzahl - 1);
        let b = &self.dokument.blocks[block];
        if b.is_preserved() {
            let zeile = geometrie.zeilen[block];
            return Position::new(block, usize::from(punkt.x >= zeile.center().x));
        }
        match geometrie.blaetter.get(&(block as u64)) {
            Some(blatt) => Position::new(block, blatt.index_for_position(punkt).min(length(b))),
            None => Position::new(block, 0),
        }
    }

    /// Eine Zeile höher oder tiefer, in derselben Spalte.
    fn senkrecht(&mut self, richtung: f32, zeilen: f32) -> Position {
        let Some((ort, hoehe)) = self.markenort(self.kopf) else {
            return self.kopf;
        };
        let x = *self.spalte.get_or_insert(ort.x);
        // Eine halbe Zeile über die Marke hinaus trifft die Zeile darüber
        // bzw. darunter, auch über Absatzabstände hinweg.
        let zeile = hoehe.max(px(10.0)) * 1.3;
        let weiter = zeile * (zeilen - 1.0).max(0.0) + zeile * 0.6;
        let ziel_y = if richtung < 0.0 {
            ort.y - weiter
        } else {
            ort.y + hoehe + weiter
        };
        let ziel = self.stelle_bei(point(x, ziel_y));
        // Ganz oben oder unten: an den Anfang bzw. das Ende.
        if ziel == self.kopf {
            return if richtung < 0.0 {
                if self.kopf.block == 0 {
                    Position::default()
                } else {
                    self.kopf
                }
            } else if self.kopf.block + 1 >= self.dokument.blocks.len() {
                end(&self.dokument)
            } else {
                self.kopf
            };
        }
        ziel
    }

    /// Anfang oder Ende der sichtbaren Zeile, in der die Marke steht.
    fn zeilenrand(&self, zum_ende: bool) -> Position {
        let stelle = self.kopf;
        let Some(block) = self.block_text(stelle.block) else {
            return stelle;
        };
        if block.is_preserved() {
            return Position::new(stelle.block, usize::from(zum_ende));
        }
        let geometrie = self.geometrie.borrow();
        let Some(blatt) = geometrie.blaetter.get(&(stelle.block as u64)) else {
            return Position::new(stelle.block, if zum_ende { length(block) } else { 0 });
        };
        let caret = Caret {
            index: stelle.byte.min(blatt.len()),
            affinity: self.seite,
        };
        let ort = blatt.position_for_caret(caret);
        let mitte = ort.y + blatt.caret_height() * 0.5;
        let rand = blatt.bounds();
        let x = if zum_ende {
            rand.right() + px(1000.0)
        } else {
            rand.left() - px(1000.0)
        };
        let index = blatt.caret_for_position(point(x, mitte)).index;
        Position::new(stelle.block, index.min(length(block)))
    }

    // ----- Aktionen ------------------------------------------------------

    fn links(&mut self, _: &Links, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = if self.hat_auswahl() {
            self.geordnet().0
        } else {
            self.vorige(self.kopf)
        };
        self.spalte = None;
        self.bewegen(ziel, false, cx);
    }

    fn rechts(&mut self, _: &Rechts, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = if self.hat_auswahl() {
            self.geordnet().1
        } else {
            self.naechste(self.kopf)
        };
        self.spalte = None;
        self.bewegen(ziel, false, cx);
    }

    fn hoch(&mut self, _: &Hoch, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.senkrecht(-1.0, 1.0);
        self.bewegen_senkrecht(ziel, false, cx);
    }

    fn runter(&mut self, _: &Runter, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.senkrecht(1.0, 1.0);
        self.bewegen_senkrecht(ziel, false, cx);
    }

    fn seite_hoch(&mut self, _: &SeiteHoch, _: &mut Window, cx: &mut Context<Self>) {
        let zeilen = self.seitenzeilen();
        let ziel = self.senkrecht(-1.0, zeilen);
        self.bewegen_senkrecht(ziel, false, cx);
    }

    fn seite_runter(&mut self, _: &SeiteRunter, _: &mut Window, cx: &mut Context<Self>) {
        let zeilen = self.seitenzeilen();
        let ziel = self.senkrecht(1.0, zeilen);
        self.bewegen_senkrecht(ziel, false, cx);
    }

    /// A wheel or touchpad scroll over the text stays here when the text has
    /// room to scroll (#1978). GPUI hands the event on to every scroll area
    /// below the pointer: without this the settings page or the compose
    /// form scrolled along and pulled the editor away under the pointer.
    /// This listener runs after the editor's own scrolling, so stopping
    /// here only stops the areas around it.
    fn keep_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        if keeps_scroll(delta, self.scroll.max_offset()) {
            cx.stop_propagation();
        }
    }

    fn seitenzeilen(&self) -> f32 {
        let hoehe = self.scroll.bounds().size.height;
        (hoehe / px(NORMAL * 1.5)).max(1.0) - 1.0
    }

    fn bewegen_senkrecht(&mut self, ziel: Position, auswaehlen: bool, cx: &mut Context<Self>) {
        let spalte = self.spalte;
        self.bewegen(ziel, auswaehlen, cx);
        self.spalte = spalte;
    }

    fn wort_links_(&mut self, _: &WortLinks, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.wort_links(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, false, cx);
    }

    fn wort_rechts_(&mut self, _: &WortRechts, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.wort_rechts(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, false, cx);
    }

    fn zeilenanfang(&mut self, _: &Zeilenanfang, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.zeilenrand(false);
        self.spalte = None;
        self.bewegen(ziel, false, cx);
    }

    fn zeilenende(&mut self, _: &Zeilenende, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.zeilenrand(true);
        self.spalte = None;
        self.bewegen(ziel, false, cx);
        self.seite = CaretAffinity::Upstream;
    }

    fn anfang(&mut self, _: &Anfang, _: &mut Window, cx: &mut Context<Self>) {
        self.spalte = None;
        self.bewegen(Position::default(), false, cx);
    }

    fn ende_(&mut self, _: &Ende, _: &mut Window, cx: &mut Context<Self>) {
        self.spalte = None;
        let ziel = end(&self.dokument);
        self.bewegen(ziel, false, cx);
    }

    fn auswahl_links(&mut self, _: &AuswahlLinks, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.vorige(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
    }

    fn auswahl_rechts(&mut self, _: &AuswahlRechts, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.naechste(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
    }

    fn auswahl_hoch(&mut self, _: &AuswahlHoch, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.senkrecht(-1.0, 1.0);
        self.bewegen_senkrecht(ziel, true, cx);
    }

    fn auswahl_runter(&mut self, _: &AuswahlRunter, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.senkrecht(1.0, 1.0);
        self.bewegen_senkrecht(ziel, true, cx);
    }

    fn auswahl_wort_links(&mut self, _: &AuswahlWortLinks, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = self.wort_links(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
    }

    fn auswahl_wort_rechts(
        &mut self,
        _: &AuswahlWortRechts,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ziel = self.wort_rechts(self.kopf);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
    }

    fn auswahl_zeilenanfang(
        &mut self,
        _: &AuswahlZeilenanfang,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ziel = self.zeilenrand(false);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
    }

    fn auswahl_zeilenende(
        &mut self,
        _: &AuswahlZeilenende,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ziel = self.zeilenrand(true);
        self.spalte = None;
        self.bewegen(ziel, true, cx);
        self.seite = CaretAffinity::Upstream;
    }

    fn auswahl_anfang(&mut self, _: &AuswahlAnfang, _: &mut Window, cx: &mut Context<Self>) {
        self.bewegen(Position::default(), true, cx);
    }

    fn auswahl_ende(&mut self, _: &AuswahlEnde, _: &mut Window, cx: &mut Context<Self>) {
        let ziel = end(&self.dokument);
        self.bewegen(ziel, true, cx);
    }

    fn alles_auswaehlen(&mut self, _: &AllesAuswaehlen, _: &mut Window, cx: &mut Context<Self>) {
        let schluss = end(&self.dokument);
        self.auswahl_setzen(Position::default(), schluss, cx);
        self.zeigen = false;
    }

    fn rueckschritt(&mut self, _: &Rueckschritt, _: &mut Window, cx: &mut Context<Self>) {
        if self.hat_auswahl() {
            self.aendern(Gruppe::Loeschen, cx, delete);
            return;
        }
        let kopf = self.kopf;
        if kopf.byte == 0 {
            self.aendern(Gruppe::Loeschen, cx, |dokument, _, _| {
                backspace_at_start(dokument, kopf.block)
            });
            return;
        }
        let von = self.vorige(kopf);
        self.aendern(Gruppe::Loeschen, cx, |dokument, _, _| {
            delete(dokument, von, kopf)
        });
    }

    fn entfernen(&mut self, _: &Entfernen, _: &mut Window, cx: &mut Context<Self>) {
        if self.hat_auswahl() {
            self.aendern(Gruppe::Loeschen, cx, delete);
            return;
        }
        let kopf = self.kopf;
        let am_ende = self
            .block_text(kopf.block)
            .is_some_and(|block| kopf.byte >= length(block));
        if am_ende {
            self.aendern(Gruppe::Loeschen, cx, |dokument, _, _| {
                remove_at_end(dokument, kopf.block)
            });
            return;
        }
        let bis = self.naechste(kopf);
        self.aendern(Gruppe::Loeschen, cx, |dokument, _, _| {
            delete(dokument, kopf, bis)
        });
    }

    fn wort_rueckschritt(
        &mut self,
        _: &WortRueckschritt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hat_auswahl() || self.kopf.byte == 0 {
            return self.rueckschritt(&Rueckschritt, window, cx);
        }
        let kopf = self.kopf;
        let von = self.wort_links(kopf);
        self.aendern(Gruppe::Sonst, cx, |dokument, _, _| {
            delete(dokument, von, kopf)
        });
    }

    fn wort_entfernen(&mut self, _: &WortEntfernen, window: &mut Window, cx: &mut Context<Self>) {
        let am_ende = self
            .block_text(self.kopf.block)
            .is_some_and(|block| self.kopf.byte >= length(block));
        if self.hat_auswahl() || am_ende {
            return self.entfernen(&Entfernen, window, cx);
        }
        let kopf = self.kopf;
        let bis = self.wort_rechts(kopf);
        self.aendern(Gruppe::Sonst, cx, |dokument, _, _| {
            delete(dokument, kopf, bis)
        });
    }

    fn absatz_teilen(&mut self, cx: &mut Context<Self>) {
        self.aendern(Gruppe::Sonst, cx, |dokument, von, bis| {
            let stelle = delete(dokument, von, bis);
            split(dokument, stelle)
        });
    }

    fn eingabe(&mut self, _: &Eingabe, _: &mut Window, cx: &mut Context<Self>) {
        self.absatz_teilen(cx);
    }

    fn zeilenumbruch(&mut self, _: &Zeilenumbruch, _: &mut Window, cx: &mut Context<Self>) {
        if self.nur_text {
            return self.absatz_teilen(cx);
        }
        let auszeichnung = typing_style(&self.dokument, self.geordnet().0);
        self.aendern(Gruppe::Sonst, cx, |dokument, von, bis| {
            replace(dokument, von, bis, "\n", &auszeichnung)
        });
    }

    fn einruecken_(&mut self, _: &Einruecken, _: &mut Window, cx: &mut Context<Self>) {
        if !self.einruecken(1, cx) {
            cx.propagate();
        }
    }

    fn ausruecken(&mut self, _: &Ausruecken, _: &mut Window, cx: &mut Context<Self>) {
        if !self.einruecken(-1, cx) {
            cx.propagate();
        }
    }

    fn zuruecknehmen_(&mut self, _: &Zuruecknehmen, _: &mut Window, cx: &mut Context<Self>) {
        self.zuruecknehmen(cx);
    }

    fn wiederholen_(&mut self, _: &Wiederholen, _: &mut Window, cx: &mut Context<Self>) {
        self.wiederholen(cx);
    }

    fn fett(&mut self, _: &Fett, _: &mut Window, cx: &mut Context<Self>) {
        self.merkmal(StyleFlag::Bold, cx);
    }

    fn kursiv(&mut self, _: &Kursiv, _: &mut Window, cx: &mut Context<Self>) {
        self.merkmal(StyleFlag::Italic, cx);
    }

    fn unterstrichen(&mut self, _: &Unterstrichen, _: &mut Window, cx: &mut Context<Self>) {
        self.merkmal(StyleFlag::Underline, cx);
    }

    fn verweis(&mut self, _: &Verweis, window: &mut Window, cx: &mut Context<Self>) {
        self.verweis_oeffnen(window, cx);
    }

    fn schliessen(&mut self, _: &Schliessen, window: &mut Window, cx: &mut Context<Self>) {
        self.ausklapp = None;
        self.fokussieren(window, cx);
        cx.notify();
    }

    // ----- Maus ----------------------------------------------------------

    fn maus_runter(
        &mut self,
        ereignis: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fokussieren(window, cx);
        let stelle = self.stelle_bei(ereignis.position);
        self.spalte = None;
        match ereignis.click_count {
            2 => {
                let (a, b) = self.wort_um(stelle);
                self.auswahl_setzen(a, b, cx);
            }
            3.. => {
                let schluss = self.block_text(stelle.block).map_or(0, length);
                self.auswahl_setzen(
                    Position::new(stelle.block, 0),
                    Position::new(stelle.block, schluss),
                    cx,
                );
            }
            _ => {
                let anker = if ereignis.modifiers.shift {
                    self.anker
                } else {
                    stelle
                };
                self.seite = self.seite_bei(stelle, ereignis.position);
                self.auswahl_setzen(anker, stelle, cx);
                self.ziehen = true;
            }
        }
        self.zeigen = false;
    }

    fn seite_bei(&self, stelle: Position, punkt: Point<Pixels>) -> CaretAffinity {
        let geometrie = self.geometrie.borrow();
        geometrie
            .blaetter
            .get(&(stelle.block as u64))
            .map_or(CaretAffinity::Downstream, |blatt| {
                blatt.caret_for_position(punkt).affinity
            })
    }

    fn maus_bewegt(&mut self, ereignis: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.ziehen || ereignis.pressed_button != Some(MouseButton::Left) {
            self.ziehen = false;
            return;
        }
        let stelle = self.stelle_bei(ereignis.position);
        if stelle != self.kopf {
            self.kopf = clamp(&self.dokument, stelle);
            self.tipp = None;
            cx.notify();
        }
    }

    fn maus_hoch(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.ziehen = false;
    }

    // ----- Zeichnen ------------------------------------------------------

    /// Der gerenderte Knoten eines Blocks, aus dem Zwischenspeicher, wenn
    /// sich der Block nicht geändert hat.
    fn knoten(&self, nummer: usize, block: &ComposeBlock) -> BlockNode {
        let mut speicher = self.knoten.borrow_mut();
        if speicher.len() <= nummer {
            speicher.resize_with(nummer + 1, || None);
        }
        if let Some(knoten) = &speicher[nummer]
            && knoten.block == *block
        {
            return knoten.knoten.clone();
        }
        let knoten = blockknoten(block, nummer as u64);
        speicher[nummer] = Some(Knoten {
            block: block.clone(),
            knoten: knoten.clone(),
        });
        knoten
    }

    fn zeilen(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let rahmen = theme.border;
        let leise = theme.muted_foreground;
        let grund = RenderContext::from_app(cx).on_link_click(|_, _, _, _| {});
        let bildquelle = self.bildquelle.clone();
        let grund = grund.with_image_source(move |uri| bildquelle_fuer(&bildquelle, uri));
        let nummern = self.dokument.numbers();
        let anzahl = self.dokument.blocks.len();
        {
            let mut speicher = self.knoten.borrow_mut();
            speicher.truncate(anzahl);
        }
        let leer = self.dokument.is_empty() && anzahl == 1;
        let mut zeilen = Vec::with_capacity(anzahl);
        for (nummer, block) in self.dokument.blocks.iter().enumerate() {
            let groesse = px(block.size.pixel().map_or(NORMAL, |px| px as f32));
            let mut inhalt = div().flex_1().min_w_0();
            if let BlockKind::Preserved { html } = &block.kind {
                let bildquelle = self.bildquelle.clone();
                inhalt = inhalt.child(
                    div()
                        .id(("bewahrt", nummer))
                        .border_1()
                        .border_dashed()
                        .border_color(rahmen)
                        .rounded_sm()
                        .p_1()
                        .child(
                            gpui_kit::base::text::TextView::html(
                                ("bewahrt-inhalt", nummer),
                                html.clone(),
                            )
                            .image_source(move |uri| bildquelle_fuer(&bildquelle, uri))
                            // Ohne Handler öffnet `TextView` den Verweis selbst
                            // — ohne Rückfrage, mit jedem Schema (Bug #1899).
                            // Im Editor wird geschrieben, nicht gesurft: Ein
                            // Klick öffnet hier nichts, wie bei den eigenen
                            // Verweisen oben. Das Original mit Rückfrage steht
                            // in der Leseansicht.
                            .on_link_click(|_, _, _, _| {})
                            .selectable(false),
                        )
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Übernommen, wie es war (Tabelle oder Layout). Bleibt beim Senden \
                                 unverändert; markieren und löschen nimmt es heraus.",
                            )
                            .build(window, cx)
                        }),
                );
            } else {
                let knoten = self.knoten(nummer, block);
                let mut kontext = grund.clone().with_body_font_size(groesse);
                let farben = farbbereiche(block);
                if !farben.is_empty() {
                    kontext = kontext.with_foreground_ranges(nummer as u64, farben);
                }
                let flow = FlowPosition::at(&[&knoten], 0, true);
                inhalt = inhalt.child(knoten.render(nummer, flow, &kontext, window, cx));
                if leer {
                    inhalt = inhalt.relative().child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .text_size(groesse)
                            .text_color(leise)
                            .child(self.platzhalter.clone()),
                    );
                }
            }
            let mut zeile = div().flex().flex_row().w_full();
            for _ in 0..block.quote.min(8) {
                zeile = zeile.child(div().w(px(3.0)).mr(px(9.0)).flex_none().bg(rahmen));
            }
            if let Some(ebene) = block.kind.list_level() {
                let zeichen: SharedString =
                    match (&block.kind, nummern.get(nummer).copied().flatten()) {
                        (BlockKind::Numbered { .. }, Some(zahl)) => format!("{zahl}.").into(),
                        _ => ["•", "◦", "▪"][ebene as usize % 3].into(),
                    };
                zeile = zeile.child(
                    div()
                        .flex_none()
                        .w(px(EINZUG * (ebene + 1) as f32))
                        .pr(px(6.0))
                        .flex()
                        .justify_end()
                        .text_size(groesse)
                        .line_height(relative(1.5))
                        .child(zeichen),
                );
            }
            zeilen.push(zeile.child(inhalt).into_any_element());
        }
        zeilen
    }
}

impl Focusable for Schreibfeld {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.fokus.clone()
    }
}

impl Render for Schreibfeld {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.eingabe_seit.is_some() {
            self.zeichnen_seit = Some(Instant::now());
        }
        let zeilen = self.zeilen(window, cx);
        // Own text, signature, quote: the order of the sent mail (#11800).
        let (kinder, extra) = self.arrange(zeilen, cx);
        let geometrie = self.geometrie.clone();
        let spalte = v_flex()
            .w_full()
            .gap(px(2.0))
            .text_size(px(NORMAL))
            .on_children_prepainted(move |grenzen, _, _| {
                geometrie.borrow_mut().zeilen = boundary::rows_only(grenzen, &extra);
            })
            .children(kinder);
        let kontext = if self.ausklapp.is_some() {
            "Schreibrahmen Ausklapp"
        } else {
            "Schreibrahmen"
        };
        v_flex()
            .size_full()
            .key_context(kontext)
            .on_action(cx.listener(Self::schliessen))
            .when(!self.nur_text, |dies| dies.child(self.leiste(window, cx)))
            .children(self.ausklapp_zeile(window, cx))
            .child(
                div()
                    .id("schreibfeld")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(Self::keep_scroll))
                    .track_focus(&self.fokus)
                    // Die Tasten gelten nur hier, nicht im Verweisfeld darüber:
                    // Enter dort darf keinen Absatz in den Text setzen.
                    .key_context(KONTEXT)
                    .on_action(cx.listener(Self::links))
                    .on_action(cx.listener(Self::rechts))
                    .on_action(cx.listener(Self::hoch))
                    .on_action(cx.listener(Self::runter))
                    .on_action(cx.listener(Self::seite_hoch))
                    .on_action(cx.listener(Self::seite_runter))
                    .on_action(cx.listener(Self::wort_links_))
                    .on_action(cx.listener(Self::wort_rechts_))
                    .on_action(cx.listener(Self::zeilenanfang))
                    .on_action(cx.listener(Self::zeilenende))
                    .on_action(cx.listener(Self::anfang))
                    .on_action(cx.listener(Self::ende_))
                    .on_action(cx.listener(Self::auswahl_links))
                    .on_action(cx.listener(Self::auswahl_rechts))
                    .on_action(cx.listener(Self::auswahl_hoch))
                    .on_action(cx.listener(Self::auswahl_runter))
                    .on_action(cx.listener(Self::auswahl_wort_links))
                    .on_action(cx.listener(Self::auswahl_wort_rechts))
                    .on_action(cx.listener(Self::auswahl_zeilenanfang))
                    .on_action(cx.listener(Self::auswahl_zeilenende))
                    .on_action(cx.listener(Self::auswahl_anfang))
                    .on_action(cx.listener(Self::auswahl_ende))
                    .on_action(cx.listener(Self::alles_auswaehlen))
                    .on_action(cx.listener(Self::rueckschritt))
                    .on_action(cx.listener(Self::entfernen))
                    .on_action(cx.listener(Self::wort_rueckschritt))
                    .on_action(cx.listener(Self::wort_entfernen))
                    .on_action(cx.listener(Self::eingabe))
                    .on_action(cx.listener(Self::zeilenumbruch))
                    .on_action(cx.listener(Self::einruecken_))
                    .on_action(cx.listener(Self::ausruecken))
                    .on_action(cx.listener(Self::kopieren))
                    .on_action(cx.listener(Self::ausschneiden))
                    .on_action(cx.listener(Self::einfuegen))
                    .on_action(cx.listener(Self::als_text_einfuegen))
                    .on_action(cx.listener(Self::zuruecknehmen_))
                    .on_action(cx.listener(Self::wiederholen_))
                    .on_action(cx.listener(Self::fett))
                    .on_action(cx.listener(Self::kursiv))
                    .on_action(cx.listener(Self::unterstrichen))
                    .on_action(cx.listener(Self::verweis))
                    .cursor(CursorStyle::IBeam)
                    .px_3()
                    .py_2()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::maus_runter))
                    .on_mouse_move(cx.listener(Self::maus_bewegt))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::maus_hoch))
                    .child(flaeche::Flaeche::new(
                        cx.entity(),
                        spalte.into_any_element(),
                    )),
            )
    }
}

/// Whether a scroll by `delta` belongs to the editor and not to the areas
/// around it: the text overflows (`max_offset` of its scroll handle) and the
/// gesture moves mostly vertically. Like the text areas of gpui-kit, text
/// with room to scroll keeps the scroll even at its end, so reaching the
/// end does not start moving the page; a gesture's start or end (no delta)
/// stays too. Text that fits leaves every scroll to the page.
fn keeps_scroll(delta: Point<Pixels>, max_offset: Point<Pixels>) -> bool {
    max_offset.y > px(0.0) && delta.y.abs() >= delta.x.abs()
}

/// Der Absatz als Knoten für gpui-base, mit der Blocknummer als Schlüssel.
fn blockknoten(block: &ComposeBlock, schluessel: u64) -> BlockNode {
    let mut absatz = Paragraph::default();
    for lauf in &block.runs {
        if let Some(bild) = &lauf.image {
            let mut knoten = ImageNode::default();
            knoten.url = format!("cid:{}", bild.content_id).into();
            if bild.width > 0 && bild.height > 0 {
                let (breite, hoehe) = sd::display_size(bild.width, bild.height);
                knoten.width = Some(px(breite as f32).into());
                knoten.height = Some(px(hoehe as f32).into());
            }
            if !bild.old.is_empty() {
                knoten.alt = Some(bild.old.clone().into());
            }
            if let Some(ziel) = &lauf.link {
                knoten.link = Some(LinkMark {
                    url: ziel.clone().into(),
                    ..Default::default()
                });
            }
            absatz.push(InlineNode::image(knoten));
            continue;
        }
        if lauf.text.is_empty() {
            continue;
        }
        let mark = TextMark {
            bold: lauf.bold,
            italic: lauf.italic,
            underline: lauf.underline,
            strikethrough: lauf.strikethrough,
            link: lauf.link.as_ref().map(|ziel| LinkMark {
                url: ziel.clone().into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let laenge = lauf.text.len();
        absatz.push(InlineNode::new(lauf.text.clone()).marks(vec![(0..laenge, mark)]));
    }
    let absatz = absatz.with_leaf_key(schluessel);
    let inneres = match block.kind {
        BlockKind::Heading { level: stufe } => BlockNode::Heading {
            level: stufe.clamp(1, 3) as u8,
            children: absatz,
            span: None,
        },
        _ => BlockNode::Paragraph(absatz),
    };
    let align = match block.align {
        TextAlign::Left => None,
        TextAlign::Center => Some(gpui_kit::TextAlign::Center),
        TextAlign::Right => Some(gpui_kit::TextAlign::Right),
    };
    BlockNode::Root {
        children: vec![inneres],
        align,
        indent: false,
        span: None,
    }
}

/// Textfarben eines Blocks als Bereiche für gpui-base.
fn farbbereiche(block: &ComposeBlock) -> Vec<(Range<usize>, Hsla)> {
    let mut aus = Vec::new();
    for (anfang, lauf) in block.runs_with_start() {
        if let Some(farbe) = lauf.color.as_deref().and_then(farbe_lesen) {
            aus.push((anfang..anfang + lauf.text.len(), farbe));
        }
    }
    aus
}

fn farbe_lesen(farbe: &str) -> Option<Hsla> {
    let hex = farbe.strip_prefix('#')?;
    let wert = u32::from_str_radix(hex, 16).ok()?;
    Some(rgb(wert).into())
}

fn bildquelle_fuer(bilder: &HashMap<String, Arc<Image>>, uri: &SharedUri) -> ImageSource {
    let cid = uri.trim_start_matches("cid:");
    match bilder.get(cid) {
        Some(bild) => ImageSource::Image(bild.clone()),
        // Der Editor holt nichts aus dem Netz: Ein fremdes Bild (aus einer
        // importierten Signatur) bleibt eine leere Fläche, bis „Bilder
        // übernehmen“ es einbettet.
        None => ImageSource::Image(Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new()))),
    }
}

fn bildformat(medientyp: &str) -> Option<ImageFormat> {
    Some(match medientyp.trim().to_ascii_lowercase().as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::Webp,
        "image/bmp" => ImageFormat::Bmp,
        "image/svg+xml" => ImageFormat::Svg,
        "image/tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

fn ist_wortzeichen(zeichen: char) -> bool {
    zeichen.is_alphanumeric() || zeichen == '_'
}

/// Das Dokument ohne Formatierung, „>" als Zeichen: so sieht „Nur Text" aus.
fn klartext(dokument: &ComposeDocument) -> ComposeDocument {
    ComposeDocument::from_plain_text(&dokument.as_text())
}

// ----- Eingabemethode (IME) ----------------------------------------------
//
// Die Plattform zählt in UTF-16 über den ganzen Text. Hier ist das der Text
// aller Blöcke, je durch einen Zeilenumbruch getrennt; ein bewahrter Block
// zählt als ein Zeichen.

impl Schreibfeld {
    fn block_utf16(&self, block: &ComposeBlock) -> usize {
        if block.is_preserved() {
            1
        } else {
            block
                .runs
                .iter()
                .map(|lauf| lauf.text.encode_utf16().count())
                .sum()
        }
    }

    fn linear(&self, stelle: Position) -> usize {
        let mut summe = 0;
        for (nummer, block) in self.dokument.blocks.iter().enumerate() {
            if nummer == stelle.block {
                if block.is_preserved() {
                    return summe + stelle.byte.min(1);
                }
                let text = block.text();
                let byte = stelle.byte.min(text.len());
                return summe + text[..byte].encode_utf16().count();
            }
            summe += self.block_utf16(block) + 1;
        }
        summe.saturating_sub(1)
    }

    fn aus_linear(&self, mut stelle: usize) -> Position {
        for (nummer, block) in self.dokument.blocks.iter().enumerate() {
            let laenge = self.block_utf16(block);
            if stelle <= laenge {
                if block.is_preserved() {
                    return Position::new(nummer, stelle.min(1));
                }
                let text = block.text();
                let mut einheiten = 0;
                for (byte, zeichen) in text.char_indices() {
                    if einheiten >= stelle {
                        return Position::new(nummer, byte);
                    }
                    einheiten += zeichen.len_utf16();
                }
                return Position::new(nummer, text.len());
            }
            stelle -= laenge + 1;
        }
        end(&self.dokument)
    }

    fn bereich_aus_utf16(&self, bereich: &Range<usize>) -> (Position, Position) {
        (self.aus_linear(bereich.start), self.aus_linear(bereich.end))
    }
}

impl EntityInputHandler for Schreibfeld {
    fn text_for_range(
        &mut self,
        bereich: Range<usize>,
        angepasst: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (von, bis) = self.bereich_aus_utf16(&bereich);
        let mut text = String::new();
        for nummer in von.block..=bis.block {
            let block = self.dokument.blocks.get(nummer)?;
            if nummer > von.block {
                text.push('\n');
            }
            if block.is_preserved() {
                text.push(sd::IMAGE_CHAR);
                continue;
            }
            let inhalt = block.text();
            let anfang = if nummer == von.block { von.byte } else { 0 };
            let schluss = if nummer == bis.block {
                bis.byte
            } else {
                inhalt.len()
            };
            text.push_str(inhalt.get(anfang.min(schluss)..schluss.min(inhalt.len()))?);
        }
        *angepasst = Some(self.linear(von)..self.linear(bis));
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (von, bis) = self.geordnet();
        Some(UTF16Selection {
            range: self.linear(von)..self.linear(bis),
            reversed: self.kopf < self.anker,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let (von, bis) = self.markiert?;
        Some(self.linear(von)..self.linear(bis))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.markiert = None;
    }

    fn replace_text_in_range(
        &mut self,
        bereich: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((von, bis)) = bereich
            .map(|bereich| self.bereich_aus_utf16(&bereich))
            .or(self.markiert)
        {
            self.anker = von;
            self.kopf = bis;
        }
        self.markiert = None;
        self.eingabe_seit = Some(Instant::now());
        self.tippen(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        bereich: Option<Range<usize>>,
        text: &str,
        neue_auswahl: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((von, bis)) = bereich
            .map(|bereich| self.bereich_aus_utf16(&bereich))
            .or(self.markiert)
        {
            self.anker = von;
            self.kopf = bis;
        }
        let anfang = self.geordnet().0;
        let anfang_linear = self.linear(anfang);
        self.tippen(text, cx);
        if text.is_empty() {
            self.markiert = None;
            return;
        }
        self.markiert = Some((anfang, self.kopf));
        if let Some(auswahl) = neue_auswahl {
            let von = self.aus_linear(anfang_linear + auswahl.start);
            let bis = self.aus_linear(anfang_linear + auswahl.end);
            self.anker = von;
            self.kopf = bis;
        }
    }

    fn bounds_for_range(
        &mut self,
        bereich: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let stelle = self.aus_linear(bereich.start);
        let (ort, hoehe) = self.markenort(stelle)?;
        Some(Bounds::new(ort, size(px(2.0), hoehe)))
    }

    fn character_index_for_point(
        &mut self,
        punkt: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.linear(self.stelle_bei(punkt)))
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.linear(end(&self.dokument)))
    }
}

#[cfg(test)]
mod tests;
