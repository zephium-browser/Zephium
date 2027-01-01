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
    /// It is drawn somewhere else just now, on its way to here or from here.
    Away,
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
/// No text can be read in a place this small, and a photo in bands says less
/// than most of it. One of a phone would lose too much.
const SMALL: f32 = 110.;
const SMALL_LOSS: f32 = 0.46;
/// Edges that differ no more than this are the ground of what is shown.
const EVEN: u8 = 14;
const WHITE: u8 = 240;
/// How much of such a tone is seen beside a photo that ends in it. The rest
/// is what the picture lies on.
const HINT: f32 = 0.35;

/// The tone where the uncovered bands meet the picture (BGRA pixels), and
/// whether the picture goes on in it without a seam.
fn edge(image: &RenderImage, w: usize, h: usize, wide: bool) -> Option<(gpui::Rgba, bool)> {
    let bytes = image.as_bytes(0)?;
    let mut all: Vec<[u8; 3]> = Vec::with_capacity(18);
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
            if p[3] > 127 {
                all.push([p[0], p[1], p[2]]);
            }
        }
    }
    // What reaches the edge here and there does not change the ground.
    all.sort_unstable_by_key(|p| p.iter().map(|c| u32::from(*c)).sum::<u32>());
    let tone = *all.get(all.len() / 2)?;
    let near = |p: &&[u8; 3]| (0..3).all(|k| p[k].abs_diff(tone[k]) <= EVEN);
    // A thing on white may reach past its edges. Of a photo a sky is no
    // ground.
    let most = match tone.iter().all(|c| *c >= WHITE) {
        true => all.len() / 2,
        false => all.len() * 8 / 9,
    };
    let even = all.iter().filter(near).count() >= most;
    let [b, g, r] = tone.map(|c| f32::from(c) / 255.);
    Some((gpui::Rgba { r, g, b, a: 1. }, even))
}

/// Fills its place. What is lost of a whole page is what stands far down on it.
fn cover(
    image: Arc<RenderImage>,
    corner: Pixels,
    small: Pixels,
    page: bool,
    fills: bool,
    most: f32,
) -> impl IntoElement {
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
            let loss = 1. - x.min(y) / x.max(y);
            let mut fit = !page && loss > most;
            let ground = fit.then(|| edge(&image, w as usize, h as usize, x < y));
            if let Some((tone, even)) = ground.flatten() {
                let is_small = place.size.width.max(place.size.height) <= small;
                fit = even || !fills && (!is_small || loss > SMALL_LOSS);
                if fit {
                    let tone = Hsla::from(tone);
                    let tone = if even { tone } else { tone.opacity(HINT) };
                    window.paint_quad(gpui::fill(place, tone).corner_radii(corner));
                }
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
            // On its own ground it ends without a corner of its own.
            let is_wide = over.width.max(over.height) * 0.5 >= corner;
            let corner = if fit && is_wide { px(0.) } else { corner };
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

impl Pane {
    /// It fills its place, whatever it loses, unless its ground does.
    pub fn filled(self) -> Filled {
        Filled(self, LOSS)
    }

    /// The same, but what stands on an even ground loses hardly anything of
    /// itself. A thin band beside it would look like a frame.
    pub fn whole(self) -> Filled {
        Filled(self, 0.12)
    }

    fn drawn(self, fills: bool, most: f32, look: &crate::tokens::Look) -> gpui::Div {
        let corner = self.scale.of(self.corner);
        let place = div()
            .relative()
            .size_full()
            .flex_none()
            .rounded(corner)
            .overflow_hidden();
        match self.still {
            Still::None | Still::Away => place,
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
                    None => {
                        let small = self.scale.of(px(SMALL));
                        cover(image, corner, small, false, fills, most).into_any_element()
                    }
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
                    .child(edge_layer(corner, pane_edge(look)))
            }
        }
    }
}

impl RenderOnce for Pane {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(false, LOSS, &cx.look())
    }
}

/// A photo in a place of another shape.
#[derive(IntoElement)]
pub struct Filled(Pane, f32);

impl RenderOnce for Filled {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.drawn(true, self.1, &cx.look())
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
            .child(cover(self.image, self.corner, px(0.), true, false, LOSS))
            .child(edge_layer(self.corner, pane_edge(&look)))
    }
}
