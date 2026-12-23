//! Glyphen hinten wie Thunderbird mit `hintslight` (#11545).
//!
//! Blitz zeichnet über glifo, und glifo hintet mit skrifa im Modus
//! `Engine::AutoFallback`: Hat eine TrueType-Schrift eigene Instruktionen
//! (`fpgm`, `prep`, Glyphen-Bytecode), nimmt skrifa diesen Bytecode. FreeType
//! dagegen nimmt bei `hintslight` — der Vorgabe von fontconfig, auch auf
//! Omarchy — den Autohinter. Bei Liberation Sans (Ersatz für Arial, Calibri,
//! Aptos) macht das den sichtbaren Unterschied: In 10 pt ist ein „P“ mit
//! Bytecode 10 Punkte hoch, mit dem Autohinter 9 wie in Thunderbird. Die
//! Schrift wirkt in RustyMail sonst höher und fetter, als wäre es eine andere.
//!
//! glifo lässt den Modus nicht einstellen. Deshalb bekommt es eine Kopie der
//! Schrift, in der die Instruktionen als leer ausgewiesen sind; skrifa wählt
//! dann selbst den Autohinter. Formung und Laufweiten (parley) sehen weiter
//! die unveränderte Datei — nur das Rastern ändert sich. Schriften, die ohne
//! ihren Bytecode falsch aussähen (skrifa: `require_interpreter`, bei
//! FreeType „tricky“), behalten ihn.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect,
    NormalizedCoord, PaintRef, PaintScene, RenderContext, ResourceId,
};
use kurbo::{Affine, Shape, Stroke, Vec2};
use peniko::{BlendMode, Blob, Color, Fill, FontData, StyleRef};
use skrifa::MetadataProvider;

/// Die Schriften, wie sie gezeichnet werden — je Datei und Index einmal
/// angelegt. Dieselbe Kopie behält ihre Kennung, so findet glifo seine
/// zwischengespeicherten Glyphen wieder.
static FOR_PAINTING: LazyLock<Mutex<HashMap<(u64, u32), FontData>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn for_painting(font: &FontData) -> FontData {
    let key = (font.data.id(), font.index);
    let Ok(mut copies) = FOR_PAINTING.lock() else {
        return font.clone();
    };
    copies
        .entry(key)
        .or_insert_with(|| {
            without_bytecode(font.data.data(), font.index)
                .map(|data| FontData::new(Blob::new(Arc::new(data)), font.index))
                .unwrap_or_else(|| font.clone())
        })
        .clone()
}

/// Die Schriftdatei mit leeren `fpgm`/`prep` und `maxSizeOfInstructions`
/// 0 — genau das, woran skrifa (wie FreeType) entscheidet, ob es den
/// Bytecode nimmt. Die Tabellen bleiben an ihrem Platz und in ihrer
/// Reihenfolge; nur Längen werden genullt. `None`, wenn es nichts zu tun gibt
/// oder die Schrift ihren Bytecode braucht.
pub(crate) fn without_bytecode(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let outlines = font.outline_glyphs();
    if !outlines.prefer_interpreter() || outlines.require_interpreter() {
        return None;
    }
    let u16_at = |pos: usize| -> Option<usize> {
        Some(u16::from_be_bytes(data.get(pos..pos + 2)?.try_into().ok()?).into())
    };
    let u32_at = |pos: usize| -> Option<usize> {
        usize::try_from(u32::from_be_bytes(data.get(pos..pos + 4)?.try_into().ok()?)).ok()
    };
    let table_directory = if data.get(0..4)? == b"ttcf" {
        u32_at(12 + 4 * usize::try_from(index).ok()?)?
    } else {
        0
    };
    let mut new = data.to_vec();
    for table_index in 0..u16_at(table_directory + 4)? {
        let record = table_directory + 12 + 16 * table_index;
        match data.get(record..record + 4)? {
            b"fpgm" | b"prep" => new.get_mut(record + 12..record + 16)?.fill(0),
            b"maxp" => {
                // maxp 1.0: maxSizeOfInstructions an Stelle 26.
                let pos = u32_at(record + 8)? + 26;
                if u32_at(record + 12)? >= 28 {
                    new.get_mut(pos..pos + 2)?.fill(0);
                }
            }
            _ => {}
        }
    }
    Some(new)
}

/// Eine Zeichenfläche, die alles an die eigentliche weitergibt — Glyphen
/// mit der Schrift aus [`zum_zeichnen`].
pub(crate) struct LikeFreetype<'s, S> {
    inner: &'s mut S,
}

impl<'s, S: PaintScene> LikeFreetype<'s, S> {
    pub(crate) fn new(inner: &'s mut S) -> Self {
        Self { inner }
    }
}

impl<S: PaintScene> RenderContext for LikeFreetype<'_, S> {
    fn try_register_custom_resource(
        &mut self,
        resource: Box<dyn std::any::Any>,
    ) -> Result<ResourceId, anyrender::RegisterResourceError> {
        self.inner.try_register_custom_resource(resource)
    }

    fn unregister_resource(&mut self, resource_id: ResourceId) {
        self.inner.unregister_resource(resource_id)
    }

    fn renderer_specific_context(&self) -> Option<Box<dyn std::any::Any>> {
        self.inner.renderer_specific_context()
    }
}

impl<S: PaintScene> PaintScene for LikeFreetype<'_, S> {
    fn reset(&mut self) {
        self.inner.reset()
    }

    fn push_layer(
        &mut self,
        fill: Fill,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        clip: &impl Shape,
        filter: Option<Arc<Filter>>,
        backdrop_filter: Option<Arc<Filter>>,
    ) {
        self.inner
            .push_layer(fill, blend, alpha, transform, clip, filter, backdrop_filter)
    }

    fn push_clip_layer(&mut self, fill: Fill, transform: Affine, clip: &impl Shape) {
        self.inner.push_clip_layer(fill, transform, clip)
    }

    fn push_mask_layer(
        &mut self,
        fill: Fill,
        mode: MaskMode,
        transform: Affine,
        clip: &impl Shape,
    ) {
        self.inner.push_mask_layer(fill, mode, transform, clip)
    }

    fn pop_layer(&mut self) {
        self.inner.pop_layer()
    }

    fn stroke<'a>(
        &mut self,
        style: &Stroke,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        self.inner.stroke(
            style,
            transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        )
    }

    fn fill<'a>(
        &mut self,
        style: Fill,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        self.inner.fill(
            style,
            transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        )
    }

    fn draw_glyphs<'a, 'b: 'a>(
        &'b mut self,
        font: &'a FontData,
        font_size: f32,
        pixel_snap: GlyphPixelSnap,
        normalized_coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        brush_alpha: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        anti_aliasing: AntiAliasing,
    ) {
        let font = for_painting(font);
        self.inner.draw_glyphs(
            &font,
            font_size,
            pixel_snap,
            normalized_coords,
            embolden,
            style.into(),
            brush.into(),
            brush_alpha,
            transform,
            glyph_transform,
            glyphs,
            anti_aliasing,
        )
    }

    fn draw_box_shadow(
        &mut self,
        transform: Affine,
        box_shape: &NonUniformRoundedRect,
        offset: Vec2,
        spread: f64,
        std_dev: f64,
        color: Color,
        kind: BoxShadowKind,
    ) {
        self.inner
            .draw_box_shadow(transform, box_shape, offset, spread, std_dev, color, kind)
    }

    fn append_scene(&mut self, scene: anyrender::Scene, scene_transform: Affine) {
        // Über die eigene Fläche abspielen, damit auch Glyphen aus
        // aufgezeichneten Szenen umgestellt werden.
        scene.replay(self, scene_transform);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::raw::TableProvider;

    /// Liberation Sans (Ersatz für Arial) hat Bytecode — die Kopie nicht
    /// mehr, sonst ist alles gleich: skrifa nimmt dann den Autohinter.
    #[test]
    fn copy_without_bytecode_picks_the_autohinter() {
        let Some((data, index)) = crate::line_height::file_for("Arial") else {
            return;
        };
        let original = skrifa::FontRef::from_index(&data, index).unwrap();
        assert!(
            original.outline_glyphs().prefer_interpreter(),
            "Probe braucht eine Schrift mit Bytecode"
        );
        let stripped_data = without_bytecode(&data, index).expect("Kopie");
        let stripped = skrifa::FontRef::from_index(&stripped_data, index).unwrap();
        assert!(!stripped.outline_glyphs().prefer_interpreter());
        assert_eq!(stripped_data.len(), data.len());
        assert_eq!(
            stripped.hhea().unwrap().ascender(),
            original.hhea().unwrap().ascender()
        );
        assert_eq!(
            stripped.glyf().unwrap().offset_data().len(),
            original.glyf().unwrap().offset_data().len()
        );
    }
}
