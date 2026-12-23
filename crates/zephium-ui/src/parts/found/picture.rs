//! Pictures on the map, which are never a grey box: until one is there its
//! place is a calm tone, and one that never comes leaves no place behind.

use std::sync::Arc;

use gpui::{
    canvas, div, img, point, px, size, App, Bounds, Hsla, IntoElement, ObjectFit, ParentElement,
    Pixels, RenderImage, RenderOnce, Styled, StyledImage as _, Window,
};

use super::Scale;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::tokens::ActiveLook;

/// A picture on its way.
#[derive(Clone, Default)]
pub enum Still {
    /// There is none, so nothing keeps a place for it.
    #[default]
    None,
    Coming,
    Ready {
        image: Arc<RenderImage>,
        /// The tone around a thing photographed alone. It is shown whole on it.
        ground: Option<Hsla>,
        /// How far it has come in, from 0 to 1.
        seen: f32,
    },
}

impl Still {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// What a mark that has no ground of its own is seen on.
pub fn ground_for(dark_mark: bool) -> Hsla {
    if dark_mark {
        gpui::white().blend(gpui::black().opacity(0.03))
    } else {
        gpui::black().blend(gpui::white().opacity(0.1))
    }
}

/// How much of what a tall picture loses is lost above: faces are up there.
const ABOVE: f32 = 0.15;
/// The most a picture loses to fill its place. A share card in a place that
/// is much narrower or higher stays whole, for its text would be cut.
const LOSS: f32 = 0.28;

/// Sample the opposing edges that meet the uncovered bands (BGRA pixels).
fn edge(image: &RenderImage, w: usize, h: usize, wide: bool) -> Option<gpui::Rgba> {
    let bytes = image.as_bytes(0)?;
    let mut sum = [0u32; 3];
    let mut weight = 0;
    for i in 0..=8 {
        let x = i * (w - 1) / 8;
        let y = i * (h - 1) / 8;
        let samples = if wide {
            [x, (h - 1) * w + x]
        } else {
            [y * w, (y + 1) * w - 1]
        };
        for index in samples {
            let p = bytes.get(index * 4..index * 4 + 4)?;
            let alpha = u32::from(p[3]);
            weight += alpha;
            for k in 0..3 {
                sum[k] += u32::from(p[k]) * alpha;
            }
        }
    }
    let [b, g, r] = sum.map(|v| v as f32 / weight.max(1) as f32 / 255.);
    (weight > 0).then_some(gpui::Rgba { r, g, b, a: 1. })
}

/// Fills its place. What is lost of a whole page is what stands far down on it.
fn cover(image: Arc<RenderImage>, corner: Pixels, page: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |place, _, window, _| {
            let real = image.size(0);
            let (w, h) = (real.width.0 as f32, real.height.0 as f32);
            if w < 1. || h < 1. {
                return;
            }
            let x = f32::from(place.size.width) / w;
            let y = f32::from(place.size.height) / h;
            let fit = !page && x.min(y) < x.max(y) * (1. - LOSS);
            if fit && let Some(color) = edge(&image, w as usize, h as usize, x < y) {
                window.paint_quad(gpui::fill(place, color).corner_radii(corner));
            }
            let by = if fit { x.min(y) } else { x.max(y) };
            let whole = size(px(w * by), px(h * by));
            let over = place.size - whole;
            let above = match (page, !fit && h >= w) {
                (true, _) => 0.,
                (_, true) => ABOVE,
                _ => 0.5,
            };
            let from = point(over.width * 0.5, over.height * above);
            let bounds = Bounds::new(place.origin + from, whole);
            // A picture the window cannot hold now is tried again when drawn.
            let _ = window.paint_image(place, bounds, corner.into(), image, 0, false);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A picture in a place of its own size.
#[derive(IntoElement)]
pub struct Pane {
    pub still: Still,
    pub corner: Pixels,
    pub scale: Scale,
}

impl RenderOnce for Pane {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = self.scale.of(self.corner);
        let place = div()
            .relative()
            .size_full()
            .flex_none()
            .rounded(corner)
            .overflow_hidden();
        match self.still {
            Still::None => place,
            Still::Coming => place.bg(look.ink.primary.opacity(0.035)),
            Still::Ready {
                image,
                ground,
                seen,
            } => {
                let shown = match ground {
                    Some(_) => img(image)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(corner)
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => cover(image, corner, false).into_any_element(),
                };
                place
                    .bg(look.ink.primary.opacity(0.035))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .rounded(corner)
                            .opacity(seen)
                            .bg(ground.unwrap_or(gpui::transparent_black()))
                            .child(shown),
                    )
                    .child(edge_layer(corner, pane_edge(&look)))
            }
        }
    }
}

/// A picture of a whole page, seen from its top.
#[derive(IntoElement)]
pub struct Top {
    pub image: Arc<RenderImage>,
    pub corner: Pixels,
}

impl RenderOnce for Top {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .relative()
            .size_full()
            .child(cover(self.image, self.corner, true))
            .child(edge_layer(self.corner, pane_edge(&look)))
    }
}
