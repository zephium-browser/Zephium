// Modified by Longbridge for gpui-fast.
//! What the core hands a renderer about scroll layers: the tiles it
//! composites, as polychrome sprites whose texture id lies in a range no
//! atlas allocates, and the content those tiles are rasterized from.

use crate::{
    AtlasTextureId, AtlasTextureKind, Bounds, Point, Rgba, ScaledPixels, Scene, TileId, point,
    scene::{PaintOperation, Primitive, TransformationMatrix},
    size,
};
use std::rc::Rc;

/// A live scroll layer, stable while it lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey(pub u32);

/// A tile of a layer's content space, in units of the tile size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileCoord {
    /// The tile's column; tile `x` starts at `x * tile_size` device pixels.
    pub x: i32,
    /// The tile's row; tile `y` starts at `y * tile_size` device pixels.
    pub y: i32,
}

/// The first texture index of layer tiles; atlases allocate indices from 0.
pub const LAYER_TILE_TEXTURE_BASE: u32 = 0xF000_0000;
pub(crate) const LAYER_KEY_LIMIT: u32 = 0x0100_0000;
const TILE_COORD_BIAS: i32 = 2048;

/// The texture id the tiles of `layer` are composited with.
pub fn layer_tile_texture_id(layer: LayerKey) -> AtlasTextureId {
    debug_assert!(layer.0 < LAYER_KEY_LIMIT);
    AtlasTextureId {
        index: LAYER_TILE_TEXTURE_BASE + layer.0,
        kind: AtlasTextureKind::Polychrome,
    }
}

/// The tile id a composited `tile` carries.
pub fn layer_tile_id(tile: TileCoord) -> TileId {
    debug_assert!((-TILE_COORD_BIAS..TILE_COORD_BIAS).contains(&tile.x));
    debug_assert!((-TILE_COORD_BIAS..TILE_COORD_BIAS).contains(&tile.y));
    let x = (tile.x + TILE_COORD_BIAS) as u32;
    let y = (tile.y + TILE_COORD_BIAS) as u32;
    TileId((x << 16) | y)
}

/// The layer and tile a composited sprite stands for, if it is one.
pub fn decode_layer_tile(texture: AtlasTextureId, tile: TileId) -> Option<(LayerKey, TileCoord)> {
    if texture.kind != AtlasTextureKind::Polychrome
        || texture.index < LAYER_TILE_TEXTURE_BASE
        || texture.index - LAYER_TILE_TEXTURE_BASE >= LAYER_KEY_LIMIT
    {
        return None;
    }
    let layer = LayerKey(texture.index - LAYER_TILE_TEXTURE_BASE);
    let x = (tile.0 >> 16) as i32 - TILE_COORD_BIAS;
    let y = (tile.0 & 0xFFFF) as i32 - TILE_COORD_BIAS;
    Some((layer, TileCoord { x, y }))
}

/// The scroll layers a frame composites, for the renderer to rasterize their
/// tiles from.
#[derive(Default)]
pub struct SceneLayers {
    /// One per layer the frame composites.
    pub frames: Vec<LayerFrame>,
}

impl SceneLayers {
    /// Forgets the frame's layers, as [`Scene::clear`] forgets its primitives.
    pub fn clear(&mut self) {
        self.frames.clear();
    }
}

/// A layer the frame composites: the content its tiles are rasterized from.
#[derive(Clone)]
pub struct LayerFrame {
    /// The layer, stable while it lives.
    pub key: LayerKey,
    /// Bumps whenever `content` is replaced.
    pub generation: u64,
    /// The opaque colour every tile is cleared with before its content is drawn.
    pub background: Rgba,
    /// The side of a tile, in device pixels.
    pub tile_size: u32,
    /// The painted content in content space.
    pub content: LayerContent,
    /// The tiles whose content changed in this generation.
    pub dirty_tiles: Vec<TileCoord>,
}

impl LayerFrame {
    /// The rectangle `tile` covers in content space.
    pub fn tile_bounds(&self, tile: TileCoord) -> Bounds<ScaledPixels> {
        let side = self.tile_size as f32;
        Bounds {
            origin: point(
                ScaledPixels(tile.x as f32 * side),
                ScaledPixels(tile.y as f32 * side),
            ),
            size: size(ScaledPixels(side), ScaledPixels(side)),
        }
    }

    /// The primitives of `content` that are visible over `tile`, translated
    /// into the tile's space (its top-left corner at the origin), in drawing
    /// order, finished and ready to batch.
    pub fn tile_scene(&self, tile: TileCoord) -> Scene {
        let bounds = self.tile_bounds(tile);
        let delta = point(
            ScaledPixels(-bounds.origin.x.0),
            ScaledPixels(-bounds.origin.y.0),
        );
        let mut scene = Scene::default();
        for operation in self.content.operations_over(bounds) {
            match operation {
                PaintOperation::Primitive(primitive) => {
                    if visible_bounds(primitive).intersects(&bounds) {
                        scene.insert_primitive(translate_primitive(primitive, delta));
                    }
                }
                PaintOperation::StartLayer(layer_bounds) => {
                    scene.push_layer(translate_bounds(*layer_bounds, delta))
                }
                PaintOperation::EndLayer => scene.pop_layer(),
                PaintOperation::FastRoundedClip(clip) => {
                    crate::fast::rounded_clip::record(&mut scene, clip.translated(delta))
                }
            }
        }
        scene.finish();
        scene
    }
}

/// A layer's content, in content space: one or more parts drawn one after
/// another. A scrolling `div`'s content is one part, a finished scene; a
/// virtual list's is one part per row, so that a frame adding or changing
/// rows hands the renderer the rows it kept as they were, without copying
/// them.
#[derive(Clone, Default)]
pub struct LayerContent {
    parts: Rc<[LayerPart]>,
}

/// A part of a layer's content.
#[derive(Clone)]
pub(crate) enum LayerPart {
    Scene {
        bounds: Option<Bounds<ScaledPixels>>,
        scene: Rc<Scene>,
    },
    Row {
        bounds: Option<Bounds<ScaledPixels>>,
        operations: Rc<Vec<PaintOperation>>,
    },
}

impl LayerPart {
    pub(crate) fn operations(&self) -> &[PaintOperation] {
        match self {
            Self::Scene { scene, .. } => &scene.paint_operations,
            Self::Row { operations, .. } => operations,
        }
    }

    fn intersects(&self, viewport: &Bounds<ScaledPixels>) -> bool {
        let (Self::Row { bounds, .. } | Self::Scene { bounds, .. }) = self;
        bounds.is_none_or(|bounds| bounds.intersects(viewport))
    }
}

impl From<Scene> for LayerContent {
    fn from(scene: Scene) -> Self {
        Self::from(Rc::new(scene))
    }
}

impl From<Rc<Scene>> for LayerContent {
    fn from(scene: Rc<Scene>) -> Self {
        LayerContent {
            parts: Rc::new([LayerPart::Scene {
                bounds: None,
                scene,
            }]),
        }
    }
}

impl LayerContent {
    /// Content made of `parts`, drawn in order.
    pub(crate) fn from_parts<'a>(
        mut parts: impl ExactSizeIterator<Item = &'a mut LayerPart>,
    ) -> Self {
        if parts.len() == 1 {
            let part = parts.next().unwrap();
            if let LayerPart::Row { bounds, operations } = part {
                let mut scene = Scene::default();
                scene.paint_operations = std::mem::take(Rc::make_mut(operations));
                *part = LayerPart::Scene {
                    bounds: *bounds,
                    scene: Rc::new(scene),
                };
            }
            return Self {
                parts: Rc::new([part.clone()]),
            };
        }
        Self {
            parts: parts.map(|part| part.clone()).collect(),
        }
    }

    /// The content's scene, when it is one part, as a `div`'s is.
    pub fn scene(&self) -> Option<&Scene> {
        match &*self.parts {
            [LayerPart::Scene { scene, .. }] => Some(scene),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn parts(&self) -> &[LayerPart] {
        &self.parts
    }

    /// Whether `self` and `other` are the same content, shared.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.parts, &other.parts)
    }

    /// Every paint operation of the content, in drawing order.
    pub(crate) fn operations(&self) -> impl Iterator<Item = &PaintOperation> {
        self.parts.iter().flat_map(|part| part.operations().iter())
    }

    /// The paint operations of the parts that can draw over `bounds`, in
    /// drawing order. Leaving out a part that draws nothing there changes
    /// no pixel there: a layer it pushed only raises the draw orders of what
    /// follows, keeping every overlapping pair in order.
    pub(crate) fn operations_over(
        &self,
        bounds: Bounds<ScaledPixels>,
    ) -> impl Iterator<Item = &PaintOperation> {
        self.parts
            .iter()
            .filter(move |part| part.intersects(&bounds))
            .flat_map(|part| part.operations().iter())
    }
}

fn translate_bounds(
    bounds: Bounds<ScaledPixels>,
    delta: Point<ScaledPixels>,
) -> Bounds<ScaledPixels> {
    Bounds {
        origin: bounds.origin + delta,
        size: bounds.size,
    }
}

/// The part of window (or content) space `primitive` can draw into: what
/// the renderer rasterizes for it, clipped to its content mask. A drop
/// shadow reaches three blur radii past its bounds and an inset one fills
/// its element's bounds (`vs_shadow`); a mono or subpixel sprite's bounds
/// are transformed (`to_device_position_transformed`).
pub(crate) fn visible_bounds(primitive: &Primitive) -> Bounds<ScaledPixels> {
    drawn_bounds(primitive).intersect(&primitive.content_mask().bounds)
}

/// The part of window (or content) space `primitive` can draw into, its
/// content mask aside. See [`visible_bounds`].
pub(crate) fn drawn_bounds(primitive: &Primitive) -> Bounds<ScaledPixels> {
    match primitive {
        Primitive::Shadow(shadow) if shadow.inset.as_bool() => shadow.shape_bounds,
        Primitive::Shadow(shadow) => {
            let margin = ScaledPixels(3. * shadow.blur_radius.0.max(0.));
            Bounds {
                origin: point(
                    shadow.bounds.origin.x - margin,
                    shadow.bounds.origin.y - margin,
                ),
                size: size(
                    shadow.bounds.size.width + margin * 2.,
                    shadow.bounds.size.height + margin * 2.,
                ),
            }
        }
        Primitive::MonochromeSprite(sprite) => {
            transformed_bounds(sprite.bounds, &sprite.transformation)
        }
        Primitive::SubpixelSprite(sprite) => {
            transformed_bounds(sprite.bounds, &sprite.transformation)
        }
        primitive => *primitive.bounds(),
    }
}

/// The smallest rectangle holding `bounds` transformed by `matrix`.
fn transformed_bounds(
    bounds: Bounds<ScaledPixels>,
    matrix: &TransformationMatrix,
) -> Bounds<ScaledPixels> {
    if *matrix == TransformationMatrix::unit() {
        return bounds;
    }
    let apply = |x: f32, y: f32| {
        let m = &matrix.rotation_scale;
        (
            m[0][0] * x + m[0][1] * y + matrix.translation[0],
            m[1][0] * x + m[1][1] * y + matrix.translation[1],
        )
    };
    let (x0, y0) = (bounds.origin.x.0, bounds.origin.y.0);
    let (x1, y1) = (x0 + bounds.size.width.0, y0 + bounds.size.height.0);
    let corners = [apply(x0, y0), apply(x1, y0), apply(x0, y1), apply(x1, y1)];
    let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
    let max_x = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max_y = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::NEG_INFINITY, f32::max);
    Bounds {
        origin: point(ScaledPixels(min_x), ScaledPixels(min_y)),
        size: size(ScaledPixels(max_x - min_x), ScaledPixels(max_y - min_y)),
    }
}

/// `primitive` moved by `delta`: every position it carries, its content mask
/// included, so it draws the same pixels `delta` away.
pub(crate) fn translate_primitive(primitive: &Primitive, delta: Point<ScaledPixels>) -> Primitive {
    let mut primitive = primitive.clone();
    move_primitive(&mut primitive, delta);
    primitive
}

/// Moves `primitive` by `delta`, as [`translate_primitive`] does, in place.
pub(crate) fn move_primitive(primitive: &mut Primitive, delta: Point<ScaledPixels>) {
    move_with_clip(primitive, delta, None);
}

pub(super) fn insert_clipped(
    scene: &mut Scene,
    primitive: &Primitive,
    delta: Point<ScaledPixels>,
    viewports: &super::paint::Viewports,
) {
    let visible = |bounds| {
        let moved = translate_bounds(bounds, delta);
        moved.intersects(&viewports.snapped).then_some(moved)
    };
    let clip = |bounds| translate_bounds(bounds, delta).intersect(&viewports.snapped);
    match primitive {
        Primitive::MonochromeSprite(sprite)
            if sprite.transformation == TransformationMatrix::unit() =>
        {
            if let Some(bounds) = visible(sprite.bounds) {
                let mut sprite = *sprite;
                sprite.bounds = bounds;
                sprite.content_mask.bounds = clip(sprite.content_mask.bounds);
                scene.insert_layer_text(sprite, bounds, sprite.content_mask.bounds);
            }
        }
        Primitive::SubpixelSprite(sprite)
            if sprite.transformation == TransformationMatrix::unit() =>
        {
            if let Some(bounds) = visible(sprite.bounds) {
                let mut sprite = *sprite;
                sprite.bounds = bounds;
                sprite.content_mask.bounds = clip(sprite.content_mask.bounds);
                scene.insert_layer_text(sprite, bounds, sprite.content_mask.bounds);
            }
        }
        Primitive::PolychromeSprite(p) if visible(p.bounds).is_none() => {}
        Primitive::Underline(p) if visible(p.bounds).is_none() => {}
        _ => {
            let mut moved = primitive.clone();
            move_with_clip(&mut moved, delta, Some(viewports));
            scene.insert_primitive(moved);
        }
    }
}

#[inline(always)]
fn move_with_clip(
    primitive: &mut Primitive,
    delta: Point<ScaledPixels>,
    viewports: Option<&super::paint::Viewports>,
) {
    let mv = |bounds: &mut Bounds<ScaledPixels>| *bounds = translate_bounds(*bounds, delta);
    let mask = |bounds: &mut Bounds<ScaledPixels>| {
        mv(bounds);
        if let Some(viewports) = viewports {
            *bounds = bounds.intersect(&viewports.snapped);
        }
    };
    match primitive {
        Primitive::Shadow(shadow) => {
            mv(&mut shadow.bounds);
            mv(&mut shadow.shape_bounds);
            mask(&mut shadow.content_mask.bounds);
        }
        Primitive::Quad(quad) => {
            mv(&mut quad.bounds);
            mask(&mut quad.content_mask.bounds);
        }
        Primitive::Path(path) => {
            path.translate(delta);
            if let Some(viewports) = viewports {
                path.clip_content_mask(&viewports.exact);
            }
        }
        Primitive::Underline(underline) => {
            mv(&mut underline.bounds);
            mask(&mut underline.content_mask.bounds);
        }
        Primitive::MonochromeSprite(sprite) => {
            mv(&mut sprite.bounds);
            mask(&mut sprite.content_mask.bounds);
            translate_transformation(&mut sprite.transformation, delta);
        }
        Primitive::SubpixelSprite(sprite) => {
            mv(&mut sprite.bounds);
            mask(&mut sprite.content_mask.bounds);
            translate_transformation(&mut sprite.transformation, delta);
        }
        Primitive::PolychromeSprite(sprite) => {
            mv(&mut sprite.bounds);
            mask(&mut sprite.content_mask.bounds);
        }
        Primitive::Surface(surface) => {
            mv(&mut surface.bounds);
            mask(&mut surface.content_mask.bounds);
        }
        Primitive::NativeView(native_view) => {
            mv(&mut native_view.bounds);
            mask(&mut native_view.content_mask.bounds);
        }
    }
}

/// A sprite's transformation applies to window positions (`R·p + t`, see
/// `to_device_position_transformed` in the shaders), so for the sprite to
/// move by `delta` with it, `t` becomes `t + (I − R)·delta`. The unit
/// transformation stays the unit.
fn translate_transformation(matrix: &mut TransformationMatrix, delta: Point<ScaledPixels>) {
    let r = matrix.rotation_scale;
    let (dx, dy) = (delta.x.0, delta.y.0);
    matrix.translation[0] += dx - (r[0][0] * dx + r[0][1] * dy);
    matrix.translation[1] += dy - (r[1][0] * dx + r[1][1] * dy);
}

/// Exported with the layer types (`gpui::painted_path_key`).
pub use crate::fast::scene::painted_path_key;

#[cfg(test)]
mod tests {
    use super::{insert_clipped, translate_primitive};
    use crate::fast::{
        layers::paint::Viewports,
        tests::layers::{glyph, quad, sp},
    };
    use crate::{
        Bounds, ScaledPixels, Scene, SubpixelSprite, point,
        scene::{PaintOperation, Primitive, TransformationMatrix},
    };

    fn sprites(
        bounds: Bounds<ScaledPixels>,
        mask: Bounds<ScaledPixels>,
        transformation: TransformationMatrix,
    ) -> [Primitive; 2] {
        let mut mono = glyph(bounds);
        mono.content_mask.bounds = mask;
        mono.transformation = transformation;
        let subpixel = SubpixelSprite {
            order: mono.order,
            pad: 0,
            bounds,
            content_mask: mono.content_mask,
            tile: mono.tile,
            color: mono.color,
            transformation,
        };
        [mono.into(), subpixel.into()]
    }

    #[test]
    fn clipped_text_matches_general_translation() {
        let viewport = sp(0., 0., 20., 20.);
        let viewports = Viewports {
            snapped: viewport,
            exact: viewport,
        };
        let delta = point(ScaledPixels(1.5), ScaledPixels(-3.25));
        for transformation in [
            TransformationMatrix::unit(),
            TransformationMatrix {
                rotation_scale: [[0., -1.], [1., 0.]],
                translation: [12., 5.],
            },
        ] {
            for (y, mask_x, in_layer) in [
                (-15., 2., false),
                (-0.75, 2., false),
                (0., 2., false),
                (12., 2., false),
                (12., 2., true),
                (12., 10., false),
                (23., 2., false),
                (23.25, 2., false),
                (40., 2., false),
            ] {
                let mut actual = Scene::default();
                let mut expected = Scene::default();
                if in_layer {
                    actual.push_layer(viewport);
                    expected.push_layer(viewport);
                }
                let bounds = sp(1., y, 4., 4.);
                let mask = sp(mask_x, -5., 15., 35.);
                for p in sprites(bounds, mask, transformation) {
                    insert_clipped(&mut actual, &p, delta, &viewports);
                    let mut moved = translate_primitive(&p, delta);
                    let mask = match &mut moved {
                        Primitive::MonochromeSprite(s) => &mut s.content_mask,
                        Primitive::SubpixelSprite(s) => &mut s.content_mask,
                        _ => unreachable!(),
                    };
                    mask.bounds = mask.bounds.intersect(&viewport);
                    expected.insert_primitive(moved);
                }
                if in_layer {
                    actual.pop_layer();
                    expected.pop_layer();
                }
                let text = |op: &PaintOperation| match op {
                    PaintOperation::Primitive(Primitive::MonochromeSprite(s)) => Some((0, s.order)),
                    PaintOperation::Primitive(Primitive::SubpixelSprite(s)) => Some((1, s.order)),
                    _ => None,
                };
                assert_eq!(actual.describe(), expected.describe());
                let transforms = |scene: &Scene| {
                    (
                        scene.monochrome_sprites.first().map(|s| s.transformation),
                        scene.subpixel_sprites.first().map(|s| s.transformation),
                    )
                };
                assert_eq!(transforms(&actual), transforms(&expected));
                assert!(
                    actual
                        .paint_operations
                        .iter()
                        .map(text)
                        .eq(expected.paint_operations.iter().map(text))
                );
            }
        }
    }

    #[test]
    fn nested_text_keeps_the_parent_order_across_disjoint_ranges() {
        let viewport = sp(0., 0., 20., 20.);
        let viewports = Viewports {
            snapped: viewport,
            exact: viewport,
        };
        let [mono, subpixel] = sprites(viewport, viewport, TransformationMatrix::unit());
        let delta = point(ScaledPixels(0.), ScaledPixels(-1.));
        let paint = |scene: &mut Scene| {
            scene.push_layer(viewport);
            insert_clipped(scene, &mono, delta, &viewports);
            scene.push_layer(viewport);
            scene.insert_primitive(crate::Quad {
                order: 99,
                ..quad(viewport)
            });
            insert_clipped(scene, &mono, delta, &viewports);
            scene.pop_layer();
            insert_clipped(scene, &subpixel, delta, &viewports);
            scene.pop_layer();
        };
        let mut scene = Scene::default();
        paint(&mut scene);
        scene.finish();
        assert_eq!(scene.monochrome_sprites.len(), 2);
        assert_eq!(scene.subpixel_sprites.len(), 1);
        let parent = scene.subpixel_sprites[0].order;
        let child = scene.quads[0].order;
        assert!(child > parent);
        assert_eq!(scene.monochrome_sprites[0].order, parent);
        assert_eq!(scene.monochrome_sprites[1].order, child);
        let mut recording = Scene::default();
        recording.fast_purpose = crate::fast::scene::ScenePurpose::RowRecording;
        recording.replay(0..scene.len(), &scene);
        assert!(recording.monochrome_sprites.is_empty());
        assert!(recording.subpixel_sprites.is_empty());
        assert!(recording.quads.is_empty());
        assert_eq!(recording.len(), scene.len());
        let mut direct = Scene::default();
        direct.fast_purpose = crate::fast::scene::ScenePurpose::RowRecording;
        paint(&mut direct);
        let orders = direct.paint_operations.iter().filter_map(|op| match op {
            PaintOperation::Primitive(Primitive::MonochromeSprite(sprite)) => Some(sprite.order),
            PaintOperation::Primitive(Primitive::SubpixelSprite(sprite)) => Some(sprite.order),
            PaintOperation::Primitive(Primitive::Quad(quad)) => Some(quad.order),
            _ => None,
        });
        assert!(orders.eq([99; 4]));

        for source in [&scene, &recording, &direct] {
            let mut frame = Scene::default();
            frame.replay(0..source.len(), source);
            frame.finish();
            assert_eq!(frame.describe(), scene.describe());
        }
    }
}
