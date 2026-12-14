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

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use futures_channel::oneshot;

use anyrender::{ImageRenderer, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{BaseDocument, DocumentConfig, FontContext};
use blitz_html::HtmlDocument;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};

/// Höhe einer Kachel in Bildpunkten. Ein langer Newsletter ist schnell
/// 10 000 Punkte hoch; als EIN Bild sprengte er die Texturgrenze der
/// Grafikkarte (oft 8192 oder 16384) und die `u16`-Grenze von `vello_cpu`.
pub const KACHELHOEHE: u32 = 1024;

/// Mehr zeichnen wir nicht. Was darüber hinausgeht, ist keine Mail mehr,
/// sondern ein Angriff auf den Speicher.
pub const HOECHSTE_HOEHE: u32 = 60_000;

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
}

/// Ein Streifen fertiger Pixel.
#[derive(Clone)]
pub struct Kachel {
    /// Oberkante in Bildpunkten (nicht logisch).
    pub oben: u32,
    pub breite: u32,
    pub hoehe: u32,
    /// RGBA, 8 Bit je Kanal, deckend (der Grund ist weiss gefüllt).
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
    ) -> oneshot::Receiver<Option<String>> {
        let (antwort, empfang) = oneshot::channel();
        let _ = self.befehle.send(Befehl::VerweisBei {
            schluessel,
            x,
            y,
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
        let mut letzter_auftrag: HashMap<String, usize> = HashMap::new();
        for (stelle, befehl) in stapel.iter().enumerate() {
            if let Befehl::Zeichnen { schluessel, .. } = befehl {
                letzter_auftrag.insert(schluessel.clone(), stelle);
            }
        }
        for (stelle, befehl) in stapel.into_iter().enumerate() {
            match befehl {
                Befehl::Zeichnen {
                    schluessel,
                    auftrag,
                    antwort,
                } => {
                    if letzter_auftrag.get(&schluessel) != Some(&stelle) || antwort.is_canceled() {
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
                        .and_then(|seite| verweis_bei(&seite.dokument, x, y));
                    let _ = antwort.send(ziel);
                }
                Befehl::Vergessen { schluessel } => {
                    seiten.remove(&schluessel);
                }
            }
        }
    }
}

/// Ein zerlegtes, gelayoutetes Dokument samt dem, woraus es entstand.
struct Seite {
    dokument: BaseDocument,
    html: Arc<str>,
    bilder: Vec<String>,
    breite_px: u32,
    skala: f32,
    fehlende: Vec<String>,
    zuletzt: u64,
}

impl Seite {
    fn neu(auftrag: &Auftrag) -> Self {
        let skala = skala(auftrag.skala);
        let breite_px = breite_px(auftrag.breite, skala);
        let anbieter = Arc::new(OhneNetz::neu(&auftrag.bilder));
        let konfiguration = DocumentConfig {
            viewport: Some(Viewport::new(
                breite_px,
                KACHELHOEHE,
                skala,
                // Der Dunkelmodus der Mails ist ein eigener Auftrag (#11387).
                // Bis dahin: hell, wie die Mail gemeint ist.
                ColorScheme::Light,
            )),
            // Relative Adressen dürfen nirgendwohin auflösen, was es gibt.
            base_url: Some("about:blank".to_owned()),
            net_provider: Some(anbieter.clone() as Arc<dyn NetProvider>),
            font_ctx: Some(schriften()),
            ..DocumentConfig::default()
        };

        let mut dokument = HtmlDocument::from_html(&auftrag.html, konfiguration).into_inner();
        // Der Anbieter antwortet sofort; die Antworten liegen danach in der
        // Warteschlange des Dokuments, und `resolve` arbeitet sie ab.
        dokument.resolve_at_time_origin();
        Self {
            dokument,
            html: auftrag.html.clone(),
            bilder: bildschluessel(&auftrag.bilder),
            breite_px,
            skala,
            fehlende: anbieter.fehlende(),
            zuletzt: 0,
        }
    }

    /// Dasselbe HTML mit denselben Bildern: dann reicht neu auslegen.
    fn passt(&self, auftrag: &Auftrag) -> bool {
        (Arc::ptr_eq(&self.html, &auftrag.html) || *self.html == *auftrag.html)
            && self.bilder == bildschluessel(&auftrag.bilder)
    }

    fn darstellen(&mut self, auftrag: &Auftrag) -> Darstellung {
        let beginn = Instant::now();
        let skala = skala(auftrag.skala);
        let breite_px = breite_px(auftrag.breite, skala);
        if breite_px != self.breite_px || skala != self.skala {
            self.dokument.set_viewport(Viewport::new(
                breite_px,
                KACHELHOEHE,
                skala,
                ColorScheme::Light,
            ));
            self.breite_px = breite_px;
            self.skala = skala;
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

        let mut kacheln = Vec::new();
        let mut oben = 0;
        while oben < hoehe_px {
            let hoehe = KACHELHOEHE.min(hoehe_px - oben);
            kacheln.push(kachel(&mut self.dokument, breite_px, oben, hoehe, skala));
            oben += hoehe;
        }
        self.dokument
            .set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });

        Darstellung {
            hoehe: hoehe_px as f32 / skala,
            breite: breite_px as f32 / skala,
            skala,
            kacheln,
            fehlende: self.fehlende.clone(),
            dauer: beginn.elapsed(),
        }
    }
}

fn bildschluessel(bilder: &HashMap<String, Arc<Vec<u8>>>) -> Vec<String> {
    let mut schluessel: Vec<String> = bilder.keys().cloned().collect();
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

fn breite_px(breite: f32, skala: f32) -> u32 {
    (breite.clamp(80.0, 4000.0) * skala).round() as u32
}

fn verweis_bei(dokument: &BaseDocument, x: f32, y: f32) -> Option<String> {
    let treffer = dokument.hit(x, y)?;
    let mut knoten = dokument.get_node(treffer.node_id);
    while let Some(aktuell) = knoten {
        if let Some(element) = aktuell.element_data()
            && &*element.name.local == "a"
            && let Some(ziel) = element.attr(blitz_dom::local_name!("href"))
        {
            let ziel = ziel.trim();
            if !ziel.is_empty() && !ziel.starts_with('#') {
                return Some(ziel.to_owned());
            }
        }
        knoten = aktuell.parent.and_then(|id| dokument.get_node(id));
    }
    None
}

fn kachel(dokument: &mut BaseDocument, breite: u32, oben: u32, hoehe: u32, skala: f32) -> Kachel {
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
            // ohnehin (vello liefert vormultipliziertes Alpha).
            szene.fill(
                peniko::Fill::NonZero,
                kurbo::Affine::IDENTITY,
                peniko::Color::WHITE,
                None,
                &kurbo::Rect::new(0.0, 0.0, f64::from(breite), f64::from(hoehe)),
                anyrender::AntiAliasing::default(),
            );
            blitz_paint::paint_scene(szene, dokument, f64::from(skala), breite, hoehe, 0, 0);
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
        .get_or_init(|| Mutex::new(FontContext::default()))
        .lock()
        .map(|kontext| kontext.clone())
        .unwrap_or_default()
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
        };
        let darstellung =
            futures_executor::block_on(zeichner.zeichnen("n1".to_owned(), auftrag)).unwrap();
        assert_eq!(darstellung.kacheln[0].breite, 600);
        let ziel =
            futures_executor::block_on(zeichner.verweis_bei("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(ziel.as_deref(), Some("mailto:a@b.de"));
        zeichner.vergessen("n1".to_owned());
        let weg =
            futures_executor::block_on(zeichner.verweis_bei("n1".to_owned(), 10.0, 10.0)).unwrap();
        assert_eq!(weg, None);
    }
}
