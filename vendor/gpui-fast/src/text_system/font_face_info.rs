use std::ops::Deref;

use skrifa::raw::{
    tables::{
        bitmap::{BitmapContent, BitmapDataFormat},
        cbdt::Cbdt,
        cblc::Cblc,
        colr::Colr,
        cpal::Cpal,
        head::Head,
        hhea::Hhea,
        maxp::Maxp,
        post::Post,
        sbix::{Sbix, Strike},
    },
    FontData, FontRead,
};
use skrifa::{FontRef, GlyphId as FontGlyph, Tag};

use crate::{FallbackFontClass, GlyphId};

/// The `COLR` glyphs a text system's rasterizer draws in color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColrSupport {
    /// Glyphs with a version 0 base glyph record, drawn as layers of solid colors.
    Layers,
    /// Glyphs with version 0 layers or a version 1 paint graph.
    LayersAndPaintGraphs,
}

/// Whether a text system's rasterizer draws the color images of `CBDT` and `sbix` glyphs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorBitmapSupport {
    /// Color images are drawn, so glyphs with one are color glyphs.
    Drawn,
    /// Color images are not drawn, so glyphs with one are drawn from their outlines, as text.
    NotDrawn,
}

/// The color glyph formats a text system's rasterizer draws in color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColorGlyphSupport {
    /// The `COLR` glyphs drawn in color.
    pub colr: ColrSupport,
    /// Whether `CBDT` and `sbix` color images are drawn.
    pub bitmaps: ColorBitmapSupport,
}

/// What a text system needs to know about a font face to shape with it, read from the face's
/// OpenType tables: which of its glyphs to draw in color, and which class of fallback font
/// stands in for it when it lacks a glyph.
///
/// A face whose tables can't be read has no color glyphs and is proportional.
#[derive(Clone, Debug, Default)]
pub struct FontFaceInfo {
    color_glyphs: Box<[u16]>,
    fallback_class: FallbackFontClass,
}

impl FontFaceInfo {
    /// Reads the face at `face_index` of a font file or collection.
    pub fn from_font_data(data: &[u8], face_index: u32, support: ColorGlyphSupport) -> Self {
        let Ok(face) = FontRef::from_index(data, face_index) else {
            return Self::default();
        };
        Self::from_tables(
            |tag| face.table_data(Tag::new(&tag)).map(|d| d.as_bytes()),
            support,
        )
    }

    /// Reads a face from its individual tables, for text systems that expose tables rather
    /// than font files. `table` returns the table with the given tag, if the face has it.
    pub fn from_tables<T: Deref<Target = [u8]>>(
        mut table: impl FnMut([u8; 4]) -> Option<T>,
        support: ColorGlyphSupport,
    ) -> Self {
        let ColorGlyphSupport { colr: _, bitmaps } = support;
        let (Some(head), Some(hhea), Some(maxp)) =
            (table(*b"head"), table(*b"hhea"), table(*b"maxp"))
        else {
            return Self::default();
        };
        let post = table(*b"post");
        let colr = table(*b"COLR");
        let cpal = colr.as_ref().and_then(|_| table(*b"CPAL"));
        let (cbdt, cblc, sbix) = match bitmaps {
            ColorBitmapSupport::Drawn => {
                let cbdt = table(*b"CBDT");
                let cblc = cbdt.as_ref().and_then(|_| table(*b"CBLC"));
                (cbdt, cblc, table(*b"sbix"))
            }
            ColorBitmapSupport::NotDrawn => (None, None, None),
        };
        let (Ok(head), Ok(_), Ok(maxp)) = (
            Head::read(FontData::new(&head)),
            Hhea::read(FontData::new(&hhea)),
            Maxp::read(FontData::new(&maxp)),
        ) else {
            return Self::default();
        };
        if !(16..=16384).contains(&head.units_per_em()) || maxp.num_glyphs() == 0 {
            return Self::default();
        }
        let count = maxp.num_glyphs();
        let fallback_class =
            if read::<Post>(post.as_deref()).is_some_and(|p| p.is_fixed_pitch() != 0) {
                FallbackFontClass::Monospace
            } else {
                FallbackFontClass::Proportional
            };
        let colr = read::<Cpal>(cpal.as_deref()).and_then(|_| read::<Colr>(colr.as_deref()));
        let strike = sbix
            .as_deref()
            .and_then(|data| Sbix::read(FontData::new(data), count).ok())
            .and_then(|table| table.strikes().iter().flatten().max_by_key(Strike::ppem));
        let bitmap = read::<Cblc>(cblc.as_deref()).zip(read::<Cbdt>(cbdt.as_deref()));
        let color_glyphs = if colr.is_none() && strike.is_none() && bitmap.is_none() {
            Box::default()
        } else {
            (0..count)
                .filter(|&id| {
                    let glyph = FontGlyph::new(id.into());
                    colr.as_ref().is_some_and(|table| {
                        matches!(table.v0_base_glyph(glyph), Ok(Some(_)))
                            || (support.colr == ColrSupport::LayersAndPaintGraphs
                                && matches!(table.v1_base_glyph(glyph), Ok(Some(_))))
                    }) || match &strike {
                        Some(strike) => has_png(strike, glyph),
                        None => bitmap
                            .as_ref()
                            .is_some_and(|(locations, data)| color_bitmap(locations, data, glyph)),
                    }
                })
                .collect()
        };
        Self {
            color_glyphs,
            fallback_class,
        }
    }

    /// Returns whether the rasterizer draws `glyph_id` in color.
    pub fn is_color_glyph(&self, glyph_id: GlyphId) -> bool {
        u16::try_from(glyph_id.0)
            .is_ok_and(|glyph_id| self.color_glyphs.binary_search(&glyph_id).is_ok())
    }

    /// Returns the class of fallback font that stands in for this face, from the `isFixedPitch`
    /// field of its `post` table.
    pub fn fallback_class(&self) -> FallbackFontClass {
        self.fallback_class
    }
}

fn read<'a, T: FontRead<'a>>(data: Option<&'a [u8]>) -> Option<T> {
    T::read(FontData::new(data?)).ok()
}

// sbix permits references to other glyphs. Bound duplicate chains, including cycles.
fn has_png(strike: &Strike<'_>, mut glyph: FontGlyph) -> bool {
    for _ in 0..10 {
        let Ok(Some(image)) = strike.glyph_data(glyph) else {
            return false;
        };
        match &image.graphic_type().to_be_bytes() {
            b"png " => {
                return image
                    .data()
                    .get(16..24)
                    .is_some_and(|size| size[..2] == [0, 0] && size[4..6] == [0, 0])
            }
            b"dupe" => {
                let [a, b, ..] = image.data() else {
                    return false;
                };
                glyph = FontGlyph::new(u16::from_be_bytes([*a, *b]).into());
            }
            _ => return false,
        }
    }
    false
}

fn color_bitmap(locations: &Cblc<'_>, data: &Cbdt<'_>, glyph: FontGlyph) -> bool {
    let Some(size) = locations
        .bitmap_sizes()
        .iter()
        .filter(|s| (s.start_glyph_index()..=s.end_glyph_index()).contains(&glyph))
        .max_by_key(|s| s.ppem_x())
    else {
        return false;
    };
    let Ok(location) = size.location(locations.offset_data(), glyph) else {
        return false;
    };
    data.data(&location).is_ok_and(|image| match image.content {
        BitmapContent::Data(format, _) => {
            format == BitmapDataFormat::Png || location.bit_depth == 32
        }
        BitmapContent::Composite(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR_FONT: &[u8] = include_bytes!("../../test_fonts/GpuiTestColor.ttf");
    const COLOR_V1_FONT: &[u8] = include_bytes!("../../test_fonts/GpuiTestColorV1.ttf");
    const LILEX: &[u8] = include_bytes!("../../../../assets/fonts/lilex/Lilex-Regular.ttf");

    const LAYERS: ColorGlyphSupport = ColorGlyphSupport {
        colr: ColrSupport::Layers,
        bitmaps: ColorBitmapSupport::Drawn,
    };
    const PAINT_GRAPHS: ColorGlyphSupport = ColorGlyphSupport {
        colr: ColrSupport::LayersAndPaintGraphs,
        bitmaps: ColorBitmapSupport::Drawn,
    };

    fn glyph(data: &[u8], character: char) -> GlyphId {
        let face = FontRef::from_index(data, 0).unwrap();
        use skrifa::MetadataProvider;
        GlyphId(face.charmap().map(character).unwrap().to_u32())
    }

    fn from_tables(data: &[u8], support: ColorGlyphSupport) -> FontFaceInfo {
        let face = FontRef::from_index(data, 0).unwrap();
        FontFaceInfo::from_tables(
            |tag| {
                face.table_data(Tag::new(&tag))
                    .map(|d| d.as_bytes().to_vec())
            },
            support,
        )
    }

    #[test]
    fn colr_layer_glyphs_are_color_glyphs() {
        for info in [
            FontFaceInfo::from_font_data(COLOR_FONT, 0, LAYERS),
            from_tables(COLOR_FONT, LAYERS),
        ] {
            assert!(info.is_color_glyph(glyph(COLOR_FONT, 'A')));
            assert!(!info.is_color_glyph(glyph(COLOR_FONT, 'm')));
        }
    }

    #[test]
    fn colr_paint_graphs_are_color_glyphs_only_where_drawn() {
        let paint_graph = glyph(COLOR_V1_FONT, 'A');
        for (support, is_color_glyph) in [(LAYERS, false), (PAINT_GRAPHS, true)] {
            for info in [
                FontFaceInfo::from_font_data(COLOR_V1_FONT, 0, support),
                from_tables(COLOR_V1_FONT, support),
            ] {
                assert_eq!(
                    info.is_color_glyph(paint_graph),
                    is_color_glyph,
                    "{support:?}"
                );
            }
        }
    }

    #[test]
    fn fallback_class_follows_fixed_pitch() {
        for (data, fallback_class) in [
            (LILEX, FallbackFontClass::Monospace),
            (COLOR_FONT, FallbackFontClass::Proportional),
        ] {
            assert_eq!(
                FontFaceInfo::from_font_data(data, 0, LAYERS).fallback_class(),
                fallback_class
            );
            assert_eq!(from_tables(data, LAYERS).fallback_class(), fallback_class);
        }
    }
}
