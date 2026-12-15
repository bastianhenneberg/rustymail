//! Bearbeiten: was beim Tippen, Löschen und Formatieren mit dem Dokument
//! geschieht.
//!
//! Reine Funktionen auf `Schreibdokument` und `Stelle` — ohne Fenster, ohne
//! Schrift, mit `cargo test` zu prüfen. Der Desktop-Editor rechnet nur noch
//! aus, *wo* etwas geschieht (Klick, Pfeiltaste, Auswahl); *was* geschieht,
//! steht hier. Android und iOS bringen eigene Editoren mit und brauchen das
//! nicht, dürfen es aber benutzen.
//!
//! Eine **Stelle** ist ein Block und eine Byte-Stelle in seinem Text (Bilder
//! als `BILDZEICHEN`). Ein bewahrter Block hat die Länge 1: Stelle 0 steht
//! davor, 1 dahinter; wer von 0 bis 1 auswählt, hat ihn ganz.

use std::ops::Range;

use super::{
    Ausrichtung, Auszeichnung, Blockart, Inlinebild, LISTENEBENE_HOECHSTENS, Lauf, Schreibblock,
    Schreibdokument, Schriftgroesse, ZITATEBENE_HOECHSTENS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Stelle {
    pub block: usize,
    pub byte: usize,
}

impl Stelle {
    pub fn new(block: usize, byte: usize) -> Self {
        Self { block, byte }
    }
}

/// Eine Auszeichnung, die sich an- und abschalten lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merkmal {
    Fett,
    Kursiv,
    Unterstrichen,
    Durchgestrichen,
}

impl Merkmal {
    pub fn an(self, auszeichnung: &Auszeichnung) -> bool {
        match self {
            Merkmal::Fett => auszeichnung.fett,
            Merkmal::Kursiv => auszeichnung.kursiv,
            Merkmal::Unterstrichen => auszeichnung.unterstrichen,
            Merkmal::Durchgestrichen => auszeichnung.durchgestrichen,
        }
    }

    pub fn setzen(self, auszeichnung: &mut Auszeichnung, wert: bool) {
        match self {
            Merkmal::Fett => auszeichnung.fett = wert,
            Merkmal::Kursiv => auszeichnung.kursiv = wert,
            Merkmal::Unterstrichen => auszeichnung.unterstrichen = wert,
            Merkmal::Durchgestrichen => auszeichnung.durchgestrichen = wert,
        }
    }

    fn am_lauf(self, lauf: &Lauf) -> bool {
        match self {
            Merkmal::Fett => lauf.fett,
            Merkmal::Kursiv => lauf.kursiv,
            Merkmal::Unterstrichen => lauf.unterstrichen,
            Merkmal::Durchgestrichen => lauf.durchgestrichen,
        }
    }

    fn am_lauf_setzen(self, lauf: &mut Lauf, wert: bool) {
        match self {
            Merkmal::Fett => lauf.fett = wert,
            Merkmal::Kursiv => lauf.kursiv = wert,
            Merkmal::Unterstrichen => lauf.unterstrichen = wert,
            Merkmal::Durchgestrichen => lauf.durchgestrichen = wert,
        }
    }
}

/// Was die Werkzeugleiste als Absatzform anbietet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absatzform {
    Absatz,
    Ueberschrift(u32),
    Aufzaehlung,
    Nummeriert,
}

/// Die Länge eines Blocks in Stellen — ein bewahrter zählt 1.
pub fn laenge(block: &Schreibblock) -> usize {
    if block.ist_bewahrt() {
        1
    } else {
        block.laenge()
    }
}

/// Die Stelle am Ende des Dokuments.
pub fn ende(dokument: &Schreibdokument) -> Stelle {
    let block = dokument.bloecke.len().saturating_sub(1);
    Stelle::new(block, dokument.bloecke.get(block).map_or(0, laenge))
}

/// Begrenzt eine Stelle auf das Dokument und auf eine Zeichengrenze.
pub fn begrenzen(dokument: &Schreibdokument, stelle: Stelle) -> Stelle {
    let block = stelle.block.min(dokument.bloecke.len().saturating_sub(1));
    let Some(b) = dokument.bloecke.get(block) else {
        return Stelle::default();
    };
    let mut byte = stelle.byte.min(laenge(b));
    if !b.ist_bewahrt() {
        let text = b.text();
        while byte > 0 && !text.is_char_boundary(byte) {
            byte -= 1;
        }
    }
    Stelle::new(block, byte)
}

fn geordnet(a: Stelle, b: Stelle) -> (Stelle, Stelle) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Sorgt dafür, dass bei `byte` ein Lauf beginnt, und gibt dessen Stelle in
/// `laeufe` zurück (oder `laeufe.len()` am Ende).
fn schnitt(block: &mut Schreibblock, byte: usize) -> usize {
    let mut anfang = 0;
    for stelle in 0..block.laeufe.len() {
        let laenge = block.laeufe[stelle].text.len();
        if byte == anfang {
            return stelle;
        }
        if byte < anfang + laenge {
            let lauf = &mut block.laeufe[stelle];
            let rest = lauf.text.split_off(byte - anfang);
            let mut zweiter = lauf.clone();
            zweiter.text = rest;
            block.laeufe.insert(stelle + 1, zweiter);
            return stelle + 1;
        }
        anfang += laenge;
    }
    block.laeufe.len()
}

/// Die Läufe eines Blocks zwischen zwei Stellen, herausgenommen.
fn herausnehmen(block: &mut Schreibblock, von: usize, bis: usize) -> Vec<Lauf> {
    // Erst vorn schneiden: Ein Schnitt verschiebt die Läufe dahinter.
    let von = schnitt(block, von);
    let bis = schnitt(block, bis);
    let raus: Vec<Lauf> = block.laeufe.drain(von..bis).collect();
    block.ordnen();
    raus
}

fn kopieren(block: &Schreibblock, von: usize, bis: usize) -> Vec<Lauf> {
    let mut kopie = block.clone();
    herausnehmen(&mut kopie, von, bis)
}

fn absatz_wie(block: &Schreibblock) -> Schreibblock {
    let mut neu = Schreibblock::leer();
    neu.zitat = block.zitat;
    neu
}

/// Verschiebt Endpunkte, die an einem bewahrten Block nichts von ihm
/// umfassen, auf den Nachbarn: (b, 1) als Anfang wird (b+1, 0), (b, 0) als
/// Ende wird das Ende von b-1.
fn bewahrte_raender(dokument: &Schreibdokument, von: Stelle, bis: Stelle) -> (Stelle, Stelle) {
    let mut von = von;
    let mut bis = bis;
    if dokument.bloecke[von.block].ist_bewahrt()
        && von.byte >= 1
        && von.block + 1 < dokument.bloecke.len()
    {
        von = Stelle::new(von.block + 1, 0);
    }
    if dokument.bloecke[bis.block].ist_bewahrt() && bis.byte == 0 && bis.block > 0 {
        bis = Stelle::new(bis.block - 1, laenge(&dokument.bloecke[bis.block - 1]));
    }
    (von, bis)
}

/// Löscht zwischen zwei Stellen und gibt die Schreibmarke danach zurück.
pub fn loeschen(dokument: &mut Schreibdokument, a: Stelle, b: Stelle) -> Stelle {
    let (von, bis) = geordnet(begrenzen(dokument, a), begrenzen(dokument, b));
    if von == bis {
        return von;
    }
    let (von, bis) = bewahrte_raender(dokument, von, bis);
    if von >= bis {
        return geordnet(a, b).0.min(ende(dokument));
    }
    if von.block == bis.block {
        let block = &mut dokument.bloecke[von.block];
        if block.ist_bewahrt() {
            *block = absatz_wie(block);
            return Stelle::new(von.block, 0);
        }
        herausnehmen(block, von.byte, bis.byte);
        return von;
    }
    let erste_bewahrt = dokument.bloecke[von.block].ist_bewahrt();
    let letzte_bewahrt = dokument.bloecke[bis.block].ist_bewahrt();
    match (erste_bewahrt, letzte_bewahrt) {
        (false, false) => {
            let mut letzte = dokument.bloecke[bis.block].clone();
            let schluss = laenge(&letzte);
            let rest = herausnehmen(&mut letzte, bis.byte, schluss);
            let erste = &mut dokument.bloecke[von.block];
            let schluss = laenge(erste);
            herausnehmen(erste, von.byte, schluss);
            erste.laeufe.extend(rest);
            erste.ordnen();
            dokument.bloecke.drain(von.block + 1..=bis.block);
            von
        }
        (true, false) => {
            let letzte = &mut dokument.bloecke[bis.block];
            herausnehmen(letzte, 0, bis.byte);
            dokument.bloecke.drain(von.block..bis.block);
            Stelle::new(von.block, 0)
        }
        (false, true) => {
            let erste = &mut dokument.bloecke[von.block];
            let schluss = laenge(erste);
            herausnehmen(erste, von.byte, schluss);
            dokument.bloecke.drain(von.block + 1..=bis.block);
            von
        }
        (true, true) => {
            let ersatz = absatz_wie(&dokument.bloecke[von.block]);
            dokument.bloecke.splice(von.block..=bis.block, [ersatz]);
            Stelle::new(von.block, 0)
        }
    }
}

/// Wo an einem bewahrten Block geschrieben wird: in einem neuen Absatz
/// davor (Stelle 0) oder dahinter (Stelle 1).
fn schreibbar(dokument: &mut Schreibdokument, stelle: Stelle) -> Stelle {
    let stelle = begrenzen(dokument, stelle);
    if !dokument.bloecke[stelle.block].ist_bewahrt() {
        return stelle;
    }
    let neu = absatz_wie(&dokument.bloecke[stelle.block]);
    let ziel = if stelle.byte == 0 {
        stelle.block
    } else {
        stelle.block + 1
    };
    dokument.bloecke.insert(ziel, neu);
    Stelle::new(ziel, 0)
}

/// Ersetzt den Bereich durch Text mit dieser Auszeichnung. `\n` im Text ist
/// ein Zeilenumbruch im Absatz (Umschalt+Eingabe), kein neuer Absatz.
pub fn ersetzen(
    dokument: &mut Schreibdokument,
    a: Stelle,
    b: Stelle,
    text: &str,
    auszeichnung: &Auszeichnung,
) -> Stelle {
    let stelle = loeschen(dokument, a, b);
    if text.is_empty() {
        return stelle;
    }
    let stelle = schreibbar(dokument, stelle);
    let block = &mut dokument.bloecke[stelle.block];
    let hier = schnitt(block, stelle.byte);
    block
        .laeufe
        .insert(hier, Lauf::mit(text.to_owned(), auszeichnung));
    block.ordnen();
    Stelle::new(stelle.block, stelle.byte + text.len())
}

/// Setzt ein Bild an die Stelle (ersetzt eine Auswahl).
pub fn bild_einfuegen(
    dokument: &mut Schreibdokument,
    a: Stelle,
    b: Stelle,
    bild: Inlinebild,
) -> Stelle {
    let stelle = loeschen(dokument, a, b);
    let stelle = schreibbar(dokument, stelle);
    let block = &mut dokument.bloecke[stelle.block];
    let hier = schnitt(block, stelle.byte);
    let lauf = Lauf::bild(bild);
    let laenge = lauf.text.len();
    block.laeufe.insert(hier, lauf);
    block.ordnen();
    Stelle::new(stelle.block, stelle.byte + laenge)
}

/// Eingabe: teilt den Absatz. In einem leeren Listenpunkt rückt sie aus
/// (zuletzt ist es kein Listenpunkt mehr), in einer leeren zitierten Zeile
/// verlässt sie eine Zitatebene — so kommt man aus beidem heraus.
pub fn teilen(dokument: &mut Schreibdokument, stelle: Stelle) -> Stelle {
    let stelle = begrenzen(dokument, stelle);
    let block = &mut dokument.bloecke[stelle.block];
    if block.ist_bewahrt() {
        let neu = absatz_wie(block);
        if stelle.byte == 0 {
            dokument.bloecke.insert(stelle.block, neu);
            return Stelle::new(stelle.block + 1, 0);
        }
        dokument.bloecke.insert(stelle.block + 1, neu);
        return Stelle::new(stelle.block + 1, 0);
    }
    if block.ist_leer() {
        match block.art {
            Blockart::Aufzaehlung { ebene } if ebene > 0 => {
                block.art = Blockart::Aufzaehlung { ebene: ebene - 1 };
                return stelle;
            }
            Blockart::Nummeriert { ebene } if ebene > 0 => {
                block.art = Blockart::Nummeriert { ebene: ebene - 1 };
                return stelle;
            }
            Blockart::Aufzaehlung { .. } | Blockart::Nummeriert { .. } => {
                block.art = Blockart::Absatz;
                return stelle;
            }
            _ if block.zitat > 0 => {
                let unten = dokument
                    .bloecke
                    .get(stelle.block + 1)
                    .is_none_or(|naechster| naechster.zitat < dokument.bloecke[stelle.block].zitat);
                // Mitten im Zitat teilt eine leere Zeile es, wie überall.
                if unten {
                    dokument.bloecke[stelle.block].zitat -= 1;
                    return stelle;
                }
            }
            _ => {}
        }
    }
    let block = &mut dokument.bloecke[stelle.block];
    let schluss = laenge(block);
    let rest = herausnehmen(block, stelle.byte, schluss);
    let mut neu = Schreibblock {
        art: match &block.art {
            Blockart::Ueberschrift { .. } => Blockart::Absatz,
            andere => andere.clone(),
        },
        zitat: block.zitat,
        groesse: block.groesse,
        ausrichtung: block.ausrichtung,
        laeufe: rest,
    };
    // Wer am Anfang einer Überschrift Eingabe drückt, schiebt sie nach unten.
    if stelle.byte == 0 && matches!(block.art, Blockart::Ueberschrift { .. }) {
        neu.art = block.art.clone();
        block.art = Blockart::Absatz;
    }
    neu.ordnen();
    dokument.bloecke.insert(stelle.block + 1, neu);
    Stelle::new(stelle.block + 1, 0)
}

/// Rückschritt am Anfang eines Blocks. Erst fällt die Form weg (Listenpunkt,
/// Zitatebene), dann verbindet er sich mit dem Block davor.
pub fn rueckschritt_am_anfang(dokument: &mut Schreibdokument, block: usize) -> Stelle {
    let block = block.min(dokument.bloecke.len().saturating_sub(1));
    let hier = &dokument.bloecke[block];
    if hier.ist_bewahrt() {
        // Vor einem bewahrten Block: Ein leerer Absatz davor geht weg, sonst
        // springt die Marke ans Ende des vorigen.
        if block == 0 {
            return Stelle::new(0, 0);
        }
        if dokument.bloecke[block - 1].ist_leer() {
            dokument.bloecke.remove(block - 1);
            return Stelle::new(block - 1, 0);
        }
        return Stelle::new(block - 1, laenge(&dokument.bloecke[block - 1]));
    }
    if hier.art.ist_liste() {
        dokument.bloecke[block].art = Blockart::Absatz;
        return Stelle::new(block, 0);
    }
    let vorher_zitat = block
        .checked_sub(1)
        .map_or(0, |vorher| dokument.bloecke[vorher].zitat);
    if hier.zitat > vorher_zitat {
        dokument.bloecke[block].zitat -= 1;
        return Stelle::new(block, 0);
    }
    if block == 0 {
        if !matches!(hier.art, Blockart::Absatz) {
            dokument.bloecke[0].art = Blockart::Absatz;
        }
        return Stelle::new(0, 0);
    }
    if dokument.bloecke[block - 1].ist_bewahrt() {
        if dokument.bloecke[block].ist_leer() {
            dokument.bloecke.remove(block);
            return Stelle::new(block - 1, 1);
        }
        dokument.bloecke.remove(block - 1);
        return Stelle::new(block - 1, 0);
    }
    verbinden(dokument, block - 1)
}

/// Entfernen am Ende eines Blocks: Der nächste kommt herauf.
pub fn entfernen_am_ende(dokument: &mut Schreibdokument, block: usize) -> Stelle {
    let block = block.min(dokument.bloecke.len().saturating_sub(1));
    let am_ende = Stelle::new(block, laenge(&dokument.bloecke[block]));
    if block + 1 >= dokument.bloecke.len() || dokument.bloecke[block].ist_bewahrt() {
        return am_ende;
    }
    if dokument.bloecke[block + 1].ist_bewahrt() {
        if dokument.bloecke[block].ist_leer() {
            dokument.bloecke.remove(block);
            return Stelle::new(block, 0);
        }
        dokument.bloecke.remove(block + 1);
        return am_ende;
    }
    verbinden(dokument, block)
}

/// Hängt Block `oben + 1` an `oben` an. Ist `oben` leer, übernimmt er die
/// Form des unteren — sonst würde aus einem Listenpunkt unter einer leeren
/// Zeile beim Rückschritt ein gewöhnlicher Absatz.
fn verbinden(dokument: &mut Schreibdokument, oben: usize) -> Stelle {
    let unten = dokument.bloecke.remove(oben + 1);
    let ziel = &mut dokument.bloecke[oben];
    let stelle = Stelle::new(oben, laenge(ziel));
    if ziel.ist_leer() {
        ziel.art = unten.art;
        ziel.zitat = unten.zitat;
        ziel.groesse = unten.groesse;
        ziel.ausrichtung = unten.ausrichtung;
    }
    ziel.laeufe.extend(unten.laeufe);
    ziel.ordnen();
    stelle
}

/// Die bearbeitbaren Stücke eines Bereichs: (Block, Byte-Bereich).
fn stuecke(dokument: &Schreibdokument, von: Stelle, bis: Stelle) -> Vec<(usize, Range<usize>)> {
    let (von, bis) = geordnet(begrenzen(dokument, von), begrenzen(dokument, bis));
    let mut aus = Vec::new();
    let bereich = dokument.bloecke.iter().enumerate();
    for (nummer, block) in bereich.take(bis.block + 1).skip(von.block) {
        if block.ist_bewahrt() {
            continue;
        }
        let anfang = if nummer == von.block { von.byte } else { 0 };
        let schluss = if nummer == bis.block {
            bis.byte
        } else {
            block.laenge()
        };
        if anfang < schluss {
            aus.push((nummer, anfang..schluss));
        }
    }
    aus
}

/// Wendet `f` auf alle Läufe im Bereich an (Bilder ausgenommen, wenn
/// `bilder` falsch ist).
fn im_bereich(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    bilder: bool,
    mut f: impl FnMut(&mut Lauf),
) {
    for (nummer, bereich) in stuecke(dokument, von, bis) {
        let block = &mut dokument.bloecke[nummer];
        let anfang = schnitt(block, bereich.start);
        let ende = schnitt(block, bereich.end);
        for lauf in &mut block.laeufe[anfang..ende] {
            if bilder || lauf.bild.is_none() {
                f(lauf);
            }
        }
        block.ordnen();
    }
}

/// Hat der ganze Text im Bereich dieses Merkmal?
pub fn merkmal_ueberall(
    dokument: &Schreibdokument,
    von: Stelle,
    bis: Stelle,
    merkmal: Merkmal,
) -> bool {
    let mut gesehen = false;
    for (nummer, bereich) in stuecke(dokument, von, bis) {
        let block = &dokument.bloecke[nummer];
        for (anfang, lauf) in block.laeufe_mit_anfang() {
            let schluss = anfang + lauf.text.len();
            if schluss <= bereich.start || anfang >= bereich.end || lauf.bild.is_some() {
                continue;
            }
            gesehen = true;
            if !merkmal.am_lauf(lauf) {
                return false;
            }
        }
    }
    gesehen
}

/// Schaltet ein Merkmal im Bereich: Hat es schon alles, geht es weg, sonst
/// bekommt es alles. Gibt den neuen Zustand zurück.
pub fn merkmal_umschalten(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    merkmal: Merkmal,
) -> bool {
    let wert = !merkmal_ueberall(dokument, von, bis, merkmal);
    im_bereich(dokument, von, bis, false, |lauf| {
        merkmal.am_lauf_setzen(lauf, wert)
    });
    wert
}

/// Textfarbe im Bereich; `None` nimmt sie weg.
pub fn farbe_setzen(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    farbe: Option<String>,
) {
    let farbe = farbe.and_then(|f| super::html::farbe_lesen(&f));
    im_bereich(dokument, von, bis, false, |lauf| lauf.farbe = farbe.clone());
}

/// Verweis im Bereich (auch über Bilder); `None` nimmt ihn weg. Ein Ziel,
/// das niemand gefahrlos öffnen kann, wird nicht gesetzt. Gibt zurück, ob
/// gesetzt wurde. „www.…“ und „name@…“ bekommen ihr Schema.
pub fn verweis_setzen(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    ziel: Option<String>,
) -> bool {
    let ziel = match ziel {
        Some(ziel) => match verweis_vervollstaendigen(&ziel) {
            Some(ziel) => Some(ziel),
            None => return false,
        },
        None => None,
    };
    im_bereich(dokument, von, bis, true, |lauf| lauf.verweis = ziel.clone());
    true
}

/// Macht aus dem, was jemand in den Verweis-Dialog tippt, ein Ziel — oder
/// `None`, wenn es keines sein darf (`javascript:`, `data:`, Leerzeichen).
/// Exportiert, damit die Editoren auf Android und iOS dieselbe Prüfung
/// nehmen, statt sie nachzubauen (#11455).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn verweis_vervollstaendigen(ziel: &str) -> Option<String> {
    let ziel = ziel.trim();
    if ziel.is_empty() || ziel.contains(char::is_whitespace) {
        return None;
    }
    if let Some(ziel) = super::html::verweisziel(ziel) {
        return Some(ziel);
    }
    if ziel.contains(':') && !ziel.contains('@') {
        // Ein anderes Schema (javascript:, data:, file:) — nicht.
        return None;
    }
    if ziel.contains('@') && !ziel.contains('/') {
        return Some(format!("mailto:{ziel}"));
    }
    if ziel.contains('.') {
        return Some(format!("https://{ziel}"));
    }
    None
}

/// Nimmt im Bereich alle Auszeichnung weg — Verweise und Bilder bleiben.
/// Überschriften werden Absätze, die Größe normal. Listen und Zitate
/// bleiben: Sie sind Gliederung, keine Formatierung.
pub fn formatierung_entfernen(dokument: &mut Schreibdokument, von: Stelle, bis: Stelle) {
    im_bereich(dokument, von, bis, false, |lauf| {
        lauf.fett = false;
        lauf.kursiv = false;
        lauf.unterstrichen = false;
        lauf.durchgestrichen = false;
        lauf.farbe = None;
    });
    let (von, bis) = geordnet(begrenzen(dokument, von), begrenzen(dokument, bis));
    for block in &mut dokument.bloecke[von.block..=bis.block] {
        if matches!(block.art, Blockart::Ueberschrift { .. }) {
            block.art = Blockart::Absatz;
        }
        block.groesse = Schriftgroesse::Normal;
        block.ausrichtung = Ausrichtung::Links;
    }
}

fn bloecke_von(dokument: &Schreibdokument, von: Stelle, bis: Stelle) -> Range<usize> {
    let (von, bis) = geordnet(begrenzen(dokument, von), begrenzen(dokument, bis));
    von.block..bis.block + 1
}

/// Welche Form die Blöcke im Bereich gemeinsam haben, falls eine.
pub fn absatzform(dokument: &Schreibdokument, von: Stelle, bis: Stelle) -> Option<Absatzform> {
    let mut formen = dokument.bloecke[bloecke_von(dokument, von, bis)]
        .iter()
        .filter(|block| !block.ist_bewahrt())
        .map(|block| match block.art {
            Blockart::Absatz | Blockart::Bewahrt { .. } => Absatzform::Absatz,
            Blockart::Ueberschrift { stufe } => Absatzform::Ueberschrift(stufe),
            Blockart::Aufzaehlung { .. } => Absatzform::Aufzaehlung,
            Blockart::Nummeriert { .. } => Absatzform::Nummeriert,
        });
    let erste = formen.next()?;
    formen.all(|form| form == erste).then_some(erste)
}

/// Setzt die Form der Blöcke. Eine Liste, die schon alle sind, wird wieder
/// Absatz — derselbe Knopf schaltet an und aus.
pub fn absatzform_setzen(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    form: Absatzform,
) {
    let bereich = bloecke_von(dokument, von, bis);
    let schon = absatzform(dokument, von, bis) == Some(form);
    for block in &mut dokument.bloecke[bereich] {
        if block.ist_bewahrt() {
            continue;
        }
        let ebene = block.art.listenebene().unwrap_or(0);
        block.art = match form {
            Absatzform::Aufzaehlung | Absatzform::Nummeriert if schon => Blockart::Absatz,
            Absatzform::Absatz => Blockart::Absatz,
            Absatzform::Ueberschrift(stufe) => Blockart::Ueberschrift {
                stufe: stufe.clamp(1, 3),
            },
            Absatzform::Aufzaehlung => Blockart::Aufzaehlung { ebene },
            Absatzform::Nummeriert => Blockart::Nummeriert { ebene },
        };
    }
}

/// Rückt Listenpunkte im Bereich ein (`+1`) oder aus (`-1`). Ein
/// Listenpunkt auf Ebene 0 wird beim Ausrücken ein Absatz. Gibt zurück, ob
/// sich etwas änderte — sonst darf Tab etwas anderes tun.
pub fn einruecken(dokument: &mut Schreibdokument, von: Stelle, bis: Stelle, richtung: i32) -> bool {
    let bereich = bloecke_von(dokument, von, bis);
    let mut geaendert = false;
    for block in &mut dokument.bloecke[bereich] {
        let neu = match (&block.art, richtung > 0) {
            (Blockart::Aufzaehlung { ebene }, true) => Blockart::Aufzaehlung {
                ebene: (ebene + 1).min(LISTENEBENE_HOECHSTENS),
            },
            (Blockart::Nummeriert { ebene }, true) => Blockart::Nummeriert {
                ebene: (ebene + 1).min(LISTENEBENE_HOECHSTENS),
            },
            (Blockart::Aufzaehlung { ebene: 0 }, false)
            | (Blockart::Nummeriert { ebene: 0 }, false) => Blockart::Absatz,
            (Blockart::Aufzaehlung { ebene }, false) => Blockart::Aufzaehlung { ebene: ebene - 1 },
            (Blockart::Nummeriert { ebene }, false) => Blockart::Nummeriert { ebene: ebene - 1 },
            _ => continue,
        };
        if neu != block.art {
            block.art = neu;
            geaendert = true;
        }
    }
    geaendert
}

/// Zitat an und aus: Sind alle Blöcke zitiert, eine Ebene weniger, sonst
/// eine mehr.
pub fn zitat_umschalten(dokument: &mut Schreibdokument, von: Stelle, bis: Stelle) {
    let bereich = bloecke_von(dokument, von, bis);
    let alle = dokument.bloecke[bereich.clone()]
        .iter()
        .all(|b| b.zitat > 0);
    for block in &mut dokument.bloecke[bereich] {
        block.zitat = if alle {
            block.zitat - 1
        } else {
            (block.zitat + 1).min(ZITATEBENE_HOECHSTENS)
        };
    }
}

pub fn groesse_setzen(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    groesse: Schriftgroesse,
) {
    let bereich = bloecke_von(dokument, von, bis);
    for block in &mut dokument.bloecke[bereich] {
        if !block.ist_bewahrt() {
            block.groesse = groesse;
        }
    }
}

/// Richtet die Blöcke von `von` bis `bis` aus. Bewahrte bleiben, wie sie
/// sind.
pub fn ausrichtung_setzen(
    dokument: &mut Schreibdokument,
    von: Stelle,
    bis: Stelle,
    ausrichtung: Ausrichtung,
) {
    let bereich = bloecke_von(dokument, von, bis);
    for block in &mut dokument.bloecke[bereich] {
        if !block.ist_bewahrt() {
            block.ausrichtung = ausrichtung;
        }
    }
}

/// Die Auszeichnung an der Stelle: die des Zeichens davor, am Anfang eines
/// Blocks die des ersten. Damit tippt man im fetten Wort fett weiter.
pub fn auszeichnung_bei(dokument: &Schreibdokument, stelle: Stelle) -> Auszeichnung {
    let stelle = begrenzen(dokument, stelle);
    let block = &dokument.bloecke[stelle.block];
    let mut gefunden: Option<&Lauf> = None;
    for (anfang, lauf) in block.laeufe_mit_anfang() {
        if lauf.bild.is_some() {
            continue;
        }
        let schluss = anfang + lauf.text.len();
        if stelle.byte == 0 {
            gefunden = Some(lauf);
            break;
        }
        if anfang < stelle.byte && stelle.byte <= schluss {
            gefunden = Some(lauf);
            break;
        }
    }
    gefunden.map(Lauf::auszeichnung).unwrap_or_default()
}

/// Mit welcher Auszeichnung an dieser Stelle getippt wird: wie davor, aber
/// ohne Verweis, wenn der Verweis hier endet — wer hinter einem Link
/// weiterschreibt, will den Link nicht verlängern.
pub fn tippauszeichnung(dokument: &Schreibdokument, stelle: Stelle) -> Auszeichnung {
    let mut auszeichnung = auszeichnung_bei(dokument, stelle);
    if auszeichnung.verweis.is_some() {
        let danach = auszeichnung_bei(
            dokument,
            Stelle::new(stelle.block, naechste_grenze(dokument, stelle).byte),
        );
        let am_rand = stelle.byte == 0
            || naechste_grenze(dokument, stelle) == stelle
            || danach.verweis != auszeichnung.verweis;
        if am_rand {
            auszeichnung.verweis = None;
        }
    }
    auszeichnung
}

fn naechste_grenze(dokument: &Schreibdokument, stelle: Stelle) -> Stelle {
    let block = &dokument.bloecke[stelle.block];
    let text = block.text();
    let byte = text[stelle.byte.min(text.len())..]
        .chars()
        .next()
        .map_or(stelle.byte, |zeichen| stelle.byte + zeichen.len_utf8());
    Stelle::new(stelle.block, byte)
}

/// Der ganze Verweis, in dem die Stelle steht (oder der direkt davor endet).
/// Für „Link bearbeiten“ ohne Auswahl.
pub fn verweis_bereich(
    dokument: &Schreibdokument,
    stelle: Stelle,
) -> Option<(Stelle, Stelle, String)> {
    let stelle = begrenzen(dokument, stelle);
    let block = &dokument.bloecke[stelle.block];
    let laeufe: Vec<(usize, &Lauf)> = block.laeufe_mit_anfang().collect();
    let treffer = laeufe.iter().position(|(anfang, lauf)| {
        lauf.verweis.is_some() && *anfang <= stelle.byte && stelle.byte <= anfang + lauf.text.len()
    })?;
    let ziel = laeufe[treffer].1.verweis.clone()?;
    let mut erster = treffer;
    while erster > 0 && laeufe[erster - 1].1.verweis.as_ref() == Some(&ziel) {
        erster -= 1;
    }
    let mut letzter = treffer;
    while letzter + 1 < laeufe.len() && laeufe[letzter + 1].1.verweis.as_ref() == Some(&ziel) {
        letzter += 1;
    }
    let von = laeufe[erster].0;
    let bis = laeufe[letzter].0 + laeufe[letzter].1.text.len();
    Some((
        Stelle::new(stelle.block, von),
        Stelle::new(stelle.block, bis),
        ziel,
    ))
}

/// Was zwischen zwei Stellen steht, als eigenes Dokument (Kopieren).
pub fn ausschnitt(dokument: &Schreibdokument, a: Stelle, b: Stelle) -> Schreibdokument {
    let (von, bis) = geordnet(begrenzen(dokument, a), begrenzen(dokument, b));
    let mut bloecke = Vec::new();
    let bereich = dokument.bloecke.iter().enumerate();
    for (nummer, block) in bereich.take(bis.block + 1).skip(von.block) {
        if block.ist_bewahrt() {
            let anfang = if nummer == von.block { von.byte } else { 0 };
            let schluss = if nummer == bis.block { bis.byte } else { 1 };
            if anfang < schluss {
                bloecke.push(block.clone());
            }
            continue;
        }
        let anfang = if nummer == von.block { von.byte } else { 0 };
        let schluss = if nummer == bis.block {
            bis.byte
        } else {
            block.laenge()
        };
        let mut kopie = block.clone();
        kopie.laeufe = kopieren(block, anfang, schluss);
        bloecke.push(kopie);
    }
    let mut dokument = Schreibdokument { bloecke };
    // Zitattiefe relativ zum flachsten Block: Wer aus einem Zitat kopiert,
    // fügt Text ein, kein Zitat.
    let flach = dokument.bloecke.iter().map(|b| b.zitat).min().unwrap_or(0);
    for block in &mut dokument.bloecke {
        block.zitat -= flach;
    }
    dokument.ordnen();
    dokument
}

/// Fügt ein Dokument an der Stelle ein (ersetzt eine Auswahl). Der erste
/// Block verschmilzt mit dem Text davor, der letzte mit dem danach; was
/// dazwischen liegt, kommt als eigene Blöcke.
pub fn dokument_einfuegen(
    dokument: &mut Schreibdokument,
    a: Stelle,
    b: Stelle,
    einfuegen: Schreibdokument,
) -> Stelle {
    let stelle = loeschen(dokument, a, b);
    let mut neue = einfuegen.bloecke;
    if neue.is_empty() {
        return stelle;
    }
    let stelle = schreibbar(dokument, stelle);
    let ziel_zitat = dokument.bloecke[stelle.block].zitat;
    for block in &mut neue {
        block.zitat = (block.zitat + ziel_zitat).min(64);
    }
    // Ein einzelner Absatz: nur seine Läufe, die Form des Ziels bleibt.
    if neue.len() == 1 && !neue[0].ist_bewahrt() {
        let block = &mut dokument.bloecke[stelle.block];
        let hier = schnitt(block, stelle.byte);
        let laeufe = std::mem::take(&mut neue[0].laeufe);
        let laenge: usize = laeufe.iter().map(|l| l.text.len()).sum();
        for (versatz, lauf) in laeufe.into_iter().enumerate() {
            block.laeufe.insert(hier + versatz, lauf);
        }
        block.ordnen();
        return Stelle::new(stelle.block, stelle.byte + laenge);
    }
    // Den Zielblock an der Stelle teilen: Kopf bleibt, Schwanz kommt hinter
    // das Eingefügte.
    let ziel = &mut dokument.bloecke[stelle.block];
    let schluss = ziel.laenge();
    let schwanz_laeufe = herausnehmen(ziel, stelle.byte, schluss);
    let mut schwanz = ziel.clone();
    schwanz.laeufe = schwanz_laeufe;
    let kopf_leer = ziel.ist_leer();

    let mut einsetzen: Vec<Schreibblock> = Vec::new();
    let mut erste = neue.remove(0);
    if erste.ist_bewahrt() {
        einsetzen.push(erste);
    } else if kopf_leer {
        // Ein leerer Kopf nimmt die Form des Eingefügten an.
        let ziel = &mut dokument.bloecke[stelle.block];
        ziel.art = erste.art.clone();
        ziel.groesse = erste.groesse;
        ziel.ausrichtung = erste.ausrichtung;
        ziel.zitat = erste.zitat;
        ziel.laeufe = std::mem::take(&mut erste.laeufe);
    } else {
        let ziel = &mut dokument.bloecke[stelle.block];
        ziel.laeufe.append(&mut erste.laeufe);
        ziel.ordnen();
    }
    einsetzen.extend(neue);
    let letzte_bewahrt = einsetzen.last().is_some_and(Schreibblock::ist_bewahrt);
    let ende_stelle;
    if letzte_bewahrt || einsetzen.is_empty() {
        // Der Schwanz bleibt ein eigener Block.
        let anzahl = einsetzen.len();
        ende_stelle = if schwanz.ist_leer() && letzte_bewahrt {
            Stelle::new(stelle.block + anzahl, 1)
        } else {
            Stelle::new(stelle.block + anzahl + 1, 0)
        };
        if !(schwanz.ist_leer() && letzte_bewahrt) {
            einsetzen.push(schwanz);
        }
    } else {
        let letzte = einsetzen.last_mut().expect("nicht leer");
        let laenge = letzte.laenge();
        letzte.laeufe.extend(schwanz.laeufe);
        letzte.ordnen();
        ende_stelle = Stelle::new(stelle.block + einsetzen.len(), laenge);
    }
    let ort = stelle.block + 1;
    dokument.bloecke.splice(ort..ort, einsetzen);
    dokument.ordnen();
    begrenzen(dokument, ende_stelle)
}
