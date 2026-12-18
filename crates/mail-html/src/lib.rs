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

mod auswahl;
mod hinting;
mod vorgabeschrift;

pub use vorgabeschrift::{Gattung, Vorgabeschrift};
mod zeilenhoehe;

pub use auswahl::{Auswahlschritt, Ort, Verweis};
/// Worauf die Oberfläche bei jeder Anfrage an den [`Zeichner`] wartet.
pub use futures_channel::oneshot::Receiver as Empfang;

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
pub const KACHELHOEHE: u32 = 1024;

/// Mehr zeichnen wir nicht. Was darüber hinausgeht, ist keine Mail mehr,
/// sondern ein Angriff auf den Speicher.
pub const HOECHSTE_HOEHE: u32 = 60_000;

/// Abstand der Mail zum Rand der Lesespalte, ringsum, in logischen Punkten —
/// wie der Webmailer (`p-4` um den Rahmen der Mail). Ohne ihn klebt die
/// Mail oben und links an der Kante der Spalte.
pub const RAND: f32 = 16.0;

/// Was die Oberfläche zum Zeichnen mitgibt.
#[derive(Clone)]
pub struct Auftrag {
    /// Bereinigtes HTML aus dem Kern.
    pub html: Arc<str>,
    /// Breite der Spalte in logischen Punkten.
    pub breite: f32,
    /// Bildschirm-Skalierung (1.0, 1.5, 2.0 …).
    pub skala: f32,
    /// Bilder, die gezeigt werden DÜRFEN, nach ihrer Adresse im HTML
    /// (`cid:logo@x` oder `https://…`). Alles andere bleibt leer.
    pub bilder: HashMap<String, Arc<Vec<u8>>>,
    /// Die Oberfläche ist dunkel. Gezeichnet wird trotzdem nur dann dunkel,
    /// wenn die Mail selbst eine dunkle Fassung mitbringt
    /// ([`kuendigt_dunkel_an`]); sonst bleibt sie hell, auf ihrem eigenen
    /// weissen Papier — so, wie sie geschrieben wurde.
    pub dunkel: bool,
    /// Abstand ringsum in logischen Punkten ([`RAND`] in der Leseansicht,
    /// 0 für eine Vorschau, die selbst einen Rahmen hat). Der Grund der
    /// Mail reicht trotzdem bis an die Kanten; nur ihr Inhalt rückt ein.
    /// Passt die Mail mit dem vollen Abstand nicht in die Spalte, wird er
    /// links und rechts kleiner, bis sie passt ([`Seite::rand_einpassen`]) — ein Abstand soll
    /// nie der Grund für waagerechtes Rollen sein.
    pub rand: f32,
    /// Die Schrift für Mails, die keine nennen (Einstellung, #11585).
    pub vorgabeschrift: Vorgabeschrift,
}

/// Ein Streifen fertiger Pixel.
#[derive(Clone)]
pub struct Kachel {
    /// Oberkante in Bildpunkten (nicht logisch).
    pub oben: u32,
    pub breite: u32,
    pub hoehe: u32,
    /// RGBA, 8 Bit je Kanal, deckend (der Grund ist gefüllt: weiss, oder
    /// [`DUNKLER_GRUND`] in der dunklen Fassung).
    pub rgba: Vec<u8>,
}

/// Das Ergebnis: Pixel, Masse und was gefehlt hat.
#[derive(Clone)]
pub struct Darstellung {
    /// Logische Höhe des ganzen Dokuments.
    pub hoehe: f32,
    /// Logische Breite, für die gezeichnet wurde.
    pub breite: f32,
    pub skala: f32,
    pub kacheln: Vec<Kachel>,
    /// Adressen, die das Dokument laden wollte und nicht bekam — in der
    /// Reihenfolge der Anfrage, ohne Doppelte. Daraus weiss die Oberfläche,
    /// welche `cid:`-Bilder sie nachreichen kann und ob es fremde gibt.
    pub fehlende: Vec<String>,
    /// Wie lange Zerlegen (falls nötig), Layout und Rastern gedauert haben.
    pub dauer: Duration,
    /// In der dunklen Fassung der Mail gezeichnet. Falsch heisst: hell, auf
    /// weissem Grund — auch wenn `Auftrag::dunkel` gesetzt war.
    pub dunkel: bool,
}

/// Neu gerasterte Kacheln nach einer Änderung der Auswahl — nur die, in
/// denen sich etwas geändert haben kann. Die Oberfläche ersetzt ihre
/// Kacheln mit derselben Oberkante.
#[derive(Clone)]
pub struct Auffrischung {
    pub skala: f32,
    pub kacheln: Vec<Kachel>,
    /// Danach ist Text markiert.
    pub auswahl: bool,
}

/// Der Grund der dunklen Fassung: der Hintergrund der dunklen Lesespalte.
/// Eine Mail mit eigenen Dunkel-Regeln setzt meist eigene Flächen darüber;
/// wo sie es nicht tut, soll sie nahtlos in der Spalte stehen.
pub const DUNKLER_GRUND: [u8; 3] = [0x1b, 0x1c, 0x1f];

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
pub fn kuendigt_dunkel_an(html: &str) -> bool {
    let flach: String = html
        .chars()
        .filter(|zeichen| !zeichen.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    flach
        .match_indices("color-scheme")
        .any(|(stelle, treffer)| {
            // Bis zum Ende der Angabe: `;`, `}`, `)` oder `>`. `)` beendet die
            // Media-Query, `"` NICHT — bei `<meta … content="light dark">`
            // steht der Wert erst nach dem nächsten Anführungszeichen.
            flach[stelle + treffer.len()..]
                .split([';', '}', ')', '>'])
                .next()
                .is_some_and(|wert| wert.len() <= 80 && wert.contains("dark"))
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
pub struct Zeichner {
    befehle: mpsc::Sender<Befehl>,
}

enum Befehl {
    Zeichnen {
        schluessel: String,
        auftrag: Auftrag,
        antwort: oneshot::Sender<Darstellung>,
    },
    VerweisBei {
        schluessel: String,
        x: f32,
        y: f32,
        antwort: oneshot::Sender<Option<Verweis>>,
    },
    Ort {
        schluessel: String,
        x: f32,
        y: f32,
        antwort: oneshot::Sender<Ort>,
    },
    Auswaehlen {
        schluessel: String,
        schritt: Auswahlschritt,
        antwort: oneshot::Sender<Option<Auffrischung>>,
    },
    AuswahlText {
        schluessel: String,
        antwort: oneshot::Sender<Option<String>>,
    },
    Vergessen {
        schluessel: String,
    },
}

/// So viele Dokumente bleiben gelayoutet liegen. Ein Gespräch hat selten
/// mehr offene HTML-Nachrichten; was darüber geht, wird neu zerlegt.
const VORRAT: usize = 16;

impl Zeichner {
    pub fn starten() -> Self {
        let (befehle, eingang) = mpsc::channel();
        std::thread::Builder::new()
            .name("mail-html".to_owned())
            .spawn(move || arbeiten(eingang))
            .expect("Faden für die Mailansicht");
        Self { befehle }
    }

    /// Zeichnet eine Nachricht. `schluessel` ist die Nachrichtenkennung;
    /// unter ihr bleibt das Dokument für Treffer und neue Breiten liegen.
    ///
    /// Kommen mehrere Aufträge für denselben Schlüssel schneller, als
    /// gezeichnet wird (Fenster wird gezogen), zählt nur der letzte; die
    /// Antwort der übersprungenen bricht ab (`Canceled`).
    pub fn zeichnen(&self, schluessel: String, auftrag: Auftrag) -> oneshot::Receiver<Darstellung> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::Zeichnen {
            schluessel,
            auftrag,
            antwort,
        });
        empfang
    }

    /// Das Ziel eines Verweises an einer Stelle (logische Punkte, bezogen
    /// auf die linke obere Ecke der Darstellung) — oder nichts.
    pub fn verweis_bei(
        &self,
        schluessel: String,
        x: f32,
        y: f32,
    ) -> oneshot::Receiver<Option<Verweis>> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::VerweisBei {
            schluessel,
            x,
            y,
            antwort,
        });
        empfang
    }

    /// Was unter dem Mauszeiger liegt. Kommen Anfragen schneller, als der
    /// Faden sie abarbeitet, gilt nur die letzte; die übrigen brechen ab.
    pub fn ort(&self, schluessel: String, x: f32, y: f32) -> oneshot::Receiver<Ort> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::Ort {
            schluessel,
            x,
            y,
            antwort,
        });
        empfang
    }

    /// Markieren mit der Maus. Die Antwort trägt die Kacheln, die neu
    /// gerastert wurden (nichts, wenn das Dokument nicht da ist). Beim
    /// Ziehen zählt nur der letzte von mehreren wartenden Schritten.
    pub fn auswaehlen(
        &self,
        schluessel: String,
        schritt: Auswahlschritt,
    ) -> oneshot::Receiver<Option<Auffrischung>> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::Auswaehlen {
            schluessel,
            schritt,
            antwort,
        });
        empfang
    }

    /// Der markierte Text, Absätze auf eigenen Zeilen.
    pub fn auswahl_text(&self, schluessel: String) -> oneshot::Receiver<Option<String>> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::AuswahlText {
            schluessel,
            antwort,
        });
        empfang
    }

    /// Das Dokument freigeben, etwa wenn das Gespräch geschlossen wird.
    pub fn vergessen(&self, schluessel: String) {
        let _ = self.befehle.send(Befehl::Vergessen { schluessel });
    }
}

fn arbeiten(eingang: mpsc::Receiver<Befehl>) {
    let mut seiten: HashMap<String, Seite> = HashMap::new();
    let mut zaehler: u64 = 0;
    while let Ok(erster) = eingang.recv() {
        // Alles abholen, was inzwischen wartet, und überholte Aufträge
        // fallen lassen: Beim Ziehen am Fenster kommen Dutzende Breiten
        // hintereinander, gezeichnet werden muss nur die letzte.
        let mut stapel = vec![erster];
        while let Ok(weiterer) = eingang.try_recv() {
            stapel.push(weiterer);
        }
        // Je Art und Schlüssel die letzte Stelle: Zeichnen, Mauszeiger-Ort
        // und Ziehen der Auswahl überholen sich selbst.
        let mut letzter_auftrag: HashMap<(u8, String), usize> = HashMap::new();
        for (stelle, befehl) in stapel.iter().enumerate() {
            if let Some(art) = befehl.ueberholbar() {
                letzter_auftrag.insert(art, stelle);
            }
        }
        let ueberholt = |befehl: &Befehl, stelle: usize| {
            befehl
                .ueberholbar()
                .is_some_and(|art| letzter_auftrag.get(&art) != Some(&stelle))
        };
        for (stelle, befehl) in stapel.into_iter().enumerate() {
            if ueberholt(&befehl, stelle) {
                continue;
            }
            match befehl {
                Befehl::Zeichnen {
                    schluessel,
                    auftrag,
                    antwort,
                } => {
                    if antwort.is_canceled() {
                        continue;
                    }
                    zaehler += 1;
                    let beginn = Instant::now();
                    let seite = match seiten.remove(&schluessel) {
                        Some(seite) if seite.passt(&auftrag) => seite,
                        _ => Seite::neu(&auftrag),
                    };
                    let mut seite = seite;
                    seite.zuletzt = zaehler;
                    let mut darstellung = seite.darstellen(&auftrag);
                    darstellung.dauer = beginn.elapsed();
                    seiten.insert(schluessel, seite);
                    if seiten.len() > VORRAT
                        && let Some(aeltester) = seiten
                            .iter()
                            .min_by_key(|(_, seite)| seite.zuletzt)
                            .map(|(schluessel, _)| schluessel.clone())
                    {
                        seiten.remove(&aeltester);
                    }
                    let _ = antwort.send(darstellung);
                }
                Befehl::VerweisBei {
                    schluessel,
                    x,
                    y,
                    antwort,
                } => {
                    let ziel = seiten
                        .get(&schluessel)
                        .and_then(|seite| auswahl::verweis_bei(&seite.dokument, x, y));
                    let _ = antwort.send(ziel);
                }
                Befehl::Ort {
                    schluessel,
                    x,
                    y,
                    antwort,
                } => {
                    let ort = seiten
                        .get(&schluessel)
                        .map(|seite| auswahl::ort(&seite.dokument, x, y))
                        .unwrap_or_default();
                    let _ = antwort.send(ort);
                }
                Befehl::Auswaehlen {
                    schluessel,
                    schritt,
                    antwort,
                } => {
                    let auffrischung = seiten
                        .get_mut(&schluessel)
                        .map(|seite| seite.auswaehlen(schritt));
                    let _ = antwort.send(auffrischung);
                }
                Befehl::AuswahlText {
                    schluessel,
                    antwort,
                } => {
                    let text = seiten
                        .get(&schluessel)
                        .and_then(|seite| auswahl::text(&seite.dokument));
                    let _ = antwort.send(text);
                }
                Befehl::Vergessen { schluessel } => {
                    seiten.remove(&schluessel);
                }
            }
        }
    }
}

impl Befehl {
    /// Art und Schlüssel eines Befehls, der von einem späteren gleicher Art
    /// überholt wird. Ein übersprungener bricht seine Antwort ab.
    fn ueberholbar(&self) -> Option<(u8, String)> {
        match self {
            Befehl::Zeichnen { schluessel, .. } => Some((0, schluessel.clone())),
            Befehl::Ort { schluessel, .. } => Some((1, schluessel.clone())),
            Befehl::Auswaehlen {
                schluessel,
                schritt: Auswahlschritt::Erweitern { .. },
                ..
            } => Some((2, schluessel.clone())),
            _ => None,
        }
    }
}

/// Der Abstand, mit dem eine [`Seite`] gebaut wird: oben und unten der
/// gewünschte, links und rechts der eingepasste ([`Seite::rand_einpassen`]).
#[derive(Clone, Copy)]
struct Abstand {
    gewuenscht: f32,
    seitlich: f32,
}

/// Was die Oberfläche für eine Seite wünscht ([`Auftrag::dunkel`],
/// [`Auftrag::vorgabeschrift`]).
struct Wunsch {
    dunkel: bool,
    vorgabeschrift: Vorgabeschrift,
    /// Ohne das Blatt [`umbruch`]: Ein Wort bricht dann nur, wo ein Browser
    /// es bräche. Nur zum Messen ([`Seite::mindestbreiten`]).
    ganze_woerter: bool,
}

/// Ein zerlegtes, gelayoutetes Dokument samt dem, woraus es entstand.
struct Seite {
    dokument: BaseDocument,
    html: Arc<str>,
    bilder: HashMap<String, Arc<Vec<u8>>>,
    breite_px: u32,
    skala: f32,
    /// In der dunklen Fassung gebaut (Wunsch der Oberfläche UND Angebot
    /// der Mail).
    dunkel: bool,
    /// Was die Oberfläche wollte — ändert es sich, wird neu gebaut.
    dunkel_gewuenscht: bool,
    /// Der Abstand links und rechts, mit dem gebaut wurde: der gewünschte,
    /// oder weniger, wenn die Mail sonst nicht in die Spalte passt. Oben
    /// und unten gilt immer der gewünschte.
    rand: f32,
    /// Was die Oberfläche wollte ([`Auftrag::rand`]).
    rand_gewuenscht: f32,
    /// Die Schrift für Mails ohne Schriftangabe ([`Auftrag::vorgabeschrift`]).
    vorgabeschrift: Vorgabeschrift,
    fehlende: Vec<String>,
    /// Höhe der letzten Darstellung in Bildpunkten (0: noch keine).
    hoehe_px: u32,
    /// Breite der letzten Darstellung in Bildpunkten: die Spalte, oder mehr,
    /// wenn die Mail breiter ist (0: noch keine).
    zeichen_px: u32,
    zuletzt: u64,
    /// Was die Prüfungen (`tabellen_pruefen`, `hoehen_pruefen`,
    /// `breiten_pruefen`) haben markieren lassen. Ein markiertes Dokument
    /// taugt nicht zum Prüfen (die Markierung überdeckt, was die Mail
    /// will), deshalb wird es bei neuer Breite frisch gebaut.
    markiert: Vec<Markierung>,
}

impl Seite {
    fn neu(auftrag: &Auftrag) -> Self {
        let skala = skala(auftrag.skala);
        let rand = randbreite(auftrag.rand);
        let mut seite = Self::bauen(
            auftrag.html.clone(),
            auftrag.bilder.clone(),
            breite_px(auftrag.breite, skala),
            skala,
            Wunsch {
                dunkel: auftrag.dunkel,
                vorgabeschrift: auftrag.vorgabeschrift.clone(),
                ganze_woerter: false,
            },
            Vec::new(),
            Abstand {
                gewuenscht: rand,
                seitlich: rand,
            },
        );
        seite.retten();
        seite.rand_einpassen();
        seite
    }

    /// Dasselbe Dokument frisch gebaut und geprüft, mit anderem Abstand.
    fn mit_rand(&self, rand: f32) -> Self {
        let mut neu = Self::bauen(
            self.html.clone(),
            self.bilder.clone(),
            self.breite_px,
            self.skala,
            self.wunsch(),
            Vec::new(),
            Abstand {
                gewuenscht: self.rand_gewuenscht,
                seitlich: rand,
            },
        );
        neu.retten();
        neu.zuletzt = self.zuletzt;
        neu
    }

    /// Wie breit die Mail samt Abstand links UND rechts ist. Das
    /// `scroll_width` der Wurzel taugt dafür nicht allein: Es ist nie kleiner
    /// als die Spalte und zählt den rechten Innenabstand nicht mit — eine
    /// Mail, die in ihn hineinragt, stünde rechts an der Kante. Deshalb die
    /// rechte Kante der Kinder (`body`) und der rechte Abstand dazu.
    fn noetige_breite(&self) -> f32 {
        let wurzel = self.dokument.root_element();
        let kinder = wurzel
            .children
            .iter()
            .filter_map(|&kind| self.dokument.get_node(kind))
            .filter(|kind| kind.is_element())
            .map(|kind| kind.absolute_position(0.0, 0.0).x + kind.scroll_width())
            .fold(0.0, f32::max);
        (kinder + self.rand).max(wurzel.scroll_width())
    }

    /// Breiter als die Spalte (ein Punkt Spielraum wie [`zeichenbreite`]).
    fn zu_breit(&self) -> bool {
        self.noetige_breite() > self.breite_px as f32 / self.skala + 1.0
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
    fn rand_einpassen(&mut self) {
        if self.rand != self.rand_gewuenscht {
            *self = self.mit_rand(self.rand_gewuenscht);
        }
        if self.rand == 0.0 || !self.zu_breit() {
            return;
        }
        // Um so viel ist die Mail mit vollem Abstand zu breit; links und
        // rechts je die Hälfte weniger.
        let spalte = self.breite_px as f32 / self.skala;
        let ueber = self.noetige_breite() - spalte;
        let ohne = self.mit_rand(0.0);
        if ohne.zu_breit() {
            *self = ohne;
            return;
        }
        let rand = (self.rand - (ueber / 2.0).ceil()).clamp(0.0, self.rand_gewuenscht);
        if rand < 1.0 {
            *self = ohne;
            return;
        }
        let mit = self.mit_rand(rand);
        *self = if mit.zu_breit() { ohne } else { mit };
    }

    /// Ein frisches Dokument, auf Wunsch schon VOR dem ersten Layout
    /// markiert. Vorher, weil Blitz eine Tabelle, die einmal als Tabelle
    /// ausgelegt ist, nicht sauber in Blöcke umbaut (im Debug-Bau prüft es
    /// das selbst: „layout_parent … does not point at its layout container“).
    fn bauen(
        html: Arc<str>,
        bilder: HashMap<String, Arc<Vec<u8>>>,
        breite_px: u32,
        skala: f32,
        wunsch: Wunsch,
        markiert: Vec<Markierung>,
        abstand: Abstand,
    ) -> Self {
        let Wunsch {
            dunkel: dunkel_gewuenscht,
            vorgabeschrift: vorgabe,
            ganze_woerter,
        } = wunsch;
        let Abstand {
            gewuenscht: rand_gewuenscht,
            seitlich: rand,
        } = abstand;
        let dunkel = dunkel_gewuenscht && kuendigt_dunkel_an(&html);
        let anbieter = Arc::new(OhneNetz::neu(&bilder));
        let mut blaetter = vec![
            UserAgentStylesheet::default_sheet(),
            vorgabeschrift::blatt(&vorgabe),
            tabellenhilfe().clone(),
            ausrichtung().clone(),
            dunkle_vorgaben().clone(),
            linien().clone(),
        ];
        if !ganze_woerter {
            blaetter.push(umbruch().clone());
        }
        if rand_gewuenscht > 0.0 {
            blaetter.push(randblatt(rand_gewuenscht, rand));
        }
        let konfiguration = DocumentConfig {
            viewport: Some(Viewport::new(
                breite_px,
                KACHELHOEHE,
                skala,
                farbschema(dunkel),
            )),
            // Relative Adressen dürfen nirgendwohin auflösen, was es gibt.
            base_url: Some("about:blank".to_owned()),
            net_provider: Some(anbieter.clone() as Arc<dyn NetProvider>),
            font_ctx: Some(schriften()),
            ua_stylesheets: blaetter,
            ..DocumentConfig::default()
        };

        let mut dokument = als_html_zerlegen(&html, konfiguration);
        grundfarben_ausschreiben(&mut dokument);
        platzhalter_markieren(&mut dokument, &bilder);
        if !markiert.is_empty() {
            let mut aenderung = dokument.mutate();
            for (knoten, merkmal, wert) in &markiert {
                aenderung.set_attribute(*knoten, merkmalname(merkmal), wert);
            }
        }
        // Der Anbieter antwortet sofort; die Antworten liegen danach in der
        // Warteschlange des Dokuments, und `resolve` arbeitet sie ab.
        // Zeilenhöhen wie in Thunderbird: Dafür reichen die Stile (Schrift
        // und Grösse je Element); das Layout danach rechnet schon damit.
        dokument.resolve_stylist(0.0);
        // Schrift wie in Thunderbird: Listen ohne Gattung enden serifenlos.
        // Die Zeilenhöhe hängt an der Schrift, also vorher neu berechnen.
        if vorgabeschrift::gattung_nachtragen(&mut dokument, &vorgabe) {
            dokument.resolve_stylist(0.0);
        }
        zeilenhoehe::wie_gecko_setzen(&mut dokument, skala);
        dokument.resolve_at_time_origin();
        Self {
            dokument,
            html,
            bilder,
            breite_px,
            skala,
            dunkel,
            dunkel_gewuenscht,
            rand,
            rand_gewuenscht,
            vorgabeschrift: vorgabe,
            fehlende: anbieter.fehlende(),
            hoehe_px: 0,
            zeichen_px: 0,
            zuletzt: 0,
            markiert,
        }
    }

    /// Was die Oberfläche wollte, für einen Neubau.
    fn wunsch(&self) -> Wunsch {
        Wunsch {
            dunkel: self.dunkel_gewuenscht,
            vorgabeschrift: self.vorgabeschrift.clone(),
            ganze_woerter: false,
        }
    }

    /// Dasselbe HTML mit denselben Bildern: dann reicht neu auslegen.
    fn passt(&self, auftrag: &Auftrag) -> bool {
        (Arc::ptr_eq(&self.html, &auftrag.html) || *self.html == *auftrag.html)
            && bildschluessel(&self.bilder) == bildschluessel(&auftrag.bilder)
            && self.dunkel_gewuenscht == auftrag.dunkel
            && self.rand_gewuenscht == randbreite(auftrag.rand)
            && self.vorgabeschrift == auftrag.vorgabeschrift
    }

    /// Prüft das (unmarkierte) Dokument und baut es, falls nötig, markiert
    /// neu. Dieselbe HTML-Zerlegung ergibt dieselben Knotennummern; das
    /// wird trotzdem am Namen jedes markierten Knotens nachgeprüft.
    ///
    /// Zuerst, was die Stile schon sagen; danach, was erst das fertige
    /// Layout zeigt: Tabellen, deren Inhalt breiter ist als sie selbst. Eine
    /// gewachsene innere Tabelle kann die äussere sprengen — deshalb in
    /// Runden, höchstens drei.
    fn retten(&mut self) {
        debug_assert!(self.markiert.is_empty());
        let mut markieren = tabellen_pruefen(&self.dokument);
        markieren.extend(hoehen_pruefen(&self.dokument));
        let mindest = self.mindestbreiten(&markieren);
        markieren.extend(breiten_pruefen(&self.dokument, &mindest));
        if !markieren.is_empty() && !self.markiert_bauen(markieren) {
            return;
        }
        for _ in 0..3 {
            let mut mehr = ueberlauf_pruefen(&self.dokument);
            mehr.extend(umfluss_pruefen(&self.dokument));
            if mehr.is_empty() {
                break;
            }
            let mut alle = self.markiert.clone();
            alle.extend(mehr);
            if !self.markiert_bauen(alle) {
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
    fn mindestbreiten(&self, markiert: &[Markierung]) -> HashMap<NodeId, Vec<f32>> {
        let tabellen = messtabellen(&self.dokument);
        if tabellen.is_empty() {
            return HashMap::new();
        }
        let mut markieren = markiert.to_vec();
        for &tabelle in &tabellen {
            markieren.push((
                tabelle,
                "style",
                stil_mit(
                    &self.dokument,
                    tabelle,
                    "width: 1px !important; min-width: 0 !important",
                ),
            ));
            for zelle in tabellenraster(&self.dokument, tabelle).iter().flatten() {
                if zelle.breite != Zellbreite::Keine {
                    markieren.push((
                        zelle.knoten,
                        "style",
                        stil_mit(&self.dokument, zelle.knoten, "width: auto !important"),
                    ));
                }
            }
        }
        let messung = Self::bauen(
            self.html.clone(),
            self.bilder.clone(),
            self.breite_px,
            self.skala,
            Wunsch {
                ganze_woerter: true,
                ..self.wunsch()
            },
            markieren,
            Abstand {
                gewuenscht: self.rand_gewuenscht,
                seitlich: self.rand,
            },
        );
        let platz = self.breite_px as f32 / self.skala - 2.0 * self.rand;
        let mut alle: HashMap<NodeId, Vec<f32>> = HashMap::new();
        // Zelle → was die gemessenen Tabellen darin mindestens brauchen.
        let mut innen: HashMap<NodeId, f32> = HashMap::new();
        // Rückwärts in Dokumentreihenfolge: innere Tabellen vor äusseren.
        for tabelle in tabellen.into_iter().rev() {
            let mut breiten: Vec<f32> = Vec::new();
            // Das Raster aus dem eigenen Dokument: Im Messdokument sind die
            // Breiten der Zellen überdeckt, die Knoten dieselben.
            for zelle in tabellenraster(&self.dokument, tabelle)
                .iter()
                .flatten()
                .filter(|zelle| zelle.spanne == 1)
            {
                if breiten.len() <= zelle.spalte {
                    breiten.resize(zelle.spalte + 1, 0.0);
                }
                let gemessen = messung
                    .dokument
                    .get_node(zelle.knoten)
                    .map_or(0.0, |knoten| knoten.unrounded_layout().size.width);
                let noetig = gemessen.max(innen.get(&zelle.knoten).copied().unwrap_or(0.0));
                // Aufgerundet: Ein Hundertstel zu wenig, und der letzte
                // Buchstabe steht allein.
                breiten[zelle.spalte] = breiten[zelle.spalte].max(noetig.ceil());
            }
            // Den Bedarf an jede Zelle weiterreichen, in der die Tabelle
            // steht, samt Polster und Rahmen auf dem Weg dorthin.
            let mut bedarf: f32 = breiten.iter().sum();
            let mut knoten = Some(tabelle);
            while let Some(aktuell) = knoten.and_then(|knoten| messung.dokument.get_node(knoten)) {
                let layout = aktuell.unrounded_layout();
                bedarf += layout.padding.left
                    + layout.padding.right
                    + layout.border.left
                    + layout.border.right;
                if matches!(
                    tagname(&messung.dokument, aktuell.id).as_deref(),
                    Some("td" | "th")
                ) {
                    let bisher = innen.entry(aktuell.id).or_default();
                    *bisher = bisher.max(bedarf);
                }
                knoten = aktuell.parent;
            }
            alle.insert(tabelle, breiten);
        }
        alle.retain(|_, breiten| breiten.iter().sum::<f32>() <= platz);
        alle
    }

    /// Baut das Dokument mit diesen Markierungen neu. Falsch, wenn die
    /// Knoten nicht mehr dieselben sind — dann bleibt alles, wie es war.
    fn markiert_bauen(&mut self, markieren: Vec<Markierung>) -> bool {
        let namen: Vec<Option<String>> = markieren
            .iter()
            .map(|(knoten, _, _)| tagname(&self.dokument, *knoten))
            .collect();
        let zuletzt = self.zuletzt;
        let neu = Self::bauen(
            self.html.clone(),
            self.bilder.clone(),
            self.breite_px,
            self.skala,
            self.wunsch(),
            markieren.clone(),
            Abstand {
                gewuenscht: self.rand_gewuenscht,
                seitlich: self.rand,
            },
        );
        let gleich = markieren
            .iter()
            .zip(&namen)
            .all(|((knoten, _, _), name)| tagname(&neu.dokument, *knoten) == *name);
        if gleich {
            *self = neu;
            self.zuletzt = zuletzt;
        }
        gleich
    }

    fn darstellen(&mut self, auftrag: &Auftrag) -> Darstellung {
        let beginn = Instant::now();
        let skala = skala(auftrag.skala);
        let breite_px = breite_px(auftrag.breite, skala);
        if breite_px != self.breite_px || skala != self.skala {
            if self.markiert.is_empty() {
                self.dokument.set_viewport(Viewport::new(
                    breite_px,
                    KACHELHOEHE,
                    skala,
                    farbschema(self.dunkel),
                ));
                self.breite_px = breite_px;
                self.skala = skala;
                self.dokument
                    .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
                self.dokument.resolve_at_frame_time();
            } else {
                // Mit der Breite wechseln die Media-Queries — was eben zu
                // retten war, ist es vielleicht nicht mehr. Frisch prüfen.
                let zuletzt = self.zuletzt;
                *self = Self::bauen(
                    self.html.clone(),
                    self.bilder.clone(),
                    breite_px,
                    skala,
                    self.wunsch(),
                    Vec::new(),
                    Abstand {
                        gewuenscht: self.rand_gewuenscht,
                        seitlich: self.rand_gewuenscht,
                    },
                );
                self.zuletzt = zuletzt;
            }
            if self.markiert.is_empty() {
                self.retten();
            }
            self.rand_einpassen();
        }
        self.dokument
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        self.dokument.resolve_at_frame_time();

        let inhalt = self
            .dokument
            .root_element()
            .final_layout()
            .size
            .height
            .max(1.0);
        let hoehe_px = ((inhalt * skala).ceil() as u32).clamp(1, HOECHSTE_HOEHE);
        let zeichen_px = zeichenbreite(&self.dokument, breite_px, skala);

        self.hoehe_px = hoehe_px;
        self.zeichen_px = zeichen_px;
        let mut kacheln = Vec::new();
        let mut oben = 0;
        while oben < hoehe_px {
            let hoehe = KACHELHOEHE.min(hoehe_px - oben);
            kacheln.push(kachel(
                &mut self.dokument,
                zeichen_px,
                oben,
                hoehe,
                skala,
                self.dunkel,
            ));
            oben += hoehe;
        }
        self.dokument
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });

        Darstellung {
            hoehe: hoehe_px as f32 / skala,
            breite: zeichen_px as f32 / skala,
            skala,
            kacheln,
            fehlende: self.fehlende.clone(),
            dauer: beginn.elapsed(),
            dunkel: self.dunkel,
        }
    }
}

impl Seite {
    /// Ein Schritt des Markierens; neu gerastert werden die Kacheln, die die
    /// Auswahl vorher oder nachher berührt.
    fn auswaehlen(&mut self, schritt: Auswahlschritt) -> Auffrischung {
        let vorher = auswahl::bereich(&self.dokument);
        let geaendert = auswahl::schritt(&mut self.dokument, schritt);
        let nachher = auswahl::bereich(&self.dokument);
        let mut kacheln = Vec::new();
        let bereich = match (vorher, nachher) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
        if geaendert && let Some((oben, unten)) = bereich {
            let oben_px = (oben * self.skala).floor().max(0.0) as u32;
            let unten_px = (unten * self.skala).ceil().max(0.0) as u32;
            let mut kachel_oben = 0;
            while kachel_oben < self.hoehe_px {
                let hoehe = KACHELHOEHE.min(self.hoehe_px - kachel_oben);
                if kachel_oben <= unten_px && oben_px < kachel_oben + hoehe {
                    kacheln.push(kachel(
                        &mut self.dokument,
                        self.zeichen_px,
                        kachel_oben,
                        hoehe,
                        self.skala,
                        self.dunkel,
                    ));
                }
                kachel_oben += hoehe;
            }
            self.dokument
                .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        }
        Auffrischung {
            skala: self.skala,
            kacheln,
            auswahl: self.dokument.has_text_selection(),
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
fn tabellen_pruefen(dokument: &BaseDocument) -> Vec<Markierung> {
    let kinder = |knoten: NodeId| {
        dokument
            .get_node(knoten)
            .map(|knoten| knoten.children.to_vec())
            .unwrap_or_default()
    };
    let mut tabellen = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "table", &mut tabellen);
    let mut markieren = Vec::new();
    for tabelle in tabellen {
        // Bei `border-collapse: collapse` zeichnet Blitz (0.3.0-beta.7) den
        // linken Rahmen der Tabelle nicht und die Rahmen der Zellen gar
        // nicht; Mailchimp setzt es für jede Tabelle (#11530). Getrennt und
        // ohne Abstand stehen alle Rahmen da. Wo zwei Zellen aneinander
        // Rahmen haben, liegen sie nebeneinander statt übereinander — näher
        // am Browser als gar keiner.
        let zusammen = dokument
            .get_node(tabelle)
            .and_then(|knoten| knoten.primary_styles())
            .is_some_and(|stil| {
                stil.clone_border_collapse() == style::computed_values::border_collapse::T::Collapse
            });
        if zusammen {
            markieren.push((tabelle, GETRENNT, String::new()));
        }
        let mut gruppen = Vec::new();
        let mut zeilen = Vec::new();
        for kind in kinder(tabelle) {
            match tagname(dokument, kind).as_deref() {
                Some("tr") => zeilen.push(kind),
                Some("thead" | "tbody" | "tfoot") => {
                    gruppen.push(kind);
                    zeilen.extend(
                        kinder(kind)
                            .into_iter()
                            .filter(|enkel| tagname(dokument, *enkel).as_deref() == Some("tr")),
                    );
                }
                _ => {}
            }
        }
        let mut sichtbar = 0;
        let mut verloren = Vec::new();
        for &zeile in &zeilen {
            for zelle in kinder(zeile) {
                if !matches!(tagname(dokument, zelle).as_deref(), Some("td" | "th")) {
                    continue;
                }
                let Some(anzeige) = dokument
                    .get_node(zelle)
                    .and_then(|knoten| knoten.primary_styles().map(|stil| stil.clone_display()))
                else {
                    continue;
                };
                if anzeige == Display::None {
                    continue;
                }
                sichtbar += 1;
                if anzeige != Display::TableCell {
                    verloren.push(zelle);
                }
            }
        }
        if verloren.is_empty() {
            continue;
        }
        if verloren.len() == sichtbar {
            markieren.push((tabelle, STAPEL, String::new()));
            markieren.extend(
                gruppen
                    .iter()
                    .map(|&gruppe| (gruppe, STAPEL, String::new())),
            );
            markieren.extend(zeilen.iter().map(|&zeile| (zeile, STAPEL, String::new())));
        } else {
            markieren.extend(verloren.iter().map(|&zelle| (zelle, ZELLE, String::new())));
        }
    }
    markieren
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
fn als_html_zerlegen(html: &str, konfiguration: DocumentConfig) -> BaseDocument {
    use html5ever::tendril::TendrilSink;
    use html5ever::tree_builder::{QuirksMode, TreeBuilderOpts};
    let mut dokument = BaseDocument::new(konfiguration);
    {
        let mut aenderung = dokument.mutate();
        let senke = DocumentHtmlParser::new(&mut aenderung);
        let einstellungen = html5ever::ParseOpts {
            tree_builder: TreeBuilderOpts {
                scripting_enabled: false,
                drop_doctype: true,
                quirks_mode: QuirksMode::NoQuirks,
                ..TreeBuilderOpts::default()
            },
            ..html5ever::ParseOpts::default()
        };
        // Aus einem Byte-Slice zu lesen schlägt nicht fehl.
        let _ = html5ever::parse_document(senke, einstellungen)
            .from_utf8()
            .read_from(&mut html.as_bytes());
    }
    dokument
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
fn hoehen_pruefen(dokument: &BaseDocument) -> Vec<Markierung> {
    use style::values::computed::Size;
    let mut markieren = Vec::new();
    // (Knoten, steht die Höhe des Elternteils fest?)
    let mut offen = vec![(dokument.root_node().id, false)];
    while let Some((knoten, bestimmt)) = offen.pop() {
        let Some(aktuell) = dokument.get_node(knoten) else {
            continue;
        };
        let mut fuer_kinder = bestimmt;
        if aktuell.is_element() {
            fuer_kinder = match aktuell
                .primary_styles()
                .map(|stil| stil.get_position().height.clone())
            {
                Some(Size::LengthPercentage(wert)) if wert.0.has_percentage() => {
                    if !bestimmt {
                        markieren.push((knoten, HOEHE, String::new()));
                    }
                    bestimmt
                }
                Some(Size::LengthPercentage(_)) => true,
                _ => false,
            };
        }
        offen.extend(aktuell.children.iter().map(|&kind| (kind, fuer_kinder)));
    }
    markieren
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
fn breiten_pruefen(
    dokument: &BaseDocument,
    mindest: &HashMap<NodeId, Vec<f32>>,
) -> Vec<Markierung> {
    use style::computed_values::table_layout::T as Tabellenlayout;
    use style::values::computed::Size;
    let mut tabellen = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "table", &mut tabellen);
    let mut markieren = Vec::new();
    for tabelle in tabellen {
        let Some(stil) = dokument
            .get_node(tabelle)
            .and_then(|knoten| knoten.primary_styles())
        else {
            continue;
        };
        if stil.clone_table_layout() != Tabellenlayout::Auto {
            continue;
        }
        let eigene_breite = match stil.get_position().width {
            Size::LengthPercentage(_) => true,
            Size::Auto => false,
            _ => continue,
        };
        let raster = tabellenraster(dokument, tabelle);
        let Some(erste) = raster.first() else {
            continue;
        };
        let spalten = raster
            .iter()
            .flatten()
            .map(|zelle| zelle.spalte + zelle.spanne)
            .max()
            .unwrap_or(0);
        // Je Spalte: grösster Prozentwert, grösste feste Breite, und ob eine
        // Zelle mit Prozent den Umbruch verbietet.
        let mut prozent = vec![0.0f32; spalten];
        let mut laenge = vec![0.0f32; spalten];
        let mut gesperrt = vec![false; spalten];
        for zelle in raster.iter().flatten().filter(|zelle| zelle.spanne == 1) {
            match zelle.breite {
                Zellbreite::Prozent(anteil) => {
                    prozent[zelle.spalte] = prozent[zelle.spalte].max(anteil);
                    gesperrt[zelle.spalte] |= zelle.ohne_umbruch || anteil >= 1.0;
                }
                Zellbreite::Laenge(px) => laenge[zelle.spalte] = laenge[zelle.spalte].max(px),
                Zellbreite::Keine => {}
            }
        }
        // Prozente beziehen sich im Browser auf die Breite OHNE die Abstände
        // zwischen den Spalten; Taffy rechnet sie gegen die Breite samt
        // Abständen. Abgezogen wird wie in Blitz' festem Layout:
        // `calc(p% - p · Abstände)`.
        let abstaende = match stil.clone_border_collapse() {
            style::computed_values::border_collapse::T::Separate => {
                stil.clone_border_spacing().0.width.px() * spalten.saturating_sub(1) as f32
            }
            style::computed_values::border_collapse::T::Collapse => 0.0,
        };
        let erste_zelle = |spalte: usize| {
            erste
                .iter()
                .find(|zelle| zelle.spalte == spalte && zelle.spanne == 1)
        };

        let mindest = mindest
            .get(&tabelle)
            .filter(|breiten| breiten.len() == spalten);
        // Eine Spalte, die den ganzen Rest will, und sonst keine Prozente.
        let rest_spalte = prozent
            .iter()
            .position(|&anteil| anteil >= 1.0)
            .filter(|_| prozent.iter().filter(|&&anteil| anteil > 0.0).count() == 1);
        if let (true, Some(rest), Some(mindest)) = (eigene_breite, rest_spalte, mindest)
            && spalten > 1
            && (0..spalten).all(|spalte| erste_zelle(spalte).is_some())
        {
            let andere: f32 = mindest.iter().sum::<f32>() - mindest[rest];
            for zelle in erste {
                let breite = if zelle.spalte == rest {
                    format!(
                        "width: max({:.2}px, calc(100% - {:.2}px)) !important",
                        mindest[rest],
                        andere + abstaende
                    )
                } else {
                    festbreite(zelle, mindest[zelle.spalte])
                };
                markieren.push((
                    zelle.knoten,
                    "style",
                    stil_mit(dokument, zelle.knoten, &breite),
                ));
            }
            continue;
        }

        // Feste Spalten, die schmaler sind als ihr Inhalt.
        if let Some(mindest) = mindest {
            for zelle in erste.iter().filter(|zelle| zelle.spanne == 1) {
                let noetig = mindest[zelle.spalte];
                if matches!(zelle.breite, Zellbreite::Laenge(px) if px > 0.0 && px + zelle.zugabe + 0.5 < noetig)
                {
                    laenge[zelle.spalte] = laenge[zelle.spalte].max(noetig - zelle.zugabe);
                    markieren.push((
                        zelle.knoten,
                        "style",
                        stil_mit(dokument, zelle.knoten, &festbreite(zelle, noetig)),
                    ));
                }
            }
        }

        // Feste Spalten, die zusammen mehr wollen, als die Tabelle sich gibt.
        if let Some(mindest) = mindest
            && eigene_breite
            && prozent.iter().all(|&anteil| anteil == 0.0)
            && erste.len() == spalten
            && erste
                .iter()
                .all(|zelle| matches!(zelle.breite, Zellbreite::Laenge(px) if px > 0.0))
        {
            let wunsch: Vec<f32> = erste
                .iter()
                .map(|zelle| (laenge[zelle.spalte] + zelle.zugabe).max(mindest[zelle.spalte]))
                .collect();
            let summe: f32 = wunsch.iter().sum();
            let enge: f32 = mindest.iter().sum();
            let innen = zustehende_breite(dokument, tabelle) - abstaende;
            if innen > 0.0 && summe > innen + 0.5 && enge <= innen && summe > enge {
                let teil = (innen - enge) / (summe - enge);
                for (zelle, wunsch) in erste.iter().zip(&wunsch) {
                    let eng = mindest[zelle.spalte];
                    let anteil = (eng + (wunsch - eng) * teil) / innen;
                    let breite = prozentbreite(anteil, abstaende);
                    markieren.push((
                        zelle.knoten,
                        "style",
                        stil_mit(dokument, zelle.knoten, &breite),
                    ));
                }
                continue;
            }
        }

        if eigene_breite && prozent.iter().any(|&anteil| anteil > 0.0) {
            // Gehen die grössten Werte je Spalte über 100 %, zählt wie bisher
            // die erste Zeile allein, wenn sie für sich aufgeht.
            let summe: f32 = prozent.iter().sum();
            let anteile: Vec<(usize, f32)> = if summe <= 1.005 {
                prozent
                    .iter()
                    .enumerate()
                    .map(|(spalte, &anteil)| (spalte, anteil))
                    .collect()
            } else {
                let eigene: Vec<(usize, f32)> = erste
                    .iter()
                    .filter_map(|zelle| match zelle.breite {
                        Zellbreite::Prozent(anteil) => Some((zelle.spalte, anteil)),
                        _ => None,
                    })
                    .collect();
                if eigene.iter().map(|(_, anteil)| anteil).sum::<f32>() > 1.005 {
                    continue;
                }
                eigene
            };
            for (spalte, anteil) in anteile {
                if anteil <= 0.0 || gesperrt[spalte] {
                    continue;
                }
                let Some(zelle) = erste_zelle(spalte) else {
                    continue;
                };
                if matches!(zelle.breite, Zellbreite::Laenge(_)) {
                    continue;
                }
                markieren.push((
                    zelle.knoten,
                    "style",
                    stil_mit(dokument, zelle.knoten, &prozentbreite(anteil, abstaende)),
                ));
            }
        } else if !eigene_breite
            // Eine Tabelle mit `display:inline-block` (Knöpfe bei UPS) ist
            // keine Tabelle mehr; ihre Zellen haben nichts, wogegen sich
            // Prozente auflösen liessen.
            && stil.clone_display() == Display::Table
            && spalten > 0
            && prozent.iter().all(|&anteil| anteil == 0.0)
            && laenge.iter().all(|&px| px > 0.0)
            && erste.len() == spalten
            && erste.iter().all(|zelle| zelle.spanne == 1)
        {
            // Die Aussenbreite je Spalte: Inhalt plus Polster und Rahmen der
            // Zelle der ersten Zeile.
            let aussen: Vec<(NodeId, f32)> = erste
                .iter()
                .map(|zelle| (zelle.knoten, laenge[zelle.spalte] + zelle.zugabe))
                .collect();
            let summe: f32 = aussen.iter().map(|(_, px)| px).sum();
            if summe <= 0.0 {
                continue;
            }
            markieren.push((
                tabelle,
                "style",
                stil_mit(
                    dokument,
                    tabelle,
                    &format!("width: min({summe:.2}px, 100%) !important"),
                ),
            ));
            for (knoten, px) in aussen {
                markieren.push((
                    knoten,
                    "style",
                    stil_mit(dokument, knoten, &prozentbreite(px / summe, abstaende)),
                ));
            }
        }
    }
    markieren
}

/// Die Tabellen, für die [`breiten_pruefen`] Mindestbreiten braucht:
/// automatisches Layout, und in der ersten Zeile eine feste Breite oder
/// irgendwo eine Spalte mit 100 %.
fn messtabellen(dokument: &BaseDocument) -> Vec<NodeId> {
    use style::computed_values::table_layout::T as Tabellenlayout;
    let mut tabellen = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "table", &mut tabellen);
    tabellen.retain(|&tabelle| {
        let Some(stil) = dokument
            .get_node(tabelle)
            .and_then(|knoten| knoten.primary_styles())
        else {
            return false;
        };
        if stil.clone_table_layout() != Tabellenlayout::Auto
            || stil.clone_display() != Display::Table
        {
            return false;
        }
        let raster = tabellenraster(dokument, tabelle);
        let mehrspaltig = raster
            .iter()
            .flatten()
            .any(|zelle| zelle.spalte + zelle.spanne > 1);
        let fest = raster.first().is_some_and(|zeile| {
            zeile
                .iter()
                .any(|zelle| matches!(zelle.breite, Zellbreite::Laenge(px) if px > 0.0))
        });
        let ganz = raster
            .iter()
            .flatten()
            .any(|zelle| matches!(zelle.breite, Zellbreite::Prozent(anteil) if anteil >= 1.0));
        fest || (mehrspaltig && ganz)
    });
    tabellen
}

/// Wie breit der Inhalt einer Tabelle sein darf, von aussen gesehen.
///
/// Das Layout allein sagt es nicht: Steht eine Tabelle mit `width:100%` in
/// einer mit 580 Punkten und verlangt ihre Zelle 596, hat Blitz beide schon
/// gedehnt. Deshalb zählt auf dem Weg nach oben auch jede feste Breite,
/// abzüglich Polster und Rahmen dazwischen. An einer Zelle neben anderen ist
/// Schluss: Deren Breite hängt am Inhalt der Nachbarn.
fn zustehende_breite(dokument: &BaseDocument, tabelle: NodeId) -> f32 {
    use style::values::computed::Size;
    let mut schmalste = f32::INFINITY;
    let mut zugabe = 0.0;
    let mut naechster = Some(tabelle);
    while let Some(knoten) = naechster.and_then(|knoten| dokument.get_node(knoten)) {
        let layout = knoten.unrounded_layout();
        zugabe +=
            layout.padding.left + layout.padding.right + layout.border.left + layout.border.right;
        let name = tagname(dokument, knoten.id);
        // Zeilen, Zeilengruppen und der Dokumentknoten haben bei Blitz keine
        // eigene Grösse (0).
        if layout.size.width > 0.0 {
            schmalste = schmalste.min(layout.size.width - zugabe);
        }
        let breite = knoten
            .primary_styles()
            .map(|stil| stil.get_position().width.clone());
        match (name.as_deref(), breite) {
            (Some("td" | "th"), _) => {
                let allein = knoten
                    .parent
                    .and_then(|zeile| dokument.get_node(zeile))
                    .is_some_and(|zeile| {
                        zeile
                            .children
                            .iter()
                            .filter(|&&kind| {
                                dokument.get_node(kind).is_some_and(|k| k.is_element())
                            })
                            .count()
                            == 1
                    });
                if !allein {
                    break;
                }
            }
            // Vorgabe für Tabellen ist `border-box`: Polster und Rahmen
            // stecken in der Breite.
            (Some("table"), Some(Size::LengthPercentage(wert))) => {
                if let Some(laenge) = wert.0.to_length() {
                    schmalste = schmalste.min(laenge.px() - zugabe);
                    break;
                }
            }
            // Eine Tabelle ohne Breite richtet sich nach ihrem Inhalt.
            (Some("table"), _) => break,
            _ => {}
        }
        naechster = knoten.parent;
    }
    schmalste
}

/// `width` für eine Zelle, die aussen so breit sein soll.
fn festbreite(zelle: &Rasterzelle, aussen: f32) -> String {
    format!(
        "width: {:.2}px !important",
        (aussen - zelle.zugabe).max(0.0)
    )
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
fn umfluss_pruefen(dokument: &BaseDocument) -> Vec<Markierung> {
    let mut tabellen = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "table", &mut tabellen);
    let schwebt = |knoten: &blitz_dom::Node| {
        knoten
            .primary_styles()
            .is_some_and(|stil| stil.clone_float().is_floating())
    };
    let mut markieren = Vec::new();
    for tabelle in tabellen {
        let Some(knoten) = dokument.get_node(tabelle) else {
            continue;
        };
        let Some(eltern) = knoten.parent.and_then(|eltern| dokument.get_node(eltern)) else {
            continue;
        };
        if schwebt(knoten) {
            continue;
        }
        let ort = knoten.absolute_position(0.0, 0.0);
        let rechts = ort.x + knoten.final_layout().size.width;
        let innen = eltern.final_layout();
        let grenze = eltern.absolute_position(0.0, 0.0).x + innen.size.width
            - innen.padding.right
            - innen.border.right;
        if rechts <= grenze + 1.0 {
            continue;
        }
        let daneben = eltern
            .children
            .iter()
            .take_while(|&&kind| kind != tabelle)
            .filter_map(|&kind| dokument.get_node(kind))
            .filter(|kind| kind.is_element() && schwebt(kind))
            .any(|kind| {
                let oben = kind.absolute_position(0.0, 0.0);
                let masse = kind.final_layout().size;
                masse.width > 0.0
                    && oben.x + masse.width <= ort.x + 1.0
                    && oben.y + masse.height > ort.y
            });
        if daneben {
            markieren.push((
                tabelle,
                "style",
                stil_mit(dokument, tabelle, "clear: both !important"),
            ));
        }
    }
    markieren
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
fn ueberlauf_pruefen(dokument: &BaseDocument) -> Vec<Markierung> {
    use style::values::computed::Size;
    let mut tabellen = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "table", &mut tabellen);
    let mut markieren = Vec::new();
    for tabelle in tabellen {
        let Some(knoten) = dokument.get_node(tabelle) else {
            continue;
        };
        let eigene_breite = knoten
            .primary_styles()
            .is_some_and(|stil| matches!(&stil.get_position().width, Size::LengthPercentage(_)));
        if !eigene_breite {
            continue;
        }
        let layout = knoten.final_layout();
        let links = knoten.absolute_position(0.0, 0.0).x;
        let rechts = tabellenzeilen(dokument, tabelle)
            .into_iter()
            .filter_map(|zeile| dokument.get_node(zeile))
            .flat_map(|zeile| zeile.children.to_vec())
            .filter(|&zelle| matches!(tagname(dokument, zelle).as_deref(), Some("td" | "th")))
            .filter_map(|zelle| dokument.get_node(zelle))
            .map(|zelle| zelle.absolute_position(0.0, 0.0).x + zelle.final_layout().size.width)
            .fold(f32::NEG_INFINITY, f32::max);
        if !rechts.is_finite() {
            continue;
        }
        let noetig = rechts - links + layout.padding.right + layout.border.right;
        if noetig > layout.size.width + 1.0 {
            markieren.push((
                tabelle,
                "style",
                stil_mit(
                    dokument,
                    tabelle,
                    &format!("width: {}px !important", noetig.ceil()),
                ),
            ));
        }
    }
    markieren
}

/// `width: calc(p% + 0.01px)`, siehe [`breiten_pruefen`]; abzüglich des
/// Anteils an den Abständen zwischen den Spalten.
fn prozentbreite(anteil: f32, abstaende: f32) -> String {
    format!(
        "width: calc({}% + {}px) !important",
        anteil * 100.0,
        0.01 - anteil * abstaende
    )
}

/// Das Stilattribut eines Elements mit einer Angabe mehr.
fn stil_mit(dokument: &BaseDocument, knoten: NodeId, zusatz: &str) -> String {
    let bisher = dokument
        .get_node(knoten)
        .and_then(|knoten| knoten.element_data())
        .and_then(|element| element.attr(merkmalname("style").local))
        .unwrap_or_default()
        .trim()
        .trim_end_matches(';')
        .to_owned();
    if bisher.is_empty() {
        zusatz.to_owned()
    } else {
        format!("{bisher}; {zusatz}")
    }
}

/// Was eine Zelle über ihre Breite sagt.
#[derive(Clone, Copy, PartialEq)]
enum Zellbreite {
    Keine,
    /// Anteil, 0.4 für 40 %.
    Prozent(f32),
    /// Inhaltsbreite in Punkten.
    Laenge(f32),
}

/// Eine sichtbare Zelle im Raster ihrer Tabelle.
struct Rasterzelle {
    knoten: NodeId,
    spalte: usize,
    spanne: usize,
    breite: Zellbreite,
    ohne_umbruch: bool,
    /// Polster und Rahmen links und rechts — was zur Inhaltsbreite dazukommt
    /// (0 bei `box-sizing: border-box`).
    zugabe: f32,
}

/// Die Zellen einer Tabelle, Zeile für Zeile, mit ihrer Spalte — so, wie
/// ein Browser sie setzt: `colspan` belegt mehrere Spalten, `rowspan`
/// belegt die Spalte auch in den folgenden Zeilen.
fn tabellenraster(dokument: &BaseDocument, tabelle: NodeId) -> Vec<Vec<Rasterzelle>> {
    use style::computed_values::box_sizing::T as Boxmodell;
    use style::values::computed::Size;
    use style::values::specified::text::TextWrapMode;
    let mut belegt: Vec<usize> = Vec::new();
    let mut raster = Vec::new();
    for zeile in tabellenzeilen(dokument, tabelle) {
        for rest in belegt.iter_mut() {
            *rest = rest.saturating_sub(1);
        }
        let mut zellen = Vec::new();
        let mut spalte = 0;
        let kinder = dokument
            .get_node(zeile)
            .map(|knoten| knoten.children.to_vec())
            .unwrap_or_default();
        for zelle in kinder {
            if !matches!(tagname(dokument, zelle).as_deref(), Some("td" | "th")) {
                continue;
            }
            let Some(knoten) = dokument.get_node(zelle) else {
                continue;
            };
            let Some(stil) = knoten.primary_styles() else {
                continue;
            };
            if stil.clone_display() == Display::None {
                continue;
            }
            let zahl = |name: &str, hoechstens: usize| {
                knoten
                    .element_data()
                    .and_then(|element| element.attr(merkmalname(name).local))
                    .and_then(|wert| wert.trim().parse::<usize>().ok())
                    .map_or(1, |wert| wert.clamp(1, hoechstens))
            };
            let spanne = zahl("colspan", 1000);
            let zeilen = zahl("rowspan", 65534);
            while belegt.get(spalte).is_some_and(|&rest| rest > 0) {
                spalte += 1;
            }
            let breite = match &stil.get_position().width {
                Size::LengthPercentage(wert) => {
                    if let Some(anteil) = wert.0.to_percentage() {
                        Zellbreite::Prozent(anteil.0)
                    } else if let Some(laenge) = wert.0.to_length() {
                        Zellbreite::Laenge(laenge.px())
                    } else {
                        Zellbreite::Keine
                    }
                }
                _ => Zellbreite::Keine,
            };
            let zugabe = if stil.get_position().box_sizing == Boxmodell::BorderBox {
                0.0
            } else {
                let polster = stil.get_padding();
                let rahmen = stil.get_border();
                let px = |wert: &style::values::computed::LengthPercentage| {
                    wert.to_length().map_or(0.0, |laenge| laenge.px())
                };
                let links = if rahmen.border_left_style.none_or_hidden() {
                    0.0
                } else {
                    rahmen.border_left_width.0.to_f32_px()
                };
                let rechts = if rahmen.border_right_style.none_or_hidden() {
                    0.0
                } else {
                    rahmen.border_right_width.0.to_f32_px()
                };
                px(&polster.padding_left.0) + px(&polster.padding_right.0) + links + rechts
            };
            zellen.push(Rasterzelle {
                knoten: zelle,
                spalte,
                spanne,
                breite,
                ohne_umbruch: stil.get_inherited_text().text_wrap_mode == TextWrapMode::Nowrap,
                zugabe,
            });
            if belegt.len() < spalte + spanne {
                belegt.resize(spalte + spanne, 0);
            }
            for rest in &mut belegt[spalte..spalte + spanne] {
                *rest = zeilen;
            }
            spalte += spanne;
        }
        raster.push(zellen);
    }
    raster
}

/// Die Zeilen einer Tabelle: direkt darin oder in `thead`/`tbody`/`tfoot`.
fn tabellenzeilen(dokument: &BaseDocument, tabelle: NodeId) -> Vec<NodeId> {
    let kinder = |knoten: NodeId| {
        dokument
            .get_node(knoten)
            .map(|knoten| knoten.children.to_vec())
            .unwrap_or_default()
    };
    let mut zeilen = Vec::new();
    for kind in kinder(tabelle) {
        match tagname(dokument, kind).as_deref() {
            Some("tr") => zeilen.push(kind),
            Some("thead" | "tbody" | "tfoot") => zeilen.extend(
                kinder(kind)
                    .into_iter()
                    .filter(|enkel| tagname(dokument, *enkel).as_deref() == Some("tr")),
            ),
            _ => {}
        }
    }
    zeilen
}

/// Knoten, Name des Merkmals, Wert. Gesetzt wird es vor dem ersten Layout.
type Markierung = (NodeId, &'static str, String);

const STAPEL: &str = "data-rustymail-stapel";
const ZELLE: &str = "data-rustymail-zelle";
const HOEHE: &str = "data-rustymail-hoehe";
const OHNE_BILD: &str = "data-rustymail-ohne-bild";
const ALT_TEXT: &str = "data-rustymail-alt-text";
const ERSETZT: &str = "data-rustymail-ersetzt";
const GETRENNT: &str = "data-rustymail-getrennt";

/// Das UA-Stylesheet zu `tabellen_retten`. UA-Regeln mit `!important`
/// stehen in der Kaskade über allem, was die Mail selbst sagt.
fn tabellenhilfe() -> &'static UserAgentStylesheet {
    static BLATT: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(&format!(
            "[{STAPEL}] {{ display: block !important; }}\n\
             [{ZELLE}] {{ display: table-cell !important; }}\n\
             [{HOEHE}] {{ height: auto !important; }}\n\
             img[{OHNE_BILD}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; }}\n\
             img[{ERSETZT}] {{ display: none !important; }}\n\
             table[{GETRENNT}] {{ border-collapse: separate !important; border-spacing: 0 !important; }}\n\
             [{ALT_TEXT}] {{ border: 1px solid #c8c8c8 !important; box-sizing: border-box !important; \
                 height: auto !important; min-height: 0 !important; \
                 padding: 0 2px !important; overflow: hidden !important; white-space: nowrap !important; \
                 text-align: center !important; text-decoration: none !important; }}"
        ))
    });
    &BLATT
}

/// Schreibt jedes `bgcolor` als `#rrggbb` aus, bevor Blitz es liest.
///
/// Blitz (blitz-dom 0.3.0-beta.7, `parse_color_attr`) kennt nur die lange
/// Form richtig: Bei `#eef` nimmt es 0x0e statt 0xee und zeichnet fast
/// schwarz, Farbnamen und Werte ohne `#` übergeht es ganz.
fn grundfarben_ausschreiben(dokument: &mut BaseDocument) {
    let name = merkmalname("bgcolor");
    let mut offen = vec![dokument.root_node().id];
    let mut funde = Vec::new();
    while let Some(knoten) = offen.pop() {
        let Some(aktuell) = dokument.get_node(knoten) else {
            continue;
        };
        offen.extend(&aktuell.children);
        if let Some(farbe) = aktuell
            .element_data()
            .and_then(|element| element.attr(name.local.clone()))
            .and_then(alte_farbe)
        {
            funde.push((knoten, farbe));
        }
    }
    if funde.is_empty() {
        return;
    }
    let mut aenderung = dokument.mutate();
    for (knoten, [rot, gruen, blau]) in funde {
        aenderung.set_attribute(
            knoten,
            name.clone(),
            &format!("#{rot:02x}{gruen:02x}{blau:02x}"),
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
fn platzhalter_markieren(dokument: &mut BaseDocument, bilder: &HashMap<String, Arc<Vec<u8>>>) {
    let mut gefunden = Vec::new();
    elemente_mit(dokument, dokument.root_node().id, "img", &mut gefunden);
    let mass = |element: &blitz_dom::ElementData, name: &str| {
        element
            .attr(merkmalname(name).local)
            .and_then(|wert| wert.trim().trim_end_matches("px").parse::<f32>().ok())
    };
    // Die Seitenverhältnis-Regel der Browser: Aus `width`/`height` wird
    // `aspect-ratio: auto w / h`. Ohne sie fällt ein Bild mit `style=
    // "height:auto"` (Cerberus, viele Vorlagen) ohne Inhalt auf einen Strich
    // zusammen; Chromium hält den Kasten in voller Grösse.
    let mut kaesten: Vec<(NodeId, String)> = Vec::new();
    // Bild, Alt-Text, Stil des Ersatzes.
    let mut texte: Vec<(NodeId, String, String)> = Vec::new();
    for bild in gefunden {
        let Some(element) = dokument
            .get_node(bild)
            .and_then(|knoten| knoten.element_data())
        else {
            continue;
        };
        let quelle = element
            .attr(merkmalname("src").local)
            .unwrap_or_default()
            .trim();
        if quelle.starts_with("data:") || bilder.contains_key(quelle) {
            continue;
        }
        let stil = element.attr(merkmalname("style").local).unwrap_or_default();
        let (breite, hoehe) = (mass(element, "width"), mass(element, "height"));
        if breite.is_some_and(|wert| wert < 16.0) || hoehe.is_some_and(|wert| wert < 16.0) {
            continue;
        }
        match (breite, hoehe) {
            (Some(breite), Some(hoehe)) => {
                kaesten.push((bild, format!("{stil}; aspect-ratio: {breite} / {hoehe}")));
            }
            (breite, None) => {
                let alt = element
                    .attr(merkmalname("alt").local)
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
                let vorne = breite
                    .map(|px| format!("width: {px}px; "))
                    .unwrap_or_default();
                texte.push((
                    bild,
                    alt,
                    format!("display: inline-block; max-width: 100%; {vorne}{stil}"),
                ));
            }
            (None, Some(_)) => {}
        }
    }
    if kaesten.is_empty() && texte.is_empty() {
        return;
    }
    let mut aenderung = dokument.mutate();
    for (bild, stil) in kaesten {
        aenderung.set_attribute(bild, merkmalname(OHNE_BILD), "");
        aenderung.set_attribute(bild, merkmalname("style"), &stil);
    }
    for (bild, alt, stil) in texte {
        let ersatz = aenderung.create_element(
            QualName::new(None, ns!(html), LocalName::from("span")),
            vec![
                blitz_dom::Attribute {
                    name: merkmalname(ALT_TEXT),
                    value: String::new(),
                },
                blitz_dom::Attribute {
                    name: merkmalname("style"),
                    value: stil,
                },
            ],
        );
        let text = aenderung.create_text_node(&alt);
        aenderung.append_children(ersatz, &[text]);
        aenderung.insert_nodes_after(bild, &[ersatz]);
        aenderung.set_attribute(bild, merkmalname(ERSETZT), "");
    }
}

/// Eine Farbe nach den alten HTML-Regeln („rules for parsing a legacy colour
/// value"). Sie nehmen fast alles an: Was keine Hexziffer ist, zählt als 0.
/// <https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-a-legacy-colour-value>
fn alte_farbe(wert: &str) -> Option<[u8; 3]> {
    if wert.is_empty() {
        return None;
    }
    let wert = wert.trim_matches([' ', '\t', '\n', '\r', '\x0c']);
    if wert.eq_ignore_ascii_case("transparent") {
        return None;
    }
    // Nur reine Buchstaben sind ein Name — `parse_color` läse sonst auch
    // `rgb(…)`, was ein Browser hier nicht tut.
    if !wert.is_empty()
        && wert.bytes().all(|zeichen| zeichen.is_ascii_alphabetic())
        && let Ok(farbe) = peniko::color::parse_color(&wert.to_ascii_lowercase())
    {
        let farbe = farbe.to_alpha_color::<peniko::color::Srgb>().to_rgba8();
        return Some([farbe.r, farbe.g, farbe.b]);
    }
    let ziffer = |zeichen: char| zeichen.to_digit(16).unwrap_or(0) as u8;
    if let Some(kurz) = wert.strip_prefix('#')
        && kurz.len() == 3
        && kurz.bytes().all(|zeichen| zeichen.is_ascii_hexdigit())
    {
        let mut stellen = kurz.chars().map(|zeichen| ziffer(zeichen) * 17);
        return Some([stellen.next()?, stellen.next()?, stellen.next()?]);
    }

    let mut ziffern: Vec<u8> = Vec::new();
    for zeichen in wert.chars() {
        // Zeichen jenseits von U+FFFF zählen doppelt (zwei UTF-16-Einheiten).
        ziffern.extend(std::iter::repeat_n(ziffer(zeichen), zeichen.len_utf16()));
    }
    ziffern.truncate(128);
    if wert.starts_with('#') {
        ziffern.remove(0);
    }
    while ziffern.is_empty() || !ziffern.len().is_multiple_of(3) {
        ziffern.push(0);
    }
    let mut laenge = ziffern.len() / 3;
    let mut anteile: Vec<&[u8]> = ziffern.chunks(laenge).collect();
    if laenge > 8 {
        anteile
            .iter_mut()
            .for_each(|teil| *teil = &teil[laenge - 8..]);
        laenge = 8;
    }
    while laenge > 2 && anteile.iter().all(|teil| teil[0] == 0) {
        anteile.iter_mut().for_each(|teil| *teil = &teil[1..]);
        laenge -= 1;
    }
    let wert_von = |teil: &[u8]| {
        teil.iter()
            .take(2)
            .fold(0, |summe, stelle| summe * 16 + stelle)
    };
    Some([
        wert_von(anteile[0]),
        wert_von(anteile[1]),
        wert_von(anteile[2]),
    ])
}

fn farbschema(dunkel: bool) -> ColorScheme {
    if dunkel {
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
fn dunkle_vorgaben() -> &'static UserAgentStylesheet {
    static BLATT: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "@media (prefers-color-scheme: dark) {\n\
             html { color: #e6e7ea; }\n\
             a:link, a:visited { color: #6ea4ff; }\n\
             }",
        )
    });
    &BLATT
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
fn linien() -> &'static UserAgentStylesheet {
    static BLATT: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "hr:not([color]):not([noshade]) { border-style: solid; border-color: #9a9a9a #eeeeee #eeeeee #9a9a9a; }\n\
             hr[size=\"1\"][color], hr[size=\"1\"][noshade] { border-width: 1px 1px 0 1px !important; }",
        )
    });
    &BLATT
}

/// `<table align="center">` mittig, wie es die HTML-Norm vorschreibt
/// (Abschnitt „Tables“ der Rendering-Regeln: `margin-inline: auto`). Blitz
/// bringt in seinem Vorgabeblatt nur `left` und `right` mit; eine so
/// zentrierte Mail stand links an der Kante. Ohne `!important`: Setzt die
/// Mail selbst einen Rand, gilt der — auch in Chromium und Gecko schlägt er
/// das Attribut. Gross- und Kleinschreibung zählen nicht (`ALIGN=CENTER`).
fn ausrichtung() -> &'static UserAgentStylesheet {
    static BLATT: LazyLock<UserAgentStylesheet> = LazyLock::new(|| {
        UserAgentStylesheet::parse(
            "table[align=\"center\" i] { margin-left: auto; margin-right: auto; }",
        )
    });
    &BLATT
}

/// Der Abstand als Innenabstand des Wurzelelements, oben und unten immer
/// der volle, links und rechts der, der noch Platz hat
/// ([`Seite::rand_einpassen`]). Der Grund des Wurzelelements
/// (oder der des `body`) füllt nach CSS die ganze Fläche, der Inhalt rückt
/// ein. Die Breite für Media-Queries bleibt die der Spalte. `!important`,
/// weil viele Mails `html, body { padding: 0 }` setzen; `border-box`, damit
/// ein `html { width: 100% }` nicht um den Abstand zu breit wird.
fn randblatt(senkrecht: f32, waagerecht: f32) -> UserAgentStylesheet {
    UserAgentStylesheet::parse(&format!(
        "html {{ padding: {senkrecht}px {waagerecht}px !important; box-sizing: border-box !important; }}"
    ))
}

/// Ein Abstand, mit dem sich rechnen lässt: endlich, nicht negativ, ganze
/// Punkte.
fn randbreite(rand: f32) -> f32 {
    if rand.is_finite() {
        rand.clamp(0.0, 64.0).round()
    } else {
        0.0
    }
}

fn umbruch() -> &'static UserAgentStylesheet {
    static BLATT: LazyLock<UserAgentStylesheet> =
        LazyLock::new(|| UserAgentStylesheet::parse("html { overflow-wrap: anywhere; }"));
    &BLATT
}

fn merkmalname(name: &str) -> QualName {
    QualName::new(None, ns!(), LocalName::from(name))
}

fn tagname(dokument: &BaseDocument, knoten: NodeId) -> Option<String> {
    dokument
        .get_node(knoten)?
        .element_data()
        .map(|element| element.name.local.to_string())
}

fn elemente_mit(dokument: &BaseDocument, knoten: NodeId, name: &str, funde: &mut Vec<NodeId>) {
    let Some(aktuell) = dokument.get_node(knoten) else {
        return;
    };
    if aktuell
        .element_data()
        .is_some_and(|element| &*element.name.local == name)
    {
        funde.push(knoten);
    }
    for &kind in &aktuell.children {
        elemente_mit(dokument, kind, name, funde);
    }
}

fn bildschluessel(bilder: &HashMap<String, Arc<Vec<u8>>>) -> Vec<&String> {
    let mut schluessel: Vec<&String> = bilder.keys().collect();
    schluessel.sort();
    schluessel
}

fn skala(wert: f32) -> f32 {
    if wert.is_finite() && wert > 0.0 {
        wert.min(4.0)
    } else {
        1.0
    }
}

/// Wie breit gezeichnet wird: die Spalte, oder die Mail, wenn sie breiter
/// ist (feste 600 Punkte in einer schmalen Spalte). Ein Browser schneidet
/// dort nicht ab, sondern rollt waagerecht; die Oberfläche tut es auch.
/// Höchstens [`breite_px`] erlaubt (4000 Punkte).
fn zeichenbreite(dokument: &BaseDocument, breite_px: u32, skala: f32) -> u32 {
    // `scrollWidth` des Wurzelelements, wie ein Browser es misst.
    let inhalt = dokument.root_element().scroll_width();
    let spalte = breite_px as f32 / skala;
    // Ein Punkt Spielraum: Rundung soll keine Rollleiste erzeugen.
    if inhalt <= spalte + 1.0 {
        return breite_px;
    }
    breite_px.max(self::breite_px(inhalt.ceil(), skala))
}

fn breite_px(breite: f32, skala: f32) -> u32 {
    (breite.clamp(80.0, 4000.0) * skala).round() as u32
}

fn kachel(
    dokument: &mut BaseDocument,
    breite: u32,
    oben: u32,
    hoehe: u32,
    skala: f32,
    dunkel: bool,
) -> Kachel {
    dokument.set_viewport_scroll(blitz_dom::Point {
        x: 0.0,
        y: f64::from(oben) / f64::from(skala),
    });
    let mut rgba = vec![0u8; (breite * hoehe * 4) as usize];
    let mut zeichner = VelloCpuImageRenderer::new(breite, hoehe);
    zeichner.render(
        |szene| {
            // Weisser Grund: Mails ohne eigene Hintergrundfarbe sind für
            // Weiss geschrieben, und deckende Pixel braucht die Oberfläche
            // ohnehin (vello liefert vormultipliziertes Alpha). Die dunkle
            // Fassung einer Mail ist für einen dunklen Grund geschrieben.
            let [rot, gruen, blau] = DUNKLER_GRUND;
            szene.fill(
                peniko::Fill::NonZero,
                kurbo::Affine::IDENTITY,
                if dunkel {
                    peniko::Color::from_rgb8(rot, gruen, blau)
                } else {
                    peniko::Color::WHITE
                },
                None,
                &kurbo::Rect::new(0.0, 0.0, f64::from(breite), f64::from(hoehe)),
                anyrender::AntiAliasing::default(),
            );
            // Glyphen wie FreeType mit `hintslight`, siehe `hinting`.
            let mut flaeche = hinting::WieFreetype::neu(szene);
            blitz_paint::paint_scene(
                &mut flaeche,
                dokument,
                f64::from(skala),
                breite,
                hoehe,
                0,
                0,
            );
        },
        &mut rgba,
    );
    Kachel {
        oben,
        breite,
        hoehe,
        rgba,
    }
}

/// Die Schriften des Systems, einmal gesucht. Das Durchsuchen dauert; je
/// Mail neu zu suchen hiesse, bei jedem Öffnen zu warten.
fn schriften() -> FontContext {
    static SCHRIFTEN: OnceLock<Mutex<FontContext>> = OnceLock::new();
    SCHRIFTEN
        .get_or_init(|| {
            let mut kontext = FontContext::default();
            let mut namen: Vec<String> = kontext
                .collection
                .family_names()
                .map(str::to_owned)
                .collect();
            namen.sort_by_key(|name| name.to_lowercase());
            namen.dedup();
            let _ = INSTALLIERT.set(namen);
            ersatzschriften(&mut kontext.collection);
            Mutex::new(kontext)
        })
        .lock()
        .map(|kontext| kontext.clone())
        .unwrap_or_default()
}

static INSTALLIERT: OnceLock<Vec<String>> = OnceLock::new();

/// Die Familiennamen der installierten Schriften, nach dem Alphabet — zur
/// Wahl der [`Vorgabeschrift`]. Ohne die Ersatznamen (Arial, Calibri …),
/// die es nur in der Mailansicht gibt.
pub fn installierte_schriften() -> &'static [String] {
    drop(schriften());
    INSTALLIERT.get().map_or(&[], Vec::as_slice)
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
type Ersatzregel = (
    parley::fontique::GenericFamily,
    &'static [&'static str],
    &'static [&'static str],
);
const ERSATZ: [Ersatzregel; 3] = {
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
fn ersatzschriften(sammlung: &mut parley::fontique::Collection) {
    ersatzschriften_mit(sammlung, |sammlung, gattung| {
        sammlung.generic_families(gattung).collect()
    });
}

/// [`ersatzschriften`] mit eigener Antwort auf „welche Schriften hat die
/// Gattung?“ — der Test spielt damit ein System, das nichts meldet.
fn ersatzschriften_mit(
    sammlung: &mut parley::fontique::Collection,
    gattung_melden: impl Fn(
        &mut parley::fontique::Collection,
        parley::fontique::GenericFamily,
    ) -> Vec<parley::fontique::FamilyId>,
) {
    use parley::fontique::FontInfoOverride;
    for (gattung, namen, rueckfall) in ERSATZ {
        let fehlend: Vec<&str> = namen
            .iter()
            .copied()
            .filter(|name| sammlung.family_id(name).is_none())
            .collect();
        if fehlend.is_empty() {
            continue;
        }
        // Erst, was das System für die Gattung meldet, dann die bekannten
        // freien Schriften. Genommen wird die erste mit lesbaren Dateien.
        let mut kandidaten = gattung_melden(sammlung, gattung);
        kandidaten.extend(rueckfall.iter().filter_map(|name| sammlung.family_id(name)));
        let Some(dateien) = kandidaten
            .into_iter()
            .map(|kennung| schriftdateien(sammlung, kennung))
            .find(|dateien| !dateien.is_empty())
        else {
            continue;
        };
        for name in fehlend {
            for daten in &dateien {
                sammlung.register_fonts(
                    daten.clone(),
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
fn schriftdateien(
    sammlung: &mut parley::fontique::Collection,
    kennung: parley::fontique::FamilyId,
) -> Vec<parley::fontique::Blob<u8>> {
    use parley::fontique::{Blob, SourceKind};
    let Some(familie) = sammlung.family(kennung) else {
        return Vec::new();
    };
    let mut gelesen = HashSet::new();
    let mut dateien = Vec::new();
    for schnitt in familie.fonts() {
        let quelle = schnitt.source();
        if !gelesen.insert(quelle.id) {
            continue;
        }
        match quelle.kind() {
            SourceKind::Memory(daten) => dateien.push(daten.clone()),
            SourceKind::Path(pfad) => {
                if let Ok(daten) = std::fs::read(pfad) {
                    dateien.push(Blob::new(Arc::new(daten)));
                }
            }
        }
    }
    dateien
}

/// Ein `NetProvider` ohne Netz.
struct OhneNetz {
    bilder: HashMap<String, Bytes>,
    fehlende: Mutex<(Vec<String>, HashSet<String>)>,
}

impl OhneNetz {
    fn neu(bilder: &HashMap<String, Arc<Vec<u8>>>) -> Self {
        Self {
            bilder: bilder
                .iter()
                .map(|(adresse, inhalt)| (adresse.clone(), Bytes::from(inhalt.as_ref().clone())))
                .collect(),
            fehlende: Mutex::new((Vec::new(), HashSet::new())),
        }
    }

    fn fehlende(&self) -> Vec<String> {
        self.fehlende
            .lock()
            .map(|liste| liste.0.clone())
            .unwrap_or_default()
    }
}

impl NetProvider for OhneNetz {
    fn fetch(&self, _doc_id: usize, anfrage: Request, antwort: Box<dyn NetHandler>) {
        let adresse = anfrage.url.as_str().to_owned();
        // `cid:` hat keinen Pfad-Anteil, den eine URL-Bibliothek umschreiben
        // könnte; die Adresse ist also dieselbe wie im HTML.
        if let Some(inhalt) = self.bilder.get(&adresse) {
            antwort.bytes(adresse, inhalt.clone());
            return;
        }
        if let Ok(mut liste) = self.fehlende.lock()
            && liste.1.insert(adresse.clone())
        {
            liste.0.push(adresse.clone());
        }
        antwort.error(adresse, "Kein Netz in der Mailansicht".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn darstellen_mit(
        html: &str,
        breite: f32,
        bilder: HashMap<String, Arc<Vec<u8>>>,
    ) -> (Seite, Darstellung) {
        let auftrag = Auftrag {
            html: Arc::from(html),
            breite,
            skala: 1.0,
            bilder,
            dunkel: false,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let mut seite = Seite::neu(&auftrag);
        let darstellung = seite.darstellen(&auftrag);
        (seite, darstellung)
    }

    fn darstellen(html: &str, breite: f32) -> Darstellung {
        darstellen_mit(html, breite, HashMap::new()).1
    }

    fn pixel(darstellung: &Darstellung, x: u32, y: u32) -> [u8; 4] {
        let kachel = darstellung
            .kacheln
            .iter()
            .find(|kachel| y >= kachel.oben && y < kachel.oben + kachel.hoehe)
            .expect("Kachel");
        let stelle = (((y - kachel.oben) * kachel.breite + x) * 4) as usize;
        kachel.rgba[stelle..stelle + 4].try_into().unwrap()
    }

    #[test]
    fn farbe_und_masse_kommen_an() {
        let darstellung = darstellen(
            r#"<body style="margin:0"><div style="background:#ff0000;width:100px;height:300px"></div></body>"#,
            400.0,
        );
        assert_eq!(darstellung.kacheln[0].breite, 400);
        assert!(darstellung.hoehe >= 300.0, "{}", darstellung.hoehe);
        assert_eq!(pixel(&darstellung, 50, 150), [255, 0, 0, 255]);
        // Daneben der weisse Grund.
        assert_eq!(pixel(&darstellung, 300, 150), [255, 255, 255, 255]);
    }

    /// `bgcolor` folgt den alten HTML-Regeln, nicht CSS: drei Stellen
    /// werden verdoppelt, das `#` darf fehlen, Namen gelten.
    #[test]
    fn bgcolor_wird_gelesen_wie_im_browser() {
        for (wert, farbe) in [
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
            let darstellung = darstellen(
                &format!(
                    r#"<body style="margin:0"><table width="100%" height="80" bgcolor="{wert}"><tr><td>&nbsp;</td></tr></table></body>"#
                ),
                400.0,
            );
            let [rot, gruen, blau, _] = pixel(&darstellung, 300, 10);
            assert_eq!([rot, gruen, blau], farbe, "bgcolor={wert:?}");
        }
    }

    #[test]
    fn eine_farbe_im_stil_schlaegt_bgcolor() {
        let darstellung = darstellen(
            r##"<body style="margin:0"><table width="100%" height="80" bgcolor="#eef" style="background:#ff0000"><tr><td>&nbsp;</td></tr></table></body>"##,
            400.0,
        );
        assert_eq!(pixel(&darstellung, 300, 10), [255, 0, 0, 255]);
    }

    #[test]
    fn lange_mails_werden_in_kacheln_geschnitten() {
        let darstellung = darstellen(
            r#"<body style="margin:0"><div style="height:2500px;background:#00ff00"></div><div style="height:100px;background:#0000ff"></div></body>"#,
            200.0,
        );
        assert_eq!(darstellung.kacheln.len(), 3, "{}", darstellung.hoehe);
        assert_eq!(pixel(&darstellung, 10, 2000), [0, 255, 0, 255]);
        assert_eq!(pixel(&darstellung, 10, 2550), [0, 0, 255, 255]);
    }

    #[test]
    fn tabellenlayout_passt_sich_der_breite_an() {
        let html = r#"<body style="margin:0"><table width="100%" cellspacing="0" cellpadding="0"><tr>
            <td style="background:#ff0000;height:50px">&nbsp;</td>
            <td style="background:#0000ff;height:50px">&nbsp;</td></tr></table></body>"#;
        let auftrag = |breite| Auftrag {
            html: Arc::from(html),
            breite,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let mut seite = Seite::neu(&auftrag(300.0));
        // Dieselbe Seite, nur neu ausgelegt — wie beim Ziehen am Fenster.
        for breite in [300.0, 900.0, 500.0] {
            let darstellung = seite.darstellen(&auftrag(breite));
            let b = breite as u32;
            assert_eq!(darstellung.kacheln[0].breite, b);
            assert_eq!(pixel(&darstellung, b / 4, 25), [255, 0, 0, 255], "{breite}");
            assert_eq!(
                pixel(&darstellung, b * 3 / 4, 25),
                [0, 0, 255, 255],
                "{breite}"
            );
        }
    }

    fn rot_und_blau(darstellung: &Darstellung) -> (bool, bool) {
        let hat = |farbe: [u8; 4]| {
            darstellung
                .kacheln
                .iter()
                .any(|kachel| kachel.rgba.as_chunks::<4>().0.contains(&farbe))
        };
        (hat([255, 0, 0, 255]), hat([0, 0, 255, 255]))
    }

    #[test]
    fn responsive_spalten_stapeln_sich_statt_zu_verschwinden() {
        // Das Muster aus fast jedem Newsletter: zwei Spalten, die in
        // schmalen Fenstern per Media-Query untereinander rutschen.
        let html = r#"<html><head><style>
            .spalte { width: 50%; }
            @media (max-width: 500px) { .spalte { display: block !important; width: 100% !important; } }
            </style></head><body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0"><tr>
            <td class="spalte"><div style="background:#ff0000;height:40px">a</div></td>
            <td class="spalte"><div style="background:#0000ff;height:40px">b</div></td>
            </tr></table></body></html>"#;
        let auftrag = |breite| Auftrag {
            html: Arc::from(html),
            breite,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let mut seite = Seite::neu(&auftrag(300.0));
        let schmal = seite.darstellen(&auftrag(300.0));
        assert_eq!(
            rot_und_blau(&schmal),
            (true, true),
            "schmal fehlt eine Spalte"
        );
        // Untereinander: Rot oben, Blau darunter, beide über die volle Breite.
        assert_eq!(pixel(&schmal, 250, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&schmal, 50, 60), [0, 0, 255, 255]);

        // Wieder breit: nebeneinander, die Rettung von eben darf nicht
        // kleben bleiben.
        let breit = seite.darstellen(&auftrag(800.0));
        assert_eq!(pixel(&breit, 100, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&breit, 700, 20), [0, 0, 255, 255]);
    }

    #[test]
    fn eine_einzelne_umgestellte_zelle_behaelt_ihren_inhalt() {
        let (_, darstellung) = darstellen_mit(
            r#"<body style="margin:0"><table width="100%"><tr>
               <td style="display:inline-block"><div style="background:#ff0000;height:40px;width:40px">a</div></td>
               <td><div style="background:#0000ff;height:40px">b</div></td></tr></table></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(rot_und_blau(&darstellung), (true, true));
    }

    #[test]
    fn nichts_wird_geladen_was_nicht_mitgegeben_wurde() {
        let darstellung = darstellen(
            r#"<html><head><link rel="stylesheet" href="https://tracker.example/a.css">
               <style>@import url("https://tracker.example/b.css"); body{background:url(https://tracker.example/hg.png)}</style></head>
               <body><img src="https://tracker.example/pixel.gif" width="1" height="1"><img src="cid:logo@x"></body></html>"#,
            400.0,
        );
        for erwartet in [
            "https://tracker.example/pixel.gif",
            "cid:logo@x",
            "https://tracker.example/hg.png",
        ] {
            assert!(
                darstellung
                    .fehlende
                    .iter()
                    .any(|adresse| adresse == erwartet),
                "{erwartet} fehlt in {:?}",
                darstellung.fehlende
            );
        }
    }

    #[test]
    fn mitgegebenes_cid_bild_wird_gezeichnet() {
        // Ein 2×2-PNG in Reinrot.
        let mut png = Vec::new();
        {
            let mut kodierer = png::Encoder::new(&mut png, 2, 2);
            kodierer.set_color(png::ColorType::Rgba);
            kodierer.set_depth(png::BitDepth::Eight);
            let mut schreiber = kodierer.write_header().unwrap();
            schreiber
                .write_image_data(&[255, 0, 0, 255].repeat(4))
                .unwrap();
        }
        let mut bilder = HashMap::new();
        bilder.insert("cid:logo@x".to_owned(), Arc::new(png));
        let (_, darstellung) = darstellen_mit(
            r#"<body style="margin:0"><img src="cid:logo@x" width="100" height="100" style="display:block"></body>"#,
            300.0,
            bilder,
        );
        assert!(
            darstellung.fehlende.is_empty(),
            "{:?}",
            darstellung.fehlende
        );
        assert_eq!(pixel(&darstellung, 50, 50), [255, 0, 0, 255]);
    }

    fn verweis_bei(dokument: &BaseDocument, x: f32, y: f32) -> Option<String> {
        auswahl::verweis_bei(dokument, x, y).map(|verweis| verweis.ziel)
    }

    #[test]
    fn verweis_wird_am_ort_gefunden_auch_weit_unten() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font-size:20px"><p style="margin:0;height:30px">Davor</p>
               <a href="https://example.org/ziel" style="display:block;height:40px">Hier</a>
               <div style="height:3000px"></div>
               <p style="margin:0">Text mit <a href="https://example.org/unten">Verweis</a> drin</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert_eq!(
            verweis_bei(&seite.dokument, 20.0, 45.0).as_deref(),
            Some("https://example.org/ziel")
        );
        assert_eq!(verweis_bei(&seite.dokument, 20.0, 5.0), None);
        // Im Fliesstext, rund 3070 Punkte tief: links davon „Text mit“,
        // das ist kein Verweis.
        assert_eq!(verweis_bei(&seite.dokument, 5.0, 3080.0), None);
        let treffer = (60..250)
            .step_by(5)
            .find_map(|x| verweis_bei(&seite.dokument, x as f32, 3080.0));
        assert_eq!(treffer.as_deref(), Some("https://example.org/unten"));
    }

    /// #1849: Eine Zeichenkette ohne Umbruchstelle wird umbrochen, statt
    /// am rechten Rand abgeschnitten — im Absatz, im Verweis und in der
    /// Tabellenzelle, die sonst die Tabelle über die Spalte hinaus dehnt.
    #[test]
    fn wuermer_werden_umbrochen_statt_abgeschnitten() {
        let wurm = "Y".repeat(400);
        let adresse = format!("https://example.org/{}", "a".repeat(380));
        for (fall, html) in [
            (
                "Absatz",
                format!(
                    r#"<body style="margin:0;font-size:16px"><p style="margin:0">{wurm}</p></body>"#
                ),
            ),
            (
                "Verweis",
                format!(
                    r#"<body style="margin:0;font-size:16px"><a href="{adresse}">{adresse}</a></body>"#
                ),
            ),
            (
                "Zelle",
                format!(
                    r#"<body style="margin:0;font-size:16px"><table><tr><td>{adresse}</td></tr></table></body>"#
                ),
            ),
        ] {
            let darstellung = darstellen(&html, 300.0);
            // Vierhundert Zeichen zu je rund zehn Punkten sind auf 300
            // Punkten mehr als zehn Zeilen.
            assert!(
                darstellung.hoehe > 150.0,
                "{fall}: nur {} hoch",
                darstellung.hoehe
            );
            // Die ganze Breite ist beschrieben, nichts liegt dahinter.
            let tinte = |x: u32| {
                (0..darstellung.hoehe as u32).any(|y| {
                    let [r, g, b, _] = pixel(&darstellung, x, y);
                    u32::from(r) + u32::from(g) + u32::from(b) < 600
                })
            };
            assert!(tinte(20) && tinte(250), "{fall}: Zeilen nicht voll");
        }
    }

    #[test]
    fn eigene_umbruchregel_der_mail_gilt() {
        // Ohne `!important`: Wer `overflow-wrap: normal` schreibt, bekommt es.
        let wurm = "Y".repeat(400);
        let darstellung = darstellen(
            &format!(
                r#"<body style="margin:0;font-size:16px;overflow-wrap:normal"><p style="margin:0">{wurm}</p></body>"#
            ),
            300.0,
        );
        assert!(darstellung.hoehe < 60.0, "{}", darstellung.hoehe);
    }

    /// Die Farbe, mit der blitz-paint markierten Text hinterlegt.
    const MARKIERT: [u8; 4] = [180, 213, 255, 255];

    fn markiert(kachel: &Kachel) -> bool {
        kachel.rgba.as_chunks::<4>().0.contains(&MARKIERT)
    }

    #[test]
    fn ziehen_markiert_ueber_absaetze_und_kopiert_mit_zeilenumbruch() {
        let (mut seite, darstellung) = darstellen_mit(
            r#"<body style="margin:0;font-size:20px;line-height:30px">
               <p style="margin:0">Erster Absatz hier</p>
               <p style="margin:0">Zweiter Absatz dort</p></body>"#,
            400.0,
            HashMap::new(),
        );
        assert!(!darstellung.kacheln.iter().any(markiert));
        let anfang = seite.auswaehlen(Auswahlschritt::Beginnen {
            x: 1.0,
            y: 15.0,
            klicks: 1,
        });
        assert!(!anfang.auswahl, "ein Klick allein markiert nichts");
        let gezogen = seite.auswaehlen(Auswahlschritt::Erweitern { x: 60.0, y: 45.0 });
        assert!(gezogen.auswahl);
        assert_eq!(gezogen.kacheln.len(), 1);
        assert!(
            markiert(&gezogen.kacheln[0]),
            "keine Hervorhebung gezeichnet"
        );
        let text = auswahl::text(&seite.dokument).expect("markierter Text");
        assert!(text.starts_with("Erster Absatz hier\nZweit"), "{text:?}");

        let weg = seite.auswaehlen(Auswahlschritt::Loeschen);
        assert!(!weg.auswahl);
        assert!(!markiert(&weg.kacheln[0]), "Hervorhebung bleibt stehen");
        assert_eq!(auswahl::text(&seite.dokument), None);
    }

    #[test]
    fn doppelklick_markiert_das_wort_dreifachklick_den_absatz() {
        let (mut seite, _) = darstellen_mit(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Hallo Ziegelstein und mehr</p><p>Nächster</p></body>"#,
            400.0,
            HashMap::new(),
        );
        // Ins zweite Wort: rechts von „Hallo “.
        let x = (40..200).step_by(4).map(|x| x as f32).find(|&x| {
            seite.auswaehlen(Auswahlschritt::Beginnen {
                x,
                y: 15.0,
                klicks: 2,
            });
            auswahl::text(&seite.dokument).as_deref() == Some("Ziegelstein")
        });
        assert!(x.is_some(), "Wort nicht markiert");
        seite.auswaehlen(Auswahlschritt::Beginnen {
            x: x.unwrap(),
            y: 15.0,
            klicks: 3,
        });
        assert_eq!(
            auswahl::text(&seite.dokument).as_deref(),
            Some("Hallo Ziegelstein und mehr")
        );
    }

    #[test]
    fn auffrischen_rastert_nur_die_beruehrten_kacheln() {
        let (mut seite, darstellung) = darstellen_mit(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><div style="height:2500px"></div><p style="margin:0">Ganz unten steht Text</p></body>"#,
            300.0,
            HashMap::new(),
        );
        assert_eq!(darstellung.kacheln.len(), 3);
        seite.auswaehlen(Auswahlschritt::Beginnen {
            x: 1.0,
            y: 2515.0,
            klicks: 3,
        });
        let auffrischung = seite.auswaehlen(Auswahlschritt::Erweitern {
            x: 200.0,
            y: 2515.0,
        });
        assert!(auffrischung.auswahl);
        let oben: Vec<u32> = auffrischung.kacheln.iter().map(|k| k.oben).collect();
        assert_eq!(oben, [2048]);
    }

    #[test]
    fn ort_kennt_verweis_samt_text_und_markierbaren_text() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font-size:20px;line-height:30px"><p style="margin:0">Nur Text</p><a href="https://boese.example/x" style="display:block">www.bank.de</a><div style="height:60px"></div></body>"#,
            300.0,
            HashMap::new(),
        );
        let text = auswahl::ort(&seite.dokument, 5.0, 15.0);
        assert!(text.text && text.verweis.is_none());
        let verweis = auswahl::ort(&seite.dokument, 5.0, 45.0);
        assert_eq!(
            verweis.verweis,
            Some(Verweis {
                ziel: "https://boese.example/x".to_owned(),
                text: "www.bank.de".to_owned()
            })
        );
        let leer = auswahl::ort(&seite.dokument, 5.0, 80.0);
        assert_eq!(leer, Ort::default());
    }

    fn darstellen_dunkel(html: &str, dunkel: bool) -> Darstellung {
        let auftrag = Auftrag {
            html: Arc::from(html),
            breite: 300.0,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        Seite::neu(&auftrag).darstellen(&auftrag)
    }

    #[test]
    fn dunkel_angekuendigt_wird_erkannt() {
        for ja in [
            "<style>@media (prefers-color-scheme: dark) { body { background:#000 } }</style>",
            "<style>@media (PREFERS-COLOR-SCHEME:Dark){.a{color:#fff}}</style>",
            r#"<meta name="color-scheme" content="light dark">"#,
            r#"<meta name="supported-color-schemes" content="light dark">"#,
            "<style>:root { color-scheme: light dark; }</style>",
        ] {
            assert!(kuendigt_dunkel_an(ja), "{ja}");
        }
        for nein in [
            "<p>Ganz normale Mail über dark chocolate</p>",
            "<style>@media (prefers-color-scheme: light) { .a { color: red } } .dark { color: #000 }</style>",
            "<style>:root { color-scheme: light only; } .darkmode {}</style>",
            r#"<meta name="color-scheme" content="light"><p>dark</p>"#,
        ] {
            assert!(!kuendigt_dunkel_an(nein), "{nein}");
        }
    }

    #[test]
    fn mail_mit_dunkel_regeln_wird_im_dunkeln_dunkel_gezeichnet() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div>
            <div style="height:40px"></div></body></html>"#;
        let dunkel = darstellen_dunkel(html, true);
        assert!(dunkel.dunkel);
        assert_eq!(pixel(&dunkel, 10, 20), [0, 0, 255, 255]);
        // Wo die Mail nichts sagt: der dunkle Grund.
        let [r, g, b] = DUNKLER_GRUND;
        assert_eq!(pixel(&dunkel, 10, 60), [r, g, b, 255]);

        // Dieselbe Mail in heller Oberfläche: ihre helle Fassung.
        let hell = darstellen_dunkel(html, false);
        assert!(!hell.dunkel);
        assert_eq!(pixel(&hell, 10, 20), [0, 255, 0, 255]);
        assert_eq!(pixel(&hell, 10, 60), [255, 255, 255, 255]);
    }

    #[test]
    fn mail_ohne_dunkel_regeln_bleibt_im_dunkeln_hell() {
        let html = r#"<body style="margin:0"><div style="background:#ff0000;height:40px"></div>
            <div style="height:40px"></div></body>"#;
        let darstellung = darstellen_dunkel(html, true);
        assert!(!darstellung.dunkel);
        assert_eq!(pixel(&darstellung, 10, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 10, 60), [255, 255, 255, 255]);
    }

    #[test]
    fn im_dunkeln_ist_ungefaerbter_text_hell() {
        // Nur die Fläche ist für Dunkel umgestellt, die Schrift nicht: Der
        // Browser nähme dafür seine helle Vorgabe, also auch hier.
        let html = r#"<html><head><meta name="color-scheme" content="light dark"></head>
            <body style="margin:0;font-size:40px;line-height:60px">██████</body></html>"#;
        let darstellung = darstellen_dunkel(html, true);
        assert!(darstellung.dunkel);
        let hellster = darstellung.kacheln[0]
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32)
            .max()
            .unwrap();
        assert!(hellster > 600, "keine helle Schrift gefunden: {hellster}");
    }

    #[test]
    fn umschalten_baut_die_seite_neu() {
        let html = r#"<html><head><style>
            .kasten { background:#00ff00; height:40px; }
            @media (prefers-color-scheme: dark) { .kasten { background:#0000ff; } }
            </style></head><body style="margin:0"><div class="kasten"></div></body></html>"#;
        let auftrag = |dunkel| Auftrag {
            html: Arc::from(html),
            breite: 200.0,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let seite = Seite::neu(&auftrag(false));
        assert!(seite.passt(&auftrag(false)));
        assert!(!seite.passt(&auftrag(true)));
    }

    /// #11523, die UPS-Versandbenachrichtigung: zu sehen war nur der Kopf,
    /// darunter weiss. Die Probe ist eine erfundene Nachbildung mit
    /// demselben Aufbau (XHTML, `height:100%` in der ganzen Kette).
    #[test]
    fn versandbenachrichtigung_zeigt_ihren_inhalt() {
        let darstellung = darstellen(
            include_str!("../proben/versandbenachrichtigung.html"),
            800.0,
        );
        // Gleich unter dem braunen Kopf (bis y=70) beginnt die graue Fläche
        // mit den Sendungsdetails — nicht 1000 Punkte tiefer.
        assert_eq!(pixel(&darstellung, 400, 75), [0xe8, 0xe8, 0xe6, 255]);
        assert_eq!(pixel(&darstellung, 400, 260), [0xe8, 0xe8, 0xe6, 255]);
        // So hoch wie im Browser (dort 293), nicht so hoch wie das Fenster.
        assert!(
            (280.0..320.0).contains(&darstellung.hoehe),
            "{}",
            darstellung.hoehe
        );
    }

    /// Eine Mail mit XHTML-Doctype wird als HTML zerlegt: `<br>` und `<hr>`
    /// bleiben leer, statt alles Folgende als Kinder zu schlucken.
    #[test]
    fn xhtml_wird_als_html_zerlegt() {
        let (seite, _) = darstellen_mit(
            r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd"><html xmlns="http://www.w3.org/1999/xhtml"><body><p>a<br>b</p><hr><p>c</p></body></html>"#,
            400.0,
            HashMap::new(),
        );
        for name in ["br", "hr"] {
            let mut funde = Vec::new();
            elemente_mit(
                &seite.dokument,
                seite.dokument.root_node().id,
                name,
                &mut funde,
            );
            assert_eq!(funde.len(), 1, "{name}");
            let kinder = &seite.dokument.get_node(funde[0]).unwrap().children;
            assert!(kinder.is_empty(), "{name} hat {} Kinder", kinder.len());
        }
    }

    /// Prozent-Höhen ohne feste Höhe in der Kette sind `auto` — auch in
    /// einer Tabellenzelle. Mit fester Höhe darüber gelten sie.
    #[test]
    fn prozent_hoehen_gelten_nur_mit_fester_kette() {
        let darstellung = darstellen(
            r#"<body style="margin:0;height:100%"><table height="100%" width="100%" cellpadding="0" cellspacing="0"><tr><td>
               <table height="100%" width="100%" cellpadding="0" cellspacing="0" style="background:#ff0000"><tr><td style="height:20px"></td></tr></table>
               <div style="background:#0000ff;height:20px"></div></td></tr></table>
               <div style="height:200px"><div style="height:50%;background:#00ff00"></div></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&darstellung, 150, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 150, 30), [0, 0, 255, 255]);
        // 50 % von 200: grün bis 140, darunter weiss.
        assert_eq!(pixel(&darstellung, 150, 135), [0, 255, 0, 255]);
        assert_eq!(pixel(&darstellung, 150, 145), [255, 255, 255, 255]);
        assert!(darstellung.hoehe < 260.0, "{}", darstellung.hoehe);
    }

    /// Eine Zelle mit `width:40%` bekommt 40 % der Tabelle, auch im
    /// automatischen Tabellenlayout — wie im Browser.
    #[test]
    fn prozent_breiten_von_zellen_gelten() {
        let darstellung = darstellen(
            r#"<body style="margin:0"><table width="600" cellpadding="0" cellspacing="0"><tr>
               <td style="width:40%;background:#ff0000;height:20px">&nbsp;</td><td style="background:#0000ff">&nbsp;</td></tr></table>
               <table style="width:100%" cellpadding="0" cellspacing="0"><tr>
               <td width="80%" valign="top" style="background:#ff0000;height:50px;font-size:12px">Gesamt</td><td valign="top" style="background:#0000ff;font-size:12px">{{summe}}</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&darstellung, 235, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 245, 10), [0, 0, 255, 255]);
        // Unter der Textzeile der zweiten Tabelle (y 20 … 70).
        assert_eq!(pixel(&darstellung, 475, 60), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 485, 60), [0, 0, 255, 255]);
    }

    /// Der Kniff „1 % und kein Umbruch“ heisst im Browser: so schmal wie der
    /// Inhalt. Diese Zelle bleibt unangetastet, ihr Text läuft nicht über.
    #[test]
    fn schmale_zelle_ohne_umbruch_bleibt_so_breit_wie_ihr_inhalt() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font-size:16px"><table width="100%"><tr>
               <td width="1%" nowrap>Bezeichnung:</td><td>Wert</td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(
            seite
                .markiert
                .iter()
                .all(|(_, merkmal, _)| *merkmal != "style"),
            "nowrap-Zelle wurde umgestellt"
        );
    }

    /// Ein nicht geladenes Bild mit Grösse steht als Kasten da, nicht als
    /// leere Fläche; ein Zählpixel bleibt unsichtbar.
    #[test]
    fn nicht_geladenes_bild_zeigt_einen_rahmen() {
        // Das zweite Bild sagt `height:auto` (Cerberus): Ohne Seitenverhältnis
        // aus den Attributen wäre es ein Strich.
        let darstellung = darstellen(
            r#"<body style="margin:0"><img src="https://fremd.example/held.jpg" width="200" height="100" style="display:block"><img src="https://fremd.example/logo.png" width="200" height="50" style="display:block;height:auto"><img src="https://fremd.example/zaehler.gif" width="1" height="1"></body>"#,
            300.0,
        );
        let [r, g, b, _] = pixel(&darstellung, 100, 0);
        assert!(r < 230 && r == g && g == b, "kein Rahmen oben: {r} {g} {b}");
        assert_eq!(pixel(&darstellung, 100, 50), [255, 255, 255, 255]);
        let [r, _, _, _] = pixel(&darstellung, 199, 50);
        assert!(r < 230, "kein Rahmen rechts");
        assert!(
            (140..=160).any(|y| pixel(&darstellung, 100, y)[0] < 230),
            "das Logo ist kein volles Rechteck"
        );
        assert_eq!(pixel(&darstellung, 100, 125), [255, 255, 255, 255]);
    }

    /// Mails nennen Arial, Helvetica, Verdana — meist ohne `sans-serif`
    /// dahinter. Ohne Ersatz zeichnete Blitz sie in einer Serifenschrift.
    #[test]
    fn gaengige_schriften_haben_einen_ersatz() {
        let mut kontext = schriften();
        for name in [
            "Arial",
            "Helvetica",
            "Verdana",
            "Times New Roman",
            "Courier New",
        ] {
            assert!(
                kontext.collection.family_id(name).is_some(),
                "{name} unbekannt"
            );
        }
    }

    /// Je gesetztem Wort die Schriftdatei, mit der es gesetzt ist — aus den
    /// Glyphenläufen des Layouts, also das, was gezeichnet wird.
    fn schrift_je_wort(seite: &Seite) -> HashMap<String, Vec<u8>> {
        use parley::layout::PositionedLayoutItem;
        let mut schriften = HashMap::new();
        for (_, knoten) in seite.dokument.tree().iter() {
            let Some(text) = knoten
                .element_data()
                .and_then(|element| element.inline_layout_data.as_ref())
            else {
                continue;
            };
            for zeile in text.layout.lines() {
                for teil in zeile.items() {
                    let PositionedLayoutItem::GlyphRun(lauf) = teil else {
                        continue;
                    };
                    let lauf = lauf.run();
                    let Some(stueck) = text.text.get(lauf.text_range()) else {
                        continue;
                    };
                    for wort in stueck.split_whitespace() {
                        schriften.insert(wort.to_owned(), lauf.font().data.data().to_vec());
                    }
                }
            }
        }
        schriften
    }

    /// Nennt eine Mail keine Schrift, oder nur Schriften, die es nicht gibt,
    /// steht sie serifenlos da — wie in Thunderbird (`font.default` ist
    /// dort `sans-serif`), nicht in Times wie Blitz von sich aus (#11585).
    /// Ausdrückliches `serif` bleibt Serif, `monospace` und `<pre>` dicktengleich.
    #[test]
    fn ohne_schrift_serifenlos_wie_thunderbird() {
        let (seite, _) = darstellen_mit(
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
        let schriften = schrift_je_wort(&seite);
        let schrift = |wort: &str| {
            schriften
                .get(wort)
                .unwrap_or_else(|| panic!("{wort} nicht gesetzt"))
        };
        let sans = schrift("Gattungsans");
        let serif = schrift("Gattungserif");
        let mono = schrift("Gattungmono");
        assert!(
            sans != serif && sans != mono,
            "das System hat nur eine Schrift"
        );
        for wort in ["Ohneangabe", "Unbekannt", "Gequotet", "Wichtig", "Fontface"] {
            assert!(schrift(wort) == sans, "{wort} nicht serifenlos");
        }
        // Gegenprobe: Was die Mail selbst als Gattung sagt, bleibt.
        assert!(schrift("Hausserif") == serif, "Hausserif nicht Serif");
        assert!(schrift("Vorformatiert") == mono, "pre nicht dicktengleich");
    }

    /// Die Wahl aus den Einstellungen kommt an (#11585): „Mit Serifen“
    /// setzt Mails ohne Schriftangabe in Serif, eine gewählte Schrift geht
    /// vor. Was die Mail selbst nennt, bleibt.
    #[test]
    fn vorgabeschrift_aus_dem_auftrag() {
        use parley::fontique::GenericFamily;
        let html = r#"<body><p>Ohneangabe</p><p style="font-family:Unbekannt">Unbekannt</p>
            <p style="font-family:sans-serif">Gattungsans</p>
            <p style="font-family:serif">Gattungserif</p>
            <p style="font-family:monospace">Gattungmono</p></body>"#;
        let mit = |vorgabe: Vorgabeschrift| {
            let auftrag = Auftrag {
                html: Arc::from(html),
                breite: 600.0,
                skala: 1.0,
                bilder: HashMap::new(),
                dunkel: false,
                rand: 0.0,
                vorgabeschrift: vorgabe,
            };
            let mut seite = Seite::neu(&auftrag);
            seite.darstellen(&auftrag);
            schrift_je_wort(&seite)
        };
        let serif = mit(Vorgabeschrift {
            gattung: Gattung::MitSerifen,
            schrift: None,
        });
        assert!(serif["Ohneangabe"] == serif["Gattungserif"]);
        assert!(serif["Unbekannt"] == serif["Gattungserif"]);
        assert!(serif["Gattungsans"] != serif["Gattungserif"]);

        // Eine bestimmte Schrift: die dicktengleiche des Systems, damit sie
        // sich von beiden Gattungen unterscheidet.
        let mut kontext = schriften();
        let kennung = kontext
            .collection
            .generic_families(GenericFamily::Monospace)
            .next()
            .expect("eine dicktengleiche Schrift");
        let name = kontext
            .collection
            .family_name(kennung)
            .expect("Name")
            .to_owned();
        assert!(installierte_schriften().contains(&name));
        let gewaehlt = mit(Vorgabeschrift {
            gattung: Gattung::Serifenlos,
            schrift: Some(name),
        });
        assert!(gewaehlt["Ohneangabe"] == gewaehlt["Gattungmono"]);
        assert!(gewaehlt["Unbekannt"] == gewaehlt["Gattungmono"]);
        assert!(gewaehlt["Gattungsans"] != gewaehlt["Gattungmono"]);
    }

    /// Ändert sich nur die Vorgabeschrift, wird die Seite neu gebaut — die
    /// offene Mail folgt der Einstellung sofort.
    #[test]
    fn neue_vorgabeschrift_baut_neu() {
        let auftrag = Auftrag {
            html: Arc::from("<p>x</p>"),
            breite: 200.0,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let seite = Seite::neu(&auftrag);
        assert!(seite.passt(&auftrag));
        assert!(!seite.passt(&Auftrag {
            vorgabeschrift: Vorgabeschrift {
                gattung: Gattung::MitSerifen,
                schrift: None,
            },
            ..auftrag.clone()
        }));
    }

    /// Zeilen mit `line-height: normal` sind so hoch wie in Thunderbird
    /// (#11545): Bei Liberation Sans (Ersatz für Arial) in 16 px 19 statt
    /// 18 Punkte, in 10 px 13 statt 11. Auch eine Leerzeile aus einem
    /// blossen `<br>` zählt so — sie hat keinen Text, nur ihre Schrift.
    #[test]
    fn zeilenhoehe_normal_wie_thunderbird() {
        let darstellung = darstellen(
            r#"<body style="margin:0">
               <div style="font-family:Arial;font-size:16px">eins<br>zwei<br><br>drei</div>
               <div style="font-family:Arial;font-size:10px">eins<br>zwei</div>
               <p style="margin:0;font-family:Arial;font-size:13.333px">zehn Punkt</p></body>"#,
            400.0,
        );
        let arial = zeilenhoehe::metriken_fuer("Arial").expect("Arial hat einen Ersatz");
        let zeile = |groesse| zeilenhoehe::normal_wie_gecko(&arial, groesse);
        let erwartet = 4.0 * zeile(16.0) + 2.0 * zeile(10.0) + zeile(13.333);
        assert_eq!(darstellung.hoehe, erwartet);
    }

    /// Glyphen sind gehintet wie in Thunderbird mit `hintslight` (#11545):
    /// FreeType nimmt dort den Autohinter, nicht den Bytecode der Schrift.
    /// In 10 pt ist ein „P“ in Liberation Sans dann 9 Punkte hoch; mit dem
    /// Bytecode waren es 10, und die Schrift wirkte wie eine andere.
    #[test]
    fn glyphen_gehintet_wie_thunderbird() {
        // Gemessen an Liberation Sans, dem Ersatz für Arial auf Linux.
        let Some(arial) = zeilenhoehe::metriken_fuer("Arial") else {
            return;
        };
        if arial.hhea != [1854, -434, 67] {
            return;
        }
        let darstellung = darstellen(
            r#"<body style="margin:0"><div style="font-family:Arial;font-size:13.333px;padding:4px 8px">P</div></body>"#,
            60.0,
        );
        let dunkle_zeilen = (0..darstellung.hoehe as u32)
            .filter(|&y| (0..60).any(|x| pixel(&darstellung, x, y)[0] < 60))
            .count();
        assert_eq!(dunkle_zeilen, 9);
    }

    /// Meldet das System für „sans-serif“ nichts, nimmt der Ersatz eine
    /// andere vorhandene serifenlose Schrift — nie die Serifenschrift.
    #[test]
    fn ersatz_ohne_gattungsschrift_bleibt_serifenlos() {
        use parley::fontique::{Collection, CollectionOptions, GenericFamily};
        let mut sammlung = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let serif = sammlung.generic_families(GenericFamily::Serif).next();
        let serif = serif
            .map(|kennung| schriftdateien(&mut sammlung, kennung))
            .unwrap_or_default();
        ersatzschriften_mit(&mut sammlung, |sammlung, gattung| {
            if gattung == GenericFamily::SansSerif {
                Vec::new()
            } else {
                sammlung.generic_families(gattung).collect()
            }
        });
        let arial = sammlung.family_id("Arial").expect("Arial ersetzt");
        let ersatz = schriftdateien(&mut sammlung, arial);
        assert!(!ersatz.is_empty());
        for datei in &ersatz {
            assert!(
                serif.iter().all(|s| s.data() != datei.data()),
                "Arial liegt auf der Serifenschrift"
            );
        }
    }

    #[test]
    fn der_faden_zeichnet_und_findet_verweise() {
        let zeichner = Zeichner::starten();
        let auftrag = Auftrag {
            html: Arc::from(
                r#"<body style="margin:0"><a href="mailto:a@b.de" style="display:block;height:50px">x</a></body>"#,
            ),
            breite: 300.0,
            skala: 2.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand: 0.0,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let darstellung =
            futures_executor::block_on(zeichner.zeichnen("n1".to_owned(), auftrag)).unwrap();
        assert_eq!(darstellung.kacheln[0].breite, 600);
        let ziel =
            futures_executor::block_on(zeichner.verweis_bei("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(
            ziel,
            Some(Verweis {
                ziel: "mailto:a@b.de".to_owned(),
                text: "x".to_owned()
            })
        );
        zeichner.vergessen("n1".to_owned());
        let weg =
            futures_executor::block_on(zeichner.verweis_bei("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(weg, None);
    }

    /// Postmark: Kopfzeile ohne Breiten, darunter „Gesamt“ mit 80 %. Blitz
    /// liest Spaltenbreiten nur aus der ersten Zeile; ein Browser aus allen.
    #[test]
    fn spaltenbreiten_spaeterer_zeilen_gelten() {
        let darstellung = darstellen(
            r#"<body style="margin:0;font-size:12px"><table width="600" cellpadding="0" cellspacing="0">
               <tr><th align="left">Beschreibung</th><th align="right">Betrag</th></tr>
               <tr><td width="80%" style="background:#ff0000;height:40px">&nbsp;</td><td width="20%" style="background:#0000ff">&nbsp;</td></tr></table></body>"#,
            600.0,
        );
        assert_eq!(pixel(&darstellung, 470, 40), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 490, 40), [0, 0, 255, 255]);
    }

    /// Mailchimp: In einer Tabelle mit `width="600"` und Rahmen steht eine
    /// zweite mit `width="600"`. Ein Browser liest die Breite einer Tabelle
    /// als Mindestmass und macht sie so breit wie ihren Inhalt; Blitz liess
    /// den Inhalt über den rechten Rahmen laufen.
    #[test]
    fn tabelle_waechst_auf_ihren_inhalt() {
        let darstellung = darstellen(
            r#"<body style="margin:0"><table width="300" cellpadding="0" cellspacing="0" style="border:4px solid #ff0000"><tr><td>
               <table width="300" cellpadding="0" cellspacing="0"><tr><td style="background:#00ff00;height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            400.0,
        );
        // Wie Chromium: Rahmen 0…3, Inhalt 4…303, Rahmen 304…307.
        assert_eq!(pixel(&darstellung, 200, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&darstellung, 302, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&darstellung, 305, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&darstellung, 310, 10), [255, 255, 255, 255]);
    }

    /// `<hr>` wie in Chromium: oben #9a9a9a, unten #eeeeee. Mit `color` und
    /// `size="1"` eine einzige Zeile in der Farbe.
    #[test]
    fn linien_wie_im_browser() {
        let darstellung = darstellen(
            r##"<body style="margin:0;padding:10px"><hr style="margin:0"><div style="height:20px"></div><hr color="#565F73" size="1" noshade style="margin:0"></body>"##,
            200.0,
        );
        assert_eq!(pixel(&darstellung, 100, 10), [0x9a, 0x9a, 0x9a, 255]);
        assert_eq!(pixel(&darstellung, 100, 11), [0xee, 0xee, 0xee, 255]);
        assert_eq!(pixel(&darstellung, 100, 32), [0x56, 0x5f, 0x73, 255]);
        assert_eq!(pixel(&darstellung, 100, 33), [255, 255, 255, 255]);
    }

    /// Ein nicht geladenes Bild ohne Höhe hat keinen Kasten aus den Massen.
    /// Statt spurlos zu verschwinden, steht sein Alt-Text da (wie Chromium).
    /// Ohne Alt-Text bleibt es unsichtbar.
    #[test]
    fn bild_ohne_hoehe_zeigt_seinen_alt_text() {
        let mit = darstellen(
            r#"<body style="margin:0;font-size:16px"><img src="https://fremd.example/held.png" width="200" alt="Bitte Bilder laden" style="display:block;color:#000000"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_ne!(
            pixel(&mit, 100, 5),
            [0, 0, 255, 255],
            "kein Platz für den Alt-Text"
        );
        assert!(mit.hoehe >= 25.0, "{}", mit.hoehe);
        let dunkel = (0..20)
            .flat_map(|y| (2..198).map(move |x| (x, y)))
            .any(|(x, y)| pixel(&mit, x, y)[0] < 100);
        assert!(dunkel, "kein Text im Kasten");

        let ohne = darstellen(
            r#"<body style="margin:0"><img src="https://fremd.example/z.gif" alt="" style="display:block"><div style="background:#0000ff;height:10px"></div></body>"#,
            300.0,
        );
        assert_eq!(pixel(&ohne, 100, 5), [0, 0, 255, 255]);
    }

    /// Word-Tabelle: Zellen mit `width:150pt`, die Tabelle selbst ohne
    /// Breite. Ein Browser schrumpft sie, wenn die Spalte schmaler ist; ist
    /// Platz, bleibt sie so breit, wie die Zellen sagen.
    #[test]
    fn feste_zellbreiten_schrumpfen_mit_der_spalte() {
        let html = r#"<body style="margin:0;font-size:12px"><table border="1" cellspacing="0" cellpadding="0" style="border-collapse:collapse;border:none"><tr>
            <td style="width:150pt;border:solid #000000 1pt;padding:0 5.4pt;background:#ff0000;height:20px">A</td>
            <td style="width:150pt;border:solid #000000 1pt;border-left:none;padding:0 5.4pt;background:#0000ff">B</td></tr></table></body>"#;
        let schmal = darstellen(html, 300.0);
        assert_eq!(schmal.breite, 300.0);
        // Zwei gleiche Spalten teilen sich die 300 Punkte: Grenze bei ~150
        // (ungeschrumpft läge sie bei 214, die zweite Spalte endete bei 428).
        assert_eq!(pixel(&schmal, 130, 12), [255, 0, 0, 255]);
        assert_eq!(pixel(&schmal, 175, 12), [0, 0, 255, 255]);
        let breit = darstellen(html, 700.0);
        assert_eq!(pixel(&breit, 300, 12), [0, 0, 255, 255]);
        assert_eq!(pixel(&breit, 450, 12), [255, 255, 255, 255]);
    }

    /// UPS-Knopf: Tabelle mit `display:inline-block`, eine Zelle mit fester
    /// Breite und zentriertem Text. Das ist keine Tabelle mehr; sie bleibt,
    /// wie sie ist (sonst stand der Text links).
    #[test]
    fn knopf_als_inline_tabelle_bleibt_unangetastet() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0"><table cellpadding="0" cellspacing="0" style="display:inline-block;background:#ffb500"><tr>
               <td align="center" style="width:182px;padding:15px 5px;text-align:center"><a href="https://x.example/" style="display:block">Weiter</a></td></tr></table></body>"#,
            600.0,
            HashMap::new(),
        );
        assert!(
            seite.markiert.is_empty(),
            "{} Markierungen",
            seite.markiert.len()
        );
    }

    /// UPS: Eine Tabelle mit 100 % hält eine mit `width="600"`. In einer
    /// schmalen Spalte wird die äussere so breit wie die innere (Chromium:
    /// `scrollWidth` 600), und gezeichnet wird alles.
    #[test]
    fn prozent_tabelle_waechst_mit_fester_innerer() {
        let darstellung = darstellen(
            r#"<body style="margin:0"><table width="100%" cellpadding="0" cellspacing="0" style="background:#0000ff"><tr><td>
               <table width="600" cellpadding="0" cellspacing="0"><tr><td style="height:20px"></td></tr></table>
               </td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(darstellung.breite, 600.0);
        assert_eq!(pixel(&darstellung, 550, 10), [0, 0, 255, 255]);
    }

    /// Linke Kante und Breite jeder Zelle (`td`, `th`) in Punkten.
    fn zellen(seite: &Seite) -> Vec<(f32, f32)> {
        let mut funde = Vec::new();
        for name in ["th", "td"] {
            elemente_mit(
                &seite.dokument,
                seite.dokument.root_node().id,
                name,
                &mut funde,
            );
        }
        funde.sort_unstable();
        funde
            .into_iter()
            .map(|zelle| {
                let knoten = seite.dokument.get_node(zelle).expect("Zelle");
                (
                    knoten.absolute_position(0.0, 0.0).x,
                    knoten.final_layout().size.width,
                )
            })
            .collect()
    }

    /// Die Job-Tabelle aus GitHubs „Run failed“ (nachgebaut): „Status“ mit
    /// `width:24px` samt 16 Punkten Polster, „Job“ mit 100 %. Blitz setzte
    /// „Status“ senkrecht, ein Buchstabe je Zeile (#11620).
    #[test]
    fn github_lauf_spalten_wie_im_browser() {
        let html = include_str!("../proben/github-lauf.html");
        for breite in [1100.0, 420.0] {
            let (seite, _) = darstellen_mit(html, breite, HashMap::new());
            let mut koepfe = Vec::new();
            elemente_mit(
                &seite.dokument,
                seite.dokument.root_node().id,
                "th",
                &mut koepfe,
            );
            let masse: Vec<(f32, f32)> = koepfe
                .iter()
                .map(|&kopf| {
                    let groesse = seite.dokument.get_node(kopf).unwrap().final_layout().size;
                    (groesse.width, groesse.height)
                })
                .collect();
            let [status, job, anmerkungen] = masse[..] else {
                panic!("{masse:?}");
            };
            // Chromium: 59 / Rest / 98, eine Zeile (21 Punkte) plus Polster.
            assert!((58.0..=62.0).contains(&status.0), "{breite}: {masse:?}");
            assert!(
                (96.0..=102.0).contains(&anmerkungen.0),
                "{breite}: {masse:?}"
            );
            let innen = breite.min(544.0) - 2.0 * 16.0 - 2.0;
            assert!(
                (status.0 + job.0 + anmerkungen.0 - innen).abs() <= 1.0,
                "{breite}: {masse:?}"
            );
            assert!(status.1 <= 54.0, "„Status“ umbrochen: {masse:?}");
        }
    }

    /// Eine feste Breite ist ein Wunsch: Schmaler als ihr längstes Wort wird
    /// eine Spalte nicht, mit und ohne eigene Breite der Tabelle.
    #[test]
    fn feste_spalte_ist_nie_schmaler_als_ihr_wort() {
        for (fall, tabelle, zelle) in [
            ("Tabelle mit Breite", r#"width="100%""#, "width:40px"),
            ("Tabelle ohne Breite", "", "width:40px"),
            (
                "Polster in der Breite",
                r#"width="100%""#,
                "width:40px;box-sizing:border-box;padding-left:20px",
            ),
        ] {
            let html = format!(
                r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" {tabelle}><tr>
                   <td style="{zelle}">Bezeichnung</td><td>Wert</td></tr></table></body>"#
            );
            let (seite, darstellung) = darstellen_mit(&html, 500.0, HashMap::new());
            let zellen = zellen(&seite);
            assert!(zellen[0].1 > 80.0, "{fall}: {zellen:?}");
            assert!(
                (zellen[1].0 - zellen[0].1).abs() <= 1.0,
                "{fall}: {zellen:?}"
            );
            assert_eq!(darstellung.hoehe, 20.0, "{fall}: Wort umbrochen");
        }
    }

    /// Gehoben wird auf das längste WORT, nicht auf die ganze Zeile: Mehrere
    /// Wörter brechen in der festen Breite um, wie im Browser. Und neben einer
    /// Spalte mit 100 % stehen die anderen so schmal wie ihr längstes Wort.
    #[test]
    fn feste_spalte_bricht_zwischen_woertern_um() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">viele kurze Worte stehen hier drin und brechen um</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(zellen(&seite)[0].1, 100.0);

        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td>kurz kurz kurz kurz</td><td style="width:100%">Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let breite = zellen(&seite)[0].1;
        assert!((20.0..45.0).contains(&breite), "{breite}");
    }

    /// Steht in der festen Spalte eine Tabelle, die selbst gemessen wird,
    /// zählt deren Bedarf samt Polster mit.
    #[test]
    fn feste_spalte_haelt_eine_innere_tabelle() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:40px;padding:0 5px"><table cellpadding="0" cellspacing="0"><tr><td style="width:10px">Bezeichnung</td></tr></table></td>
               <td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        let zellen = zellen(&seite);
        assert!(zellen[1].1 > 80.0, "{zellen:?}");
        assert!(zellen[0].1 >= zellen[1].1 + 10.0, "{zellen:?}");
    }

    /// Foundation (Hetzner): Die Tabelle sagt 580, ihre Zelle 564 samt zweimal
    /// 16 Punkten Polster. Im Browser gilt die Tabelle (Bug #1911).
    #[test]
    fn feste_zellen_sprengen_die_feste_tabelle_nicht() {
        // Genau so steht es bei Hetzner: 100 % in einer Zelle, die allein in
        // einer Tabelle mit 580 Punkten steht.
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font:16px/20px Arial"><table style="width:580px;border:1px solid;border-collapse:collapse"><tr><td style="padding:0">
               <table style="width:100%;border-collapse:collapse"><tr><th style="width:564px;padding:16px">Wort</th></tr></table></td></tr></table></body>"#,
            700.0,
            HashMap::new(),
        );
        assert!(
            zellen(&seite).iter().all(|(_, breite)| *breite == 578.0),
            "{:?}",
            zellen(&seite)
        );
        for (tabelle, zellbreiten, erwartet) in [
            ("580px", &[564][..], &[580.0][..]),
            ("580px", &[400, 400], &[290.0, 290.0]),
            ("100%", &[564], &[580.0]),
        ] {
            let zeile: String = zellbreiten
                .iter()
                .map(|breite| format!(r#"<th style="width:{breite}px;padding:16px">Wort</th>"#))
                .collect();
            let (seite, _) = darstellen_mit(
                &format!(
                    r#"<body style="margin:0;font:16px/20px Arial"><div style="width:580px"><table style="width:{tabelle};border-collapse:collapse"><tr>{zeile}</tr></table></div></body>"#
                ),
                700.0,
                HashMap::new(),
            );
            let breiten: Vec<f32> = zellen(&seite).iter().map(|(_, breite)| *breite).collect();
            assert_eq!(breiten, erwartet);
        }
    }

    /// Eine feste Breite, in die ihr Inhalt passt, bleibt, wie sie ist.
    #[test]
    fn feste_spalte_mit_platz_behaelt_ihre_breite() {
        let (seite, _) = darstellen_mit(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:200px">kurz</td><td>Wert</td></tr></table></body>"#,
            500.0,
            HashMap::new(),
        );
        assert_eq!(zellen(&seite), [(0.0, 200.0), (200.0, 300.0)]);
    }

    /// Ein Wurm in einer festen Spalte dehnt die Mail nicht, er wird
    /// umbrochen (Bug #1849).
    #[test]
    fn wurm_in_fester_spalte_wird_weiter_umbrochen() {
        let html = format!(
            r#"<body style="margin:0;font:16px/20px Arial"><table cellpadding="0" cellspacing="0" width="100%"><tr>
               <td style="width:100px">{}</td><td>Wert</td></tr></table></body>"#,
            "Y".repeat(200)
        );
        let (seite, darstellung) = darstellen_mit(&html, 300.0, HashMap::new());
        assert_eq!(darstellung.breite, 300.0);
        assert_eq!(zellen(&seite)[0].1, 100.0);
        assert!(darstellung.hoehe > 100.0, "{}", darstellung.hoehe);
    }

    /// Nach einer schwebenden Tabelle mit 100 % ist daneben kein Platz: Die
    /// nächste steht darunter. Blitz setzte sie rechts neben die Seite, und
    /// der Abstand fehlte (GitHub, #11620). Ist Platz, bleibt sie daneben.
    #[test]
    fn tabelle_rutscht_unter_eine_schwebende_ohne_platz_daneben() {
        let html = |breite: &str| {
            format!(
                r##"<body style="margin:0;font:16px/20px Arial"><table align="left" width="{breite}" cellpadding="0" cellspacing="0"><tr><td style="background:#ff0000">Kopf</td></tr></table>
                   <table cellpadding="0" cellspacing="0"><tr><td height="16" style="font-size:16px;line-height:16px">&nbsp;</td></tr></table>
                   <div style="background:#0000ff;height:10px"></div></body>"##
            )
        };
        let voll = darstellen(&html("100%"), 400.0);
        assert_eq!(voll.breite, 400.0);
        assert_eq!(pixel(&voll, 200, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&voll, 200, 28), [255, 255, 255, 255], "Abstand fehlt");
        assert_eq!(pixel(&voll, 200, 40), [0, 0, 255, 255]);
        let (seite, _) = darstellen_mit(&html("100"), 400.0, HashMap::new());
        assert_eq!(zellen(&seite)[1].0, 100.0, "steht nicht mehr daneben");
    }

    /// Was breiter ist als die Spalte, wird ganz gezeichnet — die Oberfläche
    /// rollt dann waagerecht (wie Thunderbird), statt abzuschneiden.
    #[test]
    fn zu_breite_mail_wird_ganz_gezeichnet() {
        let breit = darstellen(
            r#"<body style="margin:0"><div style="width:600px;height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(breit.breite, 600.0);
        assert_eq!(breit.kacheln[0].breite, 600);
        assert_eq!(pixel(&breit, 550, 10), [255, 0, 0, 255]);
        let passend = darstellen(
            r#"<body style="margin:0"><div style="height:20px;background:#ff0000"></div></body>"#,
            300.0,
        );
        assert_eq!(passend.breite, 300.0);
    }

    /// Blitz (0.3.0-beta.7) zeichnet bei `border-collapse: collapse` den
    /// linken Rahmen der Tabelle nicht und die Rahmen der Zellen gar nicht.
    /// Mailchimp setzt `collapse` für alle Tabellen: Der Rahmen um den
    /// Inhalt fehlte (#11530).
    #[test]
    fn rahmen_zusammenfallender_tabellen_werden_gezeichnet() {
        let darstellung = darstellen(
            r#"<body style="margin:0;background:#ffffff"><table style="border-collapse:collapse;border:4px solid #ff0000;width:200px"><tr><td style="height:30px;background:#eeeeee;border-bottom:4px solid #0000ff">x</td><td style="background:#dddddd">y</td></tr><tr><td style="height:30px">z</td><td>w</td></tr></table></body>"#,
            300.0,
        );
        assert_eq!(
            pixel(&darstellung, 1, 20),
            [255, 0, 0, 255],
            "linker Rahmen"
        );
        let blau = (30..50).any(|y| pixel(&darstellung, 40, y) == [0, 0, 255, 255]);
        assert!(blau, "Rahmen der Zelle");
    }

    /// Linke Kante und Zeile des ersten roten Bildpunkts (von oben).
    fn erstes_rot(darstellung: &Darstellung) -> Option<(u32, u32)> {
        let breite = darstellung.kacheln[0].breite;
        let hoehe: u32 = darstellung.kacheln.iter().map(|k| k.hoehe).sum();
        (0..hoehe).find_map(|y| {
            (0..breite)
                .find(|&x| {
                    let [r, g, b, _] = pixel(darstellung, x, y);
                    r > 200 && g < 60 && b < 60
                })
                .map(|x| (x, y))
        })
    }

    fn darstellen_mit_rand(html: &str, breite: f32, rand: f32) -> (Seite, Darstellung) {
        let auftrag = Auftrag {
            html: Arc::from(html),
            breite,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let mut seite = Seite::neu(&auftrag);
        let darstellung = seite.darstellen(&auftrag);
        (seite, darstellung)
    }

    /// Jede Art, mit der Mails ihren Inhalt mittig setzen, an der Stelle,
    /// an der Chromium (headless, 600 breit) den Inhalt zeichnet (#11580).
    /// Je einmal ohne DOCTYPE (Quirks, wie die meisten Mails) und mit.
    #[test]
    fn zentriertes_steht_wo_chromium_es_zeichnet() {
        const BLOCK: &str = r#"<div style="width:200px;height:40px;background:#ff0000"></div>"#;
        const ZEILE: &str = r#"<span style="display:inline-block;width:200px;height:40px;background:#ff0000"></span>"#;
        let tabelle = |merkmale: &str| {
            format!(
                r#"<table {merkmale} width="200" cellpadding="0" cellspacing="0"><tr><td style="height:40px;background:#ff0000"></td></tr></table>"#
            )
        };
        let aussen = |zelle: &str, inhalt: &str| {
            format!(
                r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><td {zelle}>{inhalt}</td></tr></table>"#
            )
        };
        let t = tabelle("");
        let faelle: Vec<(&str, String, u32)> = vec![
            ("table align=center", tabelle(r#"align="center""#), 200),
            ("TABLE ALIGN=CENTER", tabelle(r#"ALIGN="CENTER""#), 200),
            (
                "table align=center, Mail setzt margin-left",
                tabelle(r#"align="center" style="margin-left:0""#),
                0,
            ),
            (
                "table align=center in td align=left",
                aussen(r#"align="left""#, &tabelle(r#"align="center""#)),
                200,
            ),
            (
                "table align=center in 400er div",
                format!(
                    r#"<div style="width:400px">{}</div>"#,
                    tabelle(r#"align="center""#)
                ),
                100,
            ),
            ("table align=right", tabelle(r#"align="right""#), 400),
            ("center > div", format!("<center>{BLOCK}</center>"), 200),
            ("center > table", format!("<center>{t}</center>"), 200),
            (
                "center > inline-block",
                format!("<center>{ZEILE}</center>"),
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
                format!(r#"<div align="center">{ZEILE}</div>"#),
                200,
            ),
            (
                "p align=center > inline-block",
                format!(r#"<p align="center" style="margin:0">{ZEILE}</p>"#),
                200,
            ),
            (
                "td align=center > table",
                aussen(r#"align="center""#, &t),
                200,
            ),
            (
                "td align=center > div",
                aussen(r#"align="center""#, BLOCK),
                200,
            ),
            (
                "td align=center > inline-block",
                aussen(r#"align="center""#, ZEILE),
                200,
            ),
            (
                "td align=right > table",
                aussen(r#"align="right""#, &t),
                400,
            ),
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
                tabelle(r#"style="margin:0 auto""#),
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
                format!(r#"<div style="text-align:center">{ZEILE}</div>"#),
                200,
            ),
            (
                "td text-align:center > table",
                aussen(r#"style="text-align:center""#, &t),
                0,
            ),
        ];
        let mut falsch = Vec::new();
        for (name, inhalt, erwartet) in &faelle {
            for doctype in ["", "<!DOCTYPE html>"] {
                let html = format!(
                    r#"{doctype}<html><body style="margin:0;background:#fff">{inhalt}</body></html>"#
                );
                let links = erstes_rot(&darstellen(&html, 600.0)).map(|(x, _)| x);
                if links.is_none_or(|x| x.abs_diff(*erwartet) > 1) {
                    falsch.push(format!("{name} {doctype}: {links:?} statt {erwartet}"));
                }
            }
        }
        assert!(falsch.is_empty(), "{falsch:#?}");
    }

    /// Der Inhalt rückt ringsum ein, der Grund der Mail reicht bis an die
    /// Kante — auch wenn die Mail ihre Abstände auf 0 setzt.
    #[test]
    fn rand_rueckt_den_inhalt_ein_und_der_grund_bleibt_an_der_kante() {
        let html = r#"<html><head><style>html, body { margin: 0; padding: 0; }</style></head>
            <body style="background:#00ff00"><div style="height:40px;background:#ff0000"></div></body></html>"#;
        let (_, darstellung) = darstellen_mit_rand(html, 300.0, RAND);
        let gruen = [0, 255, 0, 255];
        let rot = [255, 0, 0, 255];
        assert_eq!(darstellung.breite, 300.0);
        assert_eq!(darstellung.hoehe, 40.0 + 2.0 * RAND);
        assert_eq!(pixel(&darstellung, 0, 0), gruen);
        assert_eq!(pixel(&darstellung, 15, 16), gruen);
        assert_eq!(pixel(&darstellung, 16, 15), gruen);
        assert_eq!(pixel(&darstellung, 16, 16), rot);
        assert_eq!(pixel(&darstellung, 283, 55), rot);
        assert_eq!(pixel(&darstellung, 284, 55), gruen);
        assert_eq!(pixel(&darstellung, 150, 56), gruen);
        assert_eq!(pixel(&darstellung, 299, 71), gruen);
    }

    /// Ein Abstand ist nie der Grund für waagerechtes Rollen: Eine Mail mit
    /// fester Breite, die ohne Abstand passt, passt auch mit — er wird
    /// kleiner. Passt sie ohnehin nicht, rollt sie wie vorher.
    #[test]
    fn rand_schafft_kein_waagerechtes_rollen() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        for (spalte, breite, links) in [
            (700.0, 700.0, 16),
            (632.0, 632.0, 16),
            (616.0, 616.0, 8),
            (601.0, 601.0, 0),
            (590.0, 600.0, 0),
        ] {
            // Oben bleibt der volle Abstand, auch wenn es seitlich eng wird.
            let (_, darstellung) = darstellen_mit_rand(html, spalte, RAND);
            assert_eq!(darstellung.breite, breite, "Spalte {spalte}");
            assert_eq!(
                erstes_rot(&darstellung),
                Some((links, 16)),
                "Spalte {spalte}"
            );
        }
    }

    /// Wird das Fenster wieder breit, kommt der volle Abstand zurück.
    #[test]
    fn rand_waechst_mit_der_spalte_wieder() {
        let html = r#"<body style="margin:0"><div style="width:600px;height:40px;background:#ff0000"></div></body>"#;
        let auftrag = |breite| Auftrag {
            html: Arc::from(html),
            breite,
            skala: 1.0,
            bilder: HashMap::new(),
            dunkel: false,
            rand: RAND,
            vorgabeschrift: Vorgabeschrift::default(),
        };
        let mut seite = Seite::neu(&auftrag(610.0));
        assert_eq!(
            erstes_rot(&seite.darstellen(&auftrag(610.0))),
            Some((5, 16))
        );
        assert_eq!(
            erstes_rot(&seite.darstellen(&auftrag(800.0))),
            Some((16, 16))
        );
        assert!(!seite.passt(&Auftrag {
            rand: 0.0,
            ..auftrag(800.0)
        }));
    }
}
