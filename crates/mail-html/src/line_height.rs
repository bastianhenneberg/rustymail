//! `line-height: normal` the way Thunderbird (Gecko) computes it on Linux.
//!
//! Blitz passes `normal` on to parley, and parley rounds the font's ascent,
//! descent and line gap each on its own — like Chromium. Gecko,
//! by contrast, uses FreeType's size metrics: without `USE_TYPO_METRICS`
//! ascent and descent come from `hhea` **rounded up**; with the flag they are
//! the rounded typo values; the line gap only counts as far as the
//! typo line height goes beyond them. For Liberation Sans (the substitute for
//! Arial) that is 19 instead of 18 pixels per line at 16 px, 13 instead of
//! 11 at 10 px — a mail looked visibly tighter in RustyMail than in Thunderbird.
//!
//! Measured against Firefox 162 on this system (#11545): 392 of 392
//! line heights across eight fonts and sizes from 9 to 30 px match.
//!
//! Done without touching Blitz: after the style pass it is known for every
//! element which font it names. Every element with
//! `line-height: normal` gets the Gecko height as a fixed value in its
//! style attribute before layout runs.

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

use crate::{attr_name, style_with};

/// What Gecko reads from a font file for the line height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub units_per_em: u16,
    /// `hhea`: ascent, descent (negative), line gap.
    pub hhea: [i16; 3],
    /// `OS/2`: ascent, descent (negative), line gap — if present.
    pub typo: Option<[i16; 3]>,
    /// `OS/2 fsSelection` bit 7: typo values instead of `hhea`.
    pub prefer_typo: bool,
}

impl Metrics {
    pub(crate) fn read(data: &[u8], index: u32) -> Option<Self> {
        let font = skrifa::FontRef::from_index(data, index).ok()?;
        let units_per_em = font.head().ok()?.units_per_em();
        let hhea = font.hhea().ok()?;
        let os2 = font.os2().ok();
        Some(Self {
            units_per_em,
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
            prefer_typo: os2.is_some_and(|os2| {
                os2.fs_selection()
                    .contains(SelectionFlags::USE_TYPO_METRICS)
            }),
        })
    }
}

/// Line height for `line-height: normal` in device pixels, for a font
/// of `size` device pixels — as Gecko (gfxFT2FontBase) computes it.
///
/// The computation follows FreeType in fixed point: size in 26.6, scale in 16.16
/// (`FT_DivFix`), scaled values rounded (`FT_MulFix`). Only then do
/// edge cases like 13.333 px (10 pt) match, where a value lies just above
/// a whole number.
pub(crate) fn normal_like_gecko(metrics: &Metrics, size: f32) -> f32 {
    let units_per_em = i64::from(metrics.units_per_em.max(1));
    let size_26_6 = (f64::from(size) * 64.0).round() as i64;
    let scale_16_16 = ((size_26_6 << 16) + units_per_em / 2) / units_per_em;
    // FT_MulFix: round the magnitude, keep the sign. Result in 26.6.
    let fixed_point = |value: i64| value.signum() * ((value.abs() * scale_16_16 + 0x8000) >> 16);
    let points = |value: i64| value as f64 * scale_16_16 as f64 / 65536.0 / 64.0;
    let round_half_up = |value: f64| (value + 0.5).floor();

    let [h_ascent, h_descent, h_line_gap] = metrics.hhea.map(i64::from);
    let typo = metrics
        .typo
        .map(|values| values.map(i64::from))
        .filter(|[ascent, _, _]| *ascent != 0);
    let (ascent, descent) = match typo {
        Some([t_ascent, t_descent, _]) if metrics.prefer_typo => (
            round_half_up(points(t_ascent)),
            round_half_up(points(-t_descent)),
        ),
        // FreeType: ascent rounded up, descent rounded down (FT_PIX_CEIL/FLOOR).
        _ => (
            (fixed_point(h_ascent) + 63).div_euclid(64) as f64,
            (fixed_point(-h_descent) + 63).div_euclid(64) as f64,
        ),
    };
    let line_height = match typo {
        Some([t_ascent, t_descent, t_line_gap]) => points(t_ascent - t_descent + t_line_gap),
        None => round_half_up(fixed_point(h_ascent - h_descent + h_line_gap) as f64 / 64.0),
    };
    (ascent + descent + round_half_up((line_height - ascent - descent).max(0.0))) as f32
}

/// Gives every element with `line-height: normal` the height Gecko would
/// give it. Needs only the styles, no layout.
pub(crate) fn set_like_gecko(document: &mut BaseDocument, scale: f32) {
    let heights = line_heights(document, scale);
    let mut node_styles: Vec<(NodeId, String)> = heights
        .into_iter()
        .map(|(node, height)| {
            (
                node,
                style_with(document, node, &format!("line-height: {height}px")),
            )
        })
        .collect();
    node_styles.sort_by_key(|(node, _)| *node);
    let mut mutator = document.mutate();
    for (node, styles) in node_styles {
        mutator.set_attribute(node, attr_name("style"), &styles);
    }
}

/// Per element with `line-height: normal`: the Gecko height in CSS px.
/// What counts is the first available font from `font-family` — as in
/// CSS. Elements without text of their own count too: a line made of a
/// bare `<br>` is as tall as the font of its element says.
fn line_heights(document: &BaseDocument, scale: f32) -> Vec<(NodeId, f32)> {
    let mut context = crate::font_context();
    let mut seen: HashMap<String, Option<Metrics>> = HashMap::new();
    let mut heights = Vec::new();
    for (node, content) in document.tree().iter() {
        if !content.is_element() {
            continue;
        }
        let Some(styles) = content.primary_styles() else {
            continue;
        };
        let font = styles.get_font();
        if font.line_height != LineHeight::Normal {
            continue;
        }
        let size = font.font_size.used_size.0.px() * scale;
        if size <= 0.0 {
            continue;
        }
        let query_families = query_families(font);
        let font_attributes = font_attributes(font);
        let key = format!("{query_families:?} {font_attributes:?}");
        let metrics = *seen.entry(key).or_insert_with(|| {
            let mut found = None;
            let mut query = context.collection.query(&mut context.source_cache);
            query.set_families(query_families.iter().cloned());
            query.set_attributes(font_attributes);
            query.matches_with(|font| {
                found = Metrics::read(font.blob.data(), font.index);
                if found.is_some() {
                    QueryStatus::Stop
                } else {
                    QueryStatus::Continue
                }
            });
            found
        });
        if let Some(metrics) = metrics {
            heights.push((node, normal_like_gecko(&metrics, size) / scale));
        }
    }
    heights
}

/// `font-family` as a query, the way Blitz gives it to parley: if the list
/// names no generic family, `serif` is appended (Blitz's default).
fn query_families(font: &style::properties::style_structs::Font) -> Vec<QueryFamily<'_>> {
    let css_list = &font.font_family.families;
    let mut query_families: Vec<QueryFamily<'_>> = css_list
        .iter()
        .map(|family| match family {
            SingleFontFamily::FamilyName(name) => QueryFamily::Named(name.name.as_ref()),
            SingleFontFamily::Generic(generic_family) => {
                QueryFamily::Generic(generic_family_of(*generic_family))
            }
        })
        .collect();
    if !css_list
        .iter()
        .any(|family| matches!(family, SingleFontFamily::Generic(_)))
    {
        query_families.push(QueryFamily::Generic(GenericFamily::Serif));
    }
    query_families
}

fn generic_family_of(generic_family: GenericFontFamily) -> GenericFamily {
    match generic_family {
        GenericFontFamily::None | GenericFontFamily::SansSerif => GenericFamily::SansSerif,
        GenericFontFamily::Serif => GenericFamily::Serif,
        GenericFontFamily::Monospace => GenericFamily::Monospace,
        GenericFontFamily::Cursive => GenericFamily::Cursive,
        GenericFontFamily::Fantasy => GenericFamily::Fantasy,
        GenericFontFamily::SystemUi => GenericFamily::SystemUi,
    }
}

fn font_attributes(font: &style::properties::style_structs::Font) -> Attributes {
    let face = match font.font_style {
        StyloFontStyle::NORMAL => FontStyle::Normal,
        StyloFontStyle::ITALIC => FontStyle::Italic,
        oblique => FontStyle::Oblique(Some(oblique.oblique_degrees())),
    };
    Attributes::new(
        FontWidth::from_percentage(font.font_width.0.to_float()),
        face,
        FontWeight::new(font.font_weight.value()),
    )
}

/// The file of the font a family gets — for tests.
#[cfg(test)]
pub(crate) fn file_for(family: &str) -> Option<(Vec<u8>, u32)> {
    let mut context = crate::font_context();
    let mut found = None;
    let mut query = context.collection.query(&mut context.source_cache);
    query.set_families([QueryFamily::Named(family)]);
    query.matches_with(|font| {
        found = Some((font.blob.data().to_vec(), font.index));
        QueryStatus::Stop
    });
    found
}

/// The metrics of the font a family gets — for tests.
#[cfg(test)]
pub(crate) fn metrics_for(family: &str) -> Option<Metrics> {
    let (data, index) = file_for(family)?;
    Metrics::read(&data, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBERATION_SANS: Metrics = Metrics {
        units_per_em: 2048,
        hhea: [1854, -434, 67],
        typo: Some([1491, -431, 307]),
        prefer_typo: false,
    };

    /// Values from Firefox 162 (Gecko) on Linux, per size in px the height
    /// of one line — measured in #11545.
    #[test]
    fn liberation_sans_like_thunderbird() {
        for (size, gecko) in [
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
                normal_like_gecko(&LIBERATION_SANS, size),
                gecko,
                "{size} px"
            );
        }
    }

    #[test]
    fn typo_flag_rounds_and_counts_the_gap() {
        // Victor Mono: USE_TYPO_METRICS, large line gap.
        let victor = Metrics {
            units_per_em: 1100,
            hhea: [1100, -250, 200],
            typo: Some([1100, -250, 200]),
            prefer_typo: true,
        };
        for (size, gecko) in [
            (10.0, 14.0),
            (11.0, 15.0),
            (13.333, 19.0),
            (16.0, 23.0),
            (20.0, 28.0),
        ] {
            assert_eq!(normal_like_gecko(&victor, size), gecko, "Victor {size} px");
        }
        // Noto Sans: USE_TYPO_METRICS, no gap — rounded, not rounded up.
        let noto = Metrics {
            units_per_em: 1000,
            hhea: [1069, -293, 0],
            typo: Some([1069, -293, 0]),
            prefer_typo: true,
        };
        for (size, gecko) in [(10.0, 14.0), (13.333, 18.0), (16.0, 22.0), (18.0, 25.0)] {
            assert_eq!(normal_like_gecko(&noto, size), gecko, "Noto {size} px");
        }
    }

    #[test]
    fn fixed_point_like_freetype() {
        // Liberation Mono at 10 pt: the descent is 4.0022 px, in 26.6
        // rounded exactly 4 — so FreeType does not round it up to 5.
        let mono = Metrics {
            units_per_em: 2048,
            hhea: [1705, -615, 0],
            typo: Some([1255, -386, 0]),
            prefer_typo: false,
        };
        assert_eq!(normal_like_gecko(&mono, 13.333), 16.0);
        assert_eq!(normal_like_gecko(&mono, 14.0), 17.0);
    }
}
