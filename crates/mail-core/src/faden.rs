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

use crate::ansicht::{Koerper, NachrichtAnsicht};

/// Was an einer Nachricht eingeklappt werden darf. Die Fassungen stehen im
/// Format des Körpers: HTML bei `Koerper::Html`, sonst Text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Faltung {
    /// Die Nachricht ohne den zitierten Verlauf. `None`: Es gibt keinen,
    /// oder er ist nicht belegt — dann zeigt die Oberfläche alles.
    pub ohne_verlauf: Option<String>,
    /// Wie viele Nachrichten der Verlauf zitiert (gezählte Köpfe), für den
    /// Hinweis am Knopf. 0 ohne Verlauf.
    pub zitierte: u32,
    /// Zusätzlich ohne die Signatur, die derselbe Absender im Gespräch schon
    /// gezeigt hat. `None`: keine wiederholte Signatur.
    pub ohne_signatur: Option<String>,
    /// Die gekürzte Signatur in einer Zeile („Name · Funktion · Firma“).
    pub signatur_zeile: Option<String>,
}

/// Faltet ein Gespräch. Die Reihenfolge ist die der Anzeige (älteste
/// zuerst); „schon einmal gezeigt“ heisst: weiter oben.
pub fn falten(nachrichten: &[NachrichtAnsicht]) -> Vec<Faltung> {
    let teile: Vec<Gelesen> = nachrichten.iter().map(Gelesen::aus).collect();
    let wortlisten: Vec<Vec<String>> = nachrichten
        .iter()
        .map(|nachricht| woerter(&nachricht.koerper_text()))
        .collect();

    let mut ergebnis = Vec::with_capacity(nachrichten.len());
    for (stelle, nachricht) in nachrichten.iter().enumerate() {
        let teil = &teile[stelle];
        let mut faltung = Faltung::default();

        // 1. Der Verlauf.
        let mut schnitt = None;
        if let Some(beginn) = teil.verlauf
            && !ist_weiterleitung(&nachricht.betreff)
            && teil.eigener_text_vor(beginn)
        {
            let uebrige = || {
                wortlisten
                    .iter()
                    .enumerate()
                    .filter(move |(andere, _)| *andere != stelle)
                    .map(|(_, liste)| liste)
            };
            let schindel_bestand: HashSet<Vec<&str>> =
                uebrige().flat_map(|liste| schindeln(liste)).collect();
            let wort_bestand: HashSet<&str> = uebrige().flatten().map(String::as_str).collect();
            if belegt(
                &teil.verlauf_abschnitte(beginn),
                &schindel_bestand,
                &wort_bestand,
            ) {
                schnitt = Some(beginn);
                faltung.zitierte = teil.koepfe_ab(beginn).max(1);
                faltung.ohne_verlauf = Some(teil.bis(beginn));
            }
        }

        // 2. Die Signatur — nur am Ende dessen, was stehen bleibt. Gibt es
        //    einen Verlauf, der stehen bleibt, ist die Signatur nicht das
        //    Ende; dort wird nichts gekürzt.
        if schnitt.is_some() || teil.verlauf.is_none() {
            let eigene = teil.zeilen_bis(schnitt.or(teil.verlauf));
            let frueher = nachrichten[..stelle]
                .iter()
                .enumerate()
                .filter(|(_, alt)| alt.von.adresse.eq_ignore_ascii_case(&nachricht.von.adresse))
                .map(|(andere, _)| teile[andere].zeilen_bis(teile[andere].verlauf));
            if let Some(signatur) = wiederholte_signatur(&eigene, frueher) {
                faltung.signatur_zeile = Some(signatur.zeile);
                faltung.ohne_signatur = Some(teil.bis(signatur.anfang));
            }
        }
        ergebnis.push(faltung);
    }
    ergebnis
}

/// „WG:“, „Fwd:“ … — dort ist das Zitat der Inhalt.
fn ist_weiterleitung(betreff: &str) -> bool {
    let klein = betreff.trim_start().to_lowercase();
    ["wg:", "fw:", "fwd:", "wtr:", "tr:", "weitergeleitet:"]
        .iter()
        .any(|praefix| klein.starts_with(praefix))
}

// ---------------------------------------------------------------------------
// Zeilen
// ---------------------------------------------------------------------------

/// Eine Zeile, wie ein Leser sie sieht, und wo sie im Körper beginnt: bei
/// HTML der Knoten (Vorordnungs-Nummer), bei Text die Zeilennummer.
#[derive(Debug, Clone)]
struct Zeile {
    text: String,
    anfang: usize,
    /// In einem markierten Zitat (`blockquote`, „> …“).
    im_zitat: bool,
}

/// Wo ein Verlauf beginnen kann.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marke {
    /// Ein markiertes Zitat (`blockquote type=cite`, Gmail, „> …“). Danach
    /// darf kein eigener Text mehr kommen.
    Zitat,
    /// Ein Kopf, nach dem per Konvention alles Zitat ist (Outlook
    /// „Von:/Gesendet:“, „-----Ursprüngliche Nachricht-----“).
    Kopf,
    /// „Weitergeleitete Nachricht“ — nie einklappen.
    Weiterleitung,
}

/// Eine Nachricht, zerlegt in Zeilen, mit dem Beginn ihres Verlaufs.
struct Gelesen {
    form: Form,
    zeilen: Vec<Zeile>,
    /// Kandidaten in Körperreihenfolge.
    marken: Vec<(usize, Marke)>,
    /// Der Beginn des Verlaufs, falls einer am Schwanz steht.
    verlauf: Option<usize>,
}

enum Form {
    Html(String),
    Text(String),
}

impl Gelesen {
    fn aus(nachricht: &NachrichtAnsicht) -> Self {
        let (form, zeilen, marken) = match &nachricht.koerper {
            Koerper::Html { html, .. } => {
                let (zeilen, marken) = html_lesen(html);
                (Form::Html(html.clone()), zeilen, marken)
            }
            Koerper::Text { inhalt } => {
                let (zeilen, marken) = text_lesen(inhalt);
                (Form::Text(inhalt.clone()), zeilen, marken)
            }
        };
        let mut gelesen = Gelesen {
            form,
            zeilen,
            marken,
            verlauf: None,
        };
        gelesen.verlauf = gelesen.schwanz();
        gelesen
    }

    /// Die erste Marke, ab der bis zum Ende nur noch Verlauf steht.
    fn schwanz(&self) -> Option<usize> {
        let (beginn, marke) = *self.marken.first()?;
        match marke {
            Marke::Weiterleitung => None,
            Marke::Kopf => Some(beginn),
            Marke::Zitat => {
                // Kommt nach dem ersten markierten Zitat noch Text, der in
                // keinem Zitat steht und kein weiterer Kopf ist, antwortet
                // jemand zwischen den Zeilen: nichts abschneiden.
                let eigener_danach = self.zeilen.iter().any(|zeile| {
                    zeile.anfang >= beginn
                        && !zeile.im_zitat
                        && hat_buchstaben(&zeile.text)
                        && !ist_einleitung(&zeile.text)
                        && !ist_kopfzeile(&zeile.text)
                });
                (!eigener_danach).then_some(beginn)
            }
        }
    }

    /// Steht vor dem Verlauf etwas zu lesen?
    fn eigener_text_vor(&self, beginn: usize) -> bool {
        self.zeilen
            .iter()
            .any(|zeile| zeile.anfang < beginn && hat_buchstaben(&zeile.text))
    }

    fn zeilen_bis(&self, ende: Option<usize>) -> Vec<&Zeile> {
        self.zeilen
            .iter()
            .filter(|zeile| ende.is_none_or(|ende| zeile.anfang < ende))
            .collect()
    }

    /// Der Verlauf als Abschnitte von Wörtern. Köpfe und Einleitungen
    /// trennen Abschnitte, statt herausgeschnitten zu werden: Sonst entstünden
    /// über die Lücke Wortfolgen, die es nirgends gibt.
    fn verlauf_abschnitte(&self, beginn: usize) -> Vec<Vec<String>> {
        let mut abschnitte = vec![Vec::new()];
        for zeile in self.zeilen.iter().filter(|zeile| zeile.anfang >= beginn) {
            if ist_kopfzeile(&zeile.text) || ist_einleitung(&zeile.text) {
                abschnitte.push(Vec::new());
            } else if let Some(letzter) = abschnitte.last_mut() {
                letzter.extend(woerter(&zeile.text));
            }
        }
        abschnitte.retain(|abschnitt| !abschnitt.is_empty());
        abschnitte
    }

    /// Wie viele Nachrichten der Verlauf zitiert: gezählte Köpfe und
    /// Einleitungen.
    fn koepfe_ab(&self, beginn: usize) -> u32 {
        let mut koepfe = 0;
        let mut vorige_war_kopf = false;
        for zeile in self.zeilen.iter().filter(|zeile| zeile.anfang >= beginn) {
            let klein = zeile.text.trim_start_matches(['>', ' ']).to_lowercase();
            let ist_kopf = klein.starts_with("von:")
                || klein.starts_with("from:")
                || ist_einleitung(&zeile.text)
                || ist_original_trenner(&zeile.text);
            // „-----Original-----“ und das „Von:“ darunter sind ein Kopf.
            if ist_kopf && !vorige_war_kopf {
                koepfe += 1;
            }
            vorige_war_kopf = ist_kopf && ist_original_trenner(&zeile.text);
        }
        koepfe
    }

    /// Der Körper bis vor `ende` (Knoten bzw. Zeile), im Format des Körpers.
    fn bis(&self, ende: usize) -> String {
        match &self.form {
            Form::Html(html) => html_bis(html, ende),
            Form::Text(text) => text
                .lines()
                .take(ende)
                .collect::<Vec<_>>()
                .join("\n")
                .trim_end()
                .to_owned(),
        }
    }
}

fn hat_buchstaben(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// „Am 14.12.2026 um 09:12 schrieb Jana Albrecht:“, „On … wrote:“.
fn ist_einleitung(text: &str) -> bool {
    let klein = text.trim().to_lowercase();
    klein.ends_with(':')
        && klein.len() < 300
        && (klein.contains(" schrieb") || klein.contains(" wrote") || klein.contains(" a écrit"))
}

fn ist_original_trenner(text: &str) -> bool {
    let klein = text.trim().to_lowercase();
    klein.starts_with("-----")
        && (klein.contains("ursprüngliche nachricht")
            || klein.contains("original message")
            || klein.contains("originalnachricht"))
}

fn ist_weiterleitungskopf(text: &str) -> bool {
    let klein = text.trim().to_lowercase();
    klein.contains("weitergeleitete nachricht")
        || klein.contains("forwarded message")
        || klein.contains("begin forwarded message")
        || klein.contains("anfang der weitergeleiteten")
}

/// Eine Zeile eines Mailkopfs im Zitat („Von: …“, „Betreff: …“).
fn ist_kopfzeile(text: &str) -> bool {
    let klein = text.trim_start_matches(['>', ' ']).trim().to_lowercase();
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
    .any(|feld| klein.starts_with(feld))
        || ist_original_trenner(text)
}

/// „Von:“ bzw. „From:“, und in den nächsten Zeilen ein „Gesendet:“/„Date:“.
fn ist_outlook_kopf(zeilen: &[&str]) -> bool {
    let Some(erste) = zeilen.first() else {
        return false;
    };
    let erste = erste.trim_start_matches(['>', ' ']).to_lowercase();
    if !(erste.starts_with("von:") || erste.starts_with("from:")) {
        return false;
    }
    zeilen.iter().skip(1).take(4).any(|zeile| {
        let klein = zeile.trim_start_matches(['>', ' ']).to_lowercase();
        ["gesendet:", "sent:", "datum:", "date:"]
            .iter()
            .any(|feld| klein.starts_with(feld))
    })
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

fn text_lesen(text: &str) -> (Vec<Zeile>, Vec<(usize, Marke)>) {
    let roh: Vec<&str> = text.lines().collect();
    let zeilen: Vec<Zeile> = roh
        .iter()
        .enumerate()
        .map(|(nummer, zeile)| Zeile {
            text: zeile.trim().to_owned(),
            anfang: nummer,
            im_zitat: zeile.trim_start().starts_with('>'),
        })
        // Leerzeilen sind wie bei HTML keine Zeilen: Die vor einem Zitat
        // beendete sonst den Vergleich der Signaturen, der hinten beginnt.
        .filter(|zeile| !zeile.text.is_empty())
        .collect();
    let mut marken = Vec::new();
    for (nummer, zeile) in roh.iter().enumerate() {
        let naechste_zitiert = roh[nummer + 1..]
            .iter()
            .find(|folgende| !folgende.trim().is_empty())
            .is_some_and(|folgende| folgende.trim_start().starts_with('>'));
        if ist_weiterleitungskopf(zeile) {
            marken.push((nummer, Marke::Weiterleitung));
        } else if ist_original_trenner(zeile) || ist_outlook_kopf(&roh[nummer..]) {
            marken.push((nummer, Marke::Kopf));
        } else if (ist_einleitung(zeile) && naechste_zitiert)
            || (zeile.trim_start().starts_with('>')
                && !marken
                    .last()
                    .is_some_and(|(_, marke)| *marke == Marke::Zitat))
        {
            marken.push((nummer, Marke::Zitat));
        }
    }
    (zeilen, marken)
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
const STUMM: &[&str] = &["head", "style", "script", "title", "template", "noscript"];

struct Leser {
    nummer: usize,
    zeilen: Vec<Zeile>,
    zeile: String,
    zeile_anfang: Option<usize>,
    zeile_im_zitat: bool,
    zitattiefe: usize,
    marken: Vec<(usize, Marke)>,
    /// Nur Text sammeln, keine Marken suchen — für den Blick in einen
    /// Teilbaum, der selbst gerade als Marke geprüft wird.
    nur_text: bool,
}

impl Leser {
    fn neu(nur_text: bool) -> Self {
        Leser {
            nummer: 0,
            zeilen: Vec::new(),
            zeile: String::new(),
            zeile_anfang: None,
            zeile_im_zitat: false,
            zitattiefe: 0,
            marken: Vec::new(),
            nur_text,
        }
    }

    fn umbruch(&mut self) {
        let text = self.zeile.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(anfang) = self.zeile_anfang.take()
            && !text.is_empty()
        {
            self.zeilen.push(Zeile {
                text,
                anfang,
                im_zitat: self.zeile_im_zitat,
            });
        }
        self.zeile.clear();
    }

    fn lesen(&mut self, knoten: &Handle) {
        let nummer = self.nummer;
        self.nummer += 1;
        match &knoten.data {
            NodeData::Text { contents } => {
                let inhalt = contents.borrow();
                if !inhalt.trim().is_empty() && self.zeile_anfang.is_none() {
                    self.zeile_anfang = Some(nummer);
                    self.zeile_im_zitat = self.zitattiefe > 0;
                }
                self.zeile.push_str(&inhalt);
            }
            NodeData::Element { name, attrs, .. } => {
                let element = name.local.to_ascii_lowercase();
                if STUMM.contains(&&*element) {
                    // Nummern trotzdem vergeben, damit sie zu `html_bis` passen.
                    self.nummer += zaehlen(knoten) - 1;
                    return;
                }
                let attrs = attrs.borrow();
                let wert = |schluessel: &str| {
                    attrs
                        .iter()
                        .find(|attr| &*attr.name.local == schluessel)
                        .map(|attr| attr.value.to_string())
                        .unwrap_or_default()
                };
                let klasse = wert("class").to_lowercase();
                let kennung = wert("id").to_lowercase();
                let ist_zitat = (&*element == "blockquote"
                    && (wert("type").eq_ignore_ascii_case("cite") || self.zitattiefe == 0))
                    || klasse.split_whitespace().any(|klasse| {
                        matches!(
                            klasse,
                            "gmail_quote"
                                | "gmail_quote_container"
                                | "yahoo_quoted"
                                | "moz-cite-prefix"
                                | "gmail_attr"
                        )
                    });
                let ist_kopf = !self.nur_text
                    && (kennung == "divrplyfwdmsg"
                        || kennung == "appendonsend"
                        || (wert("style").to_lowercase().contains("border-top")
                            && ist_outlook_kopf(
                                &text_von(knoten)
                                    .lines()
                                    .map(str::trim)
                                    .filter(|zeile| !zeile.is_empty())
                                    .take(5)
                                    .collect::<Vec<_>>(),
                            )));
                if ist_kopf {
                    self.marken.push((nummer, Marke::Kopf));
                } else if ist_zitat && !self.nur_text {
                    self.marken.push((nummer, Marke::Zitat));
                }
                let block = BLOCK.contains(&&*element);
                if block {
                    self.umbruch();
                }
                let zitat = &*element == "blockquote" || klasse.contains("gmail_quote");
                if zitat {
                    self.zitattiefe += 1;
                }
                drop(attrs);
                for kind in knoten.children.borrow().iter() {
                    self.lesen(kind);
                }
                if zitat {
                    self.zitattiefe -= 1;
                }
                if block {
                    self.umbruch();
                }
            }
            _ => {
                for kind in knoten.children.borrow().iter() {
                    self.lesen(kind);
                }
            }
        }
    }
}

/// Wie viele Knoten ein Teilbaum hat (er selbst eingeschlossen).
fn zaehlen(knoten: &Handle) -> usize {
    1 + knoten.children.borrow().iter().map(zaehlen).sum::<usize>()
}

/// Der Text eines Teilbaums mit Zeilenumbrüchen an Blockgrenzen.
fn text_von(knoten: &Handle) -> String {
    let mut leser = Leser::neu(true);
    leser.lesen(knoten);
    leser.umbruch();
    leser
        .zeilen
        .into_iter()
        .map(|zeile| zeile.text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn html_lesen(html: &str) -> (Vec<Zeile>, Vec<(usize, Marke)>) {
    let dom = dom(html);
    let mut leser = Leser::neu(false);
    leser.lesen(&dom.document);
    leser.umbruch();

    // Köpfe, die nur als Text dastehen: „-----Ursprüngliche Nachricht-----“,
    // ein „Von:/Gesendet:“ ohne Rahmen, „Am … schrieb …:“ vor einem Zitat,
    // „Weitergeleitete Nachricht“.
    let texte: Vec<&str> = leser
        .zeilen
        .iter()
        .map(|zeile| zeile.text.as_str())
        .collect();
    for (stelle, zeile) in leser.zeilen.iter().enumerate() {
        let danach_zitat = leser
            .zeilen
            .get(stelle + 1)
            .is_some_and(|folgende| folgende.im_zitat);
        let marke = if ist_weiterleitungskopf(&zeile.text) {
            Some(Marke::Weiterleitung)
        } else if !zeile.im_zitat
            && (ist_original_trenner(&zeile.text) || ist_outlook_kopf(&texte[stelle..]))
        {
            Some(Marke::Kopf)
        } else if !zeile.im_zitat && ist_einleitung(&zeile.text) && danach_zitat {
            Some(Marke::Zitat)
        } else {
            None
        };
        if let Some(marke) = marke {
            leser.marken.push((zeile.anfang, marke));
        }
    }
    leser.marken.sort_by_key(|(anfang, _)| *anfang);
    (leser.zeilen, leser.marken)
}

/// Das HTML bis vor den Knoten mit der Vorordnungs-Nummer `ende`: Er und
/// alles, was danach kommt, fällt weg; was davor steht, bleibt mit seinen
/// Eltern stehen. Eltern, in denen nichts mehr steht, fallen mit.
fn html_bis(html: &str, ende: usize) -> String {
    let dom = dom(html);
    if let Some(knoten) = finden(&dom.document, ende, &mut 0) {
        abschneiden(&knoten);
    }
    let mut ausgabe = Vec::new();
    let wurzel: SerializableHandle = dom.document.clone().into();
    html5ever::serialize(&mut ausgabe, &wurzel, Default::default())
        .expect("in den Speicher schreiben schlägt nicht fehl");
    String::from_utf8(ausgabe).unwrap_or_default()
}

/// Den Knoten mit der Nummer `ziel` in Vorordnung, gezählt wie im `Leser`.
fn finden(knoten: &Handle, ziel: usize, nummer: &mut usize) -> Option<Handle> {
    if *nummer == ziel {
        return Some(knoten.clone());
    }
    *nummer += 1;
    if let NodeData::Element { name, .. } = &knoten.data
        && STUMM.contains(&&*name.local.to_ascii_lowercase())
    {
        *nummer += zaehlen(knoten) - 1;
        return None;
    }
    for kind in knoten.children.borrow().iter() {
        if let Some(fund) = finden(kind, ziel, nummer) {
            return Some(fund);
        }
    }
    None
}

/// Entfernt den Knoten, seine folgenden Geschwister und auf jeder Ebene
/// darüber die folgenden Geschwister der Vorfahren. Ein Vorfahr, in dem
/// danach nichts mehr zu sehen ist, geht mit: Von einer Signatur in einer
/// Tabelle bliebe sonst der leere Rahmen mit seiner Linie.
fn abschneiden(knoten: &Handle) {
    let mut aktuell = knoten.clone();
    let mut mit_selbst = true;
    loop {
        let schwach = aktuell.parent.take();
        let eltern = schwach.as_ref().and_then(std::rc::Weak::upgrade);
        aktuell.parent.set(schwach);
        let Some(eltern) = eltern else {
            break;
        };
        {
            let mut kinder = eltern.children.borrow_mut();
            if let Some(stelle) = kinder.iter().position(|kind| Rc::ptr_eq(kind, &aktuell)) {
                kinder.truncate(if mit_selbst { stelle } else { stelle + 1 });
            }
        }
        mit_selbst = ist_huelle(&eltern) && !hat_inhalt(&eltern);
        aktuell = eltern;
    }
}

/// Ein Element, das nur umschliesst — nicht das Gerüst des Dokuments.
fn ist_huelle(knoten: &Handle) -> bool {
    matches!(&knoten.data, NodeData::Element { name, .. }
        if !matches!(&*name.local, "html" | "body"))
}

/// Elemente, die auch ohne Text etwas zeigen.
const SICHTBAR: &[&str] = &[
    "img", "svg", "picture", "video", "audio", "canvas", "object", "embed", "iframe", "hr",
    "input", "button",
];

/// Steht in dem Teilbaum noch etwas? Auch der Text eines `<style>` zählt: Er
/// formt, was davor steht.
fn hat_inhalt(knoten: &Handle) -> bool {
    match &knoten.data {
        NodeData::Text { contents } => !contents.borrow().trim().is_empty(),
        NodeData::Element { name, .. } if SICHTBAR.contains(&&*name.local) => true,
        _ => knoten.children.borrow().iter().any(hat_inhalt),
    }
}

// ---------------------------------------------------------------------------
// Beleg: Steht der Verlauf im Gespräch?
// ---------------------------------------------------------------------------

/// Kleingeschriebene Wörter, ohne Satzzeichen und Zitatzeichen.
fn woerter(text: &str) -> Vec<String> {
    text.split(|zeichen: char| !zeichen.is_alphanumeric())
        .filter(|wort| !wort.is_empty())
        .map(str::to_lowercase)
        .collect()
}

const SCHINDEL: usize = 4;

fn schindeln(woerter: &[String]) -> impl Iterator<Item = Vec<&str>> {
    woerter
        .windows(SCHINDEL)
        .map(|fenster| fenster.iter().map(String::as_str).collect())
}

/// Ob der Verlauf im übrigen Gespräch vorkommt. Gezählt werden Folgen von
/// vier Wörtern je Abschnitt: Zeilenumbrüche, Zitatzeichen und andere
/// Formatierung ändern daran nichts, eine fremde Mail aber fast alles. 90 %
/// lassen Platz für Kleinigkeiten (ein umbrochenes Datum, eine
/// „[cid:…]“-Marke), nicht für einen Absatz, den es sonst nirgends gibt.
/// Abschnitte unter vier Wörtern zählen Wort für Wort.
fn belegt(
    abschnitte: &[Vec<String>],
    schindel_bestand: &HashSet<Vec<&str>>,
    wort_bestand: &HashSet<&str>,
) -> bool {
    let mut alle = 0usize;
    let mut gefunden = 0usize;
    for abschnitt in abschnitte {
        if abschnitt.len() < SCHINDEL {
            alle += abschnitt.len();
            gefunden += abschnitt
                .iter()
                .filter(|wort| wort_bestand.contains(wort.as_str()))
                .count();
        } else {
            for schindel in schindeln(abschnitt) {
                alle += 1;
                gefunden += usize::from(schindel_bestand.contains(&schindel));
            }
        }
    }
    // Nichts zu vergleichen heisst: nichts, was verloren gehen könnte.
    alle == 0 || gefunden * 10 >= alle * 9
}

// ---------------------------------------------------------------------------
// Wiederholte Signatur
// ---------------------------------------------------------------------------

struct Signatur {
    /// Wo sie beginnt (Knoten bzw. Zeile).
    anfang: usize,
    zeile: String,
}

fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn ist_gruss(text: &str) -> bool {
    let klein = normal(text);
    let klein = klein.trim_end_matches([',', '!', '.']);
    klein.chars().count() <= 40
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
        .any(|gruss| klein == *gruss || klein.starts_with(&format!("{gruss} ")))
}

/// Der gemeinsame Schluss mit früheren Nachrichten desselben Absenders, ohne
/// Gruss und Namen darüber — die gehören zur Nachricht.
fn wiederholte_signatur<'a>(
    eigene: &[&'a Zeile],
    frueher: impl Iterator<Item = Vec<&'a Zeile>>,
) -> Option<Signatur> {
    let mut laengste = 0;
    for alt in frueher {
        let gemeinsam = eigene
            .iter()
            .rev()
            .zip(alt.iter().rev())
            .take_while(|(a, b)| normal(&a.text) == normal(&b.text))
            .count();
        laengste = laengste.max(gemeinsam);
    }
    if laengste == 0 {
        return None;
    }
    let mut beginn = eigene.len() - laengste;
    let bereich = &eigene[beginn..];
    if let Some(trenner) = bereich.iter().position(|zeile| zeile.text.trim() == "--") {
        beginn += trenner;
    } else if let Some(gruss) = bereich.iter().rposition(|zeile| ist_gruss(&zeile.text)) {
        // Gruss und die Zeile mit dem Namen bleiben stehen.
        beginn += (gruss + 2).min(bereich.len());
    }
    let signatur = &eigene[beginn..];
    let lesbar: Vec<&str> = signatur
        .iter()
        .map(|zeile| zeile.text.trim())
        .filter(|text| *text != "--" && hat_buchstaben(text))
        .collect();
    let zeichen: usize = lesbar.iter().map(|text| text.chars().count()).sum();
    // Zu wenig, um es eine Signatur zu nennen — und davor muss etwas
    // bleiben, das kein Gruss ist.
    if lesbar.len() < 2 || zeichen < 30 {
        return None;
    }
    if !eigene[..beginn]
        .iter()
        .any(|zeile| hat_buchstaben(&zeile.text) && !ist_gruss(&zeile.text))
    {
        return None;
    }
    let mut zeile = lesbar
        .iter()
        .take(3)
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    if zeile.chars().count() > 140 {
        zeile = zeile.chars().take(139).collect::<String>() + "…";
    }
    Some(Signatur {
        anfang: signatur.first()?.anfang,
        zeile,
    })
}

#[cfg(test)]
mod tests;
