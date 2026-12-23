//! Corners worked out pixel by pixel and kept, so drawing one costs no more
//! than drawing a small picture.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Hsla, RenderImage, Rgba};
use image::{Frame, RgbaImage};

use crate::material::Edge;

/// A quarter of a circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    /// In device pixels.
    pub radius: u16,
    /// Counted clockwise from the lower right.
    pub quarter: u8,
    /// The material lies outside the circle.
    pub hollow: bool,
}

impl Turn {
    /// The way from the centre into the quarter.
    pub fn way(self) -> (f32, f32) {
        match self.quarter {
            0 => (1., 1.),
            1 => (-1., 1.),
            2 => (-1., -1.),
            _ => (1., -1.),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Edge {
        turn: Turn,
        width: u32,
        edge: [u32; 4],
        /// The light left where it meets its two sides.
        ends: [u32; 2],
    },
    Fill {
        turn: Turn,
        tone: u32,
    },
    Branch {
        bend: u16,
        width: u32,
        inks: [u32; 2],
    },
}

/// More than a window ever shows at once. Past it the corners are worked out
/// anew, which takes less than a frame.
const KEPT: usize = 2048;

thread_local! {
    static CORNERS: RefCell<HashMap<Key, Arc<RenderImage>>> = RefCell::default();
}

fn kept(key: Key, draw: impl FnOnce() -> Arc<RenderImage>) -> Arc<RenderImage> {
    CORNERS.with_borrow_mut(|corners| {
        if corners.len() > KEPT {
            corners.clear();
        }
        corners.entry(key).or_insert_with(draw).clone()
    })
}

/// Draws a square around a quarter turn. `color` gets the way from the centre
/// and the distance to it, and gives a colour whose alpha already counts how
/// much of the pixel is covered.
fn draw(turn: Turn, side: u32, color: impl Fn((f32, f32), f32) -> Rgba) -> Arc<RenderImage> {
    let (sx, sy) = turn.way();
    let mut picture = RgbaImage::new(side, side);
    for (px, py, pixel) in picture.enumerate_pixels_mut() {
        let from_centre = |at: u32, way: f32| {
            let steps = if way > 0. { at } else { side - 1 - at };
            (steps as f32 + 0.5) * way
        };
        let (x, y) = (from_centre(px, sx), from_centre(py, sy));
        let away = x.hypot(y);
        let c = color((x / away, y / away), away);
        let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        // The renderer takes blue first.
        pixel.0 = [byte(c.b), byte(c.g), byte(c.r), byte(c.a)];
    }
    Arc::new(RenderImage::new(vec![Frame::new(picture)]))
}

/// How much of a pixel `away` from the centre lies inside `radius`.
fn inside(radius: f32, away: f32) -> f32 {
    (radius - away + 0.5).clamp(0., 1.)
}

/// The lit edge around a quarter turn, `width` device pixels wide, just
/// inside the material. `ends` is the light left at its level end and at its
/// upright one.
pub fn edge(turn: Turn, width: f32, edge: &Edge, ends: (f32, f32)) -> Arc<RenderImage> {
    let key = Key::Edge {
        turn,
        width: width.to_bits(),
        edge: edge.key(),
        ends: [ends.0.to_bits(), ends.1.to_bits()],
    };
    kept(key, || {
        let (r, w) = (f32::from(turn.radius), width);
        let (outer, inner, sign) = if turn.hollow {
            (r + w, r, -1.)
        } else {
            (r, r - w, 1.)
        };
        draw(turn, outer.ceil() as u32, |(x, y), away| {
            // From the level side, where the way is straight up or down, round
            // to the upright one.
            let round = y.abs().atan2(x.abs()) / std::f32::consts::FRAC_PI_2;
            let left = ends.1 + (ends.0 - ends.1) * round;
            let mut c = Rgba::from(edge.towards((x * sign, y * sign), left));
            c.a *= inside(outer, away) - inside(inner, away);
            c
        })
    })
}

/// The material left between a quarter turn and its square, or the quarter
/// itself.
pub fn fill(turn: Turn, tone: Hsla) -> Arc<RenderImage> {
    let tone = Rgba::from(tone);
    let key = Key::Fill {
        turn,
        tone: tone.into(),
    };
    kept(key, || {
        let r = f32::from(turn.radius);
        draw(turn, u32::from(turn.radius), |_, away| {
            let within = inside(r, away);
            Rgba {
                a: tone.a * if turn.hollow { 1. - within } else { within },
                ..tone
            }
        })
    })
}

/// Where a branch leaves its stem toward the lower right. The stem runs down
/// at the left side, only as far as it is needed below. Both are one drawing,
/// so where they part nothing is laid over the other.
pub fn branch(bend: u16, width: f32, branch: Hsla, below: Option<Hsla>) -> Arc<RenderImage> {
    let ink = Rgba::from(branch);
    let stem = below.map(Rgba::from);
    let key = Key::Branch {
        bend,
        width: width.to_bits(),
        inks: [ink.into(), stem.map_or(0, u32::from)],
    };
    kept(key, || {
        let (r, half) = (f32::from(bend), width / 2.);
        let side = (r + width).ceil() as u32;
        // The line the branch ends in starts on a whole pixel.
        let sunk = half - half.floor();
        let mut picture = RgbaImage::new(side, side);
        for (px, py, pixel) in picture.enumerate_pixels_mut() {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let away = (x - half - r).hypot((y - sunk).max(0.));
            let at = if x > half + r {
                (y - r - sunk).abs()
            } else {
                (away - r).abs()
            };
            let on = (half - at + 0.5).clamp(0., 1.) * ink.a;
            let down = stem.map_or(0., |s| (width - x + 0.5).clamp(0., 1.) * s.a);
            let c = match stem {
                Some(stem) if down > on => Rgba { a: down, ..stem },
                _ => Rgba { a: on, ..ink },
            };
            let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
            pixel.0 = [byte(c.b), byte(c.g), byte(c.r), byte(c.a)];
        }
        Arc::new(RenderImage::new(vec![Frame::new(picture)]))
    })
}
