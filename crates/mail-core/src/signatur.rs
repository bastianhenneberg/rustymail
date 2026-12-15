//! HTML-Signaturen mit Bildern, je Konto (#11448).
//!
//! Wer eine HTML-Signatur hat, hat sie meist schon als HTML — aus Outlook,
//! vom Webdesigner, aus einem Generator. Deshalb gibt es hier keinen Editor,
//! sondern drei Wege hinein: HTML einsetzen, ein Bild einfügen, fremde Bilder
//! einmal holen und einbetten.
//!
//! **Bereinigt wird beim Speichern**, mit demselben Riegel wie beim Lesen
//! (`koerper::bereinigen`), und darüber hinaus, was in einer Signatur nichts
//! verloren hat, weil sie in fremde Mails eingesetzt wird:
//! - `<style>`-Blöcke: Sie gälten für die ganze Mail, nicht nur für die
//!   Signatur, und Gmail wirft sie ohnehin teils weg. Was zählt, steht in
//!   den `style`-Attributen — so bauen Generatoren Signaturen.
//! - `url(…)` auf fremde Server (externes CSS, Hintergrundbilder).
//! - Kommentare, also auch Outlooks `<!--[if mso]>`-Weichen.
//! - `<head>`, `<title>`, der Rahmen eines ganzen Dokuments.
//!
//! **Bilder liegen beim Konto** (`signatur_bilder`) und stehen im HTML nur als
//! `cid:`. Beim Versand gehen sie als `multipart/related` mit — fremde Bilder
//! blockieren die meisten Empfänger, eingebettete nicht.

use std::collections::HashSet;

use mail_store::{Signaturbildzeile, Signaturzeile};

use crate::dokument::{self, Block};
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, speicherfehler};
use crate::koerper;
use crate::schreiben::Datei;

/// Höchstens so groß darf ein einzelnes Bild der Signatur sein. Eine
/// Signatur geht mit jeder Mail mit; ein Logo braucht selten mehr als 50 KB.
pub const SIGNATURBILD_HOECHSTENS: usize = 1024 * 1024;

/// Höchstens so viele Pixel breit oder hoch. Ein Logo für Retina-Schirme
/// hat 600–800; was darüber liegt, ist ein Foto, das niemand verkleinert hat.
pub const SIGNATURBILD_PIXEL_HOECHSTENS: u32 = 2000;

/// So breit wird ein Bild höchstens angezeigt. Breitere Bilder (Retina-Logos)
/// bekommen eine Breitenangabe, damit Outlook sie nicht in voller Größe zeigt.
const ANZEIGE_BREITE_HOECHSTENS: u32 = 600;

/// Mehr HTML braucht keine Signatur. Was darüber liegt, ist ein Newsletter
/// oder eingefügtes Base64, das zu groß war.
const HTML_HOECHSTENS: usize = 256 * 1024;

/// Damit erkennt der Kern eine eigene Signatur in einer Mail wieder (Entwurf
/// beim Server wieder öffnen). Steht am Element, das die Signatur umschließt.
pub(crate) const MARKE: &str = "data-rustymail-signatur";

/// So beginnen die Content-IDs der Signaturbilder. Beim Wiederöffnen eines
/// Entwurfs sind sie keine Anhänge.
pub(crate) const CID_PRAEFIX: &str = "signatur.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Signaturart {
    /// Klartext, steht im Text der Mail mit dem Trenner „-- ".
    Text,
    /// HTML mit eingebetteten Bildern. Steht nicht im Text, sondern wird beim
    /// Bauen der Mail eingesetzt.
    Html,
}

/// Ein Bild der HTML-Signatur.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Signaturbild {
    /// Ohne spitze Klammern, so wie es im HTML nach `cid:` steht.
    pub content_id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

/// Die Signatur eines Kontos, wie die Einstellungen sie zeigen.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Signatur {
    /// Welche gilt.
    pub art: Signaturart,
    /// Die Klartext-Signatur, ohne Trenner. Bleibt erhalten, wenn auf HTML
    /// umgestellt wird.
    pub text: Option<String>,
    /// Die HTML-Signatur, bereinigt; Bilder als `cid:`.
    pub html: Option<String>,
    /// Die Bilder, auf die `html` zeigt. Für die Vorschau.
    pub bilder: Vec<Signaturbild>,
    /// So steht die HTML-Signatur im Textteil der Mail.
    pub textfassung: String,
    /// Bilder, die noch von einem fremden Server kommen.
    /// `Kern::signatur_bilder_uebernehmen` bettet sie ein.
    pub fremde_bilder: u32,
    /// Was beim letzten Ändern geschah und die Person wissen sollte: was die
    /// Bereinigung entfernt hat, welches Bild nicht kam.
    pub hinweise: Vec<String>,
}

/// Was beim Bauen einer Mail eingesetzt wird.
#[derive(Debug, Clone)]
pub(crate) struct Signaturteil {
    pub html: String,
    pub textfassung: String,
    pub bilder: Vec<Signaturbild>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Die Signatur eines Kontos — Text, HTML und Bilder.
    pub async fn signatur(&self, konto_id: String) -> Ergebnis<Signatur> {
        self.signatur_lesen(&konto_id, Vec::new())
    }

    /// Stellt um, welche Signatur gilt. Die andere bleibt gespeichert.
    pub async fn signatur_art_setzen(
        &self,
        konto_id: String,
        art: Signaturart,
    ) -> Ergebnis<Signatur> {
        let da = self
            .speicher()?
            .signatur_art_schreiben(&konto_id, art_als_text(art))
            .map_err(speicherfehler)?;
        if !da {
            return Err(kein_konto(&konto_id));
        }
        self.signatur_lesen(&konto_id, Vec::new())
    }

    /// Setzt die HTML-Signatur und stellt das Konto auf HTML.
    ///
    /// Das HTML wird bereinigt. Eingebettete `data:`-Bilder (so fügen
    /// Generatoren und Outlook sie oft ein) werden zu Bildern der Signatur;
    /// Bilder, die schon da waren und weiter benutzt werden, bleiben. Fremde
    /// Bilder (`http…`) bleiben fremd, bis `signatur_bilder_uebernehmen`.
    pub async fn html_signatur_setzen(&self, konto_id: String, html: String) -> Ergebnis<Signatur> {
        if html.len() > HTML_HOECHSTENS * 8 {
            // Grob vorab: Base64-Bilder blähen das Eingefügte auf, deshalb
            // erst nach dem Herauslösen genau prüfen.
            return Err(Fehler::Eingabe {
                grund: "Das HTML ist zu groß für eine Signatur.".into(),
            });
        }
        let vorhanden = self.signatur_bilder_lesen(&konto_id)?;
        let mut hinweise = Vec::new();
        let sauber = signatur_bereinigen(&html, &mut hinweise);
        let (sauber, neue) = data_bilder_herausloesen(&sauber, &mut hinweise);
        let bekannt: HashSet<String> = vorhanden
            .iter()
            .chain(neue.iter())
            .map(|bild| bild.content_id.clone())
            .collect();
        let (sauber, _) = unbrauchbare_quellen_entfernen(&sauber, &bekannt, &mut hinweise);
        if sauber.len() > HTML_HOECHSTENS {
            return Err(Fehler::Eingabe {
                grund: format!(
                    "Das HTML ist nach dem Bereinigen {} KB groß. Mehr als {} KB braucht \
                     keine Signatur.",
                    sauber.len() / 1024,
                    HTML_HOECHSTENS / 1024
                ),
            });
        }
        let bilder = vorhanden.into_iter().chain(neue).collect();
        self.html_und_bilder_schreiben(&konto_id, &sauber, bilder)?;
        self.signatur_lesen(&konto_id, hinweise)
    }

    /// Speichert die Signatur aus dem Editor (#11452) und stellt das Konto
    /// auf HTML. `bilder` sind Bilder, die im Editor neu eingefügt wurden
    /// (`schreibdokument::bild_vorbereiten`); die schon gespeicherten bleiben,
    /// solange das Dokument auf sie zeigt.
    pub async fn signatur_dokument_setzen(
        &self,
        konto_id: String,
        dokument: crate::schreibdokument::Schreibdokument,
        bilder: Vec<crate::schreibdokument::Bild>,
    ) -> Ergebnis<Signatur> {
        if dokument.ist_leer() {
            self.html_und_bilder_schreiben(&konto_id, "", Vec::new())?;
            return self.signatur_lesen(&konto_id, Vec::new());
        }
        let html = crate::schreibdokument::als_html_koerper(&dokument);
        let mut hinweise = Vec::new();
        let mut neue = Vec::new();
        for bild in bilder {
            match bild_pruefen(&bild.dateiname, &bild.inhalt) {
                Ok(_) => neue.push(Signaturbild {
                    content_id: bild.content_id,
                    dateiname: crate::anhang::dateiname_sicher(&bild.dateiname),
                    medientyp: bild.medientyp,
                    inhalt: bild.inhalt,
                }),
                Err(fehler) => hinweise.push(fehler.to_string()),
            }
        }
        let vorhanden = self.signatur_bilder_lesen(&konto_id)?;
        let sauber = signatur_bereinigen(&html, &mut hinweise);
        let bekannt: HashSet<String> = vorhanden
            .iter()
            .chain(neue.iter())
            .map(|bild| bild.content_id.clone())
            .collect();
        let (sauber, _) = unbrauchbare_quellen_entfernen(&sauber, &bekannt, &mut hinweise);
        if sauber.len() > HTML_HOECHSTENS {
            return Err(Fehler::Eingabe {
                grund: format!(
                    "Die Signatur ist {} KB groß. Mehr als {} KB braucht keine Signatur.",
                    sauber.len() / 1024,
                    HTML_HOECHSTENS / 1024
                ),
            });
        }
        let bilder = vorhanden.into_iter().chain(neue).collect();
        // Stellt das Konto zugleich auf HTML.
        self.html_und_bilder_schreiben(&konto_id, &sauber, bilder)?;
        self.signatur_lesen(&konto_id, hinweise)
    }

    /// Wie neue Mails des Kontos beginnen: formatiert (`true`) oder als
    /// reiner Text. Gilt für die nächste Schreibvorlage.
    pub async fn schreibweise_setzen(&self, konto_id: String, formatiert: bool) -> Ergebnis<()> {
        let da = self
            .speicher()?
            .formatiert_schreiben(&konto_id, formatiert)
            .map_err(speicherfehler)?;
        if !da {
            return Err(kein_konto(&konto_id));
        }
        Ok(())
    }

    pub async fn schreibweise(&self, konto_id: String) -> Ergebnis<bool> {
        self.schreibweise_lesen(&konto_id)
    }

    /// Fügt ein Bild am Ende der HTML-Signatur ein und stellt das Konto auf
    /// HTML. Nur PNG, JPEG und GIF — die zeigen alle Mailprogramme.
    pub async fn signatur_bild_einfuegen(
        &self,
        konto_id: String,
        datei: Datei,
    ) -> Ergebnis<Signatur> {
        let dateiname = crate::anhang::dateiname_sicher(&datei.dateiname);
        let geprueft = bild_pruefen(&dateiname, &datei.inhalt)?;
        let zeile = self
            .speicher()?
            .signaturzeile(&konto_id)
            .map_err(speicherfehler)?
            .ok_or_else(|| kein_konto(&konto_id))?;
        let mut bilder = self.signatur_bilder_lesen(&konto_id)?;
        let content_id = neue_content_id();
        let marke = img_marke(&content_id, &dateiname, geprueft.breite, geprueft.hoehe);
        let html = match zeile.html.filter(|html| !html.trim().is_empty()) {
            Some(html) => format!("{html}\n<p>{marke}</p>"),
            None => format!("<p>{marke}</p>"),
        };
        bilder.push(Signaturbild {
            content_id,
            dateiname,
            medientyp: geprueft.medientyp.to_owned(),
            inhalt: datei.inhalt,
        });
        self.html_und_bilder_schreiben(&konto_id, &html, bilder)?;
        self.signatur_lesen(&konto_id, Vec::new())
    }

    /// Holt die Bilder, die die HTML-Signatur noch von fremden Servern lädt,
    /// einmal und bettet sie ein. Viele Empfänger blockieren fremde Bilder;
    /// eingebettete zeigen sie. Was nicht kommt oder nicht taugt, bleibt
    /// fremd und steht in `hinweise`.
    pub async fn signatur_bilder_uebernehmen(&self, konto_id: String) -> Ergebnis<Signatur> {
        let zeile = self
            .speicher()?
            .signaturzeile(&konto_id)
            .map_err(speicherfehler)?
            .ok_or_else(|| kein_konto(&konto_id))?;
        let Some(html) = zeile.html else {
            return self.signatur_lesen(&konto_id, Vec::new());
        };
        let adressen: Vec<String> = {
            let mut gesehen = HashSet::new();
            img_quellen(&html)
                .into_iter()
                .filter(|quelle| ist_fremd(quelle))
                .filter(|quelle| gesehen.insert(quelle.clone()))
                .collect()
        };
        let mut hinweise = Vec::new();
        let mut ersetzt: Vec<(String, String)> = Vec::new();
        let mut bilder = self.signatur_bilder_lesen(&konto_id)?;
        for adresse in adressen {
            let geholt = match mail_proto::bild::holen(&adresse).await {
                Ok(geholt) => geholt,
                Err(fehler) => {
                    hinweise.push(format!("{adresse}: nicht geladen ({fehler})"));
                    continue;
                }
            };
            let dateiname = dateiname_aus_adresse(&adresse);
            match bild_pruefen(&dateiname, &geholt.0) {
                Ok(geprueft) => {
                    let content_id = neue_content_id();
                    bilder.push(Signaturbild {
                        content_id: content_id.clone(),
                        dateiname,
                        medientyp: geprueft.medientyp.to_owned(),
                        inhalt: geholt.0,
                    });
                    ersetzt.push((adresse, content_id));
                }
                Err(fehler) => hinweise.push(format!("{adresse}: {fehler}")),
            }
        }
        if !ersetzt.is_empty() {
            let neu = img_quellen_ersetzen(&html, |quelle| {
                ersetzt
                    .iter()
                    .find(|(adresse, _)| adresse == quelle.trim())
                    .map(|(_, cid)| Some(format!("cid:{cid}")))
            });
            self.html_und_bilder_schreiben(&konto_id, &neu, bilder)?;
            hinweise.insert(
                0,
                match ersetzt.len() {
                    1 => "1 Bild eingebettet.".to_owned(),
                    n => format!("{n} Bilder eingebettet."),
                },
            );
        }
        self.signatur_lesen(&konto_id, hinweise)
    }
}

impl Kern {
    pub(crate) fn schreibweise_lesen(&self, konto_id: &str) -> Ergebnis<bool> {
        self.speicher()?
            .formatiert(konto_id)
            .map_err(speicherfehler)?
            .ok_or_else(|| kein_konto(konto_id))
    }

    fn signatur_bilder_lesen(&self, konto_id: &str) -> Ergebnis<Vec<Signaturbild>> {
        Ok(self
            .speicher()?
            .signatur_bilder(konto_id)
            .map_err(speicherfehler)?
            .into_iter()
            .map(|zeile| Signaturbild {
                content_id: zeile.content_id,
                dateiname: zeile.dateiname,
                medientyp: zeile.medientyp,
                inhalt: zeile.inhalt,
            })
            .collect())
    }

    /// Schreibt HTML und Bilder. Bilder, auf die das HTML nicht (mehr)
    /// zeigt, fallen weg — sonst wüchse die Tabelle mit jedem Einfügen.
    fn html_und_bilder_schreiben(
        &self,
        konto_id: &str,
        html: &str,
        bilder: Vec<Signaturbild>,
    ) -> Ergebnis<()> {
        let benutzt: HashSet<String> = cid_verweise(html);
        let zeilen: Vec<Signaturbildzeile> = bilder
            .into_iter()
            .filter(|bild| benutzt.contains(&bild.content_id))
            .map(|bild| Signaturbildzeile {
                content_id: bild.content_id,
                dateiname: bild.dateiname,
                medientyp: bild.medientyp,
                inhalt: bild.inhalt,
            })
            .collect();
        let html = html.trim();
        let da = self
            .speicher()?
            .signatur_html_schreiben(konto_id, (!html.is_empty()).then_some(html), &zeilen)
            .map_err(speicherfehler)?;
        if !da {
            return Err(kein_konto(konto_id));
        }
        Ok(())
    }

    fn signatur_lesen(&self, konto_id: &str, hinweise: Vec<String>) -> Ergebnis<Signatur> {
        let zeile = self
            .speicher()?
            .signaturzeile(konto_id)
            .map_err(speicherfehler)?
            .ok_or_else(|| kein_konto(konto_id))?;
        let bilder = self.signatur_bilder_lesen(konto_id)?;
        Ok(signatur_aus(zeile, bilder, hinweise))
    }

    /// Was beim Bauen einer Mail eingesetzt wird: die HTML-Signatur des
    /// Kontos, wenn sie gilt, nicht leer ist und die Mail sie haben soll.
    pub(crate) fn signaturteil(
        &self,
        konto_id: &str,
        mit_signatur: bool,
    ) -> Ergebnis<Option<Signaturteil>> {
        if !mit_signatur {
            return Ok(None);
        }
        let Some(zeile) = self
            .speicher()?
            .signaturzeile(konto_id)
            .map_err(speicherfehler)?
        else {
            return Ok(None);
        };
        if zeile.art != "html" {
            return Ok(None);
        }
        let Some(html) = zeile.html.filter(|html| !html.trim().is_empty()) else {
            return Ok(None);
        };
        let benutzt = cid_verweise(&html);
        let bilder = self
            .signatur_bilder_lesen(konto_id)?
            .into_iter()
            .filter(|bild| benutzt.contains(&bild.content_id))
            .collect();
        Ok(Some(Signaturteil {
            textfassung: textfassung(&html),
            html,
            bilder,
        }))
    }
}

fn signatur_aus(
    zeile: Signaturzeile,
    bilder: Vec<Signaturbild>,
    hinweise: Vec<String>,
) -> Signatur {
    let html = zeile.html.filter(|html| !html.trim().is_empty());
    let textfassung = html.as_deref().map(textfassung).unwrap_or_default();
    let fremde_bilder = html
        .as_deref()
        .map(|html| img_quellen(html).iter().filter(|q| ist_fremd(q)).count() as u32)
        .unwrap_or(0);
    Signatur {
        art: if zeile.art == "html" {
            Signaturart::Html
        } else {
            Signaturart::Text
        },
        text: zeile.text,
        html,
        bilder,
        textfassung,
        fremde_bilder,
        hinweise,
    }
}

fn art_als_text(art: Signaturart) -> &'static str {
    match art {
        Signaturart::Text => "text",
        Signaturart::Html => "html",
    }
}

fn kein_konto(konto_id: &str) -> Fehler {
    Fehler::NichtGefunden {
        was: format!("Konto {konto_id}"),
    }
}

fn neue_content_id() -> String {
    format!("{CID_PRAEFIX}{}@rustymail", uuid::Uuid::new_v4().simple())
}

/// Bereinigt eingefügtes Signatur-HTML. Was entfernt wurde, steht danach
/// als ein Satz in `hinweise`.
pub(crate) fn signatur_bereinigen(html: &str, hinweise: &mut Vec<String>) -> String {
    let mut entfernt: Vec<&str> = Vec::new();

    let rumpf = koerperinhalt(html);
    let ohne_kommentare = kommentare_entfernen(&rumpf);
    let mut text = ohne_kommentare.clone();
    for element in ["style", "title", "head"] {
        let vorher = text.len();
        text = element_entfernen(&text, element);
        if text.len() != vorher && element == "style" {
            entfernt.push("Stilblöcke (<style>)");
        }
    }
    let vorher = text.clone();
    let text = koerper::bereinigen(&text);
    if text != vorher {
        entfernt.push("Skripte, Formulare, Rahmen oder Ereignis-Attribute");
    }
    let (text, fremdes_css) = fremde_urls_entfernen(&text);
    if fremdes_css {
        entfernt.push("Verweise auf fremdes CSS oder Hintergrundbilder");
    }
    let (text, gefaehrlich) = gefaehrliche_stile_entschaerfen(&text);
    if gefaehrlich {
        entfernt.push("CSS-Ausdrücke und festgesetzte Positionen");
    }
    // Rahmen eines ganzen Dokuments, die ohne <body> stehen blieben.
    let text = marken_entfernen(&text, &["html", "/html", "body", "/body", "!doctype"]);
    if !entfernt.is_empty() {
        hinweise.push(format!(
            "Beim Bereinigen entfernt: {}. Empfänger blockieren so etwas ohnehin.",
            entfernt.join(", ")
        ));
    }
    text.trim().to_owned()
}

/// Bei einem ganzen Dokument nur der Inhalt von `<body>`.
fn koerperinhalt(html: &str) -> String {
    let klein = html.to_ascii_lowercase();
    let Some(start) = klein.find("<body") else {
        return html.to_owned();
    };
    let Some(ende_marke) = klein[start..].find('>') else {
        return html.to_owned();
    };
    let inhalt_start = start + ende_marke + 1;
    let inhalt_ende = klein
        .rfind("</body")
        .filter(|&stelle| stelle >= inhalt_start)
        .unwrap_or(html.len());
    html[inhalt_start..inhalt_ende].to_owned()
}

fn kommentare_entfernen(html: &str) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        sauber.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(ende) => rest = &rest[start + 4 + ende + 3..],
            None => {
                rest = "";
            }
        }
    }
    sauber.push_str(rest);
    sauber
}

/// Entfernt ein Element samt Inhalt, alle Vorkommen, ohne Rücksicht auf
/// Groß- und Kleinschreibung.
fn element_entfernen(html: &str, element: &str) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    let offen = format!("<{element}");
    let zu = format!("</{element}");
    loop {
        let klein = rest.to_ascii_lowercase();
        let Some(start) = klein.find(&offen).filter(|&stelle| {
            klein[stelle + offen.len()..]
                .chars()
                .next()
                .is_none_or(|z| z.is_ascii_whitespace() || z == '>' || z == '/')
        }) else {
            sauber.push_str(rest);
            return sauber;
        };
        sauber.push_str(&rest[..start]);
        rest = match klein[start..].find(&zu) {
            Some(ende) => {
                let nach = start + ende;
                match klein[nach..].find('>') {
                    Some(schluss) => &rest[nach + schluss + 1..],
                    None => "",
                }
            }
            // Ohne Schluss: lieber den Rest verwerfen als halbes CSS als
            // Text stehen lassen.
            None => "",
        };
    }
}

/// Entfernt einzelne Marken (ohne Inhalt), z. B. `<html …>` und `</body>`.
fn marken_entfernen(html: &str, namen: &[&str]) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        sauber.push_str(&rest[..start]);
        rest = &rest[start..];
        let ende = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
        let marke = &rest[..ende];
        let name: String = marke[1..]
            .chars()
            .take_while(|z| !z.is_ascii_whitespace() && *z != '>')
            .collect::<String>()
            .to_ascii_lowercase();
        if !namen.contains(&name.as_str()) {
            sauber.push_str(marke);
        }
        rest = &rest[ende..];
    }
    sauber.push_str(rest);
    sauber
}

/// `url(…)` auf alles außer `cid:` wird zu `none`; `@import` fällt weg.
/// Liefert, ob etwas entfernt wurde.
fn fremde_urls_entfernen(html: &str) -> (String, bool) {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    let mut geaendert = false;
    loop {
        let klein = rest.to_ascii_lowercase();
        let naechste = [klein.find("url("), klein.find("@import")]
            .into_iter()
            .flatten()
            .min();
        let Some(start) = naechste else {
            sauber.push_str(rest);
            return (sauber, geaendert);
        };
        sauber.push_str(&rest[..start]);
        if klein[start..].starts_with("@import") {
            // Bis zum Ende der Regel.
            let ende = klein[start..]
                .find([';', '"', '\'', '>'])
                .map(|e| start + e + usize::from(klein.as_bytes()[start + e] == b';'))
                .unwrap_or(rest.len());
            rest = &rest[ende..];
            geaendert = true;
            continue;
        }
        let ende = klein[start..]
            .find(')')
            .map(|e| start + e + 1)
            .unwrap_or(rest.len());
        let inhalt = klein[start + 4..ende.saturating_sub(1).max(start + 4)]
            .trim()
            .trim_matches(['"', '\'', ' '])
            .to_owned();
        if inhalt.starts_with("cid:") {
            sauber.push_str(&rest[start..ende]);
        } else {
            sauber.push_str("none");
            geaendert = true;
        }
        rest = &rest[ende..];
    }
}

/// Was in einem `style` sonst noch etwas anderes tut als gestalten: alte
/// IE-Ausdrücke (`expression(…)`, `behavior`, `-moz-binding`) führen Code
/// aus; `position:fixed`/`absolute` legt die Signatur über den Text der
/// Mail. Inline-Stile selbst bleiben — an ihnen hängen Schrift, Farbe und
/// Tabellenbreiten jeder Signatur aus Outlook oder einem Generator.
fn gefaehrliche_stile_entschaerfen(html: &str) -> (String, bool) {
    let mut aus = String::with_capacity(html.len());
    let mut geaendert = false;
    let mut rest = html;
    let mut im_tag = false;
    while let Some(stelle) = rest.find(['<', '>', 's', 'S']) {
        let zeichen = rest.as_bytes()[stelle];
        match zeichen {
            b'<' => im_tag = true,
            b'>' => im_tag = false,
            _ => {}
        }
        let davor = stelle
            .checked_sub(1)
            .map(|vorn| rest.as_bytes()[vorn].is_ascii_whitespace())
            .unwrap_or(false);
        let ist_style = im_tag
            && davor
            && rest[stelle..].len() >= 6
            && rest[stelle..stelle + 6].eq_ignore_ascii_case("style=");
        if !ist_style {
            aus.push_str(&rest[..=stelle]);
            rest = &rest[stelle + 1..];
            continue;
        }
        let wert_ab = stelle + 6;
        let (wert_start, wert_ende) = match rest.as_bytes().get(wert_ab) {
            Some(&quote @ (b'"' | b'\'')) => {
                let ende = rest[wert_ab + 1..]
                    .find(quote as char)
                    .map(|e| wert_ab + 1 + e)
                    .unwrap_or(rest.len());
                (wert_ab + 1, ende)
            }
            _ => {
                let ende = rest[wert_ab..]
                    .find(|z: char| z.is_ascii_whitespace() || z == '>')
                    .map(|e| wert_ab + e)
                    .unwrap_or(rest.len());
                (wert_ab, ende)
            }
        };
        let (neu, anders) = stil_entschaerfen(&rest[wert_start..wert_ende]);
        geaendert |= anders;
        aus.push_str(&rest[..wert_start]);
        aus.push_str(&neu);
        rest = &rest[wert_ende..];
    }
    aus.push_str(rest);
    (aus, geaendert)
}

/// Der Wert eines `style`-Attributs, entschärft.
fn stil_entschaerfen(stil: &str) -> (String, bool) {
    let mut text = stil.to_owned();
    let mut geaendert = false;
    // `expression(` bis zur passenden Klammer.
    loop {
        let klein = text.to_ascii_lowercase();
        let Some(start) = klein.find("expression(") else {
            break;
        };
        let mut tiefe = 0usize;
        let mut ende = text.len();
        for (stelle, zeichen) in klein[start..].char_indices() {
            match zeichen {
                '(' => tiefe += 1,
                ')' => {
                    tiefe -= 1;
                    if tiefe == 0 {
                        ende = start + stelle + 1;
                        break;
                    }
                }
                '"' | '\'' | '>' => {
                    ende = start + stelle;
                    break;
                }
                _ => {}
            }
        }
        text.replace_range(start..ende, "none");
        geaendert = true;
    }
    // Eigenschaften, deren Wert bis `;` oder zum Ende des Attributs weg muss.
    for eigenschaft in ["behavior", "-moz-binding"] {
        loop {
            let klein = text.to_ascii_lowercase();
            let Some(start) = klein
                .find(&format!("{eigenschaft}:"))
                .or_else(|| klein.find(&format!("{eigenschaft} :")))
            else {
                break;
            };
            let ende = klein[start..]
                .find([';', '"', '\'', '>'])
                .map(|e| start + e + usize::from(klein.as_bytes()[start + e] == b';'))
                .unwrap_or(text.len());
            text.replace_range(start..ende, "");
            geaendert = true;
        }
    }
    // position: fixed / absolute → static.
    let mut aus = String::with_capacity(text.len());
    let mut rest = text.as_str();
    loop {
        let klein = rest.to_ascii_lowercase();
        let Some(start) = klein.find("position") else {
            aus.push_str(rest);
            break;
        };
        let nach = &klein[start + "position".len()..];
        let doppelpunkt = nach.len() - nach.trim_start().len();
        let wert_ab = if nach[doppelpunkt..].starts_with(':') {
            Some(start + "position".len() + doppelpunkt + 1)
        } else {
            None
        };
        let Some(wert_ab) = wert_ab else {
            aus.push_str(&rest[..start + "position".len()]);
            rest = &rest[start + "position".len()..];
            continue;
        };
        let wert = klein[wert_ab..].trim_start();
        let leer = klein[wert_ab..].len() - wert.len();
        let ersetzen = ["fixed", "absolute"]
            .into_iter()
            .find(|art| wert.starts_with(art));
        aus.push_str(&rest[..wert_ab + leer]);
        match ersetzen {
            Some(art) => {
                aus.push_str("static");
                rest = &rest[wert_ab + leer + art.len()..];
                geaendert = true;
            }
            None => rest = &rest[wert_ab + leer..],
        }
    }
    (aus, geaendert)
}

/// Die `src` aller `<img>`, in Reihenfolge.
pub(crate) fn img_quellen(html: &str) -> Vec<String> {
    let mut quellen = Vec::new();
    img_quellen_ersetzen(html, |quelle| {
        quellen.push(quelle.to_owned());
        None
    });
    quellen
}

/// Geht durch alle `<img>` und lässt `ersetzen` über ihr `src` entscheiden:
/// `None` lässt es, `Some(Some(neu))` ersetzt es, `Some(None)` entfernt das
/// ganze Bild.
fn img_quellen_ersetzen(
    html: &str,
    mut ersetzen: impl FnMut(&str) -> Option<Option<String>>,
) -> String {
    let mut sauber = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        sauber.push_str(&rest[..start]);
        rest = &rest[start..];
        let ende = marke_ende(rest);
        let marke = &rest[..ende];
        rest = &rest[ende..];
        let ist_img = marke.len() > 4
            && marke[1..4].eq_ignore_ascii_case("img")
            && marke[4..]
                .chars()
                .next()
                .is_some_and(|z| z.is_ascii_whitespace() || z == '/' || z == '>');
        if !ist_img {
            sauber.push_str(marke);
            continue;
        }
        match attribut_wert(marke, "src") {
            Some((von, bis)) => match ersetzen(&entitaeten_aufloesen(&marke[von..bis])) {
                None => sauber.push_str(marke),
                Some(None) => {}
                Some(Some(neu)) => {
                    sauber.push_str(&marke[..von]);
                    sauber.push_str(&neu.replace('"', "&quot;"));
                    sauber.push_str(&marke[bis..]);
                }
            },
            None => sauber.push_str(marke),
        }
    }
    sauber.push_str(rest);
    sauber
}

/// Das Ende einer Marke: das erste `>` außerhalb von Anführungszeichen.
/// `data:`-Adressen enthalten kein `>`, aber Alt-Texte schon einmal.
fn marke_ende(rest: &str) -> usize {
    let mut anfuehrung: Option<u8> = None;
    for (stelle, zeichen) in rest.bytes().enumerate() {
        match (anfuehrung, zeichen) {
            (None, b'"' | b'\'') => anfuehrung = Some(zeichen),
            (Some(a), z) if a == z => anfuehrung = None,
            (None, b'>') => return stelle + 1,
            _ => {}
        }
    }
    rest.len()
}

/// Wo der Wert des Attributs `name` in der Marke steht (ohne
/// Anführungszeichen).
fn attribut_wert(marke: &str, name: &str) -> Option<(usize, usize)> {
    let bytes = marke.as_bytes();
    let klein = marke.to_ascii_lowercase();
    let mut suche_ab = 0;
    while let Some(fund) = klein[suche_ab..].find(name) {
        let stelle = suche_ab + fund;
        suche_ab = stelle + name.len();
        let davor_ok = stelle > 0 && bytes[stelle - 1].is_ascii_whitespace();
        if !davor_ok {
            continue;
        }
        let mut lauf = stelle + name.len();
        while lauf < bytes.len() && bytes[lauf].is_ascii_whitespace() {
            lauf += 1;
        }
        if bytes.get(lauf) != Some(&b'=') {
            continue;
        }
        lauf += 1;
        while lauf < bytes.len() && bytes[lauf].is_ascii_whitespace() {
            lauf += 1;
        }
        return match bytes.get(lauf) {
            Some(&a @ (b'"' | b'\'')) => {
                let von = lauf + 1;
                let bis = marke[von..].find(a as char).map(|e| von + e)?;
                Some((von, bis))
            }
            Some(_) => {
                let von = lauf;
                let bis = marke[von..]
                    .find(|z: char| z.is_ascii_whitespace() || z == '>')
                    .map(|e| von + e)
                    .unwrap_or(marke.len());
                Some((von, bis))
            }
            None => None,
        };
    }
    None
}

fn entitaeten_aufloesen(wert: &str) -> String {
    wert.replace("&amp;", "&").replace("&quot;", "\"")
}

fn ist_fremd(quelle: &str) -> bool {
    let klein = quelle.trim().to_ascii_lowercase();
    klein.starts_with("http://") || klein.starts_with("https://")
}

/// Alle Content-IDs, auf die das HTML zeigt.
fn cid_verweise(html: &str) -> HashSet<String> {
    let mut funde = HashSet::new();
    let klein = html.to_ascii_lowercase();
    let mut ab = 0;
    while let Some(fund) = klein[ab..].find("cid:") {
        let start = ab + fund + 4;
        let ende = html[start..]
            .find(|z: char| z == '"' || z == '\'' || z == ')' || z == '>' || z.is_whitespace())
            .map(|e| start + e)
            .unwrap_or(html.len());
        funde.insert(html[start..ende].to_owned());
        ab = ende;
    }
    funde
}

/// `data:image/…;base64,…` in `<img>` wird zu einem Bild der Signatur.
/// Was kein taugliches Bild ist, fällt mit einem Hinweis weg.
fn data_bilder_herausloesen(html: &str, hinweise: &mut Vec<String>) -> (String, Vec<Signaturbild>) {
    data_bilder_herausloesen_mit(html, hinweise, CID_PRAEFIX)
}

/// Wie `data_bilder_herausloesen`, mit eigenem Anfang der Content-IDs
/// (Bilder im Text einer Mail statt in der Signatur).
pub(crate) fn data_bilder_herausloesen_mit(
    html: &str,
    hinweise: &mut Vec<String>,
    praefix: &str,
) -> (String, Vec<Signaturbild>) {
    let mut bilder = Vec::new();
    let neu = img_quellen_ersetzen(html, |quelle| {
        let quelle = quelle.trim();
        if !quelle
            .get(..5)
            .is_some_and(|a| a.eq_ignore_ascii_case("data:"))
        {
            return None;
        }
        let Some((kopf, daten)) = quelle[5..].split_once(',') else {
            hinweise.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        };
        if !kopf.to_ascii_lowercase().ends_with(";base64") {
            hinweise.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        }
        let daten: Vec<u8> = daten.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let (inhalt, kaputt) = mail_parser::Encoding::Base64.decode_checked(&daten);
        if kaputt || inhalt.is_empty() {
            hinweise.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        }
        let stelle = bilder.len() + 1;
        let endung = match kopf.to_ascii_lowercase().as_str() {
            k if k.contains("png") => "png",
            k if k.contains("gif") => "gif",
            _ => "jpg",
        };
        let dateiname = format!("bild-{stelle}.{endung}");
        match bild_pruefen(&dateiname, &inhalt) {
            Ok(geprueft) => {
                let content_id = format!("{praefix}{}@rustymail", uuid::Uuid::new_v4().simple());
                bilder.push(Signaturbild {
                    content_id: content_id.clone(),
                    dateiname,
                    medientyp: geprueft.medientyp.to_owned(),
                    inhalt: inhalt.into_owned(),
                });
                Some(Some(format!("cid:{content_id}")))
            }
            Err(fehler) => {
                hinweise.push(format!("Ein eingebettetes Bild wurde entfernt: {fehler}"));
                Some(None)
            }
        }
    });
    (neu, bilder)
}

/// Bilder mit einer Quelle, die nirgends funktioniert (`file:`, relative
/// Pfade, `javascript:`), fallen weg.
fn unbrauchbare_quellen_entfernen(
    html: &str,
    bekannt: &HashSet<String>,
    hinweise: &mut Vec<String>,
) -> (String, usize) {
    let mut weg = 0;
    let neu = img_quellen_ersetzen(html, |quelle| {
        let quelle = quelle.trim();
        let klein = quelle.to_ascii_lowercase();
        // `cid:` nur, wenn es das Bild hier gibt. Outlook schreibt
        // `cid:image001.png@…` für Bilder, die es selbst mitschickt — hier
        // gibt es die nicht.
        let eigenes = klein.starts_with("cid:") && bekannt.contains(&quelle[4..]);
        if eigenes || ist_fremd(&klein) {
            None
        } else {
            weg += 1;
            Some(None)
        }
    });
    if weg > 0 {
        hinweise.push(format!(
            "{weg} Bild(er) mit einer Quelle, die beim Empfänger nicht funktioniert \
             (Datei auf diesem Rechner, relativer Pfad), entfernt. Bitte über „Bild einfügen“ \
             neu einfügen."
        ));
    }
    (neu, weg)
}

/// Die Signatur als Klartext für den `text/plain`-Teil: der Text der Blöcke,
/// Bilder weggelassen.
pub(crate) fn textfassung(html: &str) -> String {
    let dokument = dokument::aus_html(html);
    let mut zeilen: Vec<String> = Vec::new();
    for block in &dokument.bloecke {
        match block {
            Block::Absatz { abschnitte, .. } | Block::Ueberschrift { abschnitte, .. } => {
                zeilen.push(abschnitte.iter().map(|a| a.text.as_str()).collect());
            }
            Block::Listenpunkt { abschnitte, .. } => {
                zeilen.push(format!(
                    "• {}",
                    abschnitte
                        .iter()
                        .map(|a| a.text.as_str())
                        .collect::<String>()
                ));
            }
            Block::Tabellenzeile { zellen, .. } => {
                for zelle in zellen {
                    zeilen.push(zelle.clone());
                }
            }
            Block::Bild { .. } | Block::Trennlinie => {}
        }
    }
    // Bilder in Tabellenzellen stehen dort als „[Alt-Text]“.
    let bildtexte: HashSet<String> = img_alt_texte(html)
        .into_iter()
        .map(|alt| format!("[{}]", alt.trim()))
        .collect();
    zeilen
        .iter()
        .flat_map(|zeile| zeile.lines())
        .map(|zeile| zeile.trim_end().to_owned())
        .filter(|zeile| !zeile.trim().is_empty() && !bildtexte.contains(zeile.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Die Alt-Texte aller `<img>`.
fn img_alt_texte(html: &str) -> Vec<String> {
    let mut alts = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let ende = marke_ende(rest);
        let marke = &rest[..ende];
        if marke.len() > 4
            && marke[1..4].eq_ignore_ascii_case("img")
            && let Some((von, bis)) = attribut_wert(marke, "alt")
        {
            alts.push(entitaeten_aufloesen(&marke[von..bis]));
        }
        rest = &rest[ende.max(1)..];
    }
    alts
}

/// Eine `<img>`-Marke für ein eingefügtes Bild. Breite und Höhe stehen
/// dabei, sonst zeigt Outlook ein Retina-Logo in doppelter Größe.
fn img_marke(content_id: &str, dateiname: &str, breite: u32, hoehe: u32) -> String {
    let (breite, hoehe) = if breite > ANZEIGE_BREITE_HOECHSTENS {
        let neu_hoehe = (u64::from(hoehe) * u64::from(ANZEIGE_BREITE_HOECHSTENS)
            / u64::from(breite.max(1))) as u32;
        (ANZEIGE_BREITE_HOECHSTENS, neu_hoehe.max(1))
    } else {
        (breite, hoehe)
    };
    let alt = dateiname
        .rsplit_once('.')
        .map(|(name, _)| name)
        .unwrap_or(dateiname)
        .replace(['"', '<', '>', '&'], "");
    format!(
        r#"<img src="cid:{content_id}" alt="{alt}" width="{breite}" height="{hoehe}" style="display:block;border:0">"#
    )
}

fn dateiname_aus_adresse(adresse: &str) -> String {
    let pfad = adresse.split(['?', '#']).next().unwrap_or(adresse);
    let name = pfad.rsplit('/').next().unwrap_or("bild");
    let name = crate::anhang::dateiname_sicher(name);
    if name.trim().is_empty() {
        "bild".to_owned()
    } else {
        name
    }
}

/// Was die Prüfung eines Bildes ergab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Geprueft {
    pub medientyp: &'static str,
    pub breite: u32,
    pub hoehe: u32,
}

/// Prüft ein Bild für die Signatur: Format, Dateigröße, Pixelgröße. Das
/// Format kommt aus den ersten Bytes, nicht aus der Endung.
pub(crate) fn bild_pruefen(dateiname: &str, inhalt: &[u8]) -> Ergebnis<Geprueft> {
    let eingabe = |grund: String| Fehler::Eingabe { grund };
    if inhalt.len() > SIGNATURBILD_HOECHSTENS {
        return Err(eingabe(format!(
            "„{dateiname}“ ist {} KB groß. Ein Bild in der Signatur darf höchstens {} KB \
             haben — sie geht mit jeder Mail mit. Bitte verkleinern.",
            inhalt.len() / 1024,
            SIGNATURBILD_HOECHSTENS / 1024
        )));
    }
    let Some((medientyp, breite, hoehe)) = bildmasse(inhalt) else {
        return Err(eingabe(format!(
            "„{dateiname}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate (SVG, WebP, \
             HEIC) zeigen viele Mailprogramme nicht an."
        )));
    };
    if breite == 0 || hoehe == 0 {
        return Err(eingabe(format!("„{dateiname}“ hat keine Bildgröße.")));
    }
    if breite > SIGNATURBILD_PIXEL_HOECHSTENS || hoehe > SIGNATURBILD_PIXEL_HOECHSTENS {
        return Err(eingabe(format!(
            "„{dateiname}“ ist {breite} × {hoehe} Pixel groß. Für eine Signatur genügen wenige \
             hundert; höchstens {SIGNATURBILD_PIXEL_HOECHSTENS} Pixel je Seite. Bitte verkleinern."
        )));
    }
    Ok(Geprueft {
        medientyp,
        breite,
        hoehe,
    })
}

/// Format und Pixelgröße aus dem Dateikopf — PNG, GIF, JPEG. Ohne
/// Bildbibliothek: Der Kern braucht nur diese drei Zahlen.
pub(crate) fn bildmasse(inhalt: &[u8]) -> Option<(&'static str, u32, u32)> {
    let be32 = |stelle: usize| -> Option<u32> {
        Some(u32::from_be_bytes(
            inhalt.get(stelle..stelle + 4)?.try_into().ok()?,
        ))
    };
    if inhalt.starts_with(b"\x89PNG\r\n\x1a\n") && inhalt.get(12..16) == Some(b"IHDR") {
        return Some(("image/png", be32(16)?, be32(20)?));
    }
    if inhalt.starts_with(b"GIF87a") || inhalt.starts_with(b"GIF89a") {
        let le16 = |stelle: usize| -> Option<u32> {
            Some(u32::from(u16::from_le_bytes(
                inhalt.get(stelle..stelle + 2)?.try_into().ok()?,
            )))
        };
        return Some(("image/gif", le16(6)?, le16(8)?));
    }
    if inhalt.starts_with(&[0xFF, 0xD8]) {
        let be16 = |stelle: usize| -> Option<u32> {
            Some(u32::from(u16::from_be_bytes(
                inhalt.get(stelle..stelle + 2)?.try_into().ok()?,
            )))
        };
        let mut stelle = 2;
        while stelle + 4 <= inhalt.len() {
            if inhalt[stelle] != 0xFF {
                return None;
            }
            let marke = inhalt[stelle + 1];
            // Füllbytes
            if marke == 0xFF {
                stelle += 1;
                continue;
            }
            // Marken ohne Länge.
            if marke == 0xD8 || marke == 0x01 || (0xD0..=0xD7).contains(&marke) {
                stelle += 2;
                continue;
            }
            let laenge = be16(stelle + 2)? as usize;
            let ist_sof = (0xC0..=0xCF).contains(&marke) && !matches!(marke, 0xC4 | 0xC8 | 0xCC);
            if ist_sof {
                let hoehe = be16(stelle + 5)?;
                let breite = be16(stelle + 7)?;
                return Some(("image/jpeg", breite, hoehe));
            }
            if marke == 0xD9 || marke == 0xDA || laenge < 2 {
                return None;
            }
            stelle += 2 + laenge;
        }
        return None;
    }
    None
}

/// Wo im Text das Zitat beginnt — darüber gehört die Signatur. Ohne Zitat
/// das Ende des Texts.
///
/// Beide Oberflächen belegen das Textfeld gleich vor (`vorbelegung`): beim
/// Weiterleiten die Zeile „---------- Weitergeleitete Nachricht ----------",
/// beim Antworten die Einleitung („Am … schrieb …:") und darunter das mit
/// „>" eingerückte Original. Gesucht wird deshalb der Weiterleitungskopf oder
/// der Block eingerückter Zeilen am Ende samt der Zeile davor, wenn sie auf
/// „:" endet. Wer zwischen den Zitaten antwortet, bekommt die Signatur über
/// den letzten Block — dorthin, wo bei dieser Art zu schreiben das Ende ist.
pub(crate) fn zitat_beginn(text: &str) -> usize {
    const WEITERLEITUNG: &str = "---------- Weitergeleitete Nachricht ----------";
    let mut anfaenge: Vec<(usize, &str)> = Vec::new();
    let mut stelle = 0;
    for zeile in text.split_inclusive('\n') {
        anfaenge.push((stelle, zeile.trim_end_matches(['\n', '\r'])));
        stelle += zeile.len();
    }
    if let Some((anfang, _)) = anfaenge
        .iter()
        .find(|(_, zeile)| zeile.trim() == WEITERLEITUNG)
    {
        return *anfang;
    }
    // Von hinten: leere Zeilen und eingerückte Zeilen gehören zum Zitat.
    let mut erste = anfaenge.len();
    let mut eingerueckt = false;
    while erste > 0 {
        let zeile = anfaenge[erste - 1].1;
        if zeile.starts_with('>') {
            eingerueckt = true;
        } else if !zeile.trim().is_empty() {
            break;
        }
        erste -= 1;
    }
    if !eingerueckt {
        return text.len();
    }
    // Leere Zeilen über dem Zitat gehören zum eigenen Text.
    while erste < anfaenge.len() && anfaenge[erste].1.trim().is_empty() {
        erste += 1;
    }
    if erste > 0 && anfaenge[erste - 1].1.trim_end().ends_with(':') {
        erste -= 1;
    }
    anfaenge
        .get(erste)
        .map_or(text.len(), |(anfang, _)| *anfang)
}

/// Der eigene Text als einfaches HTML: maskiert, Absätze, Zeilenumbrüche,
/// mit „>" eingerückte Zeilen als `<blockquote type="cite">` — so zeigen sie
/// alle Programme als Zitat.
pub(crate) fn html_aus_text(text: &str) -> String {
    let zeilen: Vec<&str> = text.lines().collect();
    let mut html = String::with_capacity(text.len() + 64);
    zeilen_als_html(&zeilen, &mut html);
    html
}

fn zeilen_als_html(zeilen: &[&str], html: &mut String) {
    let mut stelle = 0;
    while stelle < zeilen.len() {
        if zeilen[stelle].starts_with('>') {
            let mut ende = stelle;
            let mut innen: Vec<&str> = Vec::new();
            while ende < zeilen.len() && zeilen[ende].starts_with('>') {
                let ohne = &zeilen[ende][1..];
                innen.push(ohne.strip_prefix(' ').unwrap_or(ohne));
                ende += 1;
            }
            html.push_str(
                "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:2px solid \
                 #ccc;padding-left:1ex\">",
            );
            zeilen_als_html(&innen, html);
            html.push_str("</blockquote>");
            stelle = ende;
            continue;
        }
        // Ein Absatz: bis zur nächsten leeren oder eingerückten Zeile.
        if zeilen[stelle].trim().is_empty() {
            stelle += 1;
            continue;
        }
        let mut ende = stelle;
        while ende < zeilen.len()
            && !zeilen[ende].trim().is_empty()
            && !zeilen[ende].starts_with('>')
        {
            ende += 1;
        }
        html.push_str("<p style=\"margin:0 0 1em 0\">");
        let absatz: Vec<String> = zeilen[stelle..ende]
            .iter()
            .map(|zeile| maskieren(zeile))
            .collect();
        html.push_str(&absatz.join("<br>\n"));
        html.push_str("</p>\n");
        stelle = ende;
    }
}

fn maskieren(text: &str) -> String {
    let mut aus = String::with_capacity(text.len());
    let mut vorher_leer = false;
    for zeichen in text.chars() {
        match zeichen {
            '&' => aus.push_str("&amp;"),
            '<' => aus.push_str("&lt;"),
            '>' => aus.push_str("&gt;"),
            '"' => aus.push_str("&quot;"),
            // Mehrere Leerzeichen bleiben sichtbar (Einrückungen in Listen).
            ' ' if vorher_leer => aus.push_str("&nbsp;"),
            '\t' => aus.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
            andere => aus.push(andere),
        }
        vorher_leer = zeichen == ' ';
    }
    aus
}

/// Das ganze HTML einer Mail: eigener Text, Signatur, Zitat.
pub(crate) fn html_mit_signatur(text: &str, signatur: &Signaturteil) -> String {
    let grenze = zitat_beginn(text);
    let (eigen, zitat) = text.split_at(grenze);
    let mut html = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head>\
         <body style=\"font-family:sans-serif\">\n",
    );
    html.push_str(&html_aus_text(eigen));
    html.push_str(&format!(
        "<div class=\"rustymail-signatur\" {MARKE}=\"1\">\n{}\n</div>\n",
        bilder_schmal(&signatur.html)
    ));
    if !zitat.trim().is_empty() {
        html.push_str("<br>\n");
        html.push_str(&html_aus_text(zitat));
    }
    html.push_str("</body></html>\n");
    html
}

/// Jedes Bild der Signatur bekommt `max-width:100%;height:auto` — zusätzlich
/// zu `width`/`height`, die Programme ohne CSS (Outlook) brauchen. Auf einem
/// schmalen Bildschirm läuft ein 480 Pixel breites Logo sonst rechts hinaus.
/// Beim Versand gesetzt, nicht beim Speichern: So gilt es auch für
/// Signaturen, die schon gespeichert sind.
pub(crate) fn bilder_schmal(html: &str) -> String {
    const SCHMAL: &str = "max-width:100%;height:auto";
    let mut aus = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(start) = rest.to_ascii_lowercase().find("<img") {
        let ende = start + marke_ende(&rest[start..]) - 1;
        if rest.as_bytes()[ende] != b'>' {
            // Nicht geschlossen: so lassen, wie es ist.
            break;
        }
        // `ende` zeigt auf das `>`; ein `/` davor bleibt am Schluss.
        let mut tag = rest[start..ende].to_owned();
        let schluss = if tag.ends_with('/') {
            tag.pop();
            "/>"
        } else {
            ">"
        };
        let klein = tag.to_ascii_lowercase();
        if !klein.contains("max-width") {
            match attribut_wert(&tag, "style") {
                Some((wert_start, wert_ende)) => {
                    let wert = tag[wert_start..wert_ende].trim_end().trim_end_matches(';');
                    let neu = if wert.trim().is_empty() {
                        SCHMAL.to_owned()
                    } else {
                        format!("{wert};{SCHMAL}")
                    };
                    tag.replace_range(wert_start..wert_ende, &neu);
                }
                None => {
                    let ohne = tag.trim_end().len();
                    tag.truncate(ohne);
                    tag.push_str(&format!(" style=\"{SCHMAL}\""));
                }
            }
        }
        aus.push_str(&rest[..start]);
        aus.push_str(&tag);
        aus.push_str(schluss);
        rest = &rest[ende + 1..];
    }
    aus.push_str(rest);
    aus
}

/// Der Textteil einer Mail mit HTML-Signatur: eigener Text, Trenner,
/// Textfassung der Signatur, Zitat.
pub(crate) fn text_mit_signatur(text: &str, signatur: &Signaturteil) -> String {
    let grenze = zitat_beginn(text);
    let (eigen, zitat) = text.split_at(grenze);
    let mut aus = eigen.trim_end().to_owned();
    aus.push_str("\n\n-- \n");
    aus.push_str(&signatur.textfassung);
    if !zitat.trim().is_empty() {
        aus.push_str("\n\n");
        aus.push_str(zitat.trim_end());
    }
    aus.push('\n');
    aus
}

/// Das Gegenstück zu `text_mit_signatur` für einen Entwurf, der vom Server
/// wieder geöffnet wird: Die Textfassung der Signatur fällt heraus, damit
/// sie beim nächsten Speichern nicht doppelt dasteht.
pub(crate) fn signatur_aus_text_nehmen(text: &str) -> String {
    let grenze = zitat_beginn(text);
    let (eigen, zitat) = text.split_at(grenze);
    let trenner = if eigen.starts_with("-- \n") {
        Some(0)
    } else {
        eigen.rfind("\n-- \n").map(|stelle| stelle + 1)
    };
    let Some(trenner) = trenner else {
        return text.to_owned();
    };
    let mut aus = eigen[..trenner].trim_end().to_owned();
    if !zitat.trim().is_empty() {
        aus.push_str("\n\n");
        aus.push_str(zitat.trim_end());
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn png(breite: u32, hoehe: u32) -> Vec<u8> {
        let mut daten = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        daten.extend(breite.to_be_bytes());
        daten.extend(hoehe.to_be_bytes());
        daten.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        daten
    }

    #[test]
    fn skript_und_onerror_fliegen_raus() {
        let mut hinweise = Vec::new();
        let sauber = signatur_bereinigen(
            r#"<p onclick="x()">Bastian</p><script>alert(1)</script><img src="cid:a" onerror="stehlen()"><a href="javascript:boese()">x</a><iframe src="https://fremd.de"></iframe><form action="https://fremd.de"><input name="a"></form>"#,
            &mut hinweise,
        );
        let klein = sauber.to_lowercase();
        for weg in [
            "<script",
            "alert",
            "onerror",
            "stehlen",
            "onclick",
            "javascript:",
            "<iframe",
            "<form",
            "<input",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        assert!(
            sauber.contains("Bastian") && sauber.contains("cid:a"),
            "{sauber}"
        );
        assert_eq!(hinweise.len(), 1, "{hinweise:?}");
    }

    #[test]
    fn kein_externes_css_und_kein_dokumentrahmen() {
        let mut hinweise = Vec::new();
        let sauber = signatur_bereinigen(
            r#"<!DOCTYPE html><html><head><title>Sig</title><link rel="stylesheet" href="https://fremd.de/a.css"><style>@import url(https://fremd.de/b.css); p{color:red}</style></head><body><!--[if mso]><v:image src="https://fremd.de/c.png"/><![endif]--><table style="background:url('https://fremd.de/d.png')"><tr><td style="color:#333">Bastian Henneberg</td></tr></table></body></html>"#,
            &mut hinweise,
        );
        let klein = sauber.to_lowercase();
        for weg in [
            "fremd.de", "<style", "@import", "<title", "<head", "<html", "<body", "<!--",
            "doctype", "<link",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        assert!(sauber.contains("Bastian Henneberg"), "{sauber}");
        assert!(
            sauber.contains("color:#333"),
            "Inline-Stil bleibt: {sauber}"
        );
        assert!(!hinweise.is_empty());
    }

    #[test]
    fn gefaehrliche_stile_fliegen_raus_die_gestaltung_bleibt() {
        let mut hinweise = Vec::new();
        let sauber = signatur_bereinigen(
            r#"<div style="position:fixed;top:0;left:0;width:100%;color:#c00">Über allem</div><p style="width: expression(alert(1)); font-size:12px">A</p><span style="behavior:url(x.htc);font-weight:bold">B</span><td style="-moz-binding: url('https://fremd.de/x.xml#y'); padding:4px">C</td>"#,
            &mut hinweise,
        );
        let klein = sauber.to_lowercase();
        for weg in [
            "fixed",
            "expression",
            "alert",
            "behavior",
            "-moz-binding",
            "fremd.de",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        for bleibt in [
            "color:#c00",
            "font-size:12px",
            "font-weight:bold",
            "padding:4px",
            "width:100%",
        ] {
            assert!(sauber.contains(bleibt), "{bleibt} fehlt: {sauber}");
        }
        assert!(sauber.contains("position:static"), "{sauber}");
        assert_eq!(hinweise.len(), 1, "{hinweise:?}");
        assert!(hinweise[0].contains("CSS-Ausdrücke"), "{hinweise:?}");

        // Gegenprobe: Wörter im Text sind kein CSS.
        let mut hinweise = Vec::new();
        let text =
            r#"<p title="position:fixed">Unsere position: absolute Spitze, expression(gut).</p>"#;
        let sauber = signatur_bereinigen(text, &mut hinweise);
        assert_eq!(sauber, text);
        assert!(hinweise.is_empty(), "{hinweise:?}");
    }

    /// So kommt eine Signatur aus Outlook („Signaturen“-Ordner, .htm):
    /// Word-HTML mit Klassen, `<o:p>`, bedingten Kommentaren, Inline-Stilen
    /// an jeder Zelle und einem Logo als relativer Pfad oder `cid:image001`.
    #[test]
    fn eine_signatur_aus_outlook_behaelt_ihre_gestaltung() {
        let roh = r##"<html xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><head><meta http-equiv=Content-Type content="text/html; charset=utf-8"><style><!-- p.MsoNormal {margin:0cm; font-size:11.0pt; font-family:"Calibri",sans-serif;} --></style><!--[if gte mso 9]><xml><o:shapedefaults v:ext="edit" spidmax="1026" /></xml><![endif]--></head><body lang=DE link="#0563C1" vlink="#954F72"><div class=WordSection1><table class=MsoNormalTable border=0 cellspacing=0 cellpadding=0 width=520 style='width:390.0pt;border-collapse:collapse'><tr><td width=140 valign=top style='width:105.0pt;padding:0cm 7.5pt 0cm 0cm'><p class=MsoNormal><img width=120 height=40 id="Bild_x0020_1" src="Signatur-Dateien/image001.png" alt="Peppermint Digital"></p></td><td valign=top style='border:none;border-left:solid #2E9C7A 1.5pt;padding:0cm 0cm 0cm 7.5pt'><p class=MsoNormal><b><span style='font-size:10.0pt;font-family:"Arial",sans-serif;color:#1F2937'>Bastian Henneberg<o:p></o:p></span></b></p><p class=MsoNormal><span style='font-size:9.0pt;font-family:"Arial",sans-serif;color:#6B7280'>Geschäftsführer · Peppermint Digital<o:p></o:p></span></p><p class=MsoNormal><span style='font-size:9.0pt;font-family:"Arial",sans-serif'><a href="https://peppermint-digital.de"><span style='color:#2E9C7A'>peppermint-digital.de</span></a><o:p></o:p></span></p><p class=MsoNormal><img width=16 height=16 src="cid:image002.png@01DB4F1A.2C3D4E50" alt="LinkedIn"></p></td></tr></table></div></body></html>"##;
        let mut hinweise = Vec::new();
        let sauber = signatur_bereinigen(roh, &mut hinweise);
        let bekannt = HashSet::new();
        let (sauber, weg) = unbrauchbare_quellen_entfernen(&sauber, &bekannt, &mut hinweise);

        // Gestaltung bleibt: Schrift, Farbe, Breiten, Rahmen der Zelle.
        for bleibt in [
            "width:390.0pt",
            "border-left:solid #2E9C7A 1.5pt",
            "font-size:10.0pt",
            "color:#1F2937",
            "color:#6B7280",
            "width=520",
            "Bastian Henneberg",
            "Geschäftsführer · Peppermint Digital",
            r#"href="https://peppermint-digital.de""#,
        ] {
            assert!(sauber.contains(bleibt), "{bleibt} fehlt: {sauber}");
        }
        // Weg: der Kopf mit seinem Stylesheet, die Word-Kommentare und die
        // beiden Bilder, die es hier nicht gibt (relativer Pfad, Outlooks
        // eigene cid) — sie stünden beim Empfänger als kaputtes Bild da.
        let klein = sauber.to_lowercase();
        for weg in [
            "<style",
            "msonormal {",
            "<!--",
            "<html",
            "<head",
            "image001",
            "image002",
        ] {
            assert!(!klein.contains(weg), "{weg} blieb stehen: {sauber}");
        }
        assert_eq!(weg, 2);
        assert!(
            hinweise.iter().any(|h| h.contains("Bild")),
            "Das fehlende Logo wird gemeldet: {hinweise:?}"
        );
        // Die Textfassung trägt Name und Adresse.
        let text = textfassung(&sauber);
        assert!(text.contains("Bastian Henneberg"), "{text}");
        assert!(text.contains("peppermint-digital.de"), "{text}");
    }

    /// Auf einem schmalen Bildschirm darf das Logo nicht rechts hinauslaufen.
    #[test]
    fn signaturbilder_werden_im_versand_schmal() {
        let html = r#"<p><img src="cid:a" width="480" height="120" style="display:block;border:0"></p><img src='cid:b' width=600><img src="cid:c" style="max-width:50%" /><p>Text mit <img im Satz></p>"#;
        let schmal = bilder_schmal(html);
        assert!(
            schmal.contains(r#"width="480" height="120" style="display:block;border:0;max-width:100%;height:auto">"#),
            "{schmal}"
        );
        assert!(
            schmal.contains(r#"<img src='cid:b' width=600 style="max-width:100%;height:auto">"#),
            "{schmal}"
        );
        // Wer selbst eine Höchstbreite setzt, behält sie.
        assert!(
            schmal.contains(r#"<img src="cid:c" style="max-width:50%" />"#),
            "{schmal}"
        );
        assert_eq!(schmal.matches("max-width:100%").count(), 2 + 1, "{schmal}");
        // Und es steht im versandten HTML, auch bei schon gespeicherten Signaturen.
        let teil = Signaturteil {
            html: r#"<img src="cid:a" width="480" height="120">"#.into(),
            textfassung: String::new(),
            bilder: Vec::new(),
        };
        let mail = html_mit_signatur("Hallo", &teil);
        assert!(
            mail.contains(
                r#"<img src="cid:a" width="480" height="120" style="max-width:100%;height:auto">"#
            ),
            "{mail}"
        );
    }

    #[test]
    fn gewoehnliches_signatur_html_bleibt() {
        let roh = r#"<table cellpadding="0"><tr><td><img src="cid:logo" width="120" height="40" alt="Logo"></td><td style="font-family:Arial;color:#444"><b>Bastian</b><br><a href="https://peppermint.de">peppermint.de</a></td></tr></table>"#;
        let mut hinweise = Vec::new();
        assert_eq!(signatur_bereinigen(roh, &mut hinweise), roh);
        assert!(hinweise.is_empty(), "{hinweise:?}");
    }

    #[test]
    fn data_bilder_werden_zu_cid_bildern() {
        let bild = png(120, 40);
        let base64 = {
            // Kleiner Base64-Kodierer für den Test.
            const Z: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut aus = String::new();
            for stueck in bild.chunks(3) {
                let b = [
                    stueck[0],
                    *stueck.get(1).unwrap_or(&0),
                    *stueck.get(2).unwrap_or(&0),
                ];
                let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
                for i in 0..4 {
                    if i <= stueck.len() {
                        aus.push(Z[((n >> (18 - 6 * i)) & 63) as usize] as char);
                    } else {
                        aus.push('=');
                    }
                }
            }
            aus
        };
        let mut hinweise = Vec::new();
        let (html, bilder) = data_bilder_herausloesen(
            &format!(r#"<p>Gruss</p><img alt="Logo" src="data:image/png;base64,{base64}">"#),
            &mut hinweise,
        );
        assert_eq!(bilder.len(), 1, "{hinweise:?}");
        assert_eq!(bilder[0].inhalt, bild);
        assert_eq!(bilder[0].medientyp, "image/png");
        assert!(
            html.contains(&format!("cid:{}", bilder[0].content_id)),
            "{html}"
        );
        assert!(!html.contains("data:"), "{html}");

        // Kein Bild: fliegt raus, mit Hinweis.
        let mut hinweise = Vec::new();
        let (html, bilder) =
            data_bilder_herausloesen(r#"<img src="data:image/png;base64,QUJD">"#, &mut hinweise);
        assert!(bilder.is_empty());
        assert!(!html.contains("<img"), "{html}");
        assert_eq!(hinweise.len(), 1);
    }

    #[test]
    fn bilder_werden_geprueft() {
        let gut = bild_pruefen("logo.png", &png(240, 80)).expect("taugt");
        assert_eq!(
            (gut.medientyp, gut.breite, gut.hoehe),
            ("image/png", 240, 80)
        );

        let zu_breit = bild_pruefen("foto.png", &png(4000, 3000)).expect_err("zu breit");
        assert!(zu_breit.to_string().contains("4000 × 3000"), "{zu_breit}");

        let mut gross = png(100, 100);
        gross.resize(SIGNATURBILD_HOECHSTENS + 1, 0);
        let zu_gross = bild_pruefen("gross.png", &gross).expect_err("zu groß");
        assert!(
            zu_gross.to_string().contains("höchstens 1024 KB"),
            "{zu_gross}"
        );

        let svg = bild_pruefen("logo.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>")
            .expect_err("kein SVG");
        assert!(svg.to_string().contains("kein PNG"), "{svg}");

        let gif = b"GIF89a\x40\x01\x20\x00rest";
        assert_eq!(
            bildmasse(gif),
            Some(("image/gif", 320, 32)),
            "GIF: Breite und Höhe in Little Endian"
        );
        // JPEG: SOI, APP0 (Länge 16), SOF0 mit 480 × 120.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        jpeg.extend([0u8; 14]);
        jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x78, 0x01, 0xE0, 0x03]);
        assert_eq!(bildmasse(&jpeg), Some(("image/jpeg", 480, 120)));
    }

    #[test]
    fn die_textfassung_hat_keine_bilder_und_keine_marken() {
        let text = textfassung(
            r#"<table><tr><td><img src="cid:a" alt="Logo"></td><td><b>Bastian Henneberg</b><br>Peppermint Digital<br><a href="https://peppermint.de">peppermint.de</a></td></tr></table>"#,
        );
        assert!(!text.contains("Logo") && !text.contains('<'), "{text}");
        for teil in ["Bastian Henneberg", "Peppermint Digital", "peppermint.de"] {
            assert!(text.contains(teil), "{teil} fehlt: {text}");
        }
    }

    #[test]
    fn das_zitat_beginnt_an_der_einleitung() {
        let text = "Danke!\n\nAm 13.12.2026 um 10:00 schrieb Kunde <k@x>:\n> Hallo\n>\n> Gruss";
        let grenze = zitat_beginn(text);
        assert_eq!(&text[..grenze], "Danke!\n\n");
        let weiter =
            "Zur Info\n\n---------- Weitergeleitete Nachricht ----------\nVon: a@x\n\nText";
        assert_eq!(&weiter[..zitat_beginn(weiter)], "Zur Info\n\n");
        let mitten = "Nur Text\n> 5 Stück\nnoch mehr";
        assert_eq!(zitat_beginn(mitten), mitten.len());
        assert_eq!(zitat_beginn("Kein Zitat"), "Kein Zitat".len());
    }

    #[test]
    fn signatur_ueber_dem_zitat_und_zurueck() {
        let teil = Signaturteil {
            html: "<p><b>Bastian</b></p>".into(),
            textfassung: "Bastian\nPeppermint".into(),
            bilder: Vec::new(),
        };
        let text = "Danke & bis bald\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>";
        let klar = text_mit_signatur(text, &teil);
        assert_eq!(
            klar,
            "Danke & bis bald\n\n-- \nBastian\nPeppermint\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>\n"
        );
        let html = html_mit_signatur(text, &teil);
        let sig = html.find(MARKE).expect("Signatur");
        let zitat = html.find("<blockquote").expect("Zitat");
        assert!(html.find("Danke &amp; bis bald").expect("Text") < sig && sig < zitat);
        assert!(html.contains("&lt;Hallo&gt;"), "maskiert: {html}");

        // Wieder heraus: Der Text ist wieder der getippte.
        assert_eq!(
            signatur_aus_text_nehmen(&klar),
            "Danke & bis bald\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>"
        );
        // Ohne eigenen Text (neue Mail, nur Signatur).
        let leer = text_mit_signatur("", &teil);
        assert_eq!(signatur_aus_text_nehmen(&leer), "");
    }

    #[test]
    fn verschachtelte_zitate_werden_verschachtelte_blockquotes() {
        let html = html_aus_text("> a\n>> b\n> c");
        assert_eq!(html.matches("<blockquote").count(), 2, "{html}");
    }
}

#[cfg(test)]
pub(crate) fn tests_png(breite: u32, hoehe: u32) -> Vec<u8> {
    tests::png(breite, hoehe)
}
