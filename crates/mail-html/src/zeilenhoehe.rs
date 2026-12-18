//! `line-height: normal` so, wie Thunderbird (Gecko) es auf Linux rechnet.
//!
//! Blitz gibt `normal` an parley weiter, und parley rundet Aufstieg,
//! Abstieg und Zeilenlücke der Schrift je für sich — wie Chromium. Gecko
//! nimmt dagegen die Grössenmetriken von FreeType: Ohne `USE_TYPO_METRICS`
//! sind Auf- und Abstieg aus `hhea` **aufgerundet**, mit dem Merkmal sind es
//! die gerundeten Typo-Werte; die Zeilenlücke zählt nur, soweit die
//! Typo-Zeilenhöhe darüber hinausgeht. Bei Liberation Sans (dem Ersatz für
//! Arial) sind das in 16 px 19 statt 18 Punkte je Zeile, in 10 px 13 statt
//! 11 — eine Mail stand in RustyMail sichtbar enger als in Thunderbird.
//!
//! Nachgemessen an Firefox 162 auf diesem System (#11545): 392 von 392
//! Zeilenhöhen über acht Schriften und Grössen von 9 bis 30 px stimmen.
//!
//! Umgesetzt ohne Eingriff in Blitz: Nach dem Stil-Lauf ist für jedes
//! Element bekannt, welche Schrift es nennt. Jedes Element mit
//! `line-height: normal` bekommt die Gecko-Höhe als feste Angabe im
//! Stilattribut, bevor das Layout läuft.

use std::collections::HashMap;

use blitz_dom::{BaseDocument, NodeId};
use parley::fontique::{
    Attributes, FontStyle, FontWeight, FontWidth, GenericFamily, QueryFamily, QueryStatus,
};
use skrifa::raw::TableProvider;
use skrifa::raw::tables::os2::SelectionFlags;
use style::values::computed::font::{
    FontStyle as StyloFontStyle, GenericFontFamily, LineHeight, SingleFontFamily,
};

use crate::{merkmalname, stil_mit};

/// Was Gecko aus einer Schriftdatei für die Zeilenhöhe liest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metriken {
    pub einheiten: u16,
    /// `hhea`: Aufstieg, Abstieg (negativ), Zeilenlücke.
    pub hhea: [i16; 3],
    /// `OS/2`: Aufstieg, Abstieg (negativ), Zeilenlücke — falls vorhanden.
    pub typo: Option<[i16; 3]>,
    /// `OS/2 fsSelection` Bit 7: Typo-Werte statt `hhea`.
    pub typo_bevorzugt: bool,
}

impl Metriken {
    pub(crate) fn lesen(daten: &[u8], index: u32) -> Option<Self> {
        let schrift = skrifa::FontRef::from_index(daten, index).ok()?;
        let einheiten = schrift.head().ok()?.units_per_em();
        let hhea = schrift.hhea().ok()?;
        let os2 = schrift.os2().ok();
        Some(Self {
            einheiten,
            hhea: [
                hhea.ascender().to_i16(),
                hhea.descender().to_i16(),
                hhea.line_gap().to_i16(),
            ],
            typo: os2.as_ref().map(|os2| {
                [
                    os2.s_typo_ascender(),
                    os2.s_typo_descender(),
                    os2.s_typo_line_gap(),
                ]
            }),
            typo_bevorzugt: os2.is_some_and(|os2| {
                os2.fs_selection()
                    .contains(SelectionFlags::USE_TYPO_METRICS)
            }),
        })
    }
}

/// Zeilenhöhe bei `line-height: normal` in Gerätepunkten, für eine Schrift
/// in `groesse` Gerätepunkten — wie Gecko (gfxFT2FontBase) sie bildet.
///
/// Die Rechnung folgt FreeType in Festkomma: Grösse in 26.6, Skala in 16.16
/// (`FT_DivFix`), skalierte Werte gerundet (`FT_MulFix`). Erst damit stimmen
/// auch Grenzfälle wie 13,333 px (10 pt), in denen ein Wert knapp über einer
/// ganzen Zahl liegt.
pub(crate) fn normal_wie_gecko(metriken: &Metriken, groesse: f32) -> f32 {
    let einheiten = i64::from(metriken.einheiten.max(1));
    let groesse_26 = (f64::from(groesse) * 64.0).round() as i64;
    let skala_16 = ((groesse_26 << 16) + einheiten / 2) / einheiten;
    // FT_MulFix: Betrag runden, Vorzeichen behalten. Ergebnis in 26.6.
    let festkomma = |wert: i64| wert.signum() * ((wert.abs() * skala_16 + 0x8000) >> 16);
    let punkte = |wert: i64| wert as f64 * skala_16 as f64 / 65536.0 / 64.0;
    let runden = |wert: f64| (wert + 0.5).floor();

    let [h_auf, h_ab, h_luecke] = metriken.hhea.map(i64::from);
    let typo = metriken
        .typo
        .map(|werte| werte.map(i64::from))
        .filter(|[auf, _, _]| *auf != 0);
    let (auf, ab) = match typo {
        Some([t_auf, t_ab, _]) if metriken.typo_bevorzugt => {
            (runden(punkte(t_auf)), runden(punkte(-t_ab)))
        }
        // FreeType: Aufstieg auf-, Abstieg abgerundet (FT_PIX_CEIL/FLOOR).
        _ => (
            (festkomma(h_auf) + 63).div_euclid(64) as f64,
            (festkomma(-h_ab) + 63).div_euclid(64) as f64,
        ),
    };
    let zeilenhoehe = match typo {
        Some([t_auf, t_ab, t_luecke]) => punkte(t_auf - t_ab + t_luecke),
        None => runden(festkomma(h_auf - h_ab + h_luecke) as f64 / 64.0),
    };
    (auf + ab + runden((zeilenhoehe - auf - ab).max(0.0))) as f32
}

/// Setzt jedem Element mit `line-height: normal` die Höhe, die Gecko ihm
/// gäbe. Braucht nur die Stile, kein Layout.
pub(crate) fn wie_gecko_setzen(dokument: &mut BaseDocument, skala: f32) {
    let hoehen = zeilenhoehen(dokument, skala);
    let mut stile: Vec<(NodeId, String)> = hoehen
        .into_iter()
        .map(|(knoten, hoehe)| {
            (
                knoten,
                stil_mit(dokument, knoten, &format!("line-height: {hoehe}px")),
            )
        })
        .collect();
    stile.sort_by_key(|(knoten, _)| *knoten);
    let mut aenderung = dokument.mutate();
    for (knoten, stil) in stile {
        aenderung.set_attribute(knoten, merkmalname("style"), &stil);
    }
}

/// Je Element mit `line-height: normal`: die Gecko-Höhe in CSS-px.
/// Massgeblich ist die erste verfügbare Schrift aus `font-family` — wie in
/// CSS. Auch Elemente ohne eigenen Text zählen: Eine Zeile aus einem
/// blossen `<br>` ist so hoch, wie die Schrift ihres Elements es sagt.
fn zeilenhoehen(dokument: &BaseDocument, skala: f32) -> Vec<(NodeId, f32)> {
    let mut kontext = crate::schriften();
    let mut gelesen: HashMap<String, Option<Metriken>> = HashMap::new();
    let mut hoehen = Vec::new();
    for (knoten, inhalt) in dokument.tree().iter() {
        if !inhalt.is_element() {
            continue;
        }
        let Some(stil) = inhalt.primary_styles() else {
            continue;
        };
        let font = stil.get_font();
        if font.line_height != LineHeight::Normal {
            continue;
        }
        let groesse = font.font_size.used_size.0.px() * skala;
        if groesse <= 0.0 {
            continue;
        }
        let familien = familien(font);
        let merkmale = merkmale(font);
        let schluessel = format!("{familien:?} {merkmale:?}");
        let metriken = *gelesen.entry(schluessel).or_insert_with(|| {
            let mut gefunden = None;
            let mut abfrage = kontext.collection.query(&mut kontext.source_cache);
            abfrage.set_families(familien.iter().cloned());
            abfrage.set_attributes(merkmale);
            abfrage.matches_with(|schrift| {
                gefunden = Metriken::lesen(schrift.blob.data(), schrift.index);
                if gefunden.is_some() {
                    QueryStatus::Stop
                } else {
                    QueryStatus::Continue
                }
            });
            gefunden
        });
        if let Some(metriken) = metriken {
            hoehen.push((knoten, normal_wie_gecko(&metriken, groesse) / skala));
        }
    }
    hoehen
}

/// `font-family` als Abfrage, wie Blitz sie an parley gibt: Nennt die Liste
/// keine Gattung, steht `serif` dahinter (die Vorgabe von Blitz).
fn familien(font: &style::properties::style_structs::Font) -> Vec<QueryFamily<'_>> {
    let liste = &font.font_family.families;
    let mut familien: Vec<QueryFamily<'_>> = liste
        .iter()
        .map(|familie| match familie {
            SingleFontFamily::FamilyName(name) => QueryFamily::Named(name.name.as_ref()),
            SingleFontFamily::Generic(gattung) => QueryFamily::Generic(gattung_von(*gattung)),
        })
        .collect();
    if !liste
        .iter()
        .any(|familie| matches!(familie, SingleFontFamily::Generic(_)))
    {
        familien.push(QueryFamily::Generic(GenericFamily::Serif));
    }
    familien
}

fn gattung_von(gattung: GenericFontFamily) -> GenericFamily {
    match gattung {
        GenericFontFamily::None | GenericFontFamily::SansSerif => GenericFamily::SansSerif,
        GenericFontFamily::Serif => GenericFamily::Serif,
        GenericFontFamily::Monospace => GenericFamily::Monospace,
        GenericFontFamily::Cursive => GenericFamily::Cursive,
        GenericFontFamily::Fantasy => GenericFamily::Fantasy,
        GenericFontFamily::SystemUi => GenericFamily::SystemUi,
    }
}

fn merkmale(font: &style::properties::style_structs::Font) -> Attributes {
    let schnitt = match font.font_style {
        StyloFontStyle::NORMAL => FontStyle::Normal,
        StyloFontStyle::ITALIC => FontStyle::Italic,
        schraeg => FontStyle::Oblique(Some(schraeg.oblique_degrees())),
    };
    Attributes::new(
        FontWidth::from_percentage(font.font_width.0.to_float()),
        schnitt,
        FontWeight::new(font.font_weight.value()),
    )
}

/// Die Datei der Schrift, die eine Familie bekommt — für Tests.
#[cfg(test)]
pub(crate) fn datei_fuer(familie: &str) -> Option<(Vec<u8>, u32)> {
    let mut kontext = crate::schriften();
    let mut gefunden = None;
    let mut abfrage = kontext.collection.query(&mut kontext.source_cache);
    abfrage.set_families([QueryFamily::Named(familie)]);
    abfrage.matches_with(|schrift| {
        gefunden = Some((schrift.blob.data().to_vec(), schrift.index));
        QueryStatus::Stop
    });
    gefunden
}

/// Die Metriken der Schrift, die eine Familie bekommt — für Tests.
#[cfg(test)]
pub(crate) fn metriken_fuer(familie: &str) -> Option<Metriken> {
    let (daten, index) = datei_fuer(familie)?;
    Metriken::lesen(&daten, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBERATION_SANS: Metriken = Metriken {
        einheiten: 2048,
        hhea: [1854, -434, 67],
        typo: Some([1491, -431, 307]),
        typo_bevorzugt: false,
    };

    /// Werte aus Firefox 162 (Gecko) auf Linux, je Grösse in px die Höhe
    /// einer Zeile — gemessen in #11545.
    #[test]
    fn liberation_sans_wie_thunderbird() {
        for (groesse, gecko) in [
            (10.0, 13.0),
            (11.0, 13.0),
            (12.0, 14.0),
            (13.0, 15.0),
            (13.333, 16.0),
            (14.0, 16.0),
            (15.0, 18.0),
            (16.0, 19.0),
            (17.0, 20.0),
            (18.0, 21.0),
            (20.0, 24.0),
            (24.0, 28.0),
        ] {
            assert_eq!(
                normal_wie_gecko(&LIBERATION_SANS, groesse),
                gecko,
                "{groesse} px"
            );
        }
    }

    #[test]
    fn typo_merkmal_rundet_und_zaehlt_die_luecke() {
        // Victor Mono: USE_TYPO_METRICS, grosse Zeilenlücke.
        let victor = Metriken {
            einheiten: 1100,
            hhea: [1100, -250, 200],
            typo: Some([1100, -250, 200]),
            typo_bevorzugt: true,
        };
        for (groesse, gecko) in [
            (10.0, 14.0),
            (11.0, 15.0),
            (13.333, 19.0),
            (16.0, 23.0),
            (20.0, 28.0),
        ] {
            assert_eq!(
                normal_wie_gecko(&victor, groesse),
                gecko,
                "Victor {groesse} px"
            );
        }
        // Noto Sans: USE_TYPO_METRICS, keine Lücke — gerundet, nicht aufgerundet.
        let noto = Metriken {
            einheiten: 1000,
            hhea: [1069, -293, 0],
            typo: Some([1069, -293, 0]),
            typo_bevorzugt: true,
        };
        for (groesse, gecko) in [(10.0, 14.0), (13.333, 18.0), (16.0, 22.0), (18.0, 25.0)] {
            assert_eq!(normal_wie_gecko(&noto, groesse), gecko, "Noto {groesse} px");
        }
    }

    #[test]
    fn festkomma_wie_freetype() {
        // Liberation Mono in 10 pt: Der Abstieg ist 4,0022 px, in 26.6
        // gerundet genau 4 — FreeType rundet ihn deshalb nicht auf 5.
        let mono = Metriken {
            einheiten: 2048,
            hhea: [1705, -615, 0],
            typo: Some([1255, -386, 0]),
            typo_bevorzugt: false,
        };
        assert_eq!(normal_wie_gecko(&mono, 13.333), 16.0);
        assert_eq!(normal_wie_gecko(&mono, 14.0), 17.0);
    }
}
