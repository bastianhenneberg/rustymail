//! Hint glyphs like Thunderbird with `hintslight` (#11545).
//!
//! Blitz paints via glifo, and glifo hints with skrifa in mode
//! `Engine::AutoFallback`: if a TrueType font has its own instructions
//! (`fpgm`, `prep`, glyph bytecode), skrifa uses that bytecode. FreeType,
//! by contrast, uses the autohinter with `hintslight` — the fontconfig default,
//! on Omarchy too. With Liberation Sans (substitute for Arial, Calibri,
//! Aptos) that makes the visible difference: at 10 pt a "P" is 10 pixels tall
//! with bytecode, 9 with the autohinter, as in Thunderbird. Otherwise the
//! font looks taller and bolder in RustyMail, as if it were a different one.
//!
//! glifo does not let us set the mode. So it gets a copy of the
//! font in which the instructions are declared empty; skrifa then picks
//! the autohinter itself. Shaping and advances (parley) still see the
//! unchanged file — only rasterising changes. Fonts that would look wrong
//! without their bytecode (skrifa: `require_interpreter`, in
//! FreeType "tricky") keep it.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect,
    NormalizedCoord, PaintRef, PaintScene, RenderContext, ResourceId,
};
use kurbo::{Affine, Shape, Stroke, Vec2};
use peniko::{BlendMode, Blob, Color, Fill, FontData, StyleRef};
use skrifa::MetadataProvider;

/// The fonts as they are painted — created once per file and index.
/// The same copy keeps its id, so glifo finds its
/// cached glyphs again.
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

/// The font file with empty `fpgm`/`prep` and `maxSizeOfInstructions`
/// 0 — exactly what skrifa (like FreeType) uses to decide whether it takes
/// the bytecode. The tables stay in their place and in their
/// order; only lengths are zeroed. `None` if there is nothing to do
/// or the font needs its bytecode.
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
                // maxp 1.0: maxSizeOfInstructions at offset 26.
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

/// A paint surface that passes everything on to the real one — glyphs
/// with the font from [`for_painting`].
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
        // Replay through our own surface, so that glyphs from
        // recorded scenes are switched over too.
        scene.replay(self, scene_transform);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::raw::TableProvider;

    /// Liberation Sans (substitute for Arial) has bytecode — the copy no
    /// longer does, otherwise everything is the same: skrifa then picks the autohinter.
    #[test]
    fn copy_without_bytecode_picks_the_autohinter() {
        let Some((data, index)) = crate::line_height::file_for("Arial") else {
            return;
        };
        let original = skrifa::FontRef::from_index(&data, index).unwrap();
        assert!(
            original.outline_glyphs().prefer_interpreter(),
            "probe needs a font with bytecode"
        );
        let stripped_data = without_bytecode(&data, index).expect("copy");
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
