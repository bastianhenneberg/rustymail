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

mod bearbeiten;
mod html;

pub use bearbeiten::*;
pub use html::{
    Einfuegung, als_html, als_html_koerper, aus_html, aus_html_einfuegen, schreibdokument_einfuegen,
};
#[allow(unused_imports)]
pub(crate) use html::{FORMATIERT_MARKE, bloecke_als_html, html_rahmen};

/// So beginnen die Content-IDs der Bilder im eigenen Text. Signaturbilder
/// beginnen mit `signatur.` — beim Wiederöffnen eines Entwurfs gehören die
/// einen zum Text, die anderen zur Signatur.
pub(crate) const CID_BILD: &str = "bild.";

/// So breit wird ein eingefügtes Bild höchstens gezeigt. Breitere (Fotos,
/// Bildschirmfotos) bekommen eine kleinere Anzeigegröße; die Datei bleibt.
pub const BILD_ANZEIGE_HOECHSTENS: u32 = 600;

/// Höchstens so groß darf ein Bild im Text sein. Größere gehören als Anhang
/// an die Mail, nicht in den Text.
pub const BILD_HOECHSTENS: usize = 10 * 1024 * 1024;

/// Ein Bild mit seinen Bytes — im Text einer Mail oder in der Signatur.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Bild {
    /// Ohne spitze Klammern, so wie es nach `cid:` steht.
    pub content_id: String,
    pub dateiname: String,
    pub medientyp: String,
    pub inhalt: Vec<u8>,
}

/// Ein Bild, fertig zum Einsetzen: die Bytes und der Lauf dafür.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Eingebettet {
    pub bild: Bild,
    pub inline: Inlinebild,
}

/// Prüft eine Bilddatei für den Text (PNG, JPEG, GIF — die zeigen alle
/// Mailprogramme), vergibt eine Content-ID und rechnet die Anzeigegröße aus.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn bild_vorbereiten(datei: crate::schreiben::Datei) -> crate::Ergebnis<Eingebettet> {
    let dateiname = crate::anhang::dateiname_sicher(&datei.dateiname);
    if datei.inhalt.len() > BILD_HOECHSTENS {
        return Err(crate::Fehler::Eingabe {
            grund: format!(
                "„{dateiname}“ ist {} MB groß. Ein Bild im Text darf höchstens {} MB haben — \
                 größere bitte als Anhang.",
                datei.inhalt.len() / (1024 * 1024),
                BILD_HOECHSTENS / (1024 * 1024)
            ),
        });
    }
    let Some((medientyp, breite, hoehe)) = crate::signatur::bildmasse(&datei.inhalt) else {
        return Err(crate::Fehler::Eingabe {
            grund: format!(
                "„{dateiname}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate zeigen \
                 viele Mailprogramme nicht."
            ),
        });
    };
    let (breite, hoehe) = anzeigegroesse(breite, hoehe);
    let content_id = format!("{CID_BILD}{}@rustymail", uuid::Uuid::new_v4().simple());
    let alt = dateiname
        .rsplit_once('.')
        .map_or(dateiname.as_str(), |(name, _)| name)
        .to_owned();
    Ok(Eingebettet {
        inline: Inlinebild {
            content_id: content_id.clone(),
            breite,
            hoehe,
            alt,
        },
        bild: Bild {
            content_id,
            dateiname,
            medientyp: medientyp.to_owned(),
            inhalt: datei.inhalt,
        },
    })
}

/// Die Anzeigegröße: höchstens `BILD_ANZEIGE_HOECHSTENS` breit, Seiten
/// im Verhältnis.
pub fn anzeigegroesse(breite: u32, hoehe: u32) -> (u32, u32) {
    if breite > BILD_ANZEIGE_HOECHSTENS {
        let neu = (u64::from(hoehe) * u64::from(BILD_ANZEIGE_HOECHSTENS) / u64::from(breite.max(1)))
            as u32;
        (BILD_ANZEIGE_HOECHSTENS, neu.max(1))
    } else {
        (breite, hoehe)
    }
}

/// Das Zeichen, das ein Bild im Text eines Blocks vertritt.
pub const BILDZEICHEN: char = '\u{FFFC}';
const BILDZEICHEN_TEXT: &str = "\u{FFFC}";

/// Tiefer verschachtelt keine Liste. Mehr braucht keine Mail, und jede Ebene
/// rückt um eine Daumenbreite ein.
pub const LISTENEBENE_HOECHSTENS: u32 = 5;

/// Tiefer verschachtelt kein Zitat, das man selbst setzt. Beim Zitieren
/// eines Verlaufs kann es tiefer werden; das bleibt dann so.
pub const ZITATEBENE_HOECHSTENS: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Blockart {
    Absatz,
    /// Stufe 1 bis 3.
    Ueberschrift {
        stufe: u32,
    },
    /// Ein Punkt einer Aufzählung. Ebene 0 ist die äußerste.
    Aufzaehlung {
        ebene: u32,
    },
    /// Ein Punkt einer nummerierten Liste. Die Nummer ergibt sich aus den
    /// Nachbarn (`nummern`), sie steht nicht im Block.
    Nummeriert {
        ebene: u32,
    },
    /// Etwas, das der Editor nicht abbilden kann — eine Tabelle, das Layout
    /// einer Signatur. Bereinigtes HTML, nicht editierbar.
    Bewahrt {
        html: String,
    },
}

impl Blockart {
    pub fn ist_liste(&self) -> bool {
        matches!(
            self,
            Blockart::Aufzaehlung { .. } | Blockart::Nummeriert { .. }
        )
    }

    pub fn listenebene(&self) -> Option<u32> {
        match self {
            Blockart::Aufzaehlung { ebene } | Blockart::Nummeriert { ebene } => Some(*ebene),
            _ => None,
        }
    }
}

/// Schriftgröße eines Absatzes. Je Absatz und nicht je Zeichen: gpui-base
/// kann innerhalb einer Zeile keine zweite Größe setzen, und eine Mail
/// braucht die Größe für Kleingedrucktes oder eine Ansage — beides Absätze.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Schriftgroesse {
    Klein,
    #[default]
    Normal,
    Gross,
}

impl Schriftgroesse {
    /// Die Größe in Pixeln, wie sie im HTML steht. `None` für Normal: Dort
    /// gilt, was das Programm des Empfängers für Fließtext nimmt.
    pub fn pixel(self) -> Option<u32> {
        match self {
            Schriftgroesse::Klein => Some(12),
            Schriftgroesse::Normal => None,
            Schriftgroesse::Gross => Some(18),
        }
    }
}

/// Ausrichtung eines Blocks. Vor allem für Signaturen (zentrierte Logos,
/// Grußzeilen); im HTML `text-align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Ausrichtung {
    #[default]
    Links,
    Mitte,
    Rechts,
}

impl Ausrichtung {
    /// Der Wert für `text-align`; `None` für Links, das ohnehin gilt.
    pub fn css(self) -> Option<&'static str> {
        match self {
            Ausrichtung::Links => None,
            Ausrichtung::Mitte => Some("center"),
            Ausrichtung::Rechts => Some("right"),
        }
    }
}

/// Ein Bild im Text. Die Bytes liegen beim Entwurf (`Kern::entwurf_bild_einfuegen`)
/// oder bei der Signatur; hier steht nur, worauf es zeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Inlinebild {
    /// Ohne spitze Klammern, so wie es nach `cid:` steht.
    pub content_id: String,
    /// So groß wird es gezeigt, in CSS-Pixeln.
    pub breite: u32,
    pub hoehe: u32,
    pub alt: String,
}

/// Ein Stück Text mit derselben Auszeichnung — oder ein Bild.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Lauf {
    /// Bei einem Bild genau `BILDZEICHEN`. Ein Zeilenumbruch innerhalb eines
    /// Absatzes (Umschalt+Eingabe) steht als `\n` im Text.
    pub text: String,
    pub fett: bool,
    pub kursiv: bool,
    pub unterstrichen: bool,
    pub durchgestrichen: bool,
    /// `#rrggbb`, klein geschrieben.
    pub farbe: Option<String>,
    pub verweis: Option<String>,
    pub bild: Option<Inlinebild>,
}

impl Lauf {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn bild(bild: Inlinebild) -> Self {
        Self {
            text: BILDZEICHEN_TEXT.to_owned(),
            bild: Some(bild),
            ..Self::default()
        }
    }

    /// Die Auszeichnung ohne Text und Bild.
    pub fn auszeichnung(&self) -> Auszeichnung {
        Auszeichnung {
            fett: self.fett,
            kursiv: self.kursiv,
            unterstrichen: self.unterstrichen,
            durchgestrichen: self.durchgestrichen,
            farbe: self.farbe.clone(),
            verweis: self.verweis.clone(),
        }
    }

    fn mit(text: String, auszeichnung: &Auszeichnung) -> Self {
        Self {
            text,
            fett: auszeichnung.fett,
            kursiv: auszeichnung.kursiv,
            unterstrichen: auszeichnung.unterstrichen,
            durchgestrichen: auszeichnung.durchgestrichen,
            farbe: auszeichnung.farbe.clone(),
            verweis: auszeichnung.verweis.clone(),
            bild: None,
        }
    }

    fn gleich_ausgezeichnet(&self, anderer: &Lauf) -> bool {
        self.bild.is_none()
            && anderer.bild.is_none()
            && self.auszeichnung() == anderer.auszeichnung()
    }
}

/// Wie ein Stück Text ausgezeichnet ist — ohne den Text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Auszeichnung {
    pub fett: bool,
    pub kursiv: bool,
    pub unterstrichen: bool,
    pub durchgestrichen: bool,
    pub farbe: Option<String>,
    pub verweis: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Schreibblock {
    pub art: Blockart,
    /// Wie tief zitiert; 0 ist eigener Text.
    pub zitat: u32,
    pub groesse: Schriftgroesse,
    pub ausrichtung: Ausrichtung,
    /// Leer bei einem leeren Absatz und bei `Bewahrt`.
    pub laeufe: Vec<Lauf>,
}

impl Schreibblock {
    pub fn absatz(laeufe: Vec<Lauf>) -> Self {
        Self {
            art: Blockart::Absatz,
            zitat: 0,
            groesse: Schriftgroesse::Normal,
            ausrichtung: Ausrichtung::Links,
            laeufe,
        }
    }

    pub fn leer() -> Self {
        Self::absatz(Vec::new())
    }

    /// Der Text des Blocks, Bilder als `BILDZEICHEN`. Stellen im Block sind
    /// Byte-Stellen in diesem Text.
    pub fn text(&self) -> String {
        self.laeufe.iter().map(|lauf| lauf.text.as_str()).collect()
    }

    pub fn laenge(&self) -> usize {
        self.laeufe.iter().map(|lauf| lauf.text.len()).sum()
    }

    pub fn ist_bewahrt(&self) -> bool {
        matches!(self.art, Blockart::Bewahrt { .. })
    }

    /// Ohne Text, ohne Bild. Ein bewahrter Block ist nie leer.
    pub fn ist_leer(&self) -> bool {
        !self.ist_bewahrt() && self.laeufe.iter().all(|lauf| lauf.text.is_empty())
    }

    /// Gleich ausgezeichnete Nachbarn zusammenfassen, leere Läufe weg. Nach
    /// jeder Änderung: Sonst zerfällt ein Absatz beim Tippen in hundert Läufe.
    pub fn ordnen(&mut self) {
        let mut neu: Vec<Lauf> = Vec::with_capacity(self.laeufe.len());
        for lauf in self.laeufe.drain(..) {
            if lauf.text.is_empty() {
                continue;
            }
            match neu.last_mut() {
                Some(letzter) if letzter.gleich_ausgezeichnet(&lauf) => {
                    letzter.text.push_str(&lauf.text);
                }
                _ => neu.push(lauf),
            }
        }
        self.laeufe = neu;
    }

    /// Der Text als Folge von (Lauf, Byte-Anfang im Block).
    pub fn laeufe_mit_anfang(&self) -> impl Iterator<Item = (usize, &Lauf)> {
        let mut anfang = 0;
        self.laeufe.iter().map(move |lauf| {
            let hier = anfang;
            anfang += lauf.text.len();
            (hier, lauf)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Schreibdokument {
    /// Nie leer: Ein Dokument ohne Text hat einen leeren Absatz.
    pub bloecke: Vec<Schreibblock>,
}

impl Default for Schreibdokument {
    fn default() -> Self {
        Self {
            bloecke: vec![Schreibblock::leer()],
        }
    }
}

impl Schreibdokument {
    /// Ohne eigenen Inhalt: nur leere Absätze.
    pub fn ist_leer(&self) -> bool {
        self.bloecke.iter().all(Schreibblock::ist_leer)
    }

    /// Hält die Zusicherung: mindestens ein Block, Läufe geordnet.
    pub fn ordnen(&mut self) {
        for block in &mut self.bloecke {
            block.ordnen();
        }
        if self.bloecke.is_empty() {
            self.bloecke.push(Schreibblock::leer());
        }
    }

    /// Die Inline-Bilder, auf die das Dokument zeigt, in ihrer Reihenfolge.
    pub fn bilder(&self) -> Vec<&Inlinebild> {
        self.bloecke
            .iter()
            .flat_map(|block| block.laeufe.iter())
            .filter_map(|lauf| lauf.bild.as_ref())
            .collect()
    }

    /// Die Nummer jedes Blocks in einer nummerierten Liste (sonst `None`).
    /// Gezählt wird je Zitattiefe und Ebene; ein Block, der kein Listenpunkt
    /// ist, beendet die Liste, ein flacherer Punkt beginnt die tieferen neu.
    pub fn nummern(&self) -> Vec<Option<u32>> {
        let mut zaehler: Vec<(u32, u32, bool, u32)> = Vec::new(); // (zitat, ebene, nummeriert, zahl)
        let mut aus = Vec::with_capacity(self.bloecke.len());
        for block in &self.bloecke {
            let Some(ebene) = block.art.listenebene() else {
                zaehler.clear();
                aus.push(None);
                continue;
            };
            let nummeriert = matches!(block.art, Blockart::Nummeriert { .. });
            zaehler.retain(|(zitat, e, _, _)| *zitat == block.zitat && *e <= ebene);
            match zaehler.iter_mut().find(|(_, e, _, _)| *e == ebene) {
                Some(eintrag) if eintrag.2 == nummeriert => eintrag.3 += 1,
                Some(eintrag) => *eintrag = (block.zitat, ebene, nummeriert, 1),
                None => zaehler.push((block.zitat, ebene, nummeriert, 1)),
            }
            let zahl = zaehler
                .iter()
                .find(|(_, e, _, _)| *e == ebene)
                .map_or(1, |eintrag| eintrag.3);
            aus.push(nummeriert.then_some(zahl));
        }
        aus
    }

    /// Die Textfassung für `text/plain`: Listen als „- “ und „1. “, Verweise
    /// als „Text <url>“, Zitate mit „> “, Bilder als „[Alt-Text]“.
    pub fn als_text(&self) -> String {
        let nummern = self.nummern();
        let mut zeilen: Vec<String> = Vec::new();
        for (block, nummer) in self.bloecke.iter().zip(nummern) {
            let zitat = ">".repeat(block.zitat as usize);
            let zitat = if zitat.is_empty() {
                String::new()
            } else {
                format!("{zitat} ")
            };
            if let Blockart::Bewahrt { html } = &block.art {
                for zeile in crate::signatur::textfassung(html).lines() {
                    zeilen.push(format!("{zitat}{zeile}").trim_end().to_owned());
                }
                continue;
            }
            let mut inhalt = String::new();
            for lauf in &block.laeufe {
                if let Some(bild) = &lauf.bild {
                    let alt = bild.alt.trim();
                    inhalt.push_str(&format!("[{}]", if alt.is_empty() { "Bild" } else { alt }));
                    continue;
                }
                inhalt.push_str(&lauf.text);
                if let Some(ziel) = &lauf.verweis {
                    let ohne = ziel.strip_prefix("mailto:").unwrap_or(ziel);
                    if lauf.text.trim() != ziel && lauf.text.trim() != ohne {
                        inhalt.push_str(&format!(" <{ziel}>"));
                    }
                }
            }
            let (erste, folgende) = match &block.art {
                Blockart::Aufzaehlung { ebene } => {
                    let einzug = "  ".repeat(*ebene as usize);
                    (format!("{einzug}- "), format!("{einzug}  "))
                }
                Blockart::Nummeriert { ebene } => {
                    let einzug = "  ".repeat(*ebene as usize);
                    let marke = format!("{}. ", nummer.unwrap_or(1));
                    let weiter = " ".repeat(marke.len());
                    (format!("{einzug}{marke}"), format!("{einzug}{weiter}"))
                }
                _ => (String::new(), String::new()),
            };
            for (stelle, zeile) in inhalt.split('\n').enumerate() {
                let vorne = if stelle == 0 { &erste } else { &folgende };
                zeilen.push(format!("{zitat}{vorne}{zeile}").trim_end().to_owned());
            }
        }
        // Leere Zeilen am Ende tragen nichts.
        while zeilen.last().is_some_and(|zeile| zeile.trim().is_empty()) {
            zeilen.pop();
        }
        zeilen.join("\n")
    }

    /// Ein Dokument aus Klartext: jede Zeile ein Absatz, mit „>“ eingerückte
    /// Zeilen als Zitat. Für ein Original ohne HTML und für einen Entwurf,
    /// der als „Nur Text“ begonnen wurde.
    pub fn aus_text(text: &str) -> Self {
        let mut bloecke = Vec::new();
        for zeile in text.replace("\r\n", "\n").split('\n') {
            let mut zitat = 0;
            let mut rest = zeile;
            while let Some(weiter) = rest.strip_prefix('>') {
                zitat += 1;
                rest = weiter.strip_prefix(' ').unwrap_or(weiter);
            }
            let mut block = Schreibblock::absatz(vec![Lauf::text(rest)]);
            block.zitat = zitat;
            block.ordnen();
            bloecke.push(block);
        }
        let mut dokument = Self { bloecke };
        dokument.ordnen();
        dokument
    }

    /// Klartext, wie er eingefügt wird: jede Zeile ein Absatz, sonst nichts.
    /// „>“ am Zeilenanfang bleibt Text.
    pub fn aus_klartext(text: &str) -> Self {
        let bloecke = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(|zeile| {
                let mut block = Schreibblock::absatz(vec![Lauf::text(zeile.replace('\t', "    "))]);
                block.ordnen();
                block
            })
            .collect();
        let mut dokument = Self { bloecke };
        dokument.ordnen();
        dokument
    }

    /// Wo das Zitat beginnt — darüber gehört eine HTML-Signatur. Dieselbe
    /// Regel wie `signatur::zitat_beginn` am Text: der Kopf einer
    /// Weiterleitung, sonst der Block zitierter Absätze am Ende samt der
    /// Einleitung davor, wenn sie auf „:“ endet. Ohne Zitat die Länge.
    pub fn zitat_beginn(&self) -> usize {
        if let Some(stelle) = self
            .bloecke
            .iter()
            .position(|block| block.text().trim() == WEITERLEITUNG)
        {
            return stelle;
        }
        let mut erste = self.bloecke.len();
        let mut zitiert = false;
        while erste > 0 {
            let block = &self.bloecke[erste - 1];
            if block.zitat > 0 {
                zitiert = true;
            } else if !block.ist_leer() {
                break;
            }
            erste -= 1;
        }
        if !zitiert {
            return self.bloecke.len();
        }
        while erste < self.bloecke.len() && self.bloecke[erste].ist_leer() {
            erste += 1;
        }
        if erste > 0 && self.bloecke[erste - 1].text().trim_end().ends_with(':') {
            erste -= 1;
        }
        erste
    }
}

/// Die Zeile über einer weitergeleiteten Nachricht. Dieselbe, die beide
/// Oberflächen im Klartext schreiben.
pub const WEITERLEITUNG: &str = "---------- Weitergeleitete Nachricht ----------";

/// Das Dokument, mit dem eine Antwort oder Weiterleitung beginnt: eine leere
/// Zeile zum Schreiben, die Signatur (Klartext, falls das Konto eine hat), die
/// Einleitung und das Original — beim Antworten eine Zitatebene tiefer.
///
/// Die Einleitung („Am 15.12.2026 um 10:00 schrieb …:“ oder der Kopf einer
/// Weiterleitung) baut die Oberfläche, weil sie das Datum mit eigenen Mitteln
/// formatiert. Hier kommt sie zeilenweise an.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn zitat_dokument(
    antwort: bool,
    signatur: Option<String>,
    einleitung: String,
    original: Schreibdokument,
) -> Schreibdokument {
    let mut bloecke = vec![Schreibblock::leer()];
    if let Some(signatur) = signatur.filter(|text| !text.trim().is_empty()) {
        bloecke.push(Schreibblock::leer());
        for zeile in signatur.split('\n') {
            bloecke.push(Schreibblock::absatz(vec![Lauf::text(zeile)]));
        }
    }
    bloecke.push(Schreibblock::leer());
    for zeile in einleitung.trim_end_matches('\n').split('\n') {
        bloecke.push(Schreibblock::absatz(vec![Lauf::text(zeile)]));
    }
    if !antwort {
        bloecke.push(Schreibblock::leer());
    }
    // Leere Absätze am Anfang und Ende des Originals tragen nichts.
    let mut original = original.bloecke;
    while original.last().is_some_and(Schreibblock::ist_leer) {
        original.pop();
    }
    let anfang = original
        .iter()
        .position(|b| !b.ist_leer())
        .unwrap_or(original.len());
    for mut block in original.into_iter().skip(anfang) {
        if antwort {
            block.zitat += 1;
        }
        bloecke.push(block);
    }
    let mut dokument = Schreibdokument { bloecke };
    dokument.ordnen();
    dokument
}

/// Die Klartext-Signatur samt Trenner als Zeilen, wie `zitat_dokument` sie
/// erwartet — oder für eine neue Mail.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn neues_dokument(signatur: Option<String>) -> Schreibdokument {
    let mut bloecke = vec![Schreibblock::leer()];
    if let Some(signatur) = signatur.filter(|text| !text.trim().is_empty()) {
        bloecke.push(Schreibblock::leer());
        for zeile in signatur.split('\n') {
            bloecke.push(Schreibblock::absatz(vec![Lauf::text(zeile)]));
        }
    }
    let mut dokument = Schreibdokument { bloecke };
    dokument.ordnen();
    dokument
}

/// Für die Oberflächen: HTML (eingefügt oder aus einem Entwurf) als Dokument.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn schreibdokument_aus_html(html: String) -> Schreibdokument {
    aus_html(&html)
}

/// Für die Oberflächen: das Dokument als HTML (Körper, ohne Rahmen).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn schreibdokument_als_html(dokument: Schreibdokument) -> String {
    als_html_koerper(&dokument)
}

/// Für die Oberflächen: die Textfassung.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn schreibdokument_als_text(dokument: Schreibdokument) -> String {
    dokument.als_text()
}

/// Für die Oberflächen: Klartext als Dokument („>“ wird Zitat).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn schreibdokument_aus_text(text: String) -> Schreibdokument {
    Schreibdokument::aus_text(&text)
}

#[cfg(test)]
mod tests;
