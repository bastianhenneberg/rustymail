//! Die **Originalansicht** einer HTML-Mail: so, wie der Absender sie gemeint
//! hat — Tabellenlayout, Farben, Schriften, eingebettete Bilder.
//!
//! Gezeichnet wird mit **Blitz** (DioxusLabs: Stylo für CSS, Taffy für das
//! Layout, Parley für Text) und auf der CPU gerastert (`vello_cpu`). Heraus
//! kommen fertige Pixel in Kacheln; jede Oberfläche zeigt sie als Bild. Damit
//! hängt diese Crate an keiner Grafikschnittstelle und an keiner
//! Plattform-Toolchain — `cargo test` läuft hier wie überall im Kern.
//!
//! **Kein Netz.** Blitz holt Bilder, Stylesheets und Schriften über einen
//! `NetProvider`. Der hier eingesetzte kennt kein Netz: Er beantwortet eine
//! Anfrage nur aus den Bytes, die die Oberfläche ihm mitgibt (`cid:`-Bilder
//! aus der Mail, fremde Bilder erst nach Zustimmung), und merkt sich alles
//! andere als „fehlend". So kann auch ein vergessener Riegel in der
//! Oberfläche nichts nach draussen verraten: Der Weg existiert nicht.
//!
//! **Kein Skript, keine Formulare.** Blitz hat keine Skript-Laufzeit, und
//! Ereignisse aus der Oberfläche gehen nie in das Dokument — ein Klick wird
//! hier nur gegen das Layout geprüft (`verweis_bei`) und als Ziel
//! zurückgegeben. Ein Formular kann deshalb nichts absenden. Bereinigt wird
//! das HTML trotzdem vorher im Kern; diese Crate sieht nur bereinigtes HTML.

mod default_font;
mod hinting;
mod selection;

pub use default_font::{DefaultFont, GenericFamily};
mod line_height;

/// Worauf die Oberfläche bei jeder Anfrage an den [`Zeichner`] wartet.
pub use futures_channel::oneshot::Receiver as Pending;
pub use selection::{HitTarget, Link, SelectionStep};

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use futures_channel::oneshot;

use anyrender::{ImageRenderer, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::CopyStyleGetters;
use blitz_dom::{
    BaseDocument, DocumentConfig, FontContext, LocalName, NodeId, QualName, UserAgentStylesheet, ns,
};
use blitz_html::DocumentHtmlParser;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use style::values::computed::Display;

/// Höhe einer Kachel in Bildpunkten. Ein langer Newsletter ist schnell
/// 10 000 Punkte hoch; als EIN Bild sprengte er die Texturgrenze der
/// Grafikkarte (oft 8192 oder 16384) und die `u16`-Grenze von `vello_cpu`.
pub const TILE_HEIGHT: u32 = 1024;

/// Mehr zeichnen wir nicht. Was darüber hinausgeht, ist keine Mail mehr,
/// sondern ein Angriff auf den Speicher.
pub const MAX_HEIGHT: u32 = 60_000;

/// Abstand der Mail zum Rand der Lesespalte, ringsum, in logischen Punkten —
/// wie der Webmailer (`p-4` um den Rahmen der Mail). Ohne ihn klebt die
/// Mail oben und links an der Kante der Spalte.
pub const MARGIN: f32 = 16.0;

/// Was die Oberfläche zum Zeichnen mitgibt.
#[derive(Clone)]
pub struct RenderRequest {
    /// Bereinigtes HTML aus dem Kern.
    pub html: Arc<str>,
    /// Breite der Spalte in logischen Punkten.
    pub width: f32,
    /// Bildschirm-Skalierung (1.0, 1.5, 2.0 …).
    pub scale: f32,
    /// Bilder, die gezeigt werden DÜRFEN, nach ihrer Adresse im HTML
    /// (`cid:logo@x` oder `https://…`). Alles andere bleibt leer.
    pub images: HashMap<String, Arc<Vec<u8>>>,
    /// Die Oberfläche ist dunkel. Gezeichnet wird trotzdem nur dann dunkel,
    /// wenn die Mail selbst eine dunkle Fassung mitbringt
    /// ([`kuendigt_dunkel_an`]); sonst bleibt sie hell, auf ihrem eigenen
    /// weissen Papier — so, wie sie geschrieben wurde.
    pub dark: bool,
    /// Abstand ringsum in logischen Punkten ([`RAND`] in der Leseansicht,
    /// 0 für eine Vorschau, die selbst einen Rahmen hat). Der Grund der
    /// Mail reicht trotzdem bis an die Kanten; nur ihr Inhalt rückt ein.
    /// Passt die Mail mit dem vollen Abstand nicht in die Spalte, wird er
    /// links und rechts kleiner, bis sie passt ([`Seite::rand_einpassen`]) — ein Abstand soll
    /// nie der Grund für waagerechtes Rollen sein.
    pub margin: f32,
    /// Die Schrift für Mails, die keine nennen (Einstellung, #11585).
    pub default_font: DefaultFont,
}

/// Ein Streifen fertiger Pixel.
#[derive(Clone)]
pub struct Tile {
    /// Oberkante in Bildpunkten (nicht logisch).
    pub top: u32,
    pub width: u32,
    pub height: u32,
    /// RGBA, 8 Bit je Kanal, deckend (der Grund ist gefüllt: weiss, oder
    /// [`DUNKLER_GRUND`] in der dunklen Fassung).
    pub rgba: Vec<u8>,
}

/// Das Ergebnis: Pixel, Masse und was gefehlt hat.
#[derive(Clone)]
pub struct Rendering {
    /// Logische Höhe des ganzen Dokuments.
    pub height: f32,
    /// Logische Breite, für die gezeichnet wurde.
    pub width: f32,
    pub scale: f32,
    pub tiles: Vec<Tile>,
    /// Adressen, die das Dokument laden wollte und nicht bekam — in der
    /// Reihenfolge der Anfrage, ohne Doppelte. Daraus weiss die Oberfläche,
    /// welche `cid:`-Bilder sie nachreichen kann und ob es fremde gibt.
    pub missing: Vec<String>,
    /// Wie lange Zerlegen (falls nötig), Layout und Rastern gedauert haben.
    pub duration: Duration,
    /// In der dunklen Fassung der Mail gezeichnet. Falsch heisst: hell, auf
    /// weissem Grund — auch wenn `Auftrag::dunkel` gesetzt war.
    pub dark: bool,
}

/// Neu gerasterte Kacheln nach einer Änderung der Auswahl — nur die, in
/// denen sich etwas geändert haben kann. Die Oberfläche ersetzt ihre
/// Kacheln mit derselben Oberkante.
#[derive(Clone)]
pub struct Refresh {
    pub scale: f32,
    pub tiles: Vec<Tile>,
    /// Danach ist Text markiert.
    pub selection: bool,
}

/// Der Grund der dunklen Fassung: der Hintergrund der dunklen Lesespalte.
/// Eine Mail mit eigenen Dunkel-Regeln setzt meist eigene Flächen darüber;
/// wo sie es nicht tut, soll sie nahtlos in der Spalte stehen.
pub const DARK_BACKGROUND: [u8; 3] = [0x1b, 0x1c, 0x1f];

/// Ob eine Mail selbst sagt, wie sie im Dunkeln aussieht: eine Regel
/// `@media (prefers-color-scheme: dark)` oder eine Angabe `color-scheme`
/// (CSS oder `<meta name="color-scheme">`), die `dark` enthält.
///
/// Nur solche Mails werden dunkel gezeichnet. Alle anderen sind für Weiss
/// geschrieben: Ihre Farben umzudrehen (Thunderbird, Outlook) macht aus
/// dunkler Schrift auf eigener heller Fläche schnell dunkle Schrift auf
/// dunkler Fläche, und Logos mit weissem Rand stehen als helle Kästen da.
/// Sie bleiben deshalb hell, wie Apple Mail es tut.
///
/// Gesucht wird im rohen HTML, ohne Leerraum und klein geschrieben: Ein
/// Fund in einem Kommentar zählt mit. Das ist gewollt einfach — das
/// Schlimmste, was er anrichtet, ist eine Mail, die im Dunkeln mit Blitz'
/// Vorgaben statt auf Papier steht.
pub fn announces_dark(html: &str) -> bool {
    let flat: String = html
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    flat.match_indices("color-scheme").any(|(pos, hit)| {
        // Bis zum Ende der Angabe: `;`, `}`, `)` oder `>`. `)` beendet die
        // Media-Query, `"` NICHT — bei `<meta … content="light dark">`
        // steht der Wert erst nach dem nächsten Anführungszeichen.
        flat[pos + hit.len()..]
            .split([';', '}', ')', '>'])
            .next()
            .is_some_and(|value| value.len() <= 80 && value.contains("dark"))
    })
}

/// Der Zeichner läuft auf einem **eigenen Faden** und behält die Dokumente.
///
/// Zwei Gründe: Blitz' Dokument ist nicht `Send` (es hält `Rc`-artige
/// Anbieter), kann also nicht zwischen Oberfläche und Hintergrund wandern.
/// Und ein Klick auf einen Verweis braucht das gelayoutete Dokument — der
/// Treffertest von Blitz kennt jede Textzeile, auch die zweite Zeile eines
/// umbrochenen Verweises. Eine Breitenänderung legt das vorhandene Dokument
/// nur neu aus, statt es neu zu zerlegen.
#[derive(Clone)]
pub struct Renderer {
    commands: mpsc::Sender<Command>,
}

enum Command {
    Paint {
        key: String,
        request: RenderRequest,
        reply: oneshot::Sender<Rendering>,
    },
    LinkAt {
        key: String,
        x: f32,
        y: f32,
        reply: oneshot::Sender<Option<Link>>,
    },
    HitTarget {
        key: String,
        x: f32,
        y: f32,
        reply: oneshot::Sender<HitTarget>,
    },
    Select {
        key: String,
        step: SelectionStep,
        reply: oneshot::Sender<Option<Refresh>>,
    },
    SelectionText {
        key: String,
        reply: oneshot::Sender<Option<String>>,
    },
    Forget {
        key: String,
    },
}

/// So viele Dokumente bleiben gelayoutet liegen. Ein Gespräch hat selten
/// mehr offene HTML-Nachrichten; was darüber geht, wird neu zerlegt.
const CACHE_SIZE: usize = 16;

impl Renderer {
    pub fn spawn() -> Self {
        let (commands, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("mail-html".to_owned())
            .spawn(move || run_worker(receiver))
            .expect("Faden für die Mailansicht");
        Self { commands }
    }

    /// Zeichnet eine Nachricht. `schluessel` ist die Nachrichtenkennung;
    /// unter ihr bleibt das Dokument für Treffer und neue Breiten liegen.
    ///
    /// Kommen mehrere Aufträge für denselben Schlüssel schneller, als
    /// gezeichnet wird (Fenster wird gezogen), zählt nur der letzte; die
    /// Antwort der übersprungenen bricht ab (`Canceled`).
    pub fn paint(&self, key: String, request: RenderRequest) -> oneshot::Receiver<Rendering> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::Paint {
            key,
            request,
            reply,
        });
        pending
    }

    /// Das Ziel eines Verweises an einer Stelle (logische Punkte, bezogen
    /// auf die linke obere Ecke der Darstellung) — oder nichts.
    pub fn link_at(&self, key: String, x: f32, y: f32) -> oneshot::Receiver<Option<Link>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::LinkAt { key, x, y, reply });
        pending
    }

    /// Was unter dem Mauszeiger liegt. Kommen Anfragen schneller, als der
    /// Faden sie abarbeitet, gilt nur die letzte; die übrigen brechen ab.
    pub fn hit_target(&self, key: String, x: f32, y: f32) -> oneshot::Receiver<HitTarget> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::HitTarget { key, x, y, reply });
        pending
    }

    /// Markieren mit der Maus. Die Antwort trägt die Kacheln, die neu
    /// gerastert wurden (nichts, wenn das Dokument nicht da ist). Beim
    /// Ziehen zählt nur der letzte von mehreren wartenden Schritten.
    pub fn select(&self, key: String, step: SelectionStep) -> oneshot::Receiver<Option<Refresh>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::Select { key, step, reply });
        pending
    }

    /// Der markierte Text, Absätze auf eigenen Zeilen.
    pub fn selection_text(&self, key: String) -> oneshot::Receiver<Option<String>> {
        let (reply, pending) = oneshot::channel();
        let _ = self.commands.send(Command::SelectionText { key, reply });
        pending
    }

    /// Das Dokument freigeben, etwa wenn das Gespräch geschlossen wird.
    pub fn forget(&self, key: String) {
        let _ = self.commands.send(Command::Forget { key });
    }
}

fn run_worker(receiver: mpsc::Receiver<Command>) {
    let mut pages: HashMap<String, Page> = HashMap::new();
    let mut counter: u64 = 0;
    while let Ok(first_command) = receiver.recv() {
        // Alles abholen, was inzwischen wartet, und überholte Aufträge
        // fallen lassen: Beim Ziehen am Fenster kommen Dutzende Breiten
        // hintereinander, gezeichnet werden muss nur die letzte.
        let mut batch = vec![first_command];
        while let Ok(next_command) = receiver.try_recv() {
            batch.push(next_command);
        }
        // Je Art und Schlüssel die letzte Stelle: Zeichnen, Mauszeiger-Ort
        // und Ziehen der Auswahl überholen sich selbst.
        let mut latest_index: HashMap<(u8, String), usize> = HashMap::new();
        for (pos, command) in batch.iter().enumerate() {
            if let Some(slot) = command.supersede_key() {
                latest_index.insert(slot, pos);
            }
        }
        let superseded = |command: &Command, pos: usize| {
            command
                .supersede_key()
                .is_some_and(|slot| latest_index.get(&slot) != Some(&pos))
        };
        for (pos, command) in batch.into_iter().enumerate() {
            if superseded(&command, pos) {
                continue;
            }
            match command {
                Command::Paint {
                    key,
                    request,
                    reply,
                } => {
                    if reply.is_canceled() {
                        continue;
                    }
                    counter += 1;
                    let started = Instant::now();
                    let page = match pages.remove(&key) {
                        Some(page) if page.fits(&request) => page,
                        _ => Page::new(&request),
                    };
                    let mut page = page;
                    page.last_used = counter;
                    let mut rendering = page.render(&request);
                    rendering.duration = started.elapsed();
                    pages.insert(key, page);
                    if pages.len() > CACHE_SIZE
                        && let Some(oldest) = pages
                            .iter()
                            .min_by_key(|(_, page)| page.last_used)
                            .map(|(key, _)| key.clone())
                    {
                        pages.remove(&oldest);
                    }
                    let _ = reply.send(rendering);
                }
                Command::LinkAt { key, x, y, reply } => {
                    let target = pages
                        .get(&key)
                        .and_then(|page| selection::link_at(&page.document, x, y));
                    let _ = reply.send(target);
                }
                Command::HitTarget { key, x, y, reply } => {
                    let hit_target = pages
                        .get(&key)
                        .map(|page| selection::hit_target(&page.document, x, y))
                        .unwrap_or_default();
                    let _ = reply.send(hit_target);
                }
                Command::Select { key, step, reply } => {
                    let refresh = pages.get_mut(&key).map(|page| page.select(step));
                    let _ = reply.send(refresh);
                }
                Command::SelectionText { key, reply } => {
                    let text = pages
                        .get(&key)
                        .and_then(|page| selection::text(&page.document));
                    let _ = reply.send(text);
                }
                Command::Forget { key } => {
                    pages.remove(&key);
                }
            }
        }
    }
}

impl Command {
    /// Art und Schlüssel eines Befehls, der von einem späteren gleicher Art
    /// überholt wird. Ein übersprungener bricht seine Antwort ab.
    fn supersede_key(&self) -> Option<(u8, String)> {
        match self {
            Command::Paint { key, .. } => Some((0, key.clone())),
            Command::HitTarget { key, .. } => Some((1, key.clone())),
            Command::Select {
                key,
                step: SelectionStep::Extend { .. },
                ..
            } => Some((2, key.clone())),
            _ => None,
        }
    }
}

/// Der Abstand, mit dem eine [`Seite`] gebaut wird: oben und unten der
/// gewünschte, links und rechts der eingepasste ([`Seite::rand_einpassen`]).
#[derive(Clone, Copy)]
struct Margins {
    requested: f32,
    sides: f32,
}

/// Was die Oberfläche für eine Seite wünscht ([`Auftrag::dunkel`],
/// [`Auftrag::vorgabeschrift`]).
struct Preferences {
    dark: bool,
    default_font: DefaultFont,
    /// Ohne das Blatt [`umbruch`]: Ein Wort bricht dann nur, wo ein Browser
    /// es bräche. Nur zum Messen ([`Seite::mindestbreiten`]).
    whole_words: bool,
}

/// Ein zerlegtes, gelayoutetes Dokument samt dem, woraus es entstand.
struct Page {
    document: BaseDocument,
    html: Arc<str>,
    images: HashMap<String, Arc<Vec<u8>>>,
    width_px: u32,
    scale: f32,
    /// In der dunklen Fassung gebaut (Wunsch der Oberfläche UND Angebot
    /// der Mail).
    dark: bool,
    /// Was die Oberfläche wollte — ändert es sich, wird neu gebaut.
    requested_dark: bool,
    /// Der Abstand links und rechts, mit dem gebaut wurde: der gewünschte,
    /// oder weniger, wenn die Mail sonst nicht in die Spalte passt. Oben
    /// und unten gilt immer der gewünschte.
    margin: f32,
    /// Was die Oberfläche wollte ([`Auftrag::rand`]).
    requested_margin: f32,
    /// Die Schrift für Mails ohne Schriftangabe ([`Auftrag::vorgabeschrift`]).
    default_font: DefaultFont,
    missing: Vec<String>,
    /// Höhe der letzten Darstellung in Bildpunkten (0: noch keine).
    height_px: u32,
    /// Breite der letzten Darstellung in Bildpunkten: die Spalte, oder mehr,
    /// wenn die Mail breiter ist (0: noch keine).
    painted_px: u32,
    last_used: u64,
    /// Was die Prüfungen (`tabellen_pruefen`, `hoehen_pruefen`,
    /// `breiten_pruefen`) haben markieren lassen. Ein markiertes Dokument
    /// taugt nicht zum Prüfen (die Markierung überdeckt, was die Mail
    /// will), deshalb wird es bei neuer Breite frisch gebaut.
    marked: Vec<Mark>,
}

impl Page {
    fn new(request: &RenderRequest) -> Self {
        let scale = scale(request.scale);
        let margin = margin_width(request.margin);
        let mut page = Self::build(
            request.html.clone(),
            request.images.clone(),
            width_px(request.width, scale),
            scale,
            Preferences {
                dark: request.dark,
                default_font: request.default_font.clone(),
                whole_words: false,
            },
            Vec::new(),
            Margins {
                requested: margin,
                sides: margin,
            },
        );
        page.rescue();
        page.fit_margin();
        page
    }

    /// Dasselbe Dokument frisch gebaut und geprüft, mit anderem Abstand.
    fn with_margin(&self, margin: f32) -> Self {
        let mut new = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            self.wanted(),
            Vec::new(),
            Margins {
                requested: self.requested_margin,
                sides: margin,
            },
        );
        new.rescue();
        new.last_used = self.last_used;
        new
    }

    /// Wie breit die Mail samt Abstand links UND rechts ist. Das
    /// `scroll_width` der Wurzel taugt dafür nicht allein: Es ist nie kleiner
    /// als die Spalte und zählt den rechten Innenabstand nicht mit — eine
    /// Mail, die in ihn hineinragt, stünde rechts an der Kante. Deshalb die
    /// rechte Kante der Kinder (`body`) und der rechte Abstand dazu.
    fn required_width(&self) -> f32 {
        let root = self.document.root_element();
        let children = root
            .children
            .iter()
            .filter_map(|&child| self.document.get_node(child))
            .filter(|child| child.is_element())
            .map(|child| child.absolute_position(0.0, 0.0).x + child.scroll_width())
            .fold(0.0, f32::max);
        (children + self.margin).max(root.scroll_width())
    }

    /// Breiter als die Spalte (ein Punkt Spielraum wie [`zeichenbreite`]).
    fn too_wide(&self) -> bool {
        self.required_width() > self.width_px as f32 / self.scale + 1.0
    }

    /// Den Abstand so wählen, dass er kein waagerechtes Rollen erzeugt.
    ///
    /// Eine Mail mit fester Breite (600 Punkte) in einer Spalte von 610
    /// passte ohne Abstand hinein; mit 16 links und rechts nicht mehr. Dann
    /// gilt seitlich der Abstand, der noch Platz hat. Passt sie auch ohne
    /// nicht, bleibt es dort bei 0: Gerollt wird dann wie vorher, nur nicht
    /// wegen des Abstands.
    ///
    /// Der Abstand steht in einem UA-Blatt; ändern heisst neu bauen. Das
    /// trifft nur Mails, die knapp nicht passen.
    fn fit_margin(&mut self) {
        if self.margin != self.requested_margin {
            *self = self.with_margin(self.requested_margin);
        }
        if self.margin == 0.0 || !self.too_wide() {
            return;
        }
        // Um so viel ist die Mail mit vollem Abstand zu breit; links und
        // rechts je die Hälfte weniger.
        let column = self.width_px as f32 / self.scale;
        let excess = self.required_width() - column;
        let without_margin = self.with_margin(0.0);
        if without_margin.too_wide() {
            *self = without_margin;
            return;
        }
        let margin = (self.margin - (excess / 2.0).ceil()).clamp(0.0, self.requested_margin);
        if margin < 1.0 {
            *self = without_margin;
            return;
        }
        let with = self.with_margin(margin);
        *self = if with.too_wide() {
            without_margin
        } else {
            with
        };
    }

    /// Ein frisches Dokument, auf Wunsch schon VOR dem ersten Layout
    /// markiert. Vorher, weil Blitz eine Tabelle, die einmal als Tabelle
    /// ausgelegt ist, nicht sauber in Blöcke umbaut (im Debug-Bau prüft es
    /// das selbst: „layout_parent … does not point at its layout container“).
    fn build(
        html: Arc<str>,
        images: HashMap<String, Arc<Vec<u8>>>,
        width_px: u32,
        scale: f32,
        wanted: Preferences,
        marked: Vec<Mark>,
        margins: Margins,
    ) -> Self {
        let Preferences {
            dark: requested_dark,
            default_font: preset,
            whole_words,
        } = wanted;
        let Margins {
            requested: requested_margin,
            sides: margin,
        } = margins;
        let dark = requested_dark && announces_dark(&html);
        let provider = Arc::new(NoNetwork::new(&images));
        let mut sheets = vec![
            UserAgentStylesheet::default_sheet(),
            default_font::sheet(&preset),
            table_sheet().clone(),
            alignment().clone(),
            dark_defaults().clone(),
            border_lines().clone(),
        ];
        if !whole_words {
            sheets.push(wrapping().clone());
        }
        if requested_margin > 0.0 {
            sheets.push(margin_sheet(requested_margin, margin));
        }
        let config = DocumentConfig {
            viewport: Some(Viewport::new(
                width_px,
                TILE_HEIGHT,
                scale,
                color_scheme(dark),
            )),
            // Relative Adressen dürfen nirgendwohin auflösen, was es gibt.
            base_url: Some("about:blank".to_owned()),
            net_provider: Some(provider.clone() as Arc<dyn NetProvider>),
            font_ctx: Some(font_context()),
            ua_stylesheets: sheets,
            ..DocumentConfig::default()
        };

        let mut document = parse_as_html(&html, config);
        inline_background_colors(&mut document);
        mark_placeholders(&mut document, &images);
        if !marked.is_empty() {
            let mut mutator = document.mutate();
            for (node, attribute, value) in &marked {
                mutator.set_attribute(*node, attr_name(attribute), value);
            }
        }
        // Der Anbieter antwortet sofort; die Antworten liegen danach in der
        // Warteschlange des Dokuments, und `resolve` arbeitet sie ab.
        // Zeilenhöhen wie in Thunderbird: Dafür reichen die Stile (Schrift
        // und Grösse je Element); das Layout danach rechnet schon damit.
        document.resolve_stylist(0.0);
        // Schrift wie in Thunderbird: Listen ohne Gattung enden serifenlos.
        // Die Zeilenhöhe hängt an der Schrift, also vorher neu berechnen.
        if default_font::fill_in_generic_family(&mut document, &preset) {
            document.resolve_stylist(0.0);
        }
        line_height::set_like_gecko(&mut document, scale);
        document.resolve_at_time_origin();
        Self {
            document,
            html,
            images,
            width_px,
            scale,
            dark,
            requested_dark,
            margin,
            requested_margin,
            default_font: preset,
            missing: provider.missing(),
            height_px: 0,
            painted_px: 0,
            last_used: 0,
            marked,
        }
    }

    /// Was die Oberfläche wollte, für einen Neubau.
    fn wanted(&self) -> Preferences {
        Preferences {
            dark: self.requested_dark,
            default_font: self.default_font.clone(),
            whole_words: false,
        }
    }

    /// Dasselbe HTML mit denselben Bildern: dann reicht neu auslegen.
    fn fits(&self, request: &RenderRequest) -> bool {
        (Arc::ptr_eq(&self.html, &request.html) || *self.html == *request.html)
            && image_keys(&self.images) == image_keys(&request.images)
            && self.requested_dark == request.dark
            && self.requested_margin == margin_width(request.margin)
            && self.default_font == request.default_font
    }

    /// Prüft das (unmarkierte) Dokument und baut es, falls nötig, markiert
    /// neu. Dieselbe HTML-Zerlegung ergibt dieselben Knotennummern; das
    /// wird trotzdem am Namen jedes markierten Knotens nachgeprüft.
    ///
    /// Zuerst, was die Stile schon sagen; danach, was erst das fertige
    /// Layout zeigt: Tabellen, deren Inhalt breiter ist als sie selbst. Eine
    /// gewachsene innere Tabelle kann die äussere sprengen — deshalb in
    /// Runden, höchstens drei.
    fn rescue(&mut self) {
        debug_assert!(self.marked.is_empty());
        let mut to_mark = check_tables(&self.document);
        to_mark.extend(check_heights(&self.document));
        let minimums = self.min_widths(&to_mark);
        to_mark.extend(check_widths(&self.document, &minimums));
        if !to_mark.is_empty() && !self.build_marked(to_mark) {
            return;
        }
        for _ in 0..3 {
            let mut more = check_overflow(&self.document);
            more.extend(check_floats(&self.document));
            if more.is_empty() {
                break;
            }
            let mut all = self.marked.clone();
            all.extend(more);
            if !self.build_marked(all) {
                break;
            }
        }
    }

    /// Wie breit jede Spalte mindestens sein muss, damit kein Wort zerfällt:
    /// das längste Wort, das breiteste Bild, die innere Tabelle, samt Polster
    /// und Rahmen. Nur für Tabellen, bei denen [`breiten_pruefen`] es braucht.
    ///
    /// Blitz sagt es selbst: In einem zweiten Dokument sind diese Tabellen
    /// einen Punkt breit und ihre Zellen ohne eigene Breite. Enger als ihr
    /// Inhalt werden die Spalten dabei nicht; was dasteht, ist die
    /// Mindestbreite. (`width: min-content` nimmt Blitz für Tabellen nicht an,
    /// es rechnet dann ohne Umbruch.) Dort fehlt das Blatt [`umbruch`], denn
    /// mit `overflow-wrap: anywhere` wäre jedes Wort so schmal wie sein
    /// breitester Buchstabe.
    ///
    /// Eine so gemessene Tabelle in einer anderen zählt dort nur einen Punkt.
    /// Ihr Bedarf kommt deshalb danach dazu, von innen nach aussen.
    ///
    /// Passen die Mindestbreiten zusammen nicht auf die Seite, fehlt die
    /// Tabelle in der Antwort: Dann steht ein Wurm darin, und der wird
    /// umbrochen (Bug #1849), statt die Mail zu dehnen.
    fn min_widths(&self, marked: &[Mark]) -> HashMap<NodeId, Vec<f32>> {
        let tables = tables_to_measure(&self.document);
        if tables.is_empty() {
            return HashMap::new();
        }
        let mut to_mark = marked.to_vec();
        for &table in &tables {
            to_mark.push((
                table,
                "style",
                style_with(
                    &self.document,
                    table,
                    "width: 1px !important; min-width: 0 !important",
                ),
            ));
            for cell in table_grid(&self.document, table).iter().flatten() {
                if cell.width != CellWidth::Unset {
                    to_mark.push((
                        cell.node,
                        "style",
                        style_with(&self.document, cell.node, "width: auto !important"),
                    ));
                }
            }
        }
        let measurement = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            Preferences {
                whole_words: true,
                ..self.wanted()
            },
            to_mark,
            Margins {
                requested: self.requested_margin,
                sides: self.margin,
            },
        );
        let room = self.width_px as f32 / self.scale - 2.0 * self.margin;
        let mut all: HashMap<NodeId, Vec<f32>> = HashMap::new();
        // Zelle → was die gemessenen Tabellen darin mindestens brauchen.
        let mut inner: HashMap<NodeId, f32> = HashMap::new();
        // Rückwärts in Dokumentreihenfolge: innere Tabellen vor äusseren.
        for table in tables.into_iter().rev() {
            let mut widths: Vec<f32> = Vec::new();
            // Das Raster aus dem eigenen Dokument: Im Messdokument sind die
            // Breiten der Zellen überdeckt, die Knoten dieselben.
            for cell in table_grid(&self.document, table)
                .iter()
                .flatten()
                .filter(|cell| cell.span == 1)
            {
                if widths.len() <= cell.column {
                    widths.resize(cell.column + 1, 0.0);
                }
                let measured = measurement
                    .document
                    .get_node(cell.node)
                    .map_or(0.0, |node| node.unrounded_layout().size.width);
                let required = measured.max(inner.get(&cell.node).copied().unwrap_or(0.0));
                // Aufgerundet: Ein Hundertstel zu wenig, und der letzte
                // Buchstabe steht allein.
                widths[cell.column] = widths[cell.column].max(required.ceil());
            }
            // Den Bedarf an jede Zelle weiterreichen, in der die Tabelle
            // steht, samt Polster und Rahmen auf dem Weg dorthin.
            let mut needed: f32 = widths.iter().sum();
            let mut node = Some(table);
            while let Some(current) = node.and_then(|node| measurement.document.get_node(node)) {
                let layout = current.unrounded_layout();
                needed += layout.padding.left
                    + layout.padding.right
                    + layout.border.left
                    + layout.border.right;
                if matches!(
                    tagname(&measurement.document, current.id).as_deref(),
                    Some("td" | "th")
                ) {
                    let so_far = inner.entry(current.id).or_default();
                    *so_far = so_far.max(needed);
                }
                node = current.parent;
            }
            all.insert(table, widths);
        }
        all.retain(|_, widths| widths.iter().sum::<f32>() <= room);
        all
    }

    /// Baut das Dokument mit diesen Markierungen neu. Falsch, wenn die
    /// Knoten nicht mehr dieselben sind — dann bleibt alles, wie es war.
    fn build_marked(&mut self, to_mark: Vec<Mark>) -> bool {
        let names: Vec<Option<String>> = to_mark
            .iter()
            .map(|(node, _, _)| tagname(&self.document, *node))
            .collect();
        let last_used = self.last_used;
        let new = Self::build(
            self.html.clone(),
            self.images.clone(),
            self.width_px,
            self.scale,
            self.wanted(),
            to_mark.clone(),
            Margins {
                requested: self.requested_margin,
                sides: self.margin,
            },
        );
        let same = to_mark
            .iter()
            .zip(&names)
            .all(|((node, _, _), name)| tagname(&new.document, *node) == *name);
        if same {
            *self = new;
            self.last_used = last_used;
        }
        same
    }

    fn render(&mut self, request: &RenderRequest) -> Rendering {
        let started = Instant::now();
        let scale = scale(request.scale);
        let width_px = width_px(request.width, scale);
        if width_px != self.width_px || scale != self.scale {
            if self.marked.is_empty() {
                self.document.set_viewport(Viewport::new(
                    width_px,
                    TILE_HEIGHT,
                    scale,
                    color_scheme(self.dark),
                ));
                self.width_px = width_px;
                self.scale = scale;
                self.document
                    .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
                self.document.resolve_at_frame_time();
            } else {
                // Mit der Breite wechseln die Media-Queries — was eben zu
                // retten war, ist es vielleicht nicht mehr. Frisch prüfen.
                let last_used = self.last_used;
                *self = Self::build(
                    self.html.clone(),
                    self.images.clone(),
                    width_px,
                    scale,
                    self.wanted(),
                    Vec::new(),
                    Margins {
                        requested: self.requested_margin,
                        sides: self.requested_margin,
                    },
                );
                self.last_used = last_used;
            }
            if self.marked.is_empty() {
                self.rescue();
            }
            self.fit_margin();
        }
        self.document
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        self.document.resolve_at_frame_time();

        let content = self
            .document
            .root_element()
            .final_layout()
            .size
            .height
            .max(1.0);
        let height_px = ((content * scale).ceil() as u32).clamp(1, MAX_HEIGHT);
        let painted_px = paint_width(&self.document, width_px, scale);

        self.height_px = height_px;
        self.painted_px = painted_px;
        let mut tiles = Vec::new();
        let mut top = 0;
        while top < height_px {
            let height = TILE_HEIGHT.min(height_px - top);
            tiles.push(tile(
                &mut self.document,
                painted_px,
                top,
                height,
                scale,
                self.dark,
            ));
            top += height;
        }
        self.document
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });

        Rendering {
            height: height_px as f32 / scale,
            width: painted_px as f32 / scale,
            scale,
            tiles,
            missing: self.missing.clone(),
            duration: started.elapsed(),
            dark: self.dark,
        }
    }
}

impl Page {
    /// Ein Schritt des Markierens; neu gerastert werden die Kacheln, die die
    /// Auswahl vorher oder nachher berührt.
    fn select(&mut self, step: SelectionStep) -> Refresh {
        let before_extent = selection::extent(&self.document);
        let changed = selection::step(&mut self.document, step);
        let after = selection::extent(&self.document);
        let mut tiles = Vec::new();
        let extent = match (before_extent, after) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
        if changed && let Some((top, bottom)) = extent {
            let top_px = (top * self.scale).floor().max(0.0) as u32;
            let bottom_px = (bottom * self.scale).ceil().max(0.0) as u32;
            let mut tile_top = 0;
            while tile_top < self.height_px {
                let height = TILE_HEIGHT.min(self.height_px - tile_top);
                if tile_top <= bottom_px && top_px < tile_top + height {
                    tiles.push(tile(
                        &mut self.document,
                        self.painted_px,
                        tile_top,
                        height,
                        self.scale,
                        self.dark,
                    ));
                }
                tile_top += height;
            }
            self.document
                .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        }
        Refresh {
            scale: self.scale,
            tiles,
            selection: self.document.has_text_selection(),
        }
    }
}

/// Blitz verliert Tabellenzellen, deren `display` nicht `table-cell` ist,
/// solange ihre Zeile eine Tabellenzeile bleibt — ein Browser wickelte sie
/// in eine anonyme Zelle. Genau das tun responsive Newsletter in schmalen
/// Fenstern (`td { display:block !important }` in einer Media-Query), und
/// dann fehlte ihr Inhalt ganz.
///
/// Gibt zurück, was zu markieren ist; die Markierung greift über ein
/// UA-Stylesheet mit `!important`, das jede Regel der Mail schlägt:
/// - Sind in einer Tabelle ALLE sichtbaren Zellen so umgestellt, werden
///   Tabelle, Zeilengruppen und Zeilen zum Block — die Spalten stapeln sich
///   wie im Browser.
/// - Sonst bleibt die umgestellte Zelle eine Zelle: Der Inhalt ist da, nur
///   nicht gestapelt.
fn check_tables(document: &BaseDocument) -> Vec<Mark> {
    let children = |node: NodeId| {
        document
            .get_node(node)
            .map(|node| node.children.to_vec())
            .unwrap_or_default()
    };
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        // Bei `border-collapse: collapse` zeichnet Blitz (0.3.0-beta.7) den
        // linken Rahmen der Tabelle nicht und die Rahmen der Zellen gar
        // nicht; Mailchimp setzt es für jede Tabelle (#11530). Getrennt und
        // ohne Abstand stehen alle Rahmen da. Wo zwei Zellen aneinander
        // Rahmen haben, liegen sie nebeneinander statt übereinander — näher
        // am Browser als gar keiner.
        let collapsed = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
            .is_some_and(|styles| {
                styles.clone_border_collapse()
                    == style::computed_values::border_collapse::T::Collapse
            });
        if collapsed {
            to_mark.push((table, SEPARATE, String::new()));
        }
        let mut groups = Vec::new();
        let mut rows = Vec::new();
        for child in children(table) {
            match tagname(document, child).as_deref() {
                Some("tr") => rows.push(child),
                Some("thead" | "tbody" | "tfoot") => {
                    groups.push(child);
                    rows.extend(children(child).into_iter().filter(|grandchild| {
                        tagname(document, *grandchild).as_deref() == Some("tr")
                    }));
                }
                _ => {}
            }
        }
        let mut visible = 0;
        let mut lost = Vec::new();
        for &row in &rows {
            for cell in children(row) {
                if !matches!(tagname(document, cell).as_deref(), Some("td" | "th")) {
                    continue;
                }
                let Some(display) = document
                    .get_node(cell)
                    .and_then(|node| node.primary_styles().map(|styles| styles.clone_display()))
                else {
                    continue;
                };
                if display == Display::None {
                    continue;
                }
                visible += 1;
                if display != Display::TableCell {
                    lost.push(cell);
                }
            }
        }
        if lost.is_empty() {
            continue;
        }
        if lost.len() == visible {
            to_mark.push((table, STACK, String::new()));
            to_mark.extend(groups.iter().map(|&group| (group, STACK, String::new())));
            to_mark.extend(rows.iter().map(|&row| (row, STACK, String::new())));
        } else {
            to_mark.extend(lost.iter().map(|&cell| (cell, CELL, String::new())));
        }
    }
    to_mark
}

/// Zerlegt die Mail als **HTML**, immer.
///
/// `blitz_html::HtmlDocument::from_html` schnuppert: Steht oben ein
/// XHTML-Doctype oder trägt `<html>` den XHTML-Namensraum, nimmt es den
/// XML-Zerleger. Das ist bei Mails die Regel (Vorlagen von UPS, Mailchimp &
/// Co.) — und ihr Markup ist kein gültiges XML: `<br>` und `<hr>` bleiben
/// offen und schlucken alles, was folgt. Ein Browser und jedes Mailprogramm
/// zerlegen `text/html` als HTML, gleich was im Doctype steht. Die
/// Einstellungen sind dieselben wie in blitz-html.
fn parse_as_html(html: &str, config: DocumentConfig) -> BaseDocument {
    use html5ever::tendril::TendrilSink;
    use html5ever::tree_builder::{QuirksMode, TreeBuilderOpts};
    let mut document = BaseDocument::new(config);
    {
        let mut mutator = document.mutate();
        let sink = DocumentHtmlParser::new(&mut mutator);
        let options = html5ever::ParseOpts {
            tree_builder: TreeBuilderOpts {
                scripting_enabled: false,
                drop_doctype: true,
                quirks_mode: QuirksMode::NoQuirks,
                ..TreeBuilderOpts::default()
            },
            ..html5ever::ParseOpts::default()
        };
        // Aus einem Byte-Slice zu lesen schlägt nicht fehl.
        let _ = html5ever::parse_document(sink, options)
            .from_utf8()
            .read_from(&mut html.as_bytes());
    }
    document
}

/// Prozent-Höhen, die ein Browser als `auto` behandelt, Blitz aber nicht.
///
/// Eine Höhe in Prozent bezieht sich auf die Höhe des Elternteils — aber nur,
/// wenn die feststeht. Steht sie nicht fest (das Elternteil richtet sich
/// nach seinem Inhalt), gilt nach CSS `auto`. Mails schreiben `height:100%`
/// gern auf `html`, `body` und jede Tabelle der Kette; im Browser ist das
/// folgenlos, weil am Anfang der Kette keine feste Höhe steht.
///
/// Blitz (0.3.0-beta.7) löst sie in Tabellenzellen trotzdem auf, gegen die
/// gestreckte Höhe der Zelle: Die erste Tabelle wird so hoch wie die ganze
/// Mail, alles darunter rutscht um diese Höhe nach unten, und zu sehen ist
/// nur der Kopf (#11523, die UPS-Versandbenachrichtigung).
///
/// Gibt die Elemente zurück, deren Prozent-Höhe ins Leere zeigt. Die
/// Kette beginnt unbestimmt: Eine Mail hat keine Fensterhöhe, sie ist so
/// hoch wie ihr Inhalt — `html { height:100% }` füllt hier nichts auf.
fn check_heights(document: &BaseDocument) -> Vec<Mark> {
    use style::values::computed::Size;
    let mut to_mark = Vec::new();
    // (Knoten, steht die Höhe des Elternteils fest?)
    let mut to_visit = vec![(document.root_node().id, false)];
    while let Some((node, definite)) = to_visit.pop() {
        let Some(current) = document.get_node(node) else {
            continue;
        };
        let mut for_children = definite;
        if current.is_element() {
            for_children = match current
                .primary_styles()
                .map(|styles| styles.get_position().height.clone())
            {
                Some(Size::LengthPercentage(value)) if value.0.has_percentage() => {
                    if !definite {
                        to_mark.push((node, HEIGHT, String::new()));
                    }
                    definite
                }
                Some(Size::LengthPercentage(_)) => true,
                _ => false,
            };
        }
        to_visit.extend(current.children.iter().map(|&child| (child, for_children)));
    }
    to_mark
}

/// Spaltenbreiten in Tabellen mit automatischem Layout, so wie ein Browser
/// sie liest.
///
/// Blitz (0.3.0-beta.7, `layout/table.rs`) weicht an drei Stellen ab:
///
/// 1. **Nur die erste Zeile zählt.** Die Breite einer Spalte nimmt Blitz
///    allein aus der ersten Zeile; was spätere Zellen sagen, fällt weg. Ein
///    Browser nimmt das Grösste, was eine Zelle der Spalte verlangt. Bei
///    Postmark steht oben eine Kopfzeile ohne Breiten, darunter „Gesamt“ mit
///    80 % — Blitz verteilte nach Inhalt, und „Gesamt“ stand 80 Punkte zu
///    weit links (#11530).
/// 2. **Prozente fallen weg.** Prozentbreiten von Zellen verwirft Blitz im
///    automatischen Layout. `calc()` reicht es dagegen an das Layout durch,
///    aufgelöst gegen die Breite der Tabelle. Die Markierung schreibt deshalb
///    dieselbe Breite als `calc(40% + 0.01px)` ins Stilattribut; ohne den
///    winzigen Längenanteil fasste Stylo es wieder zu reinen 40 % zusammen.
/// 3. **Feste Breiten schrumpfen nicht.** Eine Zelle mit `width:150pt` wird
///    bei Blitz eine Spur von genau dieser Breite. Ein Browser liest sie in
///    einer Tabelle ohne eigene Breite als Wunsch: Ist die Spalte schmaler,
///    schrumpft die Tabelle (Word, Outlook). Die Markierung gibt der Tabelle
///    `min(Summe, 100%)` und den Zellen ihren Anteil daran in Prozent —
///    dieselbe Breite, wo Platz ist, und anteilig weniger, wo nicht.
///
/// 4. **Feste Breiten halten auch gegen den Inhalt.** `width:24px` ist im
///    Browser ein Wunsch; schmaler als ihr längstes Wort wird eine Spalte nie.
///    GitHub gibt der Spalte „Status“ 24 Punkte samt 16 Punkten Polster — bei
///    Blitz stand dort ein Buchstabe je Zeile (#11620). Die Breite wird auf
///    die Mindestbreite aus [`Seite::mindestbreiten`] gehoben.
/// 5. **`width:100%` an einer Zelle** heisst im Browser: den ganzen Rest. Die
///    anderen Spalten werden so schmal, wie ihr Inhalt es zulässt. Blitz
///    verteilte stattdessen nach Inhalt (GitHub, Spalte „Job“).
/// 6. **Die Tabelle hat das letzte Wort.** Nennt sie `width:580px` und ihre
///    Zelle 564 samt zweimal 16 Punkten Polster, bleibt es im Browser bei 580;
///    die Zelle gibt nach. Bei Blitz wurden es 596 (Foundation-Vorlage von
///    Hetzner, Bug #1911); dasselbe gilt für eine Tabelle mit `width:100%`. Jede Spalte gibt anteilig nach, keine unter ihre
///    Mindestbreite.
///
/// Gesetzt wird jeweils die Zelle der ERSTEN Zeile; nur die liest Blitz.
/// Nicht angefasst wird, was ein Browser anders auflösen würde, als Blitz es
/// mit einer festen Spur kann: Zellen mit `nowrap` und Prozent (der Kniff
/// „1 % und kein Umbruch“ heisst: so schmal wie der Inhalt), Spalten, deren
/// Prozente zusammen über 100 gehen, Prozente in Tabellen ohne eigene
/// Breite, und eine erste Zeile mit `colspan` an der Stelle.
fn check_widths(document: &BaseDocument, minimums: &HashMap<NodeId, Vec<f32>>) -> Vec<Mark> {
    use style::computed_values::table_layout::T as TableLayout;
    use style::values::computed::Size;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(styles) = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
        else {
            continue;
        };
        if styles.clone_table_layout() != TableLayout::Auto {
            continue;
        }
        let own_width = match styles.get_position().width {
            Size::LengthPercentage(_) => true,
            Size::Auto => false,
            _ => continue,
        };
        let raster = table_grid(document, table);
        let Some(first) = raster.first() else {
            continue;
        };
        let columns = raster
            .iter()
            .flatten()
            .map(|cell| cell.column + cell.span)
            .max()
            .unwrap_or(0);
        // Je Spalte: grösster Prozentwert, grösste feste Breite, und ob eine
        // Zelle mit Prozent den Umbruch verbietet.
        let mut percents = vec![0.0f32; columns];
        let mut lengths = vec![0.0f32; columns];
        let mut locked = vec![false; columns];
        for cell in raster.iter().flatten().filter(|cell| cell.span == 1) {
            match cell.width {
                CellWidth::Percent(share) => {
                    percents[cell.column] = percents[cell.column].max(share);
                    locked[cell.column] |= cell.no_wrap || share >= 1.0;
                }
                CellWidth::Length(px) => lengths[cell.column] = lengths[cell.column].max(px),
                CellWidth::Unset => {}
            }
        }
        // Prozente beziehen sich im Browser auf die Breite OHNE die Abstände
        // zwischen den Spalten; Taffy rechnet sie gegen die Breite samt
        // Abständen. Abgezogen wird wie in Blitz' festem Layout:
        // `calc(p% - p · Abstände)`.
        let spacings = match styles.clone_border_collapse() {
            style::computed_values::border_collapse::T::Separate => {
                styles.clone_border_spacing().0.width.px() * columns.saturating_sub(1) as f32
            }
            style::computed_values::border_collapse::T::Collapse => 0.0,
        };
        let first_cell = |column: usize| {
            first
                .iter()
                .find(|cell| cell.column == column && cell.span == 1)
        };

        let minimums = minimums
            .get(&table)
            .filter(|widths| widths.len() == columns);
        // Eine Spalte, die den ganzen Rest will, und sonst keine Prozente.
        let rest_column = percents
            .iter()
            .position(|&share| share >= 1.0)
            .filter(|_| percents.iter().filter(|&&share| share > 0.0).count() == 1);
        if let (true, Some(rest), Some(minimums)) = (own_width, rest_column, minimums)
            && columns > 1
            && (0..columns).all(|column| first_cell(column).is_some())
        {
            let others: f32 = minimums.iter().sum::<f32>() - minimums[rest];
            for cell in first {
                let width = if cell.column == rest {
                    format!(
                        "width: max({:.2}px, calc(100% - {:.2}px)) !important",
                        minimums[rest],
                        others + spacings
                    )
                } else {
                    fixed_width(cell, minimums[cell.column])
                };
                to_mark.push((cell.node, "style", style_with(document, cell.node, &width)));
            }
            continue;
        }

        // Feste Spalten, die schmaler sind als ihr Inhalt.
        if let Some(minimums) = minimums {
            for cell in first.iter().filter(|cell| cell.span == 1) {
                let required = minimums[cell.column];
                if matches!(cell.width, CellWidth::Length(px) if px > 0.0 && px + cell.extra + 0.5 < required)
                {
                    lengths[cell.column] = lengths[cell.column].max(required - cell.extra);
                    to_mark.push((
                        cell.node,
                        "style",
                        style_with(document, cell.node, &fixed_width(cell, required)),
                    ));
                }
            }
        }

        // Feste Spalten, die zusammen mehr wollen, als die Tabelle sich gibt.
        if let Some(minimums) = minimums
            && own_width
            && percents.iter().all(|&share| share == 0.0)
            && first.len() == columns
            && first
                .iter()
                .all(|cell| matches!(cell.width, CellWidth::Length(px) if px > 0.0))
        {
            let wanted: Vec<f32> = first
                .iter()
                .map(|cell| (lengths[cell.column] + cell.extra).max(minimums[cell.column]))
                .collect();
            let total: f32 = wanted.iter().sum();
            let min_total: f32 = minimums.iter().sum();
            let inner = available_width(document, table) - spacings;
            if inner > 0.0 && total > inner + 0.5 && min_total <= inner && total > min_total {
                let part = (inner - min_total) / (total - min_total);
                for (cell, wanted) in first.iter().zip(&wanted) {
                    let col_min = minimums[cell.column];
                    let share = (col_min + (wanted - col_min) * part) / inner;
                    let width = percent_width(share, spacings);
                    to_mark.push((cell.node, "style", style_with(document, cell.node, &width)));
                }
                continue;
            }
        }

        if own_width && percents.iter().any(|&share| share > 0.0) {
            // Gehen die grössten Werte je Spalte über 100 %, zählt wie bisher
            // die erste Zeile allein, wenn sie für sich aufgeht.
            let total: f32 = percents.iter().sum();
            let shares: Vec<(usize, f32)> = if total <= 1.005 {
                percents
                    .iter()
                    .enumerate()
                    .map(|(column, &share)| (column, share))
                    .collect()
            } else {
                let own: Vec<(usize, f32)> = first
                    .iter()
                    .filter_map(|cell| match cell.width {
                        CellWidth::Percent(share) => Some((cell.column, share)),
                        _ => None,
                    })
                    .collect();
                if own.iter().map(|(_, share)| share).sum::<f32>() > 1.005 {
                    continue;
                }
                own
            };
            for (column, share) in shares {
                if share <= 0.0 || locked[column] {
                    continue;
                }
                let Some(cell) = first_cell(column) else {
                    continue;
                };
                if matches!(cell.width, CellWidth::Length(_)) {
                    continue;
                }
                to_mark.push((
                    cell.node,
                    "style",
                    style_with(document, cell.node, &percent_width(share, spacings)),
                ));
            }
        } else if !own_width
            // Eine Tabelle mit `display:inline-block` (Knöpfe bei UPS) ist
            // keine Tabelle mehr; ihre Zellen haben nichts, wogegen sich
            // Prozente auflösen liessen.
            && styles.clone_display() == Display::Table
            && columns > 0
            && percents.iter().all(|&share| share == 0.0)
            && lengths.iter().all(|&px| px > 0.0)
            && first.len() == columns
            && first.iter().all(|cell| cell.span == 1)
        {
            // Die Aussenbreite je Spalte: Inhalt plus Polster und Rahmen der
            // Zelle der ersten Zeile.
            let outer: Vec<(NodeId, f32)> = first
                .iter()
                .map(|cell| (cell.node, lengths[cell.column] + cell.extra))
                .collect();
            let total: f32 = outer.iter().map(|(_, px)| px).sum();
            if total <= 0.0 {
                continue;
            }
            to_mark.push((
                table,
                "style",
                style_with(
                    document,
                    table,
                    &format!("width: min({total:.2}px, 100%) !important"),
                ),
            ));
            for (node, px) in outer {
                to_mark.push((
                    node,
                    "style",
                    style_with(document, node, &percent_width(px / total, spacings)),
                ));
            }
        }
    }
    to_mark
}

/// Die Tabellen, für die [`breiten_pruefen`] Mindestbreiten braucht:
/// automatisches Layout, und in der ersten Zeile eine feste Breite oder
/// irgendwo eine Spalte mit 100 %.
fn tables_to_measure(document: &BaseDocument) -> Vec<NodeId> {
    use style::computed_values::table_layout::T as TableLayout;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    tables.retain(|&table| {
        let Some(styles) = document
            .get_node(table)
            .and_then(|node| node.primary_styles())
        else {
            return false;
        };
        if styles.clone_table_layout() != TableLayout::Auto
            || styles.clone_display() != Display::Table
        {
            return false;
        }
        let raster = table_grid(document, table);
        let multi_column = raster
            .iter()
            .flatten()
            .any(|cell| cell.column + cell.span > 1);
        let fixed = raster.first().is_some_and(|row| {
            row.iter()
                .any(|cell| matches!(cell.width, CellWidth::Length(px) if px > 0.0))
        });
        let whole = raster
            .iter()
            .flatten()
            .any(|cell| matches!(cell.width, CellWidth::Percent(share) if share >= 1.0));
        fixed || (multi_column && whole)
    });
    tables
}

/// Wie breit der Inhalt einer Tabelle sein darf, von aussen gesehen.
///
/// Das Layout allein sagt es nicht: Steht eine Tabelle mit `width:100%` in
/// einer mit 580 Punkten und verlangt ihre Zelle 596, hat Blitz beide schon
/// gedehnt. Deshalb zählt auf dem Weg nach oben auch jede feste Breite,
/// abzüglich Polster und Rahmen dazwischen. An einer Zelle neben anderen ist
/// Schluss: Deren Breite hängt am Inhalt der Nachbarn.
fn available_width(document: &BaseDocument, table: NodeId) -> f32 {
    use style::values::computed::Size;
    let mut narrowest = f32::INFINITY;
    let mut extra = 0.0;
    let mut next_node = Some(table);
    while let Some(node) = next_node.and_then(|node| document.get_node(node)) {
        let layout = node.unrounded_layout();
        extra +=
            layout.padding.left + layout.padding.right + layout.border.left + layout.border.right;
        let name = tagname(document, node.id);
        // Zeilen, Zeilengruppen und der Dokumentknoten haben bei Blitz keine
        // eigene Grösse (0).
        if layout.size.width > 0.0 {
            narrowest = narrowest.min(layout.size.width - extra);
        }
        let width = node
            .primary_styles()
            .map(|styles| styles.get_position().width.clone());
        match (name.as_deref(), width) {
            (Some("td" | "th"), _) => {
                let alone = node
                    .parent
                    .and_then(|row| document.get_node(row))
                    .is_some_and(|row| {
                        row.children
                            .iter()
                            .filter(|&&child| {
                                document.get_node(child).is_some_and(|k| k.is_element())
                            })
                            .count()
                            == 1
                    });
                if !alone {
                    break;
                }
            }
            // Vorgabe für Tabellen ist `border-box`: Polster und Rahmen
            // stecken in der Breite.
            (Some("table"), Some(Size::LengthPercentage(value))) => {
                if let Some(lengths) = value.0.to_length() {
                    narrowest = narrowest.min(lengths.px() - extra);
                    break;
                }
            }
            // Eine Tabelle ohne Breite richtet sich nach ihrem Inhalt.
            (Some("table"), _) => break,
            _ => {}
        }
        next_node = node.parent;
    }
    narrowest
}

/// `width` für eine Zelle, die aussen so breit sein soll.
fn fixed_width(cell: &GridCell, outer: f32) -> String {
    format!("width: {:.2}px !important", (outer - cell.extra).max(0.0))
}

/// Tabellen, die neben einer umflossenen Tabelle keinen Platz haben.
///
/// `<table align="left" width="100%">` schwebt; was folgt, rutscht im Browser
/// darunter, sobald es nicht daneben passt. Blitz (taffy 0.16.1,
/// `fits_in_slot`) hält eine Tabelle ohne eigene Breite für beliebig schmal
/// und setzt sie in den Rest von 0 Punkten: rechts neben die Seite. Bei
/// GitHub verschwand so der Abstand zwischen Überschrift und Kasten (#11620).
///
/// Gemessen am fertigen Layout: Ragt eine solche Tabelle rechts aus ihrem
/// Elternteil und steht ein schwebendes Geschwister davor auf gleicher Höhe
/// links von ihr, bekommt sie `clear: both`.
fn check_floats(document: &BaseDocument) -> Vec<Mark> {
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let floats = |node: &blitz_dom::Node| {
        node.primary_styles()
            .is_some_and(|styles| styles.clone_float().is_floating())
    };
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(node) = document.get_node(table) else {
            continue;
        };
        let Some(parent) = node.parent.and_then(|parent| document.get_node(parent)) else {
            continue;
        };
        if floats(node) {
            continue;
        }
        let position = node.absolute_position(0.0, 0.0);
        let right = position.x + node.final_layout().size.width;
        let inner = parent.final_layout();
        let limit = parent.absolute_position(0.0, 0.0).x + inner.size.width
            - inner.padding.right
            - inner.border.right;
        if right <= limit + 1.0 {
            continue;
        }
        let beside = parent
            .children
            .iter()
            .take_while(|&&child| child != table)
            .filter_map(|&child| document.get_node(child))
            .filter(|child| child.is_element() && floats(child))
            .any(|child| {
                let top = child.absolute_position(0.0, 0.0);
                let dimensions = child.final_layout().size;
                dimensions.width > 0.0
                    && top.x + dimensions.width <= position.x + 1.0
                    && top.y + dimensions.height > position.y
            });
        if beside {
            to_mark.push((
                table,
                "style",
                style_with(document, table, "clear: both !important"),
            ));
        }
    }
    to_mark
}

/// Tabellen mit eigener Breite, deren Inhalt breiter ist als sie.
///
/// Ein Browser liest die Breite einer Tabelle als Mindestmass: Verlangt
/// ihr Inhalt mehr, wird sie breiter. Blitz (0.3.0-beta.7) hält sie fest,
/// und der Inhalt läuft über den Rand. Bei Mailchimp steht eine Tabelle mit
/// `width="600"` in einer mit `width="600"` und Rahmen: Der rechte Rahmen
/// lag unter dem Inhalt (#11530). Bei UPS steht die feste 600er-Tabelle in
/// einer mit 100 %: In einer schmalen Spalte wird die äussere so breit wie
/// die innere, und die Mail rollt waagerecht, statt abgeschnitten zu werden.
///
/// Gemessen wird am fertigen Layout: Wo die Zellen rechts über den
/// Inhaltsbereich hinausragen, bekommt die Tabelle die Breite, die sie
/// braucht. Unter einem Punkt bleibt es, wie es ist — Rundung.
fn check_overflow(document: &BaseDocument) -> Vec<Mark> {
    use style::values::computed::Size;
    let mut tables = Vec::new();
    elements_with(document, document.root_node().id, "table", &mut tables);
    let mut to_mark = Vec::new();
    for table in tables {
        let Some(node) = document.get_node(table) else {
            continue;
        };
        let own_width = node.primary_styles().is_some_and(|styles| {
            matches!(&styles.get_position().width, Size::LengthPercentage(_))
        });
        if !own_width {
            continue;
        }
        let layout = node.final_layout();
        let left = node.absolute_position(0.0, 0.0).x;
        let right = table_rows(document, table)
            .into_iter()
            .filter_map(|row| document.get_node(row))
            .flat_map(|row| row.children.to_vec())
            .filter(|&cell| matches!(tagname(document, cell).as_deref(), Some("td" | "th")))
            .filter_map(|cell| document.get_node(cell))
            .map(|cell| cell.absolute_position(0.0, 0.0).x + cell.final_layout().size.width)
            .fold(f32::NEG_INFINITY, f32::max);
        if !right.is_finite() {
            continue;
        }
        let required = right - left + layout.padding.right + layout.border.right;
        if required > layout.size.width + 1.0 {
            to_mark.push((
                table,
                "style",
                style_with(
                    document,
                    table,
                    &format!("width: {}px !important", required.ceil()),
                ),
            ));
        }
    }
    to_mark
}

/// `width: calc(p% + 0.01px)`, siehe [`breiten_pruefen`]; abzüglich des
/// Anteils an den Abständen zwischen den Spalten.
fn percent_width(share: f32, spacings: f32) -> String {
    format!(
        "width: calc({}% + {}px) !important",
        share * 100.0,
        0.01 - share * spacings
    )
}

/// Das Stilattribut eines Elements mit einer Angabe mehr.
fn style_with(document: &BaseDocument, node: NodeId, extra_style: &str) -> String {
    let so_far = document
        .get_node(node)
        .and_then(|node| node.element_data())
        .and_then(|element| element.attr(attr_name("style").local))
        .unwrap_or_default()
        .trim()
        .trim_end_matches(';')
        .to_owned();
    if so_far.is_empty() {
        extra_style.to_owned()
    } else {
        format!("{so_far}; {extra_style}")
    }
}

/// Was eine Zelle über ihre Breite sagt.
#[derive(Clone, Copy, PartialEq)]
enum CellWidth {
    Unset,
    /// Anteil, 0.4 für 40 %.
    Percent(f32),
    /// Inhaltsbreite in Punkten.
    Length(f32),
}

/// Eine sichtbare Zelle im Raster ihrer Tabelle.
struct GridCell {
    node: NodeId,
    column: usize,
    span: usize,
    width: CellWidth,
    no_wrap: bool,
    /// Polster und Rahmen links und rechts — was zur Inhaltsbreite dazukommt
    /// (0 bei `box-sizing: border-box`).
    extra: f32,
}

/// Die Zellen einer Tabelle, Zeile für Zeile, mit ihrer Spalte — so, wie
/// ein Browser sie setzt: `colspan` belegt mehrere Spalten, `rowspan`
/// belegt die Spalte auch in den folgenden Zeilen.
fn table_grid(document: &BaseDocument, table: NodeId) -> Vec<Vec<GridCell>> {
    use style::computed_values::box_sizing::T as BoxSizing;
    use style::values::computed::Size;
    use style::values::specified::text::TextWrapMode;
    let mut occupied: Vec<usize> = Vec::new();
    let mut raster = Vec::new();
    for row in table_rows(document, table) {
        for rest in occupied.iter_mut() {
            *rest = rest.saturating_sub(1);
        }
        let mut cells = Vec::new();
        let mut column = 0;
        let children = document
            .get_node(row)
            .map(|node| node.children.to_vec())
            .unwrap_or_default();
        for cell in children {
            if !matches!(tagname(document, cell).as_deref(), Some("td" | "th")) {
                continue;
            }
            let Some(node) = document.get_node(cell) else {
                continue;
            };
            let Some(styles) = node.primary_styles() else {
                continue;
            };
            if styles.clone_display() == Display::None {
                continue;
            }
            let number = |name: &str, max: usize| {
                node.element_data()
                    .and_then(|element| element.attr(attr_name(name).local))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .map_or(1, |value| value.clamp(1, max))
            };
            let span = number("colspan", 1000);
            let rows = number("rowspan", 65534);
            while occupied.get(column).is_some_and(|&rest| rest > 0) {
                column += 1;
            }
            let width = match &styles.get_position().width {
                Size::LengthPercentage(value) => {
                    if let Some(share) = value.0.to_percentage() {
                        CellWidth::Percent(share.0)
                    } else if let Some(lengths) = value.0.to_length() {
                        CellWidth::Length(lengths.px())
                    } else {
                        CellWidth::Unset
                    }
                }
                _ => CellWidth::Unset,
            };
            let extra = if styles.get_position().box_sizing == BoxSizing::BorderBox {
                0.0
            } else {
                let padding = styles.get_padding();
                let border = styles.get_border();
                let px = |value: &style::values::computed::LengthPercentage| {
                    value.to_length().map_or(0.0, |lengths| lengths.px())
                };
                let left = if border.border_left_style.none_or_hidden() {
                    0.0
                } else {
                    border.border_left_width.0.to_f32_px()
                };
                let right = if border.border_right_style.none_or_hidden() {
                    0.0
                } else {
                    border.border_right_width.0.to_f32_px()
                };
                px(&padding.padding_left.0) + px(&padding.padding_right.0) + left + right
            };
            cells.push(GridCell {
                node: cell,
                column,
                span,
                width,
                no_wrap: styles.get_inherited_text().text_wrap_mode == TextWrapMode::Nowrap,
                extra,
            });
            if occupied.len() < column + span {
                occupied.resize(column + span, 0);
            }
            for rest in &mut occupied[column..column + span] {
                *rest = rows;
            }
            column += span;
        }
        raster.push(cells);
    }
    raster
}

/// Die Zeilen einer Tabelle: direkt darin oder in `thead`/`tbody`/`tfoot`.
fn table_rows(document: &BaseDocument, table: NodeId) -> Vec<NodeId> {
    let children = |node: NodeId| {
        document
            .get_node(node)
            .map(|node| node.children.to_vec())
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    for child in children(table) {
        match tagname(document, child).as_deref() {
            Some("tr") => rows.push(child),
            Some("thead" | "tbody" | "tfoot") => rows.extend(
                children(child)
                    .into_iter()
                    .filter(|grandchild| tagname(document, *grandchild).as_deref() == Some("tr")),
            ),
            _ => {}
        }
    }
    rows
}

/// Knoten, Name des Merkmals, Wert. Gesetzt wird es vor dem ersten Layout.
type Mark = (NodeId, &'static str, String);

const STACK: &str = "data-rustymail-stapel";
const CELL: &str = "data-rustymail-zelle";
const HEIGHT: &str = "data-rustymail-hoehe";
const NO_IMAGE: &str = "data-rustymail-ohne-bild";
const ALT_TEXT: &str = "data-rustymail-alt-text";
const REPLACED: &str = "data-rustymail-ersetzt";
const SEPARATE: &str = "data-rustymail-getrennt";

/// Das UA-Stylesheet zu `tabellen_retten`. UA-Regeln mit `!important`
/// stehen in der Kaskade über allem, was die Mail selbst sagt.
fn table_sheet() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(&format!(
            "[{STACK}] {{ display: block !important; }}\n\
             [{CELL}] {{ display: table-cell !important; }}\n\
             [{HEIGHT}] {{ height: auto !important; }}\n\
             img[{NO_IMAGE}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; }}\n\
             img[{REPLACED}] {{ display: none !important; }}\n\
             table[{SEPARATE}] {{ border-collapse: separate !important; border-spacing: 0 !important; }}\n\
             [{ALT_TEXT}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; \
                 height: auto !important; min-height: 0 !important; \
                 padding: 0 2px !important; overflow: hidden !important; white-space: nowrap !important; \
                 text-align: center !important; text-decoration: none !important; }}"
        ))
    });
    &SHEET
}

/// Schreibt jedes `bgcolor` als `#rrggbb` aus, bevor Blitz es liest.
///
/// Blitz (blitz-dom 0.3.0-beta.7, `parse_color_attr`) kennt nur die lange
/// Form richtig: Bei `#eef` nimmt es 0x0e statt 0xee und zeichnet fast
/// schwarz, Farbnamen und Werte ohne `#` übergeht es ganz.
fn inline_background_colors(document: &mut BaseDocument) {
    let name = attr_name("bgcolor");
    let mut to_visit = vec![document.root_node().id];
    let mut hits = Vec::new();
    while let Some(node) = to_visit.pop() {
        let Some(current) = document.get_node(node) else {
            continue;
        };
        to_visit.extend(&current.children);
        if let Some(color) = current
            .element_data()
            .and_then(|element| element.attr(name.local.clone()))
            .and_then(legacy_color)
        {
            hits.push((node, color));
        }
    }
    if hits.is_empty() {
        return;
    }
    let mut mutator = document.mutate();
    for (node, [red, green, blue]) in hits {
        mutator.set_attribute(
            node,
            name.clone(),
            &format!("#{red:02x}{green:02x}{blue:02x}"),
        );
    }
}

/// Bilder, die nicht gezeigt werden (fremde vor der Zustimmung, fehlende
/// `cid:`), behalten den Platz, den die Mail ihnen gibt — so wie in jedem
/// Mailprogramm. Ohne Rahmen bliebe dort eine namenlose weisse Fläche;
/// Chromium und Outlook zeichnen einen Kasten. Markiert wird, was selbst
/// eine Breite und Höhe ab 16 Punkten nennt.
///
/// Ein Bild ohne Höhe hat keinen solchen Kasten und fiele auf nichts
/// zusammen. Hat es einen Alt-Text, steht an seiner Stelle ein gerahmter
/// Kasten mit diesem Text in der Breite des Bildes, eine Zeile hoch — wie in
/// Chromium (#11530). Zählpixel (ein Mass unter 16) und Bilder ohne Alt-Text
/// bleiben unsichtbar, statt als Punkt zu erscheinen.
fn mark_placeholders(document: &mut BaseDocument, images: &HashMap<String, Arc<Vec<u8>>>) {
    let mut found = Vec::new();
    elements_with(document, document.root_node().id, "img", &mut found);
    let dimension = |element: &blitz_dom::ElementData, name: &str| {
        element
            .attr(attr_name(name).local)
            .and_then(|value| value.trim().trim_end_matches("px").parse::<f32>().ok())
    };
    // Die Seitenverhältnis-Regel der Browser: Aus `width`/`height` wird
    // `aspect-ratio: auto w / h`. Ohne sie fällt ein Bild mit `style=
    // "height:auto"` (Cerberus, viele Vorlagen) ohne Inhalt auf einen Strich
    // zusammen; Chromium hält den Kasten in voller Grösse.
    let mut boxes: Vec<(NodeId, String)> = Vec::new();
    // Bild, Alt-Text, Stil des Ersatzes.
    let mut texts: Vec<(NodeId, String, String)> = Vec::new();
    for image in found {
        let Some(element) = document
            .get_node(image)
            .and_then(|node| node.element_data())
        else {
            continue;
        };
        let source = element
            .attr(attr_name("src").local)
            .unwrap_or_default()
            .trim();
        if source.starts_with("data:") || images.contains_key(source) {
            continue;
        }
        let styles = element.attr(attr_name("style").local).unwrap_or_default();
        let (width, height) = (dimension(element, "width"), dimension(element, "height"));
        if width.is_some_and(|value| value < 16.0) || height.is_some_and(|value| value < 16.0) {
            continue;
        }
        match (width, height) {
            (Some(width), Some(height)) => {
                boxes.push((image, format!("{styles}; aspect-ratio: {width} / {height}")));
            }
            (width, None) => {
                let alt = element
                    .attr(attr_name("alt").local)
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if alt.is_empty() {
                    continue;
                }
                // Die Breite aus dem Attribut zuerst, damit ein `width` im
                // Stil der Mail (87,5 %, `max-width`) sie schlägt — wie beim
                // Bild selbst.
                let prefix = width
                    .map(|px| format!("width: {px}px; "))
                    .unwrap_or_default();
                texts.push((
                    image,
                    alt,
                    format!("display: inline-block; max-width: 100%; {prefix}{styles}"),
                ));
            }
            (None, Some(_)) => {}
        }
    }
    if boxes.is_empty() && texts.is_empty() {
        return;
    }
    let mut mutator = document.mutate();
    for (image, styles) in boxes {
        mutator.set_attribute(image, attr_name(NO_IMAGE), "");
        mutator.set_attribute(image, attr_name("style"), &styles);
    }
    for (image, alt, styles) in texts {
        let substitute = mutator.create_element(
            QualName::new(None, ns!(html), LocalName::from("span")),
            vec![
                blitz_dom::Attribute {
                    name: attr_name(ALT_TEXT),
                    value: String::new(),
                },
                blitz_dom::Attribute {
                    name: attr_name("style"),
                    value: styles,
                },
            ],
        );
        let text = mutator.create_text_node(&alt);
        mutator.append_children(substitute, &[text]);
        mutator.insert_nodes_after(image, &[substitute]);
        mutator.set_attribute(image, attr_name(REPLACED), "");
    }
}

/// Eine Farbe nach den alten HTML-Regeln („rules for parsing a legacy colour
/// value"). Sie nehmen fast alles an: Was keine Hexziffer ist, zählt als 0.
/// <https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-a-legacy-colour-value>
fn legacy_color(value: &str) -> Option<[u8; 3]> {
    if value.is_empty() {
        return None;
    }
    let value = value.trim_matches([' ', '\t', '\n', '\r', '\x0c']);
    if value.eq_ignore_ascii_case("transparent") {
        return None;
    }
    // Nur reine Buchstaben sind ein Name — `parse_color` läse sonst auch
    // `rgb(…)`, was ein Browser hier nicht tut.
    if !value.is_empty()
        && value
            .bytes()
            .all(|character| character.is_ascii_alphabetic())
        && let Ok(color) = peniko::color::parse_color(&value.to_ascii_lowercase())
    {
        let color = color.to_alpha_color::<peniko::color::Srgb>().to_rgba8();
        return Some([color.r, color.g, color.b]);
    }
    let hex_digit = |character: char| character.to_digit(16).unwrap_or(0) as u8;
    if let Some(short) = value.strip_prefix('#')
        && short.len() == 3
        && short.bytes().all(|character| character.is_ascii_hexdigit())
    {
        let mut channels = short.chars().map(|character| hex_digit(character) * 17);
        return Some([channels.next()?, channels.next()?, channels.next()?]);
    }

    let mut digits: Vec<u8> = Vec::new();
    for character in value.chars() {
        // Zeichen jenseits von U+FFFF zählen doppelt (zwei UTF-16-Einheiten).
        digits.extend(std::iter::repeat_n(
            hex_digit(character),
            character.len_utf16(),
        ));
    }
    digits.truncate(128);
    if value.starts_with('#') {
        digits.remove(0);
    }
    while digits.is_empty() || !digits.len().is_multiple_of(3) {
        digits.push(0);
    }
    let mut lengths = digits.len() / 3;
    let mut shares: Vec<&[u8]> = digits.chunks(lengths).collect();
    if lengths > 8 {
        shares
            .iter_mut()
            .for_each(|part| *part = &part[lengths - 8..]);
        lengths = 8;
    }
    while lengths > 2 && shares.iter().all(|part| part[0] == 0) {
        shares.iter_mut().for_each(|part| *part = &part[1..]);
        lengths -= 1;
    }
    let value_of = |part: &[u8]| part.iter().take(2).fold(0, |total, pos| total * 16 + pos);
    Some([
        value_of(shares[0]),
        value_of(shares[1]),
        value_of(shares[2]),
    ])
}

fn color_scheme(dark: bool) -> ColorScheme {
    if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

/// Was ein Browser im Dunkeln von selbst ändert und Blitz nicht: die
/// Vorgabe für Schrift und Verweise. Eine Mail mit Dunkel-Regeln setzt
/// oft nur ihre Flächen und verlässt sich für den Rest auf den Browser —
/// ohne diese Zeilen stünde ihr Fliesstext schwarz auf [`DUNKLER_GRUND`].
/// Ohne `!important`: Was die Mail selbst sagt, gilt. Wirkt nur, wenn
/// dunkel gezeichnet wird; hell ändert sich nichts.
fn dark_defaults() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "@media (prefers-color-scheme: dark) {\n\
             html { color: #e6e7ea; }\n\
             a:link, a:visited { color: #6ea4ff; }\n\
             }",
        )
    });
    &SHEET
}

/// Wie ein Mailprogramm, nicht wie ein Browser: Eine Zeichenkette ohne
/// Umbruchstelle (lange Adresse, „YYYY…“) wird umbrochen. Ein Browser liesse
/// sie hinauslaufen und böte einen waagrechten Bildlauf an; den hat die
/// Lesespalte nicht, und Blitz schnitte am Rand ab (#1849).
///
/// `anywhere` statt `break-word`: Nur `anywhere` zählt beim Bemessen mit.
/// Sonst dehnte eine Tabellenzelle mit langer Adresse die Tabelle über die
/// Spalte hinaus, und abgeschnitten würde trotzdem. Ohne `!important`:
/// Was die Mail selbst sagt, gilt.
/// `<hr>` wie in Chromium (#11530). Blitz zeichnet die Vorgabe `inset` in
/// Grau oben fast schwarz (#2c2c2c) und unten grau; Chromium oben #9a9a9a
/// und unten #eeeeee — eine feine helle Linie statt einer dunklen. Regeln
/// der Mail gehen vor (UA-Blatt).
///
/// `size="1"` mit `color` oder `noshade` heisst nach der HTML-Norm: Rahmen
/// von je 0,5 px. Stylo rundet sie auf 1 px auf, und aus der feinen Linie
/// werden zwei Zeilen. Chromium zeichnet eine; dafür steht die Regel mit
/// `!important` über dem Präsentationsattribut.
fn border_lines() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "hr:not([color]):not([noshade]) { border-style: solid; border-color: #9a9a9a #eeeeee #eeeeee #9a9a9a; }\n\
             hr[size=\"1\"][color], hr[size=\"1\"][noshade] { border-width: 1px 1px 0 1px !important; }",
        )
    });
    &SHEET
}

/// `<table align="center">` mittig, wie es die HTML-Norm vorschreibt
/// (Abschnitt „Tables“ der Rendering-Regeln: `margin-inline: auto`). Blitz
/// bringt in seinem Vorgabeblatt nur `left` und `right` mit; eine so
/// zentrierte Mail stand links an der Kante. Ohne `!important`: Setzt die
/// Mail selbst einen Rand, gilt der — auch in Chromium und Gecko schlägt er
/// das Attribut. Gross- und Kleinschreibung zählen nicht (`ALIGN=CENTER`).
fn alignment() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "table[align=\"center\" i] { margin-left: auto; margin-right: auto; }",
        )
    });
    &SHEET
}

/// Der Abstand als Innenabstand des Wurzelelements, oben und unten immer
/// der volle, links und rechts der, der noch Platz hat
/// ([`Seite::rand_einpassen`]). Der Grund des Wurzelelements
/// (oder der des `body`) füllt nach CSS die ganze Fläche, der Inhalt rückt
/// ein. Die Breite für Media-Queries bleibt die der Spalte. `!important`,
/// weil viele Mails `html, body { padding: 0 }` setzen; `border-box`, damit
/// ein `html { width: 100% }` nicht um den Abstand zu breit wird.
fn margin_sheet(vertical: f32, horizontal: f32) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!(
        "html {{ padding: {vertical}px {horizontal}px !important; box-sizing: border-box !important; }}"
    ))
}

/// Ein Abstand, mit dem sich rechnen lässt: endlich, nicht negativ, ganze
/// Punkte.
fn margin_width(margin: f32) -> f32 {
    if margin.is_finite() {
        margin.clamp(0.0, 64.0).round()
    } else {
        0.0
    }
}

fn wrapping() -> &'static UserAgentStylesheet {
    static SHEET: LazyLock<UserAgentStylesheet> =
        LazyLock::new(|| UserAgentStylesheet::parse("html { overflow-wrap: anywhere; }"));
    &SHEET
}

fn attr_name(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}

fn tagname(document: &BaseDocument, node: NodeId) -> Option<String> {
    document
        .get_node(node)?
        .element_data()
        .map(|element| element.name.local.to_string())
}

fn elements_with(document: &BaseDocument, node: NodeId, name: &str, hits: &mut Vec<NodeId>) {
    let Some(current) = document.get_node(node) else {
        return;
    };
    if current
        .element_data()
        .is_some_and(|element| &*element.name.local == name)
    {
        hits.push(node);
    }
    for &child in &current.children {
        elements_with(document, child, name, hits);
    }
}

fn image_keys(images: &HashMap<String, Arc<Vec<u8>>>) -> Vec<&String> {
    let mut key: Vec<&String> = images.keys().collect();
    key.sort();
    key
}

fn scale(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.min(4.0)
    } else {
        1.0
    }
}

/// Wie breit gezeichnet wird: die Spalte, oder die Mail, wenn sie breiter
/// ist (feste 600 Punkte in einer schmalen Spalte). Ein Browser schneidet
/// dort nicht ab, sondern rollt waagerecht; die Oberfläche tut es auch.
/// Höchstens [`breite_px`] erlaubt (4000 Punkte).
fn paint_width(document: &BaseDocument, width_px: u32, scale: f32) -> u32 {
    // `scrollWidth` des Wurzelelements, wie ein Browser es misst.
    let content = document.root_element().scroll_width();
    let column = width_px as f32 / scale;
    // Ein Punkt Spielraum: Rundung soll keine Rollleiste erzeugen.
    if content <= column + 1.0 {
        return width_px;
    }
    width_px.max(self::width_px(content.ceil(), scale))
}

fn width_px(width: f32, scale: f32) -> u32 {
    (width.clamp(80.0, 4000.0) * scale).round() as u32
}

fn tile(
    document: &mut BaseDocument,
    width: u32,
    top: u32,
    height: u32,
    scale: f32,
    dark: bool,
) -> Tile {
    document.set_viewport_scroll(blitz_dom::Point {
        x: 0.0,
        y: f64::from(top) / f64::from(scale),
    });
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut renderer = VelloCpuImageRenderer::new(width, height);
    renderer.render(
        |scene| {
            // Weisser Grund: Mails ohne eigene Hintergrundfarbe sind für
            // Weiss geschrieben, und deckende Pixel braucht die Oberfläche
            // ohnehin (vello liefert vormultipliziertes Alpha). Die dunkle
            // Fassung einer Mail ist für einen dunklen Grund geschrieben.
            let [red, green, blue] = DARK_BACKGROUND;
            scene.fill(
                peniko::Fill::NonZero,
                kurbo::Affine::IDENTITY,
                if dark {
                    peniko::Color::from_rgb8(red, green, blue)
                } else {
                    peniko::Color::WHITE
                },
                None,
                &kurbo::Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
                anyrender::AntiAliasing::default(),
            );
            // Glyphen wie FreeType mit `hintslight`, siehe `hinting`.
            let mut surface = hinting::LikeFreetype::new(scene);
            blitz_paint::paint_scene(
                &mut surface,
                document,
                f64::from(scale),
                width,
                height,
                0,
                0,
            );
        },
        &mut rgba,
    );
    Tile {
        top,
        width,
        height,
        rgba,
    }
}

/// Die Schriften des Systems, einmal gesucht. Das Durchsuchen dauert; je
/// Mail neu zu suchen hiesse, bei jedem Öffnen zu warten.
fn font_context() -> FontContext {
    static FONTS: OnceLock<Mutex<FontContext>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut context = FontContext::default();
            let mut names: Vec<String> = context
                .collection
                .family_names()
                .map(str::to_owned)
                .collect();
            names.sort_by_key(|name| name.to_lowercase());
            names.dedup();
            let _ = INSTALLED.set(names);
            fallback_fonts(&mut context.collection);
            Mutex::new(context)
        })
        .lock()
        .map(|context| context.clone())
        .unwrap_or_default()
}

static INSTALLED: OnceLock<Vec<String>> = OnceLock::new();

/// Die Familiennamen der installierten Schriften, nach dem Alphabet — zur
/// Wahl der [`Vorgabeschrift`]. Ohne die Ersatznamen (Arial, Calibri …),
/// die es nur in der Mailansicht gibt.
pub fn installed_fonts() -> &'static [String] {
    drop(font_context());
    INSTALLED.get().map_or(&[], Vec::as_slice)
}

/// Schriften, die Mails beim Namen nennen und die es auf Linux meist nicht
/// gibt — nach ihrer Gattung. Eine Mail schreibt oft nur `font-family:
/// Arial` ohne `sans-serif` dahinter. Ein Browser fragt fontconfig und
/// bekommt Liberation Sans; Blitz (fontique) kennt diese Ersatzregeln
/// nicht und nimmt die Vorgabe, eine Serifenschrift. Dann steht ein
/// Newsletter in Times da, der in Thunderbird und Outlook serifenlos ist.
///
/// Je Gattung: die Namen, die Ersatz bekommen, und verbreitete freie
/// Schriften dieser Gattung als Rückfall, falls das System für die Gattung
/// selbst nichts meldet. Nur Schriften derselben Gattung — eine Arial wird
/// lieber gar nicht ersetzt als durch eine Serifenschrift.
type FallbackRule = (
    parley::fontique::GenericFamily,
    &'static [&'static str],
    &'static [&'static str],
);
const FALLBACK_RULES: [FallbackRule; 3] = {
    use parley::fontique::GenericFamily;
    [
        (
            GenericFamily::SansSerif,
            &[
                "Arial",
                "Helvetica",
                "Helvetica Neue",
                "Verdana",
                "Tahoma",
                "Segoe UI",
                "Calibri",
                "Aptos",
                "Trebuchet MS",
                "Lucida Grande",
                "Lucida Sans Unicode",
                "Geneva",
                "Candara",
                "Corbel",
                "Century Gothic",
                "Franklin Gothic Medium",
                "Gill Sans",
                "-apple-system",
                "BlinkMacSystemFont",
            ],
            &[
                "Liberation Sans",
                "Arimo",
                "DejaVu Sans",
                "Noto Sans",
                "Cantarell",
                "Ubuntu",
                "Roboto",
                "Open Sans",
                "Inter",
                "FreeSans",
            ],
        ),
        (
            GenericFamily::Serif,
            &[
                "Times New Roman",
                "Times",
                "Georgia",
                "Cambria",
                "Garamond",
                "Palatino",
                "Palatino Linotype",
                "Book Antiqua",
                "Baskerville",
            ],
            &[
                "Liberation Serif",
                "Tinos",
                "DejaVu Serif",
                "Noto Serif",
                "FreeSerif",
            ],
        ),
        (
            GenericFamily::Monospace,
            &[
                "Courier New",
                "Courier",
                "Consolas",
                "Lucida Console",
                "Monaco",
                "Menlo",
            ],
            &[
                "Liberation Mono",
                "Cousine",
                "DejaVu Sans Mono",
                "Noto Sans Mono",
                "FreeMono",
            ],
        ),
    ]
};

/// Trägt jede fehlende Schrift aus [`ERSATZ`] unter ihrem Namen ein, mit den
/// Dateien einer vorhandenen Schrift ihrer Gattung — so wie fontconfig es
/// für einen Browser tut. Was installiert ist, bleibt unberührt.
fn fallback_fonts(collection: &mut parley::fontique::Collection) {
    fallback_fonts_with(collection, |collection, generic_family| {
        collection.generic_families(generic_family).collect()
    });
}

/// [`ersatzschriften`] mit eigener Antwort auf „welche Schriften hat die
/// Gattung?“ — der Test spielt damit ein System, das nichts meldet.
fn fallback_fonts_with(
    collection: &mut parley::fontique::Collection,
    report_generic: impl Fn(
        &mut parley::fontique::Collection,
        parley::fontique::GenericFamily,
    ) -> Vec<parley::fontique::FamilyId>,
) {
    use parley::fontique::FontInfoOverride;
    for (generic_family, names, fallback) in FALLBACK_RULES {
        let unmatched: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| collection.family_id(name).is_none())
            .collect();
        if unmatched.is_empty() {
            continue;
        }
        // Erst, was das System für die Gattung meldet, dann die bekannten
        // freien Schriften. Genommen wird die erste mit lesbaren Dateien.
        let mut candidates = report_generic(collection, generic_family);
        candidates.extend(
            fallback
                .iter()
                .filter_map(|name| collection.family_id(name)),
        );
        let Some(files) = candidates
            .into_iter()
            .map(|family_id| font_files(collection, family_id))
            .find(|files| !files.is_empty())
        else {
            continue;
        };
        for name in unmatched {
            for data in &files {
                collection.register_fonts(
                    data.clone(),
                    Some(FontInfoOverride {
                        family_name: Some(name),
                        ..FontInfoOverride::default()
                    }),
                );
            }
        }
    }
}

/// Die Dateien einer Schriftfamilie, jede einmal gelesen.
fn font_files(
    collection: &mut parley::fontique::Collection,
    family_id: parley::fontique::FamilyId,
) -> Vec<parley::fontique::Blob<u8>> {
    use parley::fontique::{Blob, SourceKind};
    let Some(family) = collection.family(family_id) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for face in family.fonts() {
        let source = face.source();
        if !seen.insert(source.id) {
            continue;
        }
        match source.kind() {
            SourceKind::Memory(data) => files.push(data.clone()),
            SourceKind::Path(path) => {
                if let Ok(data) = std::fs::read(path) {
                    files.push(Blob::new(Arc::new(data)));
                }
            }
        }
    }
    files
}

/// Ein `NetProvider` ohne Netz.
struct NoNetwork {
    images: HashMap<String, Bytes>,
    missing: Mutex<(Vec<String>, HashSet<String>)>,
}

impl NoNetwork {
    fn new(images: &HashMap<String, Arc<Vec<u8>>>) -> Self {
        Self {
            images: images
                .iter()
                .map(|(address, content)| (address.clone(), Bytes::from(content.as_ref().clone())))
                .collect(),
            missing: Mutex::new((Vec::new(), HashSet::new())),
        }
    }

    fn missing(&self) -> Vec<String> {
        self.missing
            .lock()
            .map(|css_list| css_list.0.clone())
            .unwrap_or_default()
    }
}

impl NetProvider for NoNetwork {
    fn fetch(&self, _doc_id: usize, net_request: Request, reply: Box<dyn NetHandler>) {
        let address = net_request.url.as_str().to_owned();
        // `cid:` hat keinen Pfad-Anteil, den eine URL-Bibliothek umschreiben
        // könnte; die Adresse ist also dieselbe wie im HTML.
        if let Some(content) = self.images.get(&address) {
            reply.bytes(address, content.clone());
            return;
        }
        if let Ok(mut css_list) = self.missing.lock()
            && css_list.1.insert(address.clone())
        {
            css_list.0.push(address.clone());
        }
        reply.error(address, "Kein Netz in der Mailansicht".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_with(
        html: &str,
        width: f32,
        images: HashMap<String, Arc<Vec<u8>>>,
    ) -> (Page, Rendering) {
        let request = RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images,
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request);
        let rendering = page.render(&request);
        (page, rendering)
    }

    fn render(html: &str, width: f32) -> Rendering {
        render_with(html, width, HashMap::new()).1
    }

    fn pixel(rendering: &Rendering, x: u32, y: u32) -> [u8; 4] {
        let tile = rendering
            .tiles
            .iter()
            .find(|tile| y >= tile.top && y < tile.top + tile.height)
            .expect("Kachel");
        let pos = (((y - tile.top) * tile.width + x) * 4) as usize;
        tile.rgba[pos..pos + 4].try_into().unwrap()
    }

    #[test]
    fn color_and_dimensions_arrive() {
        let rendering = render(
            r#"<body style="margin:0"><div style="background:#ff0000;width:100px;height:300px"></div></body>"#,
            400.0,
        );
        assert_eq!(rendering.tiles[0].width, 400);
        assert!(rendering.height >= 300.0, "{}", rendering.height);
        assert_eq!(pixel(&rendering, 50, 150), [255, 0, 0, 255]);
        // Daneben der weisse Grund.
        assert_eq!(pixel(&rendering, 300, 150), [255, 255, 255, 255]);
    }

    /// `bgcolor` folgt den alten HTML-Regeln, nicht CSS: drei Stellen
    /// werden verdoppelt, das `#` darf fehlen, Namen gelten.
    #[test]
    fn bgcolor_is_read_like_in_a_browser() {
        for (value, color) in [
            ("#eef", [0xee, 0xee, 0xff]),
            ("#EEF", [0xee, 0xee, 0xff]),
            ("eef", [0x0e, 0x0e, 0x0f]),
            ("#eeeeff", [0xee, 0xee, 0xff]),
            ("eeeeff", [0xee, 0xee, 0xff]),
            (" #eef ", [0xee, 0xee, 0xff]),
            ("yellow", [0xff, 0xff, 0x00]),
            ("LightBlue", [0xad, 0xd8, 0xe6]),
            // Kein Wert: Es bleibt der weisse Grund.
            ("", [0xff, 0xff, 0xff]),
            ("transparent", [0xff, 0xff, 0xff]),
        ] {
            let rendering = render(
                &format!(
                    r#"<body style="margin:0"><table width="100%" height="80" bgcolor="{value}"><tr><td>&nbsp;</td></tr></table></body>"#
                ),
                400.0,
            );
            let [red, green, blue, _] = pixel(&rendering, 300, 10);
            assert_eq!([red, green, blue], color, "bgcolor={value:?}");
        }
    }

    #[test]
    fn a_color_in_the_style_beats_bgcolor() {
        let rendering = render(
            r##"<body style="margin:0"><table width="100%" height="80" bgcolor="#eef" style="background:#ff0000"><tr><td>&nbsp;</td></tr></table></body>"##,
            400.0,
        );
        assert_eq!(pixel(&rendering, 300, 10), [255, 0, 0, 255]);
    }

    #[test]
    fn long_mails_are_cut_into_tiles() {
        let rendering = render(
            r#"<body style="margin:0"><div style="height:2500px;background:#00ff00"></div><div style="height:100px;background:#0000ff"></div></body>"#,
            200.0,
        );
        assert_eq!(rendering.tiles.len(), 3, "{}", rendering.height);
        assert_eq!(pixel(&rendering, 10, 2000), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 10, 2550), [0, 0, 255, 255]);
    }

    #[test]
    fn table_layout_adapts_to_the_width() {
        let html = r#"<body style="margin:0"><table width="100%" cellspacing="0" cellpadding="0"><tr>
            <td style="background:#ff0000;height:50px">&nbsp;</td>
            <td style="background:#0000ff;height:50px">&nbsp;</td></tr></table></body>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(300.0));
        // Dieselbe Seite, nur neu ausgelegt — wie beim Ziehen am Fenster.
        for width in [300.0, 900.0, 500.0] {
            let rendering = page.render(&request(width));
            let b = width as u32;
            assert_eq!(rendering.tiles[0].width, b);
            assert_eq!(pixel(&rendering, b / 4, 25), [255, 0, 0, 255], "{width}");
            assert_eq!(
                pixel(&rendering, b * 3 / 4, 25),
                [0, 0, 255, 255],
                "{width}"
            );
        }
    }

    fn red_and_blue(rendering: &Rendering) -> (bool, bool) {
        let has = |color: [u8; 4]| {
            rendering
                .tiles
                .iter()
                .any(|tile| tile.rgba.as_chunks::<4>().0.contains(&color))
        };
        (has([255, 0, 0, 255]), has([0, 0, 255, 255]))
    }

    #[test]
    fn responsive_columns_stack_instead_of_vanishing() {
        // Das Muster aus fast jedem Newsletter: zwei Spalten, die in
        // schmalen Fenstern per Media-Query untereinander rutschen.
        let html = r#"<html><head><style>
            .spalte { width: 50%; }
            @media (max-width: 500px) { .spalte { display: block !important; width: 100% !important; } }
            </style></head><body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0"><tr>
            <td class="spalte"><div style="background:#ff0000;height:40px">a</div></td>
            <td class="spalte"><div style="background:#0000ff;height:40px">b</div></td>
            </tr></table></body></html>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(300.0));
        let narrow = page.render(&request(300.0));
        assert_eq!(
            red_and_blue(&narrow),
            (true, true),
            "schmal fehlt eine Spalte"
        );
        // Untereinander: Rot oben, Blau darunter, beide über die volle Breite.
        assert_eq!(pixel(&narrow, 250, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&narrow, 50, 60), [0, 0, 255, 255]);

        // Wieder breit: nebeneinander, die Rettung von eben darf nicht
        // kleben bleiben.
        let wide = page.render(&request(800.0));
        assert_eq!(pixel(&wide, 100, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&wide, 700, 20), [0, 0, 255, 255]);
    }

    #[test]
    fn a_single_restacked_cell_keeps_its_content() {
        let (_, rendering) = render_with(
            r#"<body style="margin:0"><table width="100%"><tr>
               <td style="display:inline-block"><div style="background:#ff0000;height:40px;width:40px">a</div></td>
               <td><div style="background:#0000ff;height:40px">b</div></td></tr></table></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(red_and_blue(&rendering), (true, true));
    }

    #[test]
    fn nothing_is_loaded_that_was_not_supplied() {
        let rendering = render(
            r#"<html><head><link rel="stylesheet" href="https://tracker.example/a.css">
               <style>@import url("https://tracker.example/b.css"); body{background:url(https://tracker.example/hg.png)}</style></head>
               <body><img src="https://tracker.example/pixel.gif" width="1" height="1"><img src="cid:logo@x"></body></html>"#,
            400.0,
        );
        for expected in [
            "https://tracker.example/pixel.gif",
            "cid:logo@x",
            "https://tracker.example/hg.png",
        ] {
            assert!(
                rendering.missing.iter().any(|address| address == expected),
                "{expected} fehlt in {:?}",
                rendering.missing
            );
        }
    }

    #[test]
    fn supplied_cid_image_is_painted() {
        // Ein 2×2-PNG in Reinrot.
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[255, 0, 0, 255].repeat(4))
                .unwrap();
        }
        let mut images = HashMap::new();
        images.insert("cid:logo@x".to_owned(), Arc::new(png));
        let (_, rendering) = render_with(
            r#"<body style="margin:0"><img src="cid:logo@x" width="100" height="100" style="display:block"></body>"#,
            300.0,
            images,
        );
        assert!(rendering.missing.is_empty(), "{:?}", rendering.missing);
        assert_eq!(pixel(&rendering, 50, 50), [255, 0, 0, 255]);
    }

    fn link_at(document: &BaseDocument, x: f32, y: f32) -> Option<String> {
        selection::link_at(document, x, y).map(|link| link.target)
    }

    #[test]
    fn link_is_found_at_its_position_even_far_down() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:20px"><p style="margin:0;height:30px">Davor</p>
               <a href="https://example.org/ziel" style="display:block;height:40px">Hier</a>
               <div style="height:3000px"></div>
               <p style="margin:0">Text mit <a href="https://example.org/unten">Verweis</a> drin</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(
            link_at(&page.document, 20.0, 45.0).as_deref(),
            Some("https://example.org/ziel")
        );
        assert_eq!(link_at(&page.document, 20.0, 5.0), None);
        // Im Fliesstext, rund 3070 Punkte tief: links davon „Text mit“,
        // das ist kein Verweis.
        assert_eq!(link_at(&page.document, 5.0, 3080.0), None);
        let hit = (60..250)
            .step_by(5)
            .find_map(|x| link_at(&page.document, x as f32, 3080.0));
        assert_eq!(hit.as_deref(), Some("https://example.org/unten"));
    }

    /// #1849: Eine Zeichenkette ohne Umbruchstelle wird umbrochen, statt
    /// am rechten Rand abgeschnitten — im Absatz, im Verweis und in der
    /// Tabellenzelle, die sonst die Tabelle über die Spalte hinaus dehnt.
    #[test]
    fn worms_are_wrapped_instead_of_cut_off() {
        let worm = "Y".repeat(400);
        let address = format!("https://example.org/{}", "a".repeat(380));
        for (case, html) in [
            (
                "Absatz",
                format!(
                    r#"<body style="margin:0;font-size:16px"><p style="margin:0">{worm}</p></body>"#
                ),
            ),
            (
                "Verweis",
                format!(
                    r#"<body style="margin:0;font-size:16px"><a href="{address}">{address}</a></body>"#
                ),
            ),
            (
                "Zelle",
                format!(
                    r#"<body style="margin:0;font-size:16px"><table><tr><td>{address}</td></tr></table></body>"#
                ),
            ),
        ] {
            let rendering = render(&html, 300.0);
            // Vierhundert Zeichen zu je rund zehn Punkten sind auf 300
            // Punkten mehr als zehn Zeilen.
            assert!(
                rendering.height > 150.0,
                "{case}: nur {} hoch",
                rendering.height
            );
            // Die ganze Breite ist beschrieben, nichts liegt dahinter.
            let ink = |x: u32| {
                (0..rendering.height as u32).any(|y| {
                    let [r, g, b, _] = pixel(&rendering, x, y);
                    u32::from(r) + u32::from(g) + u32::from(b) < 600
                })
            };
            assert!(ink(20) && ink(250), "{case}: Zeilen nicht voll");
        }
    }

    #[test]
    fn the_mails_own_break_rule_applies() {
        // Ohne `!important`: Wer `overflow-wrap: normal` schreibt, bekommt es.
        let worm = "Y".repeat(400);
        let rendering = render(
            &format!(
                r#"<body style="margin:0;font-size:16px;overflow-wrap:normal"><p style="margin:0">{worm}</p></body>"#
            ),
            300.0,
        );
        assert!(rendering.height < 60.0, "{}", rendering.height);
    }

    /// Die Farbe, mit der blitz-paint markierten Text hinterlegt.
    const SELECTED: [u8; 4] = [180, 213, 255, 255];

    fn marked(tile: &Tile) -> bool {
        tile.rgba.as_chunks::<4>().0.contains(&SELECTED)
    }

    #[test]
    fn dragging_selects_across_paragraphs_and_copies_with_line_break() {
        let (mut page, rendering) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px">
               <p style="margin:0">Erster Absatz hier</p>
               <p style="margin:0">Zweiter Absatz dort</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert!(!rendering.tiles.iter().any(marked));
        let start = page.select(SelectionStep::Start {
            x: 1.0,
            y: 15.0,
            clicks: 1,
        });
        assert!(!start.selection, "ein Klick allein markiert nichts");
        let dragged = page.select(SelectionStep::Extend { x: 60.0, y: 45.0 });
        assert!(dragged.selection);
        assert_eq!(dragged.tiles.len(), 1);
        assert!(marked(&dragged.tiles[0]), "keine Hervorhebung gezeichnet");
        let text = selection::text(&page.document).expect("markierter Text");
        assert!(text.starts_with("Erster Absatz hier\nZweit"), "{text:?}");

        let cleared = page.select(SelectionStep::Clear);
        assert!(!cleared.selection);
        assert!(!marked(&cleared.tiles[0]), "Hervorhebung bleibt stehen");
        assert_eq!(selection::text(&page.document), None);
    }

    #[test]
    fn double_click_selects_the_word_triple_click_the_paragraph() {
        let (mut page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Hallo Ziegelstein und mehr</p><p>Nächster</p></body>"#,
            400.0,
            HashMap::new(),
        );
        // Ins zweite Wort: rechts von „Hallo “.
        let x = (40..200).step_by(4).map(|x| x as f32).find(|&x| {
            page.select(SelectionStep::Start {
                x,
                y: 15.0,
                clicks: 2,
            });
            selection::text(&page.document).as_deref() == Some("Ziegelstein")
        });
        assert!(x.is_some(), "Wort nicht markiert");
        page.select(SelectionStep::Start {
            x: x.unwrap(),
            y: 15.0,
            clicks: 3,
        });
        assert_eq!(
            selection::text(&page.document).as_deref(),
            Some("Hallo Ziegelstein und mehr")
        );
    }

    #[test]
    fn refresh_rasterizes_only_the_touched_tiles() {
        let (mut page, rendering) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><div style="height:2500px"></div><p style="margin:0">Ganz unten steht Text</p></body>"#,
            300.0,
            HashMap::new(),
        );
        assert_eq!(rendering.tiles.len(), 3);
        page.select(SelectionStep::Start {
            x: 1.0,
            y: 2515.0,
            clicks: 3,
        });
        let refresh = page.select(SelectionStep::Extend {
            x: 200.0,
            y: 2515.0,
        });
        assert!(refresh.selection);
        let top: Vec<u32> = refresh.tiles.iter().map(|k| k.top).collect();
        assert_eq!(top, [2048]);
    }

    #[test]
    fn hit_target_knows_link_with_text_and_selectable_text() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Nur Text</p><a href="https://boese.example/x" style="display:block">www.bank.de</a><div style="height:60px"></div></body>"#,
            300.0,
            HashMap::new(),
        );
        let text = selection::hit_target(&page.document, 5.0, 15.0);
        assert!(text.text && text.link.is_none());
        let link = selection::hit_target(&page.document, 5.0, 45.0);
        assert_eq!(
            link.link,
            Some(Link {
                target: "https://boese.example/x".to_owned(),
                text: "www.bank.de".to_owned()
            })
        );
        let empty = selection::hit_target(&page.document, 5.0, 80.0);
        assert_eq!(empty, HitTarget::default());
    }

    fn render_dark(html: &str, dark: bool) -> Rendering {
        let request = RenderRequest {
            html: Arc::from(html),
            width: 300.0,
            scale: 1.0,
            images: HashMap::new(),
            dark,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        Page::new(&request).render(&request)
    }

    #[test]
    fn announced_dark_mode_is_detected() {
        for yes in [
            "<style>@media (prefers-color-scheme: dark) { body { background:#000 } }</style>",
            "<style>@media (PREFERS-COLOR-SCHEME:Dark){.a{color:#fff}}</style>",
            r#"<meta name="color-scheme" content="light dark">"#,
            r#"<meta name="supported-color-schemes" content="light dark">"#,
            "<style>:root { color-scheme: light dark; }</style>",
        ] {
            assert!(announces_dark(yes), "{yes}");
        }
        for no in [
            "<p>Ganz normale Mail über dark chocolate</p>",
            "<style>@media (prefers-color-scheme: light) { .a { color: red } } .dark { color: #000 }</style>",
            "<style>:root { color-scheme: light only; } .darkmode {}</style>",
            r#"<meta name="color-scheme" content="light"><p>dark</p>"#,
        ] {
            assert!(!announces_dark(no), "{no}");
        }
    }

    #[test]
    fn mail_with_dark_rules_is_painted_dark_in_the_dark() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div>
            <div style="height:40px"></div></body></html>"#;
        let dark = render_dark(html, true);
        assert!(dark.dark);
        assert_eq!(pixel(&dark, 10, 20), [0, 0, 255, 255]);
        // Wo die Mail nichts sagt: der dunkle Grund.
        let [r, g, b] = DARK_BACKGROUND;
        assert_eq!(pixel(&dark, 10, 60), [r, g, b, 255]);

        // Dieselbe Mail in heller Oberfläche: ihre helle Fassung.
        let light = render_dark(html, false);
        assert!(!light.dark);
        assert_eq!(pixel(&light, 10, 20), [0, 255, 0, 255]);
        assert_eq!(pixel(&light, 10, 60), [255, 255, 255, 255]);
    }

    #[test]
    fn mail_without_dark_rules_stays_light_in_the_dark() {
        let html = r#"<body style="margin:0"><div style="background:#ff0000;height:40px"></div>
            <div style="height:40px"></div></body>"#;
        let rendering = render_dark(html, true);
        assert!(!rendering.dark);
        assert_eq!(pixel(&rendering, 10, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 10, 60), [255, 255, 255, 255]);
    }

    #[test]
    fn uncolored_text_is_light_in_the_dark() {
        // Nur die Fläche ist für Dunkel umgestellt, die Schrift nicht: Der
        // Browser nähme dafür seine helle Vorgabe, also auch hier.
        let html = r#"<html><head><meta name="color-scheme" content="light dark"></head>
            <body style="margin:0;font-size:40px;line-height:60px">██████</body></html>"#;
        let rendering = render_dark(html, true);
        assert!(rendering.dark);
        let brightest = rendering.tiles[0]
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
            .max()
            .unwrap();
        assert!(brightest > 600, "keine helle Schrift gefunden: {brightest}");
    }

    #[test]
    fn toggling_rebuilds_the_page() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div></body></html>"#;
        let request = |dark| RenderRequest {
            html: Arc::from(html),
            width: 200.0,
            scale: 1.0,
            images: HashMap::new(),
            dark,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let page = Page::new(&request(false));
        assert!(page.fits(&request(false)));
        assert!(!page.fits(&request(true)));
    }

    /// #11523, die UPS-Versandbenachrichtigung: zu sehen war nur der Kopf,
    /// darunter weiss. Die Probe ist eine erfundene Nachbildung mit
    /// demselben Aufbau (XHTML, `height:100%` in der ganzen Kette).
    #[test]
    fn shipping_notification_shows_its_content() {
        let rendering = render(
            include_str!("../proben/versandbenachrichtigung.html"),
            800.0,
        );
        // Gleich unter dem braunen Kopf (bis y=70) beginnt die graue Fläche
        // mit den Sendungsdetails — nicht 1000 Punkte tiefer.
        assert_eq!(pixel(&rendering, 400, 75), [0xe8, 0xe8, 0xe6, 255]);
        assert_eq!(pixel(&rendering, 400, 260), [0xe8, 0xe8, 0xe6, 255]);
        // So hoch wie im Browser (dort 293), nicht so hoch wie das Fenster.
        assert!(
            (280.0..320.0).contains(&rendering.height),
            "{}",
            rendering.height
        );
    }

    /// Eine Mail mit XHTML-Doctype wird als HTML zerlegt: `<br>` und `<hr>`
    /// bleiben leer, statt alles Folgende als Kinder zu schlucken.
    #[test]
    fn xhtml_is_parsed_as_html() {
        let (page, _) = render_with(
            r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"><html xmlns="http://www.w3.org/1999/xhtml"><body><p>a<br>b</p><hr><p>c</p></body></html>"#,
            400.0,
            HashMap::new(),
        );
        for name in ["br", "hr"] {
            let mut hits = Vec::new();
            elements_with(
                &page.document,
                page.document.root_node().id,
                name,
                &mut hits,
            );
            assert_eq!(hits.len(), 1, "{name}");
            let children = &page.document.get_node(hits[0]).unwrap().children;
            assert!(children.is_empty(), "{name} hat {} Kinder", children.len());
        }
    }

    /// Prozent-Höhen ohne feste Höhe in der Kette sind `auto` — auch in
    /// einer Tabellenzelle. Mit fester Höhe darüber gelten sie.
    #[test]
    fn percent_heights_apply_only_with_a_fixed_chain() {
        let rendering = render(
            r#"<body style="margin:0;height:100%"><table height="100%" width="100%" cellpadding="0" cellspacing="0"><tr><td>
               <table height="100%" width="100%" cellpadding="0" cellspacing="0" style="background:#ff0000"><tr><td style="height:20px"></td></tr></table>
               <div style="background:#0000ff;height:20px"></div></td></tr></table>
               <div style="height:200px"><div style="height:50%;background:#00ff00"></div></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&rendering, 150, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 150, 30), [0, 0, 255, 255]);
        // 50 % von 200: grün bis 140, darunter weiss.
        assert_eq!(pixel(&rendering, 150, 135), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 150, 145), [255, 255, 255, 255]);
        assert!(rendering.height < 260.0, "{}", rendering.height);
    }

    /// Eine Zelle mit `width:40%` bekommt 40 % der Tabelle, auch im
    /// automatischen Tabellenlayout — wie im Browser.
    #[test]
    fn percent_widths_of_cells_apply() {
        let rendering = render(
            r#"<body style="margin:0"><table width="600" cellpadding="0" cellspacing="0"><tr>
               <td style="width:40%;background:#ff0000;height:20px">&nbsp;</td><td style="background:#0000ff">&nbsp;</td></tr></table>
               <table style="width:100%" cellpadding="0" cellspacing="0"><tr>
               <td width="80%" valign="top" style="background:#ff0000;height:50px;font-size:12px">Gesamt</td><td valign="top" style="background:#0000ff;font-size:12px">{{summe}}</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&rendering, 235, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 245, 10), [0, 0, 255, 255]);
        // Unter der Textzeile der zweiten Tabelle (y 20 … 70).
        assert_eq!(pixel(&rendering, 475, 60), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 485, 60), [0, 0, 255, 255]);
    }

    /// Der Kniff „1 % und kein Umbruch“ heisst im Browser: so schmal wie der
    /// Inhalt. Diese Zelle bleibt unangetastet, ihr Text läuft nicht über.
    #[test]
    fn narrow_nowrap_cell_stays_as_wide_as_its_content() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font-size:16px"><table width="100%"><tr>
               <td width="1%" nowrap>Bezeichnung:</td><td>Wert</td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(
            page.marked
                .iter()
                .all(|(_, attribute, _)| *attribute != "style"),
            "nowrap-Zelle wurde umgestellt"
        );
    }

    /// Ein nicht geladenes Bild mit Grösse steht als Kasten da, nicht als
    /// leere Fläche; ein Zählpixel bleibt unsichtbar.
    #[test]
    fn unloaded_image_shows_a_frame() {
        // Das zweite Bild sagt `height:auto` (Cerberus): Ohne Seitenverhältnis
        // aus den Attributen wäre es ein Strich.
        let rendering = render(
            r#"<body style="margin:0"><img src="https://fremd.example/held.jpg" width="200" height="100" style="display:block"><img src="https://fremd.example/logo.png" width="200" height="50" style="display:block;height:auto"><img src="https://fremd.example/zaehler.gif" width="1" height="1"></body>"#,
            300.0,
        );
        let [r, g, b, _] = pixel(&rendering, 100, 0);
        assert!(r < 230 && r == g && g == b, "kein Rahmen oben: {r} {g} {b}");
        assert_eq!(pixel(&rendering, 100, 50), [255, 255, 255, 255]);
        let [r, _, _, _] = pixel(&rendering, 199, 50);
        assert!(r < 230, "kein Rahmen rechts");
        assert!(
            (140..=160).any(|y| pixel(&rendering, 100, y)[0] < 230),
            "das Logo ist kein volles Rechteck"
        );
        assert_eq!(pixel(&rendering, 100, 125), [255, 255, 255, 255]);
    }

    /// Mails nennen Arial, Helvetica, Verdana — meist ohne `sans-serif`
    /// dahinter. Ohne Ersatz zeichnete Blitz sie in einer Serifenschrift.
    #[test]
    fn common_fonts_have_a_fallback() {
        let mut context = font_context();
        for name in [
            "Arial",
            "Helvetica",
            "Verdana",
            "Times New Roman",
            "Courier New",
        ] {
            assert!(
                context.collection.family_id(name).is_some(),
                "{name} unbekannt"
            );
        }
    }

    /// Je gesetztem Wort die Schriftdatei, mit der es gesetzt ist — aus den
    /// Glyphenläufen des Layouts, also das, was gezeichnet wird.
    fn font_per_word(page: &Page) -> HashMap<String, Vec<u8>> {
        use parley::layout::PositionedLayoutItem;
        let mut font_context = HashMap::new();
        for (_, node) in page.document.tree().iter() {
            let Some(text) = node
                .element_data()
                .and_then(|element| element.inline_layout_data.as_ref())
            else {
                continue;
            };
            for row in text.layout.lines() {
                for part in row.items() {
                    let PositionedLayoutItem::GlyphRun(glyph_run) = part else {
                        continue;
                    };
                    let glyph_run = glyph_run.run();
                    let Some(piece) = text.text.get(glyph_run.text_range()) else {
                        continue;
                    };
                    for word in piece.split_whitespace() {
                        font_context.insert(word.to_owned(), glyph_run.font().data.data().to_vec());
                    }
                }
            }
        }
        font_context
    }

    /// Nennt eine Mail keine Schrift, oder nur Schriften, die es nicht gibt,
    /// steht sie serifenlos da — wie in Thunderbird (`font.default` ist
    /// dort `sans-serif`), nicht in Times wie Blitz von sich aus (#11585).
    /// Ausdrückliches `serif` bleibt Serif, `monospace` und `<pre>` dicktengleich.
    #[test]
    fn without_font_sans_serif_like_thunderbird() {
        let (page, _) = render_with(
            r#"<html><head><style>.k { font-family: "Gibt Es Nicht" !important; }</style></head>
               <body><div><p>Ohneangabe</p>
               <p style="font-family:'Hausschrift Unbekannt'">Unbekannt</p>
               <p style="font-family:Hausschrift, &quot;sans-serif&quot;">Gequotet</p>
               <p class="k" style="font-family:sans-serif">Wichtig</p>
               <font face="Nirgends">Fontface</font>
               <p style="font-family:sans-serif">Gattungsans</p>
               <p style="font-family:serif">Gattungserif</p>
               <p style="font-family:Hausschrift, serif">Hausserif</p>
               <p style="font-family:monospace">Gattungmono</p>
               <pre>Vorformatiert</pre></div></body></html>"#,
            600.0,
            HashMap::new(),
        );
        let font_context = font_per_word(&page);
        let font = |word: &str| {
            font_context
                .get(word)
                .unwrap_or_else(|| panic!("{word} nicht gesetzt"))
        };
        let sans = font("Gattungsans");
        let serif = font("Gattungserif");
        let mono = font("Gattungmono");
        assert!(
            sans != serif && sans != mono,
            "das System hat nur eine Schrift"
        );
        for word in ["Ohneangabe", "Unbekannt", "Gequotet", "Wichtig", "Fontface"] {
            assert!(font(word) == sans, "{word} nicht serifenlos");
        }
        // Gegenprobe: Was die Mail selbst als Gattung sagt, bleibt.
        assert!(font("Hausserif") == serif, "Hausserif nicht Serif");
        assert!(font("Vorformatiert") == mono, "pre nicht dicktengleich");
    }

    /// Die Wahl aus den Einstellungen kommt an (#11585): „Mit Serifen“
    /// setzt Mails ohne Schriftangabe in Serif, eine gewählte Schrift geht
    /// vor. Was die Mail selbst nennt, bleibt.
    #[test]
    fn default_font_from_the_request() {
        use parley::fontique::GenericFamily;
        let html = r#"<body><p>Ohneangabe</p><p style="font-family:Unbekannt">Unbekannt</p>
            <p style="font-family:sans-serif">Gattungsans</p>
            <p style="font-family:serif">Gattungserif</p>
            <p style="font-family:monospace">Gattungmono</p></body>"#;
        let with = |preset: DefaultFont| {
            let request = RenderRequest {
                html: Arc::from(html),
                width: 600.0,
                scale: 1.0,
                images: HashMap::new(),
                dark: false,
                margin: 0.0,
                default_font: preset,
            };
            let mut page = Page::new(&request);
            page.render(&request);
            font_per_word(&page)
        };
        let serif = with(DefaultFont {
            generic_family: crate::GenericFamily::Serif,
            font: None,
        });
        assert!(serif["Ohneangabe"] == serif["Gattungserif"]);
        assert!(serif["Unbekannt"] == serif["Gattungserif"]);
        assert!(serif["Gattungsans"] != serif["Gattungserif"]);

        // Eine bestimmte Schrift: die dicktengleiche des Systems, damit sie
        // sich von beiden Gattungen unterscheidet.
        let mut context = font_context();
        let family_id = context
            .collection
            .generic_families(GenericFamily::Monospace)
            .next()
            .expect("eine dicktengleiche Schrift");
        let name = context
            .collection
            .family_name(family_id)
            .expect("Name")
            .to_owned();
        assert!(installed_fonts().contains(&name));
        let chosen = with(DefaultFont {
            generic_family: crate::GenericFamily::SansSerif,
            font: Some(name),
        });
        assert!(chosen["Ohneangabe"] == chosen["Gattungmono"]);
        assert!(chosen["Unbekannt"] == chosen["Gattungmono"]);
        assert!(chosen["Gattungsans"] != chosen["Gattungmono"]);
    }

    /// Ändert sich nur die Vorgabeschrift, wird die Seite neu gebaut — die
    /// offene Mail folgt der Einstellung sofort.
    #[test]
    fn new_default_font_rebuilds() {
        let request = RenderRequest {
            html: Arc::from("<p>x</p>"),
            width: 200.0,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let page = Page::new(&request);
        assert!(page.fits(&request));
        assert!(!page.fits(&RenderRequest {
            default_font: DefaultFont {
                generic_family: GenericFamily::Serif,
                font: None,
            },
            ..request.clone()
        }));
    }

    /// Zeilen mit `line-height: normal` sind so hoch wie in Thunderbird
    /// (#11545): Bei Liberation Sans (Ersatz für Arial) in 16 px 19 statt
    /// 18 Punkte, in 10 px 13 statt 11. Auch eine Leerzeile aus einem
    /// blossen `<br>` zählt so — sie hat keinen Text, nur ihre Schrift.
    #[test]
    fn line_height_normal_like_thunderbird() {
        let rendering = render(
            r#"<body style="margin:0">
               <div style="font-family:Arial;font-size:16px">eins<br>zwei<br><br>drei</div>
               <div style="font-family:Arial;font-size:10px">eins<br>zwei</div>
               <p style="margin:0;font-family:Arial;font-size:13.333px">zehn Punkt</p></body>"#,
            400.0,
        );
        let arial = line_height::metrics_for("Arial").expect("Arial hat einen Ersatz");
        let row = |size| line_height::normal_like_gecko(&arial, size);
        let expected = 4.0 * row(16.0) + 2.0 * row(10.0) + row(13.333);
        assert_eq!(rendering.height, expected);
    }

    /// Glyphen sind gehintet wie in Thunderbird mit `hintslight` (#11545):
    /// FreeType nimmt dort den Autohinter, nicht den Bytecode der Schrift.
    /// In 10 pt ist ein „P“ in Liberation Sans dann 9 Punkte hoch; mit dem
    /// Bytecode waren es 10, und die Schrift wirkte wie eine andere.
    #[test]
    fn glyphs_hinted_like_thunderbird() {
        // Gemessen an Liberation Sans, dem Ersatz für Arial auf Linux.
        let Some(arial) = line_height::metrics_for("Arial") else {
            return;
        };
        if arial.hhea != [1854, -434, 67] {
            return;
        }
        let rendering = render(
            r#"<body style="margin:0"><div style="font-family:Arial;font-size:13.333px;padding:4px 8px">P</div></body>"#,
            60.0,
        );
        let dark_lines = (0..rendering.height as u32)
            .filter(|&y| (0..60).any(|x| pixel(&rendering, x, y)[0] < 60))
            .count();
        assert_eq!(dark_lines, 9);
    }

    /// Meldet das System für „sans-serif“ nichts, nimmt der Ersatz eine
    /// andere vorhandene serifenlose Schrift — nie die Serifenschrift.
    #[test]
    fn fallback_without_generic_font_stays_sans_serif() {
        use parley::fontique::{Collection, CollectionOptions, GenericFamily};
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let serif = collection.generic_families(GenericFamily::Serif).next();
        let serif = serif
            .map(|family_id| font_files(&mut collection, family_id))
            .unwrap_or_default();
        fallback_fonts_with(&mut collection, |collection, generic_family| {
            if generic_family == GenericFamily::SansSerif {
                Vec::new()
            } else {
                collection.generic_families(generic_family).collect()
            }
        });
        let arial = collection.family_id("Arial").expect("Arial ersetzt");
        let substitute = font_files(&mut collection, arial);
        assert!(!substitute.is_empty());
        for file in &substitute {
            assert!(
                serif.iter().all(|s| s.data() != file.data()),
                "Arial liegt auf der Serifenschrift"
            );
        }
    }

    #[test]
    fn the_thread_paints_and_finds_links() {
        let renderer = Renderer::spawn();
        let request = RenderRequest {
            html: Arc::from(
                r#"<body style="margin:0"><a href="mailto:a@b.de" style="display:block;height:50px">x</a></body>"#,
            ),
            width: 300.0,
            scale: 2.0,
            images: HashMap::new(),
            dark: false,
            margin: 0.0,
            default_font: DefaultFont::default(),
        };
        let rendering =
            futures_executor::block_on(renderer.paint("n1".to_owned(), request)).unwrap();
        assert_eq!(rendering.tiles[0].width, 600);
        let target =
            futures_executor::block_on(renderer.link_at("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(
            target,
            Some(Link {
                target: "mailto:a@b.de".to_owned(),
                text: "x".to_owned()
            })
        );
        renderer.forget("n1".to_owned());
        let cleared =
            futures_executor::block_on(renderer.link_at("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(cleared, None);
    }

    /// Postmark: Kopfzeile ohne Breiten, darunter „Gesamt“ mit 80 %. Blitz
    /// liest Spaltenbreiten nur aus der ersten Zeile; ein Browser aus allen.
    #[test]
    fn column_widths_of_later_rows_apply() {
        let rendering = render(
            r#"<body style="margin:0;font-size:12px"><table width="600" cellpadding="0" cellspacing="0">
               <tr><th align="left">Beschreibung</th><th align="right">Betrag</th></tr>
               <tr><td width="80%" style="background:#ff0000;height:40px">&nbsp;</td><td width="20%" style="background:#0000ff">&nbsp;</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&rendering, 470, 40), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 490, 40), [0, 0, 255, 255]);
    }

    /// Mailchimp: In einer Tabelle mit `width="600"` und Rahmen steht eine
    /// zweite mit `width="600"`. Ein Browser liest die Breite einer Tabelle
    /// als Mindestmass und macht sie so breit wie ihren Inhalt; Blitz liess
    /// den Inhalt über den rechten Rahmen laufen.
    #[test]
    fn table_grows_to_its_content() {
        let rendering = render(
            r#"<body style="margin:0"><table width="300" cellpadding="0" cellspacing="0" style="border:4px solid #ff0000"><tr><td>
               <table width="300" cellpadding="0" cellspacing="0"><tr><td style="background:#00ff00;height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            400.0,
        );
        // Wie Chromium: Rahmen 0…3, Inhalt 4…303, Rahmen 304…307.
        assert_eq!(pixel(&rendering, 200, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 302, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&rendering, 305, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&rendering, 310, 10), [255, 255, 255, 255]);
    }

    /// `<hr>` wie in Chromium: oben #9a9a9a, unten #eeeeee. Mit `color` und
    /// `size="1"` eine einzige Zeile in der Farbe.
    #[test]
    fn border_lines_like_in_a_browser() {
        let rendering = render(
            r##"<body style="margin:0;padding:10px"><hr style="margin:0"><div style="height:20px"></div><hr color="#565F73" size="1" noshade style="margin:0"></body>"##,
            200.0,
        );
        assert_eq!(pixel(&rendering, 100, 10), [0x9a, 0x9a, 0x9a, 255]);
        assert_eq!(pixel(&rendering, 100, 11), [0xee, 0xee, 0xee, 255]);
        assert_eq!(pixel(&rendering, 100, 32), [0x56, 0x5f, 0x73, 255]);
        assert_eq!(pixel(&rendering, 100, 33), [255, 255, 255, 255]);
    }

    /// Ein nicht geladenes Bild ohne Höhe hat keinen Kasten aus den Massen.
    /// Statt spurlos zu verschwinden, steht sein Alt-Text da (wie Chromium).
    /// Ohne Alt-Text bleibt es unsichtbar.
    #[test]
    fn image_without_height_shows_its_alt_text() {
        let with = render(
            r#"<body style="margin:0;font-size:16px"><img src="https://fremd.example/held.png" width="200" alt="Bitte Bilder laden" style="display:block;color:#000000"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_ne!(
            pixel(&with, 100, 5),
            [0, 0, 255, 255],
            "kein Platz für den Alt-Text"
        );
        assert!(with.height >= 25.0, "{}", with.height);
        let dark = (0..20)
            .flat_map(|y| (2..198).map(move |x| (x, y)))
            .any(|(x, y)| pixel(&with, x, y)[0] < 100);
        assert!(dark, "kein Text im Kasten");

        let without_margin = render(
            r#"<body style="margin:0"><img src="https://fremd.example/z.gif" alt="" style="display:block"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&without_margin, 100, 5), [0, 0, 255, 255]);
    }

    /// Word-Tabelle: Zellen mit `width:150pt`, die Tabelle selbst ohne
    /// Breite. Ein Browser schrumpft sie, wenn die Spalte schmaler ist; ist
    /// Platz, bleibt sie so breit, wie die Zellen sagen.
    #[test]
    fn fixed_cell_widths_shrink_with_the_column() {
        let html = r#"<body style="margin:0;font-size:12px"><table border="1" cellspacing="0" cellpadding="0" style="border-collapse:collapse;border:none"><tr>
            <td style="width:150pt;border:solid #000000 1pt;padding:0 5.4pt;background:#ff0000;height:20px">A</td>
            <td style="width:150pt;border:solid #000000 1pt;border-left:none;padding:0 5.4pt;background:#0000ff">B</td></tr></table></body>"#;
        let narrow = render(html, 300.0);
        assert_eq!(narrow.width, 300.0);
        // Zwei gleiche Spalten teilen sich die 300 Punkte: Grenze bei ~150
        // (ungeschrumpft läge sie bei 214, die zweite Spalte endete bei 428).
        assert_eq!(pixel(&narrow, 130, 12), [255, 0, 0, 255]);
        assert_eq!(pixel(&narrow, 175, 12), [0, 0, 255, 255]);
        let wide = render(html, 700.0);
        assert_eq!(pixel(&wide, 300, 12), [0, 0, 255, 255]);
        assert_eq!(pixel(&wide, 450, 12), [255, 255, 255, 255]);
    }

    /// UPS-Knopf: Tabelle mit `display:inline-block`, eine Zelle mit fester
    /// Breite und zentriertem Text. Das ist keine Tabelle mehr; sie bleibt,
    /// wie sie ist (sonst stand der Text links).
    #[test]
    fn button_as_inline_table_stays_untouched() {
        let (page, _) = render_with(
            r#"<body style="margin:0"><table cellpadding="0" cellspacing="0" style="display:inline-block;background:#ffb500"><tr>
               <td align="center" style="width:182px;padding:15px 5px;text-align:center"><a href="https://x.example/" style="display:block">Weiter</a></td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(page.marked.is_empty(), "{} Markierungen", page.marked.len());
    }

    /// UPS: Eine Tabelle mit 100 % hält eine mit `width="600"`. In einer
    /// schmalen Spalte wird die äussere so breit wie die innere (Chromium:
    /// `scrollWidth` 600), und gezeichnet wird alles.
    #[test]
    fn percent_table_grows_with_fixed_inner() {
        let rendering = render(
            r#"<body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0" style="background:#0000ff"><tr><td>
               <table width="600" cellpadding="0" cellspacing="0"><tr><td style="height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(rendering.width, 600.0);
        assert_eq!(pixel(&rendering, 550, 10), [0, 0, 255, 255]);
    }

    /// Linke Kante und Breite jeder Zelle (`td`, `th`) in Punkten.
    fn cells(page: &Page) -> Vec<(f32, f32)> {
        let mut hits = Vec::new();
        for name in ["th", "td"] {
            elements_with(
                &page.document,
                page.document.root_node().id,
                name,
                &mut hits,
            );
        }
        hits.sort_unstable();
        hits.into_iter()
            .map(|cell| {
                let node = page.document.get_node(cell).expect("Zelle");
                (
                    node.absolute_position(0.0, 0.0).x,
                    node.final_layout().size.width,
                )
            })
            .collect()
    }

    /// Die Job-Tabelle aus GitHubs „Run failed“ (nachgebaut): „Status“ mit
    /// `width:24px` samt 16 Punkten Polster, „Job“ mit 100 %. Blitz setzte
    /// „Status“ senkrecht, ein Buchstabe je Zeile (#11620).
    #[test]
    fn github_run_columns_like_in_a_browser() {
        let html = include_str!("../proben/github-lauf.html");
        for width in [1100.0, 420.0] {
            let (page, _) = render_with(html, width, HashMap::new());
            let mut header_cells = Vec::new();
            elements_with(
                &page.document,
                page.document.root_node().id,
                "th",
                &mut header_cells,
            );
            let dimensions: Vec<(f32, f32)> = header_cells
                .iter()
                .map(|&header_cell| {
                    let size = page
                        .document
                        .get_node(header_cell)
                        .unwrap()
                        .final_layout()
                        .size;
                    (size.width, size.height)
                })
                .collect();
            let [status, job, notes] = dimensions[..] else {
                panic!("{dimensions:?}");
            };
            // Chromium: 59 / Rest / 98, eine Zeile (21 Punkte) plus Polster.
            assert!((58.0..=62.0).contains(&status.0), "{width}: {dimensions:?}");
            assert!((96.0..=102.0).contains(&notes.0), "{width}: {dimensions:?}");
            let inner = width.min(544.0) - 2.0 * 16.0 - 2.0;
            assert!(
                (status.0 + job.0 + notes.0 - inner).abs() <= 1.0,
                "{width}: {dimensions:?}"
            );
            assert!(status.1 <= 54.0, "„Status“ umbrochen: {dimensions:?}");
        }
    }

    /// Eine feste Breite ist ein Wunsch: Schmaler als ihr längstes Wort wird
    /// eine Spalte nicht, mit und ohne eigene Breite der Tabelle.
    #[test]
    fn fixed_column_is_never_narrower_than_its_word() {
        for (case, table, cell) in [
            ("Tabelle mit Breite", r#"width="100%""#, "width:40px"),
            ("Tabelle ohne Breite", "", "width:40px"),
            (
                "Polster in der Breite",
                r#"width="100%""#,
                "width:40px;box-sizing:border-box;padding-left:20px",
            ),
        ] {
            let html = format!(
                r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" {table}><tr>
                   <td style="{cell}">Bezeichnung</td><td>Wert</td></tr></table></body>"#
            );
            let (page, rendering) = render_with(&html, 500.0, HashMap::new());
            let cells = cells(&page);
            assert!(cells[0].1 > 80.0, "{case}: {cells:?}");
            assert!((cells[1].0 - cells[0].1).abs() <= 1.0, "{case}: {cells:?}");
            assert_eq!(rendering.height, 20.0, "{case}: Wort umbrochen");
        }
    }

    /// Gehoben wird auf das längste WORT, nicht auf die ganze Zeile: Mehrere
    /// Wörter brechen in der festen Breite um, wie im Browser. Und neben einer
    /// Spalte mit 100 % stehen die anderen so schmal wie ihr längstes Wort.
    #[test]
    fn fixed_column_breaks_between_words() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">viele kurze Worte stehen hier drin und brechen um</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(cells(&page)[0].1, 100.0);

        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td>kurz kurz kurz kurz</td><td style="width:100%">Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let width = cells(&page)[0].1;
        assert!((20.0..45.0).contains(&width), "{width}");
    }

    /// Steht in der festen Spalte eine Tabelle, die selbst gemessen wird,
    /// zählt deren Bedarf samt Polster mit.
    #[test]
    fn fixed_column_holds_an_inner_table() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:40px;padding:0 5px"><table cellpadding="0" cellspacing="0"><tr><td style="width:10px">Bezeichnung</td></tr></table></td>
               <td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let cells = cells(&page);
        assert!(cells[1].1 > 80.0, "{cells:?}");
        assert!(cells[0].1 >= cells[1].1 + 10.0, "{cells:?}");
    }

    /// Foundation (Hetzner): Die Tabelle sagt 580, ihre Zelle 564 samt zweimal
    /// 16 Punkten Polster. Im Browser gilt die Tabelle (Bug #1911).
    #[test]
    fn fixed_cells_do_not_burst_the_fixed_table() {
        // Genau so steht es bei Hetzner: 100 % in einer Zelle, die allein in
        // einer Tabelle mit 580 Punkten steht.
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table style="width:580px;border:1px solid;border-collapse:collapse"><tr><td style="padding:0">
               <table style="width:100%;border-collapse:collapse"><tr><th style="width:564px;padding:16px">Wort</th></tr></table></td></tr></table></body>"#,
            700.0,
            HashMap::new(),
        );
        assert!(
            cells(&page).iter().all(|(_, width)| *width == 578.0),
            "{:?}",
            cells(&page)
        );
        for (table, cell_widths, expected) in [
            ("580px", &[564][..], &[580.0][..]),
            ("580px", &[400, 400], &[290.0, 290.0]),
            ("100%", &[564], &[580.0]),
        ] {
            let row: String = cell_widths
                .iter()
                .map(|width| format!(r#"<th style="width:{width}px;padding:16px">Wort</th>"#))
                .collect();
            let (page, _) = render_with(
                &format!(
                    r#"<body style="margin:0;font:16px/20px Arial"><div style="width:580px"><table style="width:{table};border-collapse:collapse"><tr>{row}</tr></table></div></body>"#
                ),
                700.0,
                HashMap::new(),
            );
            let widths: Vec<f32> = cells(&page).iter().map(|(_, width)| *width).collect();
            assert_eq!(widths, expected);
        }
    }

    /// Eine feste Breite, in die ihr Inhalt passt, bleibt, wie sie ist.
    #[test]
    fn fixed_column_with_room_keeps_its_width() {
        let (page, _) = render_with(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:200px">kurz</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(cells(&page), [(0.0, 200.0), (200.0, 300.0)]);
    }

    /// Ein Wurm in einer festen Spalte dehnt die Mail nicht, er wird
    /// umbrochen (Bug #1849).
    #[test]
    fn worm_in_fixed_column_keeps_wrapping() {
        let html = format!(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">{}</td><td>Wert</td></tr></table></body>"#,
            "Y".repeat(200)
        );
        let (page, rendering) = render_with(&html, 300.0, HashMap::new());
        assert_eq!(rendering.width, 300.0);
        assert_eq!(cells(&page)[0].1, 100.0);
        assert!(rendering.height > 100.0, "{}", rendering.height);
    }

    /// Nach einer schwebenden Tabelle mit 100 % ist daneben kein Platz: Die
    /// nächste steht darunter. Blitz setzte sie rechts neben die Seite, und
    /// der Abstand fehlte (GitHub, #11620). Ist Platz, bleibt sie daneben.
    #[test]
    fn table_drops_below_a_float_without_room_beside_it() {
        let html = |width: &str| {
            format!(
                r##"<body style="margin:0;font:16px/20px Arial"><table align="left" width="{width}" cellpadding="0" cellspacing="0"><tr><td style="background:#ff0000">Kopf</td></tr></table>
                   <table cellpadding="0" cellspacing="0"><tr><td height="16" style="font-size:16px;line-height:16px">&nbsp;</td></tr></table>
                   <div style="background:#0000ff;height:10px"></div></body>"##
            )
        };
        let full = render(&html("100%"), 400.0);
        assert_eq!(full.width, 400.0);
        assert_eq!(pixel(&full, 200, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&full, 200, 28), [255, 255, 255, 255], "Abstand fehlt");
        assert_eq!(pixel(&full, 200, 40), [0, 0, 255, 255]);
        let (page, _) = render_with(&html("100"), 400.0, HashMap::new());
        assert_eq!(cells(&page)[1].0, 100.0, "steht nicht mehr daneben");
    }

    /// Was breiter ist als die Spalte, wird ganz gezeichnet — die Oberfläche
    /// rollt dann waagerecht (wie Thunderbird), statt abzuschneiden.
    #[test]
    fn too_wide_mail_is_painted_whole() {
        let wide = render(
            r#"<body style="margin:0"><div style="width:600px;height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(wide.width, 600.0);
        assert_eq!(wide.tiles[0].width, 600);
        assert_eq!(pixel(&wide, 550, 10), [255, 0, 0, 255]);
        let fitting = render(
            r#"<body style="margin:0"><div style="height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(fitting.width, 300.0);
    }

    /// Blitz (0.3.0-beta.7) zeichnet bei `border-collapse: collapse` den
    /// linken Rahmen der Tabelle nicht und die Rahmen der Zellen gar nicht.
    /// Mailchimp setzt `collapse` für alle Tabellen: Der Rahmen um den
    /// Inhalt fehlte (#11530).
    #[test]
    fn borders_of_collapsed_tables_are_painted() {
        let rendering = render(
            r#"<body style="margin:0;background:#ffffff"><table style="border-collapse:collapse;border:4px solid #ff0000;width:200px"><tr><td style="height:30px;background:#eeeeee;border-bottom:4px solid #0000ff">x</td><td style="background:#dddddd">y</td></tr><tr><td style="height:30px">z</td><td>w</td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(pixel(&rendering, 1, 20), [255, 0, 0, 255], "linker Rahmen");
        let blue = (30..50).any(|y| pixel(&rendering, 40, y) == [0, 0, 255, 255]);
        assert!(blue, "Rahmen der Zelle");
    }

    /// Linke Kante und Zeile des ersten roten Bildpunkts (von oben).
    fn first_red(rendering: &Rendering) -> Option<(u32, u32)> {
        let width = rendering.tiles[0].width;
        let height: u32 = rendering.tiles.iter().map(|k| k.height).sum();
        (0..height).find_map(|y| {
            (0..width)
                .find(|&x| {
                    let [r, g, b, _] = pixel(rendering, x, y);
                    r > 200 && g < 60 && b < 60
                })
                .map(|x| (x, y))
        })
    }

    fn render_with_margin(html: &str, width: f32, margin: f32) -> (Page, Rendering) {
        let request = RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request);
        let rendering = page.render(&request);
        (page, rendering)
    }

    /// Jede Art, mit der Mails ihren Inhalt mittig setzen, an der Stelle,
    /// an der Chromium (headless, 600 breit) den Inhalt zeichnet (#11580).
    /// Je einmal ohne DOCTYPE (Quirks, wie die meisten Mails) und mit.
    #[test]
    fn centered_content_sits_where_chromium_paints_it() {
        const BLOCK: &str = r#"<div style="width:200px;height:40px;background:#ff0000"></div>"#;
        const LINE: &str = r#"<span style="display:inline-block;width:200px;height:40px;background:#ff0000"></span>"#;
        let table = |font_attributes: &str| {
            format!(
                r#"<table {font_attributes} width="200" cellpadding="0" cellspacing="0"><tr><td style="height:40px;background:#ff0000"></td></tr></table>"#
            )
        };
        let outer = |cell: &str, content: &str| {
            format!(
                r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><td {cell}>{content}</td></tr></table>"#
            )
        };
        let t = table("");
        let cases: Vec<(&str, String, u32)> = vec![
            ("table align=center", table(r#"align="center""#), 200),
            ("TABLE ALIGN=CENTER", table(r#"ALIGN="CENTER""#), 200),
            (
                "table align=center, Mail setzt margin-left",
                table(r#"align="center" style="margin-left:0""#),
                0,
            ),
            (
                "table align=center in td align=left",
                outer(r#"align="left""#, &table(r#"align="center""#)),
                200,
            ),
            (
                "table align=center in 400er div",
                format!(
                    r#"<div style="width:400px">{}</div>"#,
                    table(r#"align="center""#)
                ),
                100,
            ),
            ("table align=right", table(r#"align="right""#), 400),
            ("center > div", format!("<center>{BLOCK}</center>"), 200),
            ("center > table", format!("<center>{t}</center>"), 200),
            (
                "center > inline-block",
                format!("<center>{LINE}</center>"),
                200,
            ),
            (
                "center > div align=left > table",
                format!(r#"<center><div align="left">{t}</div></center>"#),
                0,
            ),
            (
                "div align=center > table",
                format!(r#"<div align="center">{t}</div>"#),
                200,
            ),
            (
                "div align=center > div",
                format!(r#"<div align="center">{BLOCK}</div>"#),
                200,
            ),
            (
                "div align=center > inline-block",
                format!(r#"<div align="center">{LINE}</div>"#),
                200,
            ),
            (
                "p align=center > inline-block",
                format!(r#"<p align="center" style="margin:0">{LINE}</p>"#),
                200,
            ),
            (
                "td align=center > table",
                outer(r#"align="center""#, &t),
                200,
            ),
            (
                "td align=center > div",
                outer(r#"align="center""#, BLOCK),
                200,
            ),
            (
                "td align=center > inline-block",
                outer(r#"align="center""#, LINE),
                200,
            ),
            ("td align=right > table", outer(r#"align="right""#, &t), 400),
            (
                "tr align=center > td > table",
                format!(
                    r#"<table width="100%" cellpadding="0" cellspacing="0"><tr align="center"><td>{t}</td></tr></table>"#
                ),
                200,
            ),
            (
                "th > table",
                format!(
                    r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><th>{t}</th></tr></table>"#
                ),
                0,
            ),
            (
                "table margin:0 auto",
                table(r#"style="margin:0 auto""#),
                200,
            ),
            (
                "div margin:0 auto",
                r#"<div style="width:200px;height:40px;background:#ff0000;margin:0 auto"></div>"#
                    .to_owned(),
                200,
            ),
            (
                "text-align:center > table",
                format!(r#"<div style="text-align:center">{t}</div>"#),
                0,
            ),
            (
                "text-align:center > inline-block",
                format!(r#"<div style="text-align:center">{LINE}</div>"#),
                200,
            ),
            (
                "td text-align:center > table",
                outer(r#"style="text-align:center""#, &t),
                0,
            ),
        ];
        let mut wrong = Vec::new();
        for (name, content, expected) in &cases {
            for doctype in ["", "<!DOCTYPE html>"] {
                let html = format!(
                    r#"{doctype}<html><body style="margin:0;background:#fff">{content}</body></html>"#
                );
                let left = first_red(&render(&html, 600.0)).map(|(x, _)| x);
                if left.is_none_or(|x| x.abs_diff(*expected) > 1) {
                    wrong.push(format!("{name} {doctype}: {left:?} statt {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Der Inhalt rückt ringsum ein, der Grund der Mail reicht bis an die
    /// Kante — auch wenn die Mail ihre Abstände auf 0 setzt.
    #[test]
    fn margin_indents_the_content_and_the_background_stays_at_the_edge() {
        let html = r#"<html><head><style>html, body { margin: 0; padding: 0; }</style></head>
            <body style="background:#00ff00"><div style="height:40px;background:#ff0000"></div></body></html>"#;
        let (_, rendering) = render_with_margin(html, 300.0, MARGIN);
        let green = [0, 255, 0, 255];
        let red = [255, 0, 0, 255];
        assert_eq!(rendering.width, 300.0);
        assert_eq!(rendering.height, 40.0 + 2.0 * MARGIN);
        assert_eq!(pixel(&rendering, 0, 0), green);
        assert_eq!(pixel(&rendering, 15, 16), green);
        assert_eq!(pixel(&rendering, 16, 15), green);
        assert_eq!(pixel(&rendering, 16, 16), red);
        assert_eq!(pixel(&rendering, 283, 55), red);
        assert_eq!(pixel(&rendering, 284, 55), green);
        assert_eq!(pixel(&rendering, 150, 56), green);
        assert_eq!(pixel(&rendering, 299, 71), green);
    }

    /// Ein Abstand ist nie der Grund für waagerechtes Rollen: Eine Mail mit
    /// fester Breite, die ohne Abstand passt, passt auch mit — er wird
    /// kleiner. Passt sie ohnehin nicht, rollt sie wie vorher.
    #[test]
    fn margin_causes_no_horizontal_scrolling() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        for (column, width, left) in [
            (700.0, 700.0, 16),
            (632.0, 632.0, 16),
            (616.0, 616.0, 8),
            (601.0, 601.0, 0),
            (590.0, 600.0, 0),
        ] {
            // Oben bleibt der volle Abstand, auch wenn es seitlich eng wird.
            let (_, rendering) = render_with_margin(html, column, MARGIN);
            assert_eq!(rendering.width, width, "Spalte {column}");
            assert_eq!(first_red(&rendering), Some((left, 16)), "Spalte {column}");
        }
    }

    /// Wird das Fenster wieder breit, kommt der volle Abstand zurück.
    #[test]
    fn margin_grows_back_with_the_column() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        let request = |width| RenderRequest {
            html: Arc::from(html),
            width,
            scale: 1.0,
            images: HashMap::new(),
            dark: false,
            margin: MARGIN,
            default_font: DefaultFont::default(),
        };
        let mut page = Page::new(&request(610.0));
        assert_eq!(first_red(&page.render(&request(610.0))), Some((5, 16)));
        assert_eq!(first_red(&page.render(&request(800.0))), Some((16, 16)));
        assert!(!page.fits(&RenderRequest {
            margin: 0.0,
            ..request(800.0)
        }));
    }
}
