// Modified by Longbridge for gpui-fast.
use super::{Layer, PaintOperation, Primitive, PrimitiveKind, Scene, TransformationMatrix};
use crate::{Bounds, Point, ScaledPixels};
use std::{iter::Peekable, ops::Range};

#[inline(always)]
pub(super) fn record(
    scene: &mut Scene,
    kind: PrimitiveKind,
    clipped_bounds: Bounds<ScaledPixels>,
) -> bool {
    if scene.fast_purpose == crate::fast::scene::ScenePurpose::RowRecording {
        return true;
    }
    if let Some(&layer) = scene.layer_stack.last()
        && let Some(layer) = scene.pending_layers.get_mut(layer)
    {
        layer.bounds = if layer.bounds.is_empty() {
            clipped_bounds
        } else {
            layer.bounds.union(&clipped_bounds)
        };
        let index = scene.paint_operations.len();
        layer.record_range(kind, index..index + 1);
        true
    } else {
        false
    }
}

impl Layer {
    #[inline]
    fn record_range(&mut self, kind: PrimitiveKind, indices: Range<usize>) {
        self.max_kind = self.max_kind.max(kind);
        self.max_shared_kind = self.max_shared_kind.min(kind.max_shared_kind());
        self.has_native_view |= kind == PrimitiveKind::NativeView;
        match self.primitives.last_mut() {
            Some(range) if range.end == indices.start => range.end = indices.end,
            _ => self.primitives.push(indices),
        }
    }
}

#[inline]
pub(super) fn push_layer_primitives(scene: &mut Scene, layer: Layer, order: super::DrawOrder) {
    for range in layer.primitives {
        let mut start = range.start;
        while start < range.end {
            let len = scene.paint_operations[start..range.end]
                .iter()
                .take_while(|op| {
                    matches!(
                        op,
                        PaintOperation::Primitive(Primitive::MonochromeSprite(_))
                    )
                })
                .count();
            if len == 0 {
                crate::fast::scene::push_layer_primitive(scene, start, order);
                start += 1;
                continue;
            }
            scene.monochrome_sprites.extend(
                scene.paint_operations[start..start + len]
                    .iter_mut()
                    .map(|op| {
                        let PaintOperation::Primitive(Primitive::MonochromeSprite(sprite)) = op
                        else {
                            unreachable!()
                        };
                        sprite.order = order;
                        *sprite
                    }),
            );
            start += len;
        }
    }
}

impl Scene {
    pub(crate) fn insert_text_run<'a>(
        &mut self,
        first: &Primitive,
        operations: &mut Peekable<impl Iterator<Item = &'a PaintOperation>>,
        delta: Point<ScaledPixels>,
        viewport: Bounds<ScaledPixels>,
    ) -> bool {
        let Some(&index) = self.layer_stack.last() else {
            return false;
        };
        if self.fast_purpose == crate::fast::scene::ScenePurpose::RowRecording {
            return false;
        }
        let Some(layer) = self.pending_layers.get_mut(index) else {
            return false;
        };
        let start = self.paint_operations.len();
        macro_rules! insert {
            ($kind:ident, $first:ident) => {{
                let source = $first.content_mask.bounds;
                let mut mask = source;
                mask.origin = mask.origin + delta;
                let mask = mask.intersect(&viewport);
                let mut current = $first;
                loop {
                    let mut bounds = current.bounds;
                    bounds.origin = bounds.origin + delta;
                    let clipped = bounds.intersect(&mask);
                    if !clipped.is_empty() {
                        layer.bounds = if layer.bounds.is_empty() {
                            clipped
                        } else {
                            layer.bounds.union(&clipped)
                        };
                        self.paint_operations.extend(std::iter::once_with(|| {
                            let mut sprite = *current;
                            sprite.bounds = bounds;
                            sprite.content_mask.bounds = mask;
                            PaintOperation::Primitive(Primitive::$kind(sprite))
                        }));
                    }
                    let Some(PaintOperation::Primitive(Primitive::$kind(next))) =
                        operations.peek().copied()
                    else {
                        break;
                    };
                    if next.content_mask.bounds != source
                        || next.transformation != TransformationMatrix::unit()
                    {
                        break;
                    }
                    current = next;
                    operations.next();
                }
            }};
        }
        match first {
            Primitive::MonochromeSprite(sprite)
                if sprite.transformation == TransformationMatrix::unit() =>
            {
                insert!(MonochromeSprite, sprite)
            }
            Primitive::SubpixelSprite(sprite)
                if sprite.transformation == TransformationMatrix::unit() =>
            {
                insert!(SubpixelSprite, sprite)
            }
            _ => return false,
        }
        let end = self.paint_operations.len();
        if end != start {
            layer.record_range(first.kind(), start..end);
        }
        true
    }

    #[inline]
    pub(crate) fn insert_layer_text(
        &mut self,
        sprite: impl Into<Primitive>,
        bounds: Bounds<ScaledPixels>,
        mask: Bounds<ScaledPixels>,
    ) {
        let clipped = bounds.intersect(&mask);
        if clipped.is_empty() {
            return;
        }
        let primitive = sprite.into();
        debug_assert!(
            matches!(
                primitive,
                Primitive::MonochromeSprite(_) | Primitive::SubpixelSprite(_)
            ) && primitive.transformation() == super::TransformationMatrix::unit()
        );
        if record(self, primitive.kind(), clipped) {
            self.paint_operations
                .push(PaintOperation::Primitive(primitive));
        } else {
            self.try_insert_primitive(primitive);
        }
    }
}
