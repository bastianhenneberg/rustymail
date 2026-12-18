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

use super::{
    Ausrichtung, Blockart, Inlinebild, Lauf, Schreibblock, Schreibdokument, Schriftgroesse,
};

// ─── Hinaus ────────────────────────────────────────────────────────────────

/// Das ganze HTML-Dokument einer Mail.
pub fn als_html(dokument: &Schreibdokument) -> String {
    html_rahmen(&als_html_koerper(dokument))
}

/// Steht am `<body>` jeder formatiert gebauten Mail. Daran erkennt der
/// Kern einen eigenen Entwurf vom Server als formatiert wieder — auch wenn
/// er eine HTML-Signatur trägt wie ein Klartext-Entwurf mit Signatur.
pub(crate) const FORMATIERT_MARKE: &str = "data-rustymail-formatiert";

pub(crate) fn html_rahmen(koerper: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head>\
         <body style=\"font-family:sans-serif\" {FORMATIERT_MARKE}=\"1\">\n{koerper}</body></html>\n"
    )
}

/// Nur der Inhalt von `<body>`.
pub fn als_html_koerper(dokument: &Schreibdokument) -> String {
    bloecke_als_html(&dokument.bloecke)
}

pub(crate) const ZITAT_ANFANG: &str = "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:2px solid #ccc;padding-left:1ex\">";

/// Eine Folge von Blöcken als HTML. Eigene Funktion, weil beim Bauen einer
/// Mail die Signatur zwischen eigenen Text und Zitat kommt.
pub(crate) fn bloecke_als_html(bloecke: &[Schreibblock]) -> String {
    let mut aus = String::with_capacity(bloecke.len() * 48);
    let mut tiefe = 0u32;
    // Offene Listen von außen nach innen: (nummeriert, Punkt offen).
    let mut listen: Vec<(bool, bool)> = Vec::new();

    fn listen_schliessen(aus: &mut String, listen: &mut Vec<(bool, bool)>, bis: usize) {
        while listen.len() > bis {
            let (nummeriert, punkt_offen) = listen.pop().unwrap_or_default();
            if punkt_offen {
                aus.push_str("</li>");
            }
            aus.push_str(if nummeriert { "</ol>\n" } else { "</ul>\n" });
        }
    }

    for block in bloecke {
        if block.zitat != tiefe || !block.art.ist_liste() {
            listen_schliessen(&mut aus, &mut listen, 0);
        }
        while tiefe > block.zitat {
            aus.push_str("</blockquote>\n");
            tiefe -= 1;
        }
        while tiefe < block.zitat {
            aus.push_str(ZITAT_ANFANG);
            aus.push('\n');
            tiefe += 1;
        }
        let groesse = block_stil(block, "");
        match &block.art {
            Blockart::Absatz => {
                aus.push_str(&format!("<div{groesse}>"));
                laeufe_als_html(&block.laeufe, &mut aus);
                aus.push_str("</div>\n");
            }
            Blockart::Ueberschrift { stufe } => {
                let stufe = (*stufe).clamp(1, 3);
                let stil = block_stil(block, "margin:0");
                aus.push_str(&format!("<h{stufe}{stil}>"));
                laeufe_als_html(&block.laeufe, &mut aus);
                aus.push_str(&format!("</h{stufe}>\n"));
            }
            Blockart::Aufzaehlung { ebene } | Blockart::Nummeriert { ebene } => {
                let nummeriert = matches!(block.art, Blockart::Nummeriert { .. });
                let ziel = *ebene as usize + 1;
                if listen.len() > ziel {
                    listen_schliessen(&mut aus, &mut listen, ziel);
                }
                if listen.len() == ziel && listen.last().is_some_and(|l| l.0 != nummeriert) {
                    listen_schliessen(&mut aus, &mut listen, ziel - 1);
                }
                if listen.len() == ziel
                    && let Some(oben) = listen.last_mut()
                    && oben.1
                {
                    aus.push_str("</li>\n");
                    oben.1 = false;
                }
                while listen.len() < ziel {
                    aus.push_str(if nummeriert {
                        "<ol style=\"margin:0;padding-left:1.5em\">\n"
                    } else {
                        "<ul style=\"margin:0;padding-left:1.5em\">\n"
                    });
                    listen.push((nummeriert, false));
                }
                aus.push_str(&format!("<li{groesse}>"));
                laeufe_als_html(&block.laeufe, &mut aus);
                if let Some(oben) = listen.last_mut() {
                    oben.1 = true;
                }
            }
            Blockart::Bewahrt { html } => {
                // Noch einmal bereinigen, obwohl es beim Hereinkommen schon
                // geschah: Ein gespeicherter Entwurf kann von einem älteren,
                // nachgiebigeren Bereiniger stammen, und über die FFI-Grenze
                // kommt jedes Dokument. Was hinausgeht, geht an fremde
                // Mailprogramme (#11537). Harmloses bleibt bytegleich.
                aus.push_str(crate::koerper::bereinigen(html.trim()).trim());
                aus.push('\n');
            }
        }
    }
    listen_schliessen(&mut aus, &mut listen, 0);
    while tiefe > 0 {
        aus.push_str("</blockquote>\n");
        tiefe -= 1;
    }
    aus
}

/// Das `style`-Attribut eines Blocks: `vorweg`, Größe und Ausrichtung.
fn block_stil(block: &Schreibblock, vorweg: &str) -> String {
    let mut teile: Vec<String> = Vec::new();
    if !vorweg.is_empty() {
        teile.push(vorweg.to_owned());
    }
    if let Some(px) = block.groesse.pixel() {
        teile.push(format!("font-size:{px}px"));
    }
    if let Some(wert) = block.ausrichtung.css() {
        teile.push(format!("text-align:{wert}"));
    }
    if teile.is_empty() {
        String::new()
    } else {
        format!(" style=\"{}\"", teile.join(";"))
    }
}

fn laeufe_als_html(laeufe: &[Lauf], aus: &mut String) {
    let text: String = laeufe.iter().map(|lauf| lauf.text.as_str()).collect();
    if text.is_empty() {
        // Ohne `<br>` hat ein leerer Absatz keine Höhe.
        aus.push_str("<br>");
        return;
    }
    let zeichen: Vec<char> = text.chars().collect();
    let mut stelle = 0usize; // Zeichen-Stelle im ganzen Block
    for lauf in laeufe {
        if let Some(bild) = &lauf.bild {
            aus.push_str(&bild_marke(bild, lauf.verweis.as_deref()));
            stelle += lauf.text.chars().count();
            continue;
        }
        let mut oeffnen = String::new();
        let mut schliessen: Vec<&str> = Vec::new();
        if let Some(ziel) = &lauf.verweis {
            oeffnen.push_str(&format!("<a href=\"{}\">", attribut_maskieren(ziel)));
            schliessen.push("</a>");
        }
        if let Some(farbe) = &lauf.farbe {
            oeffnen.push_str(&format!("<span style=\"color:{farbe}\">"));
            schliessen.push("</span>");
        }
        for (an, auf, zu) in [
            (lauf.fett, "<b>", "</b>"),
            (lauf.kursiv, "<i>", "</i>"),
            (lauf.unterstrichen, "<u>", "</u>"),
            (lauf.durchgestrichen, "<s>", "</s>"),
        ] {
            if an {
                oeffnen.push_str(auf);
                schliessen.push(zu);
            }
        }
        aus.push_str(&oeffnen);
        for zeichen_hier in lauf.text.chars() {
            let vorher = stelle.checked_sub(1).map(|i| zeichen[i]);
            let nachher = zeichen.get(stelle + 1).copied();
            match zeichen_hier {
                '&' => aus.push_str("&amp;"),
                '<' => aus.push_str("&lt;"),
                '>' => aus.push_str("&gt;"),
                '\n' => aus.push_str("<br>"),
                '\t' => aus.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
                ' ' => {
                    // HTML zieht Leerraum zusammen und wirft ihn am Rand
                    // einer Zeile weg. Wo ein Leerzeichen sonst verschwände,
                    // steht ein festes.
                    let am_rand =
                        matches!(vorher, None | Some('\n')) || matches!(nachher, None | Some('\n'));
                    if am_rand || vorher == Some(' ') {
                        aus.push_str("&nbsp;");
                    } else {
                        aus.push(' ');
                    }
                }
                anderes => aus.push(anderes),
            }
            stelle += 1;
        }
        for zu in schliessen.iter().rev() {
            aus.push_str(zu);
        }
    }
    // Ein Umbruch am Ende braucht ein zweites `<br>`, sonst sieht man ihn nicht.
    if text.ends_with('\n') {
        aus.push_str("<br>");
    }
}

fn bild_marke(bild: &Inlinebild, verweis: Option<&str>) -> String {
    let groesse = if bild.breite > 0 && bild.hoehe > 0 {
        format!(" width=\"{}\" height=\"{}\"", bild.breite, bild.hoehe)
    } else {
        String::new()
    };
    let marke = format!(
        "<img src=\"cid:{}\" alt=\"{}\"{groesse} style=\"max-width:100%;height:auto\">",
        attribut_maskieren(&bild.content_id),
        attribut_maskieren(&bild.alt),
    );
    match verweis {
        Some(ziel) => format!("<a href=\"{}\">{marke}</a>", attribut_maskieren(ziel)),
        None => marke,
    }
}

fn attribut_maskieren(wert: &str) -> String {
    wert.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ─── Herein ────────────────────────────────────────────────────────────────

/// Liest (bereits bereinigtes) HTML als Schreibdokument. Die eingesetzte
/// HTML-Signatur (Marke `data-rustymail-signatur`) fällt weg: Sie kommt beim
/// Bauen der Mail wieder hinzu und stünde sonst doppelt da.
pub fn aus_html(html: &str) -> Schreibdokument {
    let dom = match html5ever::parse_document(RcDom::default(), Default::default())
        .from_utf8()
        .read_from(&mut html.as_bytes())
    {
        Ok(dom) => dom,
        Err(_) => return Schreibdokument::default(),
    };
    let mut leser = Leser::default();
    leser.knoten(&dom.document, &Stil::default());
    leser.abschliessen();
    let mut dokument = Schreibdokument {
        bloecke: leser.bloecke,
    };
    // Leere Absätze am Ende sind Reste von `<br>` und Rahmen.
    while dokument.bloecke.len() > 1 && dokument.bloecke.last().is_some_and(Schreibblock::ist_leer)
    {
        dokument.bloecke.pop();
    }
    dokument.ordnen();
    dokument
}

/// Was eingefügtes HTML ergab.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Einfuegung {
    pub dokument: Schreibdokument,
    /// Eingebettete (`data:`) Bilder. Die Oberfläche legt sie beim Entwurf
    /// ab (`Kern::entwurf_bilder_ablegen`), bevor sie das Dokument speichert.
    pub bilder: Vec<super::Bild>,
    pub hinweise: Vec<String>,
}

/// Eingefügtes HTML (aus dem Browser, einem anderen Mailprogramm): erst
/// bereinigt wie eine Signatur, `data:`-Bilder werden eigene Bilder, fremde
/// Bilder fallen weg — der Editor holt nichts aus dem Netz.
pub fn aus_html_einfuegen(html: &str) -> Einfuegung {
    let mut hinweise = Vec::new();
    let sauber = crate::signatur::signatur_bereinigen(html, &mut hinweise);
    let (sauber, bilder) =
        crate::signatur::data_bilder_herausloesen_mit(&sauber, &mut hinweise, super::CID_BILD);
    let fremde = crate::signatur::img_quellen(&sauber)
        .iter()
        .filter(|quelle| !quelle.trim().to_ascii_lowercase().starts_with("cid:"))
        .count();
    if fremde > 0 {
        hinweise.push(format!(
            "{fremde} Bild(er) von fremden Servern nicht übernommen — bitte als Datei einfügen."
        ));
    }
    let mut dokument = aus_html(&sauber);
    // Was schon ein Absatz ohne Inhalt war, bleibt nicht als Rest stehen.
    while dokument.bloecke.len() > 1 && dokument.bloecke[0].ist_leer() {
        dokument.bloecke.remove(0);
    }
    let bilder = bilder
        .into_iter()
        .map(|bild| super::Bild {
            content_id: bild.content_id,
            dateiname: bild.dateiname,
            medientyp: bild.medientyp,
            inhalt: bild.inhalt,
        })
        .collect();
    Einfuegung {
        dokument,
        bilder,
        hinweise,
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn schreibdokument_einfuegen(html: String) -> Einfuegung {
    aus_html_einfuegen(&html)
}

#[derive(Debug, Clone, Default)]
struct Stil {
    fett: bool,
    kursiv: bool,
    unterstrichen: bool,
    durchgestrichen: bool,
    farbe: Option<String>,
    verweis: Option<String>,
    zitat: u32,
    /// Offene Listen von außen nach innen: nummeriert?
    listen: Vec<bool>,
    /// Die Art, die ein hier beginnender Block bekommt.
    art: Option<Blockart>,
    groesse: Schriftgroesse,
    ausrichtung: Ausrichtung,
    vorformatiert: bool,
}

#[derive(Default)]
struct Leser {
    bloecke: Vec<Schreibblock>,
    /// Der Block, der gerade entsteht.
    offen: Option<Schreibblock>,
    /// Ein `<p>` hat einen Abstand danach; vor dem nächsten Block steht dann
    /// ein leerer Absatz.
    abstand: bool,
}

impl Leser {
    fn block_beginnen(&mut self, stil: &Stil) -> &mut Schreibblock {
        if self.offen.is_none() {
            if self.abstand
                && self
                    .bloecke
                    .last()
                    .is_some_and(|letzter| !letzter.ist_leer())
            {
                let mut leer = Schreibblock::leer();
                leer.zitat = self.bloecke.last().map_or(0, |b| b.zitat);
                self.bloecke.push(leer);
            }
            self.abstand = false;
            self.offen = Some(Schreibblock {
                art: stil.art.clone().unwrap_or(Blockart::Absatz),
                zitat: stil.zitat,
                groesse: stil.groesse,
                ausrichtung: stil.ausrichtung,
                laeufe: Vec::new(),
            });
        }
        self.offen.as_mut().expect("eben angelegt")
    }

    /// Schliesst den offenen Block. Ein Umbruch am Ende (`<br>` vor `</div>`)
    /// zählt nicht — außer er ist alles, dann ist es ein leerer Absatz.
    fn abschliessen(&mut self) {
        let Some(mut block) = self.offen.take() else {
            return;
        };
        if let Some(letzter) = block.laeufe.last_mut()
            && letzter.bild.is_none()
            && letzter.text.ends_with('\n')
        {
            letzter.text.pop();
        }
        block.ordnen();
        self.bloecke.push(block);
    }

    fn text(&mut self, text: &str, stil: &Stil) {
        let text = if stil.vorformatiert {
            text.replace("\r\n", "\n")
        } else {
            // Leerraum zusammenziehen wie HTML, aber nur ASCII-Leerraum:
            // ein festes Leerzeichen bleibt eines (und wird ein normales).
            let mut aus = String::with_capacity(text.len());
            let mut leer = false;
            for zeichen in text.chars() {
                if matches!(zeichen, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                    if !leer {
                        aus.push(' ');
                    }
                    leer = true;
                } else {
                    aus.push(zeichen);
                    leer = false;
                }
            }
            // Am Anfang einer Zeile trägt Leerraum nichts.
            let davor = self
                .offen
                .as_ref()
                .and_then(|block| block.laeufe.last())
                .and_then(|lauf| lauf.text.chars().last());
            if matches!(davor, None | Some(' ') | Some('\n')) {
                aus = aus.trim_start_matches(' ').to_owned();
            }
            if aus.is_empty() {
                return;
            }
            aus.replace('\u{a0}', " ")
        };
        if text.is_empty() {
            return;
        }
        let lauf = Lauf {
            text,
            fett: stil.fett,
            kursiv: stil.kursiv,
            unterstrichen: stil.unterstrichen,
            durchgestrichen: stil.durchgestrichen,
            farbe: stil.farbe.clone(),
            verweis: stil.verweis.clone(),
            bild: None,
        };
        self.block_beginnen(stil).laeufe.push(lauf);
    }

    fn knoten(&mut self, knoten: &Handle, stil: &Stil) {
        match &knoten.data {
            NodeData::Document => self.kinder(knoten, stil),
            NodeData::Text { contents } => {
                let text = contents.borrow().to_string();
                self.text(&text, stil);
            }
            NodeData::Element { name, attrs, .. } => {
                let marke = name.local.to_ascii_lowercase().to_string();
                let attribut = |gesucht: &str| -> Option<String> {
                    attrs
                        .borrow()
                        .iter()
                        .find(|attribut| (*attribut.name.local).eq_ignore_ascii_case(gesucht))
                        .map(|attribut| attribut.value.to_string())
                };
                if attribut(crate::signatur::MARKE).is_some() {
                    return;
                }
                let mut stil = stil.clone();
                if marke == "center" {
                    stil.ausrichtung = Ausrichtung::Mitte;
                } else if marke != "img"
                    && let Some(ausrichtung) = attribut("align").and_then(|w| ausrichtung_lesen(&w))
                {
                    stil.ausrichtung = ausrichtung;
                }
                if let Some(css) = attribut("style") {
                    stil_lesen(&css, &mut stil);
                }
                match marke.as_str() {
                    "head" | "style" | "title" | "script" | "template" => {}
                    "br" => {
                        let block = self.block_beginnen(&stil);
                        block.laeufe.push(Lauf {
                            text: "\n".into(),
                            ..Lauf::default()
                        });
                    }
                    "img" => {
                        let quelle = attribut("src").unwrap_or_default();
                        let Some(content_id) = quelle
                            .trim()
                            .get(..4)
                            .filter(|anfang| anfang.eq_ignore_ascii_case("cid:"))
                            .map(|_| quelle.trim()[4..].to_owned())
                        else {
                            return;
                        };
                        let zahl = |name: &str| {
                            attribut(name)
                                .and_then(|wert| {
                                    wert.trim().trim_end_matches("px").parse::<u32>().ok()
                                })
                                .unwrap_or(0)
                        };
                        let bild = Inlinebild {
                            content_id,
                            breite: zahl("width"),
                            hoehe: zahl("height"),
                            alt: attribut("alt").unwrap_or_default(),
                        };
                        let mut lauf = Lauf::bild(bild);
                        lauf.verweis = stil.verweis.clone();
                        self.block_beginnen(&stil).laeufe.push(lauf);
                    }
                    "table" | "hr" | "svg" | "video" | "audio" | "iframe" | "object" | "math" => {
                        self.abschliessen();
                        // Das Zurückschreiben aus dem Baum liest anders als
                        // der Bereiniger davor; also danach bereinigen. Was
                        // zu Recht bleibt, ändert sich dabei nicht.
                        let html = crate::koerper::bereinigen(&serialisieren(knoten));
                        if !html.trim().is_empty() {
                            self.bloecke.push(Schreibblock {
                                art: Blockart::Bewahrt { html },
                                zitat: stil.zitat,
                                groesse: Schriftgroesse::Normal,
                                ausrichtung: Ausrichtung::Links,
                                laeufe: Vec::new(),
                            });
                        }
                    }
                    "blockquote" => {
                        self.abschliessen();
                        stil.zitat = (stil.zitat + 1).min(64);
                        stil.art = None;
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                    }
                    "ul" | "ol" | "menu" | "dir" => {
                        self.abschliessen();
                        stil.listen.push(marke == "ol");
                        stil.art = None;
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                    }
                    "li" => {
                        self.abschliessen();
                        let ebene = (stil.listen.len().max(1) - 1) as u32;
                        let ebene = ebene.min(super::LISTENEBENE_HOECHSTENS);
                        stil.art = Some(if stil.listen.last().copied().unwrap_or(false) {
                            Blockart::Nummeriert { ebene }
                        } else {
                            Blockart::Aufzaehlung { ebene }
                        });
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        self.abschliessen();
                        let stufe = marke[1..].parse::<u32>().unwrap_or(1).min(3);
                        stil.art = Some(Blockart::Ueberschrift { stufe });
                        stil.fett = false;
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                    }
                    "pre" => {
                        self.abschliessen();
                        stil.vorformatiert = true;
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                    }
                    "p" | "div" | "center" | "section" | "article" | "header" | "footer"
                    | "address" | "dd" | "dt" | "dl" | "figure" | "figcaption" | "main" | "nav"
                    | "aside" | "body" | "html" | "form" | "fieldset" | "details" | "summary" => {
                        self.abschliessen();
                        self.kinder(knoten, &stil);
                        self.abschliessen();
                        // `<p>` hat in jedem Programm einen Abstand darunter,
                        // außer der Absender hat ihn abgestellt (Outlook:
                        // `margin:0`).
                        if marke == "p"
                            && stil.listen.is_empty()
                            && !attribut("style")
                                .is_some_and(|css| css.to_ascii_lowercase().contains("margin"))
                        {
                            self.abstand = true;
                        }
                    }
                    andere => {
                        match andere {
                            "b" | "strong" => stil.fett = true,
                            "i" | "em" | "cite" | "dfn" | "var" => stil.kursiv = true,
                            "u" | "ins" => stil.unterstrichen = true,
                            "s" | "strike" | "del" => stil.durchgestrichen = true,
                            "a" => {
                                stil.verweis = attribut("href").and_then(|ziel| verweisziel(&ziel));
                            }
                            "font" => {
                                if let Some(farbe) = attribut("color").and_then(|f| farbe_lesen(&f))
                                {
                                    stil.farbe = Some(farbe);
                                }
                                if let Some(groesse) = attribut("size") {
                                    stil.groesse = match groesse.trim() {
                                        "1" | "2" | "-1" | "-2" => Schriftgroesse::Klein,
                                        "4" | "5" | "6" | "7" | "+1" | "+2" | "+3" => {
                                            Schriftgroesse::Gross
                                        }
                                        _ => stil.groesse,
                                    };
                                }
                            }
                            _ => {}
                        }
                        self.kinder(knoten, &stil);
                    }
                }
            }
            _ => {}
        }
    }

    fn kinder(&mut self, knoten: &Handle, stil: &Stil) {
        for kind in knoten.children.borrow().iter() {
            self.knoten(kind, stil);
        }
    }
}

fn serialisieren(knoten: &Rc<markup5ever_rcdom::Node>) -> String {
    let mut aus = Vec::new();
    let griff: SerializableHandle = knoten.clone().into();
    let optionen = html5ever::serialize::SerializeOpts {
        traversal_scope: html5ever::serialize::TraversalScope::IncludeNode,
        create_missing_parent: true,
        ..Default::default()
    };
    if html5ever::serialize::serialize(&mut aus, &griff, optionen).is_err() {
        return String::new();
    }
    String::from_utf8(aus).unwrap_or_default()
}

/// Was ein `style`-Attribut zur Auszeichnung beiträgt.
fn stil_lesen(css: &str, stil: &mut Stil) {
    for erklaerung in css.split(';') {
        let Some((name, wert)) = erklaerung.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let wert = wert.trim().to_ascii_lowercase();
        let wert = wert.trim_end_matches("!important").trim();
        match name.as_str() {
            "font-weight" => {
                stil.fett = match wert {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    zahl => zahl.parse::<u32>().map_or(stil.fett, |z| z >= 600),
                };
            }
            "font-style" => stil.kursiv = wert.contains("italic") || wert.contains("oblique"),
            "text-decoration" | "text-decoration-line" => {
                if wert.contains("underline") {
                    stil.unterstrichen = true;
                }
                if wert.contains("line-through") {
                    stil.durchgestrichen = true;
                }
                if wert == "none" {
                    stil.unterstrichen = false;
                    stil.durchgestrichen = false;
                }
            }
            "color" => {
                if let Some(farbe) = farbe_lesen(wert) {
                    stil.farbe = Some(farbe);
                }
            }
            "font-size" => stil.groesse = groesse_lesen(wert).unwrap_or(stil.groesse),
            "text-align" => stil.ausrichtung = ausrichtung_lesen(wert).unwrap_or(stil.ausrichtung),
            _ => {}
        }
    }
}

fn ausrichtung_lesen(wert: &str) -> Option<Ausrichtung> {
    match wert.trim().to_ascii_lowercase().as_str() {
        "center" | "middle" | "-webkit-center" | "-moz-center" => Some(Ausrichtung::Mitte),
        "right" | "end" | "-webkit-right" => Some(Ausrichtung::Rechts),
        "left" | "start" | "justify" | "-webkit-left" => Some(Ausrichtung::Links),
        _ => None,
    }
}

fn groesse_lesen(wert: &str) -> Option<Schriftgroesse> {
    let wert = wert.trim();
    match wert {
        "xx-small" | "x-small" | "small" | "smaller" => return Some(Schriftgroesse::Klein),
        "medium" => return Some(Schriftgroesse::Normal),
        "large" | "x-large" | "xx-large" | "larger" => return Some(Schriftgroesse::Gross),
        _ => {}
    }
    let (zahl, einheit) = wert.split_at(
        wert.find(|c: char| c.is_ascii_alphabetic() || c == '%')
            .unwrap_or(wert.len()),
    );
    let zahl: f32 = zahl.trim().parse().ok()?;
    let px = match einheit {
        "px" | "" => zahl,
        "pt" => zahl * 4.0 / 3.0,
        "em" | "rem" => zahl * 16.0,
        "%" => zahl * 16.0 / 100.0,
        _ => return None,
    };
    Some(if px <= 13.0 {
        Schriftgroesse::Klein
    } else if px >= 17.0 {
        Schriftgroesse::Gross
    } else {
        Schriftgroesse::Normal
    })
}

/// Eine Farbe als `#rrggbb`, oder `None`, wenn sie nicht zu lesen ist.
pub(crate) fn farbe_lesen(wert: &str) -> Option<String> {
    let wert = wert.trim().to_ascii_lowercase();
    if let Some(hex) = wert.strip_prefix('#') {
        let voll = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 => hex.to_owned(),
            _ => return None,
        };
        if voll.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(format!("#{voll}"));
        }
        return None;
    }
    if let Some(innen) = wert
        .strip_prefix("rgb(")
        .or_else(|| wert.strip_prefix("rgba("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let teile: Vec<u8> = innen
            .split([',', ' ', '/'])
            .filter(|teil| !teil.trim().is_empty())
            .take(3)
            .filter_map(|teil| teil.trim().parse::<f32>().ok())
            .map(|zahl| zahl.clamp(0.0, 255.0) as u8)
            .collect();
        if teile.len() == 3 {
            return Some(format!("#{:02x}{:02x}{:02x}", teile[0], teile[1], teile[2]));
        }
        return None;
    }
    let name = match wert.as_str() {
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
pub(crate) fn verweisziel(ziel: &str) -> Option<String> {
    let ziel = ziel.trim();
    let klein = ziel.to_ascii_lowercase();
    let erlaubt = ["http://", "https://", "mailto:", "tel:", "ftp://"]
        .iter()
        .any(|anfang| klein.starts_with(anfang));
    (erlaubt && ziel.len() > 4).then(|| ziel.to_owned())
}
