//! The material: one sheet, one light. A shape is seen by its edge, and the
//! edge is lit by the way it faces.
//!
//! Lit is the usual case: buttons, chips, app tiles, fields, cards, menus and
//! the piece that slides in a track. Quiet, one flat tone without an edge, is
//! for what is chosen or pointed at in a list. Ink is for the one main action
//! in a place.
//!
//! The light falls on one corner, so it fades two ways: around a corner with
//! `normal · light`, and along a side as that side leaves the corner that
//! catches it. A side is one thin fill; a corner is worked out once for its
//! radius and light, pixel by pixel, and kept as a small picture. An edge is
//! then four fills and four pictures, whatever its size.

#[cfg(windows)]
pub mod acrylic;
mod corners;

use gpui::{
    canvas, linear_color_stop, linear_gradient, point, px, App, Background, Bounds, Div, Hsla,
    IntoElement, ParentElement, Pixels, Styled, Window,
};

use crate::tokens::{glint, line, EdgeStrength, Look};
use corners::Turn;

/// Whether a thing stands out of its panel, lies in it, or is pushed into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relief {
    Raised,
    /// A sheet of the window's own material: only the light on it is seen.
    Sheet,
    Level,
    Sunken,
    /// The field, hanging in the canvas.
    Field,
}

/// How long the edge is. Long edges are quieter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Control,
    Panel,
    Window,
}

/// An edge ready to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    near: Hsla,
    far: Hsla,
    base: Hsla,
    width: Pixels,
    light: f32,
    /// What is left of the light at the end of a very long side.
    fall: f32,
}

impl Look {
    pub fn edge(&self, relief: Relief, reach: Reach) -> Edge {
        let e = &self.edge;
        let gain = match reach {
            Reach::Control => 1.,
            Reach::Panel => e.panel_gain,
            Reach::Window => e.window_gain,
        };
        let strength = match relief {
            Relief::Raised => e.raised,
            Relief::Sheet => e.sheet,
            Relief::Level => e.level,
            Relief::Sunken => e.sunken,
            Relief::Field => e.field,
        };
        self.edge_of(strength).gain(gain)
    }

    /// The edge of the main button, whose fill is ink and not the panel.
    pub fn main_edge(&self) -> Edge {
        Edge {
            near: gpui::white().opacity(self.main_edge.near),
            ..self.edge_of(self.main_edge)
        }
    }

    fn edge_of(&self, strength: EdgeStrength) -> Edge {
        Edge {
            near: self.edge.near_ink.opacity(strength.near),
            far: self.edge.far_ink.opacity(strength.far),
            base: self.edge.base_ink.opacity(strength.base),
            width: line::edge(),
            light: glint::REST,
            fall: glint::fall(),
        }
    }
}

/// The colour `part` of the way from one to the other. What can't be seen
/// has no colour of its own to bring.
pub fn mix(from: Hsla, to: Hsla, part: f32) -> Hsla {
    let (a, b) = (gpui::Rgba::from(from), gpui::Rgba::from(to));
    let of = |a: f32, b: f32| a + (b - a) * part;
    let alpha = of(a.a, b.a);
    if alpha <= 0. {
        return gpui::transparent_black();
    }
    let seen = |x: f32, y: f32| of(x * a.a, y * b.a) / alpha;
    gpui::Rgba {
        r: seen(a.r, b.r),
        g: seen(a.g, b.g),
        b: seen(a.b, b.b),
        a: alpha,
    }
    .into()
}

impl Edge {
    /// The edge `part` of the way to another of the same width.
    pub fn toward(self, to: Self, part: f32) -> Self {
        Self {
            near: mix(self.near, to.near, part),
            far: mix(self.far, to.far, part),
            base: mix(self.base, to.base, part),
            ..self
        }
    }

    /// Brighter or quieter, everywhere alike.
    pub fn gain(mut self, gain: f32) -> Self {
        let more = |c: Hsla| Hsla {
            a: (c.a * gain).min(1.),
            ..c
        };
        self.near = more(self.near);
        self.far = more(self.far);
        self.base = more(self.base);
        self
    }

    /// Closed all the way round in one colour: focused, chosen or wrong.
    pub fn closed(color: Hsla, width: Pixels) -> Self {
        Self {
            near: gpui::transparent_black(),
            far: gpui::transparent_black(),
            base: color,
            width,
            light: glint::REST,
            fall: 1.,
        }
    }

    /// Turns the light by `angle` from where it rests.
    pub fn turned(mut self, angle: f32) -> Self {
        self.light += angle;
        self
    }

    /// One colour all the way round.
    fn is_even(&self) -> bool {
        self.near.a == 0. && self.far.a == 0.
    }

    /// What tells its corners from those of another edge.
    pub fn key(&self) -> [u32; 4] {
        let packed = |c: Hsla| u32::from(gpui::Rgba::from(c));
        [
            packed(self.near),
            packed(self.far),
            packed(self.base),
            self.light.to_bits(),
        ]
    }

    /// The edge with its light on one of the steps corners are kept for.
    fn steady(mut self) -> Self {
        let step = std::f32::consts::TAU / glint::STEPS;
        self.light = ((self.light - glint::REST) / step).round() * step + glint::REST;
        self
    }

    /// The colour where the edge faces `(x, y)`, a direction of length one,
    /// with `part` of the light left there.
    pub fn towards(&self, (x, y): Way, part: f32) -> Hsla {
        let facing = x * self.light.cos() + y * self.light.sin();
        let lit = if facing > 0. { self.near } else { self.far };
        over(lit.opacity(facing.abs() * part), self.base)
    }

    /// How much of the light is left where a side of `length` meets the corner
    /// that points to `(x, y)`. All of it at the corner the light falls on, and
    /// less the further a side has run from there.
    fn left_at(&self, (x, y): Way, length: Pixels) -> f32 {
        let facing = x * self.light.cos() + y * self.light.sin();
        let facing = facing.abs() / x.hypot(y).max(f32::EPSILON);
        let run = length / (length + glint::fall_by());
        let far = 1. - (1. - self.fall) * run;
        let left = far + (1. - far) * facing;
        // In steps no eye sees, so that few corners have to be kept.
        (left * LEFT_STEPS).round() / LEFT_STEPS
    }
}

/// How finely the light left at a corner is told apart.
const LEFT_STEPS: f32 = 48.;

/// `top` laid over `under`, as one colour.
fn over(top: Hsla, under: Hsla) -> Hsla {
    if under.a <= 0. {
        return top;
    }
    let (t, u) = (gpui::Rgba::from(top), gpui::Rgba::from(under));
    let a = t.a + u.a * (1. - t.a);
    if a <= 0. {
        return top;
    }
    let mix = |t_c: f32, u_c: f32| (t_c * t.a + u_c * u.a * (1. - t.a)) / a;
    gpui::Rgba {
        r: mix(t.r, u.r),
        g: mix(t.g, u.g),
        b: mix(t.b, u.b),
        a,
    }
    .into()
}

/// A direction in device pixels.
pub type Way = (f32, f32);

const RIGHT: Way = (1., 0.);
const DOWN: Way = (0., 1.);
const LEFT: Way = (-1., 0.);
const UP: Way = (0., -1.);

/// One part of an outline, in whole device pixels.
#[derive(Clone, Copy, Debug)]
enum Piece {
    /// A straight run from `(x0, y0)` to `(x1, y1)`, the line the material
    /// ends at; `out` points away from the material.
    Side {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        out: Way,
    },
    Turn {
        x: f32,
        y: f32,
        turn: Turn,
    },
}

/// The line around a piece of material.
#[derive(Clone, Copy, Debug)]
pub enum Outline {
    Rounded(Bounds<Pixels>, Pixels),
    /// The edge of the window's material where a canvas is cut into it and
    /// the field hangs into the canvas from the top: one unbroken line.
    Cut(CanvasCut),
    Sheet(Sheet),
}

/// The sidebar: a sheet of the window's own material that goes around the
/// window's buttons in its upper left corner, as the canvas does while the
/// sheet is away. Its right side comes and goes, the corner never moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    /// Where the window's buttons end, across and down.
    pub corner: Option<gpui::Point<Pixels>>,
    /// How round the tip of that corner is.
    pub tip: Pixels,
}

/// The same in device pixels.
#[derive(Clone, Copy)]
struct Folds {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    /// Where the corner ends, once the sheet reaches past it.
    corner: Option<(f32, f32)>,
    /// How round it is at its upper right end, its other ends and the tip.
    end: f32,
    round: f32,
    tip: f32,
}

impl Sheet {
    fn folds(&self, grid: Grid) -> Option<Folds> {
        let b = self.bounds;
        let (x0, y0) = (grid.to(b.left()), grid.to(b.top()));
        let (x1, y1) = (grid.to(b.right()), grid.to(b.bottom()));
        if x1 - x0 < 2. || y1 - y0 < 2. {
            return None;
        }
        let round = grid
            .to(self.radius)
            .min(((x1 - x0).min(y1 - y0) / 2.).floor());
        let whole = Folds {
            x0,
            y0,
            x1,
            y1,
            corner: None,
            end: round,
            round,
            tip: 0.,
        };
        let Some((cx, cy)) = self.corner.map(|c| (grid.to(c.x), grid.to(c.y))) else {
            return Some(whole);
        };
        if cx <= x0 {
            return Some(whole);
        }
        let past = x1 - cx;
        if past < 1. {
            // It comes from under the corner, and turns up behind it.
            let end = (round * (-past / (round * 2.).max(1.)).min(1.)).floor();
            return Some(Folds {
                y0: cy,
                end,
                ..whole
            });
        }
        let end = round.min((past / 2.).floor());
        Some(Folds {
            corner: Some((cx, cy)),
            end,
            tip: (grid.to(self.tip) * (past / (round * 2.).max(1.)).min(1.)).floor(),
            ..whole
        })
    }

    /// Opens the corner it goes around again, where what lies on the sheet
    /// passed over it on its way.
    pub fn open_corner(&self, frame: &Frame, window: &mut Window) {
        let grid = Grid::of(window);
        let (Some(f), Some(corner)) = (self.folds(grid), self.corner) else {
            return;
        };
        let y0 = grid.to(self.bounds.top());
        let end = grid.to(corner.x).min(f.x1);
        let radii = gpui::Corners {
            bottom_right: px(f.tip / grid.0),
            ..gpui::Corners::default()
        };
        frame.open(
            9,
            grid.bounds(f.x0, y0, end, grid.to(corner.y)),
            radii,
            window,
        );
    }

    /// Fills it. Its parts never overlap, so `tone` may be seen through.
    pub fn fill(&self, tone: Hsla, window: &mut Window) {
        let grid = Grid::of(window);
        let Some(f) = self.folds(grid) else {
            return;
        };
        let round = |v: f32| px(v / grid.0);
        let low = gpui::Corners {
            top_left: round(f.round),
            top_right: round(if f.corner.is_some() { 0. } else { f.end }),
            bottom_right: round(f.round),
            bottom_left: round(f.round),
        };
        let top = f.corner.map_or(f.y0, |(_, cy)| cy);
        let body = grid.bounds(f.x0, top, f.x1, f.y1);
        window.paint_quad(gpui::fill(body, tone).corner_radii(low));
        if let Some((cx, cy)) = f.corner {
            let head = grid.bounds(cx, f.y0, f.x1, cy);
            window.paint_quad(gpui::fill(head, tone).corner_radii(gpui::Corners {
                top_left: round(f.end),
                top_right: round(f.end),
                ..gpui::Corners::default()
            }));
            hollow(cx - f.tip, cy - f.tip, f.tip, 0, tone, grid, window);
        }
    }
}

/// Rounds lengths to the pixels of the screen.
#[derive(Clone, Copy)]
struct Grid(f32);

impl Grid {
    fn of(window: &Window) -> Self {
        Self(window.scale_factor())
    }
    fn to(self, v: Pixels) -> f32 {
        (f32::from(v) * self.0).round()
    }
    /// The width of a line. It may end inside a pixel, which is then drawn
    /// in part.
    fn thin(self, v: Pixels) -> f32 {
        (f32::from(v) * self.0).max(1.)
    }
    /// The same in whole pixels.
    fn whole(self, v: Pixels) -> f32 {
        self.thin(v).floor()
    }
    fn bounds(self, x0: f32, y0: f32, x1: f32, y1: f32) -> Bounds<Pixels> {
        let at = |v: f32| px(v / self.0);
        Bounds::from_corners(
            point(at(x0.min(x1)), at(y0.min(y1))),
            point(at(x0.max(x1)), at(y0.max(y1))),
        )
    }
}

fn side(x0: f32, y0: f32, x1: f32, y1: f32, out: Way) -> Piece {
    Piece::Side {
        x0,
        y0,
        x1,
        y1,
        out,
    }
}

fn turn(x: f32, y: f32, radius: f32, quarter: u8, hollow: bool) -> Piece {
    Piece::Turn {
        x,
        y,
        turn: Turn {
            radius: radius as u16,
            quarter,
            hollow,
        },
    }
}

impl Outline {
    pub fn rounded(bounds: Bounds<Pixels>, radius: Pixels) -> Self {
        Self::Rounded(bounds, radius)
    }

    /// Calls `each` with every part, in device pixels.
    fn pieces(&self, grid: Grid, mut each: impl FnMut(Piece)) {
        match self {
            Self::Rounded(bounds, radius) => {
                let (x0, y0) = (grid.to(bounds.left()), grid.to(bounds.top()));
                let (x1, y1) = (grid.to(bounds.right()), grid.to(bounds.bottom()));
                let r = grid.to(*radius).min(((x1 - x0).min(y1 - y0) / 2.).floor());
                if r < 1. {
                    return;
                }
                each(side(x0 + r, y0, x1 - r, y0, UP));
                each(side(x0 + r, y1, x1 - r, y1, DOWN));
                each(side(x0, y0 + r, x0, y1 - r, LEFT));
                each(side(x1, y0 + r, x1, y1 - r, RIGHT));
                each(turn(x1 - r, y1 - r, r, 0, false));
                each(turn(x0 + r, y1 - r, r, 1, false));
                each(turn(x0 + r, y0 + r, r, 2, false));
                each(turn(x1 - r, y0 + r, r, 3, false));
            }
            Self::Sheet(sheet) => {
                let Some(f) = sheet.folds(grid) else {
                    return;
                };
                let Folds {
                    x0,
                    y0,
                    x1,
                    y1,
                    end,
                    round: r,
                    tip,
                    ..
                } = f;
                each(side(x0 + r, y1, x1 - r, y1, DOWN));
                each(side(x1, y0 + end, x1, y1 - r, RIGHT));
                each(turn(x1 - r, y1 - r, r, 0, false));
                each(turn(x0 + r, y1 - r, r, 1, false));
                each(turn(x1 - end, y0 + end, end, 3, false));
                let top = f.corner.map_or(y0, |(_, cy)| cy);
                each(side(x0, top + r, x0, y1 - r, LEFT));
                each(turn(x0 + r, top + r, r, 2, false));
                if let Some((cx, cy)) = f.corner {
                    each(side(x0 + r, cy, cx - tip, cy, UP));
                    each(turn(cx - tip, cy - tip, tip, 0, true));
                    each(side(cx, y0 + end, cx, cy - tip, LEFT));
                    each(turn(cx + end, y0 + end, end, 2, false));
                    each(side(cx + end, y0, x1 - end, y0, UP));
                } else {
                    each(side(x0 + r, y0, x1 - end, y0, UP));
                }
            }
            Self::Cut(cut) => {
                let w = &cut.well;
                let (x0, y0) = (grid.to(w.left()), grid.to(w.top()));
                let (x1, y1) = (grid.to(w.right()), grid.to(w.bottom()));
                let r = grid.to(cut.radius);
                let (a, b) = (grid.to(cut.field_left), grid.to(cut.field_right));
                let s = grid.to(cut.shoulder);
                let fr = grid.to(cut.field_radius);
                let yb = grid.to(cut.field_bottom);
                let (left, right) = (cut.left_corner(grid), cut.right_corner(grid));
                let yc = grid.to(cut.corner_bottom);
                // The material lies outside the well, so its outward side
                // points in.
                each(side(
                    left.map_or(x0 + r, |c| c.end + s),
                    y0,
                    a - s,
                    y0,
                    DOWN,
                ));
                each(side(
                    b + s,
                    y0,
                    right.map_or(x1 - r, |c| c.end - s),
                    y0,
                    DOWN,
                ));
                if let Some(c) = left {
                    each(side(x0 + c.inner, yc, c.end - c.outer, yc, DOWN));
                    each(side(c.end, y0 + s, c.end, yc - c.outer, RIGHT));
                    each(turn(c.end - c.outer, yc - c.outer, c.outer, 0, false));
                    each(turn(c.end + s, y0 + s, s, 2, true));
                    each(turn(x0 + c.inner, yc + c.inner, c.inner, 2, true));
                } else {
                    each(turn(x0 + r, y0 + r, r, 2, true));
                }
                if let Some(c) = right {
                    each(side(c.end + c.outer, yc, x1 - c.inner, yc, DOWN));
                    each(side(c.end, y0 + s, c.end, yc - c.outer, LEFT));
                    each(turn(c.end + c.outer, yc - c.outer, c.outer, 1, false));
                    each(turn(c.end - s, y0 + s, s, 3, true));
                    each(turn(x1 - c.inner, yc + c.inner, c.inner, 3, true));
                } else {
                    each(turn(x1 - r, y0 + r, r, 3, true));
                }
                let near = left.map_or(y0 + r, |c| yc + c.inner);
                let far = right.map_or(y0 + r, |c| yc + c.inner);
                each(side(x1, far, x1, y1 - r, LEFT));
                each(side(x0 + r, y1, x1 - r, y1, UP));
                each(side(x0, near, x0, y1 - r, RIGHT));
                each(side(a, y0 + s, a, yb - fr, LEFT));
                if let Some(h) = cut.hung(grid) {
                    let (l, r, y) = (h.left, h.right, h.bottom);
                    each(side(a + fr, yb, l - h.turn, yb, DOWN));
                    each(side(r + h.turn, yb, b - fr, yb, DOWN));
                    each(turn(l - h.turn, yb + h.turn, h.turn, 3, true));
                    each(turn(r + h.turn, yb + h.turn, h.turn, 2, true));
                    each(side(l, yb + h.turn, l, y - h.radius, LEFT));
                    each(side(r, yb + h.turn, r, y - h.radius, RIGHT));
                    each(turn(l + h.radius, y - h.radius, h.radius, 1, false));
                    each(turn(r - h.radius, y - h.radius, h.radius, 0, false));
                    each(side(l + h.radius, y, r - h.radius, y, DOWN));
                } else {
                    each(side(a + fr, yb, b - fr, yb, DOWN));
                }
                each(side(b, y0 + s, b, yb - fr, RIGHT));
                each(turn(x1 - r, y1 - r, r, 0, true));
                each(turn(x0 + r, y1 - r, r, 1, true));
                each(turn(a - s, y0 + s, s, 3, true));
                each(turn(b + s, y0 + s, s, 2, true));
                each(turn(a + fr, yb - fr, fr, 1, false));
                each(turn(b - fr, yb - fr, fr, 0, false));
            }
        }
    }

    /// Draws the edge just inside the material.
    pub fn paint(&self, edge: &Edge, window: &mut Window) {
        let grid = Grid::of(window);
        if let (Self::Rounded(bounds, radius), true) = (self, edge.is_even()) {
            window.paint_quad(
                gpui::outline(*bounds, edge.base, gpui::BorderStyle::Solid)
                    .corner_radii(*radius)
                    .border_widths(edge.width),
            );
            return;
        }
        let w = grid.thin(edge.width);
        let mut edge = edge.steady();
        if !matches!(self, Self::Rounded(..)) {
            // It winds in and out, so no corner of it is the lit one.
            edge.fall = 1.;
        }
        let straight = self.straight(grid);
        // The parts never overlap, so they share one place in the drawing
        // order; finding one for each would cost more than drawing them.
        window.paint_layer(self.bounds().dilate(edge.width), |window| {
            self.pieces(grid, |piece| match piece {
                Piece::Side {
                    x0,
                    y0,
                    x1,
                    y1,
                    out,
                } => {
                    // The corners it runs between.
                    let along = if out.0 == 0. { (1., 0.) } else { (0., 1.) };
                    let length = px((x1 - x0).max(y1 - y0) / grid.0);
                    let first = edge.left_at((out.0 - along.0, out.1 - along.1), length);
                    let last = edge.left_at((out.0 + along.0, out.1 + along.1), length);
                    let (first, last) = (edge.towards(out, first), edge.towards(out, last));
                    if first.a.max(last.a) > 0. && (x1 > x0 || y1 > y0) {
                        let turn = if out.0 == 0. { 90. } else { 180. };
                        let fade = |part: f32| {
                            linear_gradient(
                                turn,
                                linear_color_stop(first.opacity(part), 0.),
                                linear_color_stop(last.opacity(part), 1.),
                            )
                        };
                        let mut strip = |from: f32, to: f32, color: Background| {
                            let (a, b) = (from * out.0, from * out.1);
                            let (c, d) = (to * out.0, to * out.1);
                            let strip = grid.bounds(x0 - a, y0 - b, x1 - c, y1 - d);
                            window.paint_quad(gpui::fill(strip, color));
                        };
                        let (full, rest) = (w.floor(), w.fract());
                        strip(0., full, fade(1.));
                        if rest > 0. {
                            strip(full, full + 1., fade(rest));
                        }
                    }
                }
                Piece::Turn { turn, .. } if turn.radius == 0 => {}
                Piece::Turn { x, y, turn } => {
                    let ends = (
                        edge.left_at(turn.way(), straight.0),
                        edge.left_at(turn.way(), straight.1),
                    );
                    let picture = corners::edge(turn, w, &edge, ends);
                    place(picture, x, y, turn, grid, window);
                }
            })
        });
    }

    /// How long its straight sides are, across and down.
    fn straight(&self, grid: Grid) -> (Pixels, Pixels) {
        match self {
            Self::Rounded(bounds, radius) => {
                let (w, h) = (bounds.size.width, bounds.size.height);
                let round = (*radius).min(w.min(h) / 2.) * 2.;
                let side = |v: Pixels| px(grid.to((v - round).max(px(0.))) / grid.0);
                (side(w), side(h))
            }
            Self::Cut(_) | Self::Sheet(_) => (px(0.), px(0.)),
        }
    }

    fn bounds(&self) -> Bounds<Pixels> {
        match self {
            Self::Rounded(bounds, _) => *bounds,
            Self::Cut(cut) => cut.well,
            Self::Sheet(sheet) => sheet.bounds,
        }
    }
}

/// Lays the picture of a quarter turn around its centre.
fn place(
    picture: std::sync::Arc<gpui::RenderImage>,
    x: f32,
    y: f32,
    turn: Turn,
    grid: Grid,
    window: &mut Window,
) {
    let reach = picture.size(0).width.0 as f32;
    let (dx, dy) = turn.way();
    let bounds = grid.bounds(x, y, x + dx * reach, y + dy * reach);
    // A picture that can't be kept is an edge without its corner, not an error.
    let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), picture, 0, false);
}

/// The canvas cut into the window's material, with the field hanging into it.
#[derive(Clone, Copy, Debug)]
pub struct CanvasCut {
    pub well: Bounds<Pixels>,
    pub radius: Pixels,
    pub field_left: Pixels,
    pub field_right: Pixels,
    pub field_bottom: Pixels,
    pub field_radius: Pixels,
    pub shoulder: Pixels,
    /// Where the window's own buttons end, where they stand in an upper corner
    /// of the canvas. That corner stays material.
    pub left: Option<Pixels>,
    pub right: Option<Pixels>,
    pub corner_bottom: Pixels,
    /// The smaller piece that hangs from the field's lower edge.
    pub step: Option<Step>,
}

/// A smaller piece of the same material hanging from the lower edge of the
/// field, which goes over into it in two hollow turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub left: Pixels,
    pub right: Pixels,
    pub bottom: Pixels,
    pub radius: Pixels,
    /// How round it is where it leaves the field.
    pub turn: Pixels,
}

/// The same in device pixels.
#[derive(Clone, Copy)]
struct Hung {
    left: f32,
    right: f32,
    bottom: f32,
    radius: f32,
    turn: f32,
}

/// An upper corner that is cut, in device pixels.
#[derive(Clone, Copy)]
struct CutCorner {
    end: f32,
    /// How round it is where it meets the canvas's side, and at its own tip.
    inner: f32,
    outer: f32,
}

impl CanvasCut {
    /// The piece under the field. One that has hardly come out yet has as much
    /// of its turns as there is room for.
    fn hung(&self, grid: Grid) -> Option<Hung> {
        let step = self.step?;
        let (top, bottom) = (grid.to(self.field_bottom), grid.to(step.bottom));
        let high = bottom - top;
        if high < 2. {
            return None;
        }
        let (radius, turn) = (grid.to(step.radius), grid.to(step.turn));
        let part = (high / (radius + turn).max(1.)).min(1.);
        Some(Hung {
            left: grid.to(step.left),
            right: grid.to(step.right),
            bottom,
            radius: (radius * part).floor(),
            turn: (turn * part).floor(),
        })
    }

    fn corner(&self, end: f32, room: f32, grid: Grid) -> Option<CutCorner> {
        if room < 1. {
            return None;
        }
        // A side that comes over it squeezes it shut without a jump.
        let (inner, outer) = (grid.to(self.radius), grid.to(self.field_radius));
        let part = (room / (inner + outer).max(1.)).min(1.);
        Some(CutCorner {
            end,
            inner: (inner * part).floor(),
            outer: (outer * part).floor(),
        })
    }

    fn left_corner(&self, grid: Grid) -> Option<CutCorner> {
        let end = grid.to(self.left?);
        self.corner(end, end - grid.to(self.well.left()), grid)
    }

    fn right_corner(&self, grid: Grid) -> Option<CutCorner> {
        let end = grid.to(self.right?);
        self.corner(end, grid.to(self.well.right()) - end, grid)
    }

    /// Opens the corners that are cut, down to the window's material.
    pub fn open_corners(&self, frame: &Frame, window: &mut Window) {
        let grid = Grid::of(window);
        let (y0, y1) = (grid.to(self.well.top()), grid.to(self.corner_bottom));
        let s = grid.to(self.shoulder);
        let round = |v: f32| px(v / grid.0);
        if let Some(c) = self.left_corner(grid) {
            let x = grid.to(self.well.left());
            let radii = gpui::Corners {
                bottom_right: round(c.outer),
                ..gpui::Corners::default()
            };
            frame.open(0, grid.bounds(x, y0, c.end, y1), radii, window);
            frame.shoulder(1, (c.end + s, y0 + s, s, 2), grid, window);
            frame.shoulder(2, (x + c.inner, y1 + c.inner, c.inner, 2), grid, window);
        }
        if let Some(c) = self.right_corner(grid) {
            let x = grid.to(self.well.right());
            let radii = gpui::Corners {
                bottom_left: round(c.outer),
                ..gpui::Corners::default()
            };
            frame.open(3, grid.bounds(c.end, y0, x, y1), radii, window);
            frame.shoulder(4, (c.end - s, y0 + s, s, 3), grid, window);
            frame.shoulder(5, (x - c.inner, y1 + c.inner, c.inner, 3), grid, window);
        }
    }

    /// The same for the field where it hangs into the well.
    pub fn open_field(&self, frame: &Frame, window: &mut Window) {
        let grid = Grid::of(window);
        let (a, b) = (grid.to(self.field_left), grid.to(self.field_right));
        let (y, s) = (grid.to(self.well.top()), grid.to(self.shoulder));
        let body = grid.bounds(a, y, b, grid.to(self.field_bottom));
        let radii = gpui::Corners {
            bottom_left: self.field_radius,
            bottom_right: self.field_radius,
            ..gpui::Corners::default()
        };
        frame.open(6, body, radii, window);
        for (key, x, quarter) in [(7, a - s, 3), (8, b + s, 2)] {
            frame.shoulder(key, (x, y + s, s, quarter), grid, window);
        }
        if let Some(h) = self.hung(grid) {
            let top = grid.to(self.field_bottom);
            let round = px(h.radius / grid.0);
            let radii = gpui::Corners {
                bottom_left: round,
                bottom_right: round,
                ..gpui::Corners::default()
            };
            let body = grid.bounds(h.left, top, h.right, h.bottom);
            frame.open(10, body, radii, window);
            let t = h.turn;
            for (key, x, quarter) in [(11, h.left - t, 3), (12, h.right + t, 2)] {
                frame.shoulder(key, (x, top + t, t, quarter), grid, window);
            }
        }
    }
}

impl CanvasCut {
    /// Lays a tone over the piece under the field, with its turns. It goes
    /// over into another towards the foot.
    pub fn lay_step(&self, [tone, to]: [Hsla; 2], window: &mut Window) {
        let grid = Grid::of(window);
        let Some(h) = self.hung(grid) else { return };
        let top = grid.to(self.field_bottom);
        let round = px(h.radius / grid.0);
        let radii = gpui::Corners {
            bottom_left: round,
            bottom_right: round,
            ..gpui::Corners::default()
        };
        let body = grid.bounds(h.left, top, h.right, h.bottom);
        let t = h.turn;
        let ground = gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(tone, t / (h.bottom - top)),
            gpui::linear_color_stop(to, 1.),
        );
        window.paint_quad(gpui::fill(body, ground).corner_radii(radii));
        for (x, quarter) in [(h.left - t, 3), (h.right + t, 2)] {
            hollow(x, top + t, t, quarter, tone, grid, window);
        }
    }
}

/// How the window's frame shows where the canvas would lie.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// An opening erases the window's ground. Lay it back once.
    pub cover: Hsla,
}

impl Frame {
    pub fn of(look: &Look) -> Self {
        Self {
            cover: look.tone.material.opacity(look.sidebar_cover),
        }
    }

    fn open(
        &self,
        key: u32,
        bounds: Bounds<Pixels>,
        radii: gpui::Corners<Pixels>,
        window: &mut Window,
    ) {
        window.paint_opening(key, bounds, radii);
        if self.cover.a > 0. {
            window.paint_quad(gpui::fill(bounds, self.cover).corner_radii(radii));
        }
    }

    /// The frame goes over into the canvas in a quarter turn around `(x, y)`,
    /// which stays canvas, with whatever lies there.
    fn shoulder(
        &self,
        key: u32,
        (x, y, radius, quarter): (f32, f32, f32, u8),
        grid: Grid,
        window: &mut Window,
    ) {
        if radius < 1. {
            return;
        }
        let turn = Turn {
            radius: radius as u16,
            quarter,
            hollow: true,
        };
        let (dx, dy) = turn.way();
        let square = grid.bounds(x, y, x + dx * radius, y + dy * radius);
        let bend = px(-radius / grid.0);
        let mut radii = gpui::Corners::default();
        *match (dx > 0., dy > 0.) {
            (true, true) => &mut radii.top_left,
            (false, true) => &mut radii.top_right,
            (false, false) => &mut radii.bottom_right,
            (true, false) => &mut radii.bottom_left,
        } = bend;
        window.paint_opening(key, square, radii);
        if self.cover.a > 0. {
            hollow(x, y, radius, quarter, self.cover, grid, window);
        }
    }
}

/// Fills what a quarter turn around `(x, y)` leaves of its square.
fn hollow(x: f32, y: f32, radius: f32, quarter: u8, tone: Hsla, grid: Grid, window: &mut Window) {
    if radius < 1. {
        return;
    }
    let turn = Turn {
        radius: radius as u16,
        quarter,
        hollow: true,
    };
    place(corners::fill(turn, tone), x, y, turn, grid, window);
}

/// Draws how a row hangs on the one above it: a stem at `x` from `top` down to
/// `end`, and a branch that leaves it softly to the right for the row at
/// `middle`.
pub struct Branch {
    pub x: Pixels,
    pub top: Pixels,
    pub middle: Pixels,
    /// How far the branch goes.
    pub to: Pixels,
    pub bend: Pixels,
    pub width: Pixels,
    /// The stem above the branch, the branch, and the stem below it as far as
    /// `end`, where more follows.
    pub above: Hsla,
    pub branch: Hsla,
    pub below: Option<(Hsla, Pixels)>,
}

impl Branch {
    pub fn paint(&self, window: &mut Window) {
        let grid = Grid::of(window);
        let wide = grid.whole(self.width);
        let bend = grid.to(self.bend).max(1.);
        let x = grid.to(self.x) - (wide / 2.).floor();
        let middle = grid.to(self.middle);
        let picture = corners::branch(
            bend as u16,
            wide,
            self.branch,
            self.below.map(|below| below.0),
        );
        let reach = picture.size(0).width.0 as f32;
        let from = middle - bend;
        let mut fill = |x0: f32, y0: f32, x1: f32, y1: f32, ink: Hsla| {
            if x1 > x0 && y1 > y0 {
                window.paint_quad(gpui::fill(grid.bounds(x0, y0, x1, y1), ink));
            }
        };
        fill(x, grid.to(self.top), x + wide, from, self.above);
        // The branch's line lies around the row's middle.
        let line = middle - (wide / 2.).floor();
        fill(x + reach, line, grid.to(self.to), line + wide, self.branch);
        if let Some((ink, end)) = self.below {
            fill(x, from + reach, x + wide, grid.to(end), ink);
        }
        let place = grid.bounds(x, from, x + reach, from + reach);
        let _ = window.paint_image(place, place, gpui::Corners::default(), picture, 0, false);
    }
}

/// A stem that only passes a row.
pub fn stem(x: Pixels, top: Pixels, end: Pixels, width: Pixels, ink: Hsla, window: &mut Window) {
    let grid = Grid::of(window);
    let wide = grid.whole(width);
    let left = grid.to(x) - (wide / 2.).floor();
    let line = grid.bounds(left, grid.to(top), left + wide, grid.to(end));
    window.paint_quad(gpui::fill(line, ink));
}

/// Closes `tone` over the square corners of something that cannot round its
/// own, like a live page.
pub fn round_off(bounds: Bounds<Pixels>, radius: Pixels, tone: Hsla, window: &mut Window) {
    let grid = Grid::of(window);
    let (x0, y0) = (grid.to(bounds.left()), grid.to(bounds.top()));
    let (x1, y1) = (grid.to(bounds.right()), grid.to(bounds.bottom()));
    let r = grid
        .to(radius)
        .min((x1 - x0) / 2.)
        .min((y1 - y0) / 2.)
        .floor();
    if r < 1. {
        return;
    }
    let corners = [
        (x1 - r, y1 - r),
        (x0 + r, y1 - r),
        (x0 + r, y0 + r),
        (x1 - r, y0 + r),
    ];
    for (quarter, (x, y)) in corners.into_iter().enumerate() {
        let turn = Turn {
            radius: r as u16,
            quarter: quarter as _,
            hollow: true,
        };
        place(corners::fill(turn, tone), x, y, turn, grid, window);
    }
}

/// An edge laid over its parent's bounds. The parent must be `relative`.
pub fn edge_layer(radius: Pixels, edge: Edge) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _: &mut App| Outline::rounded(bounds, radius).paint(&edge, window),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Gives a box its corners and its lit edge.
pub trait Lit: Sized {
    fn lit(self, radius: Pixels, edge: Edge) -> Self;
}

impl<T: ParentElement + Styled> Lit for T {
    fn lit(self, radius: Pixels, edge: Edge) -> Self {
        self.relative()
            .rounded(radius)
            .child(edge_layer(radius, edge))
    }
}

/// The edge of a card while it is written in.
pub fn written(look: &Look) -> Edge {
    Edge::closed(look.focus.opacity(0.7), line::edge())
}

/// The closed edge of keyboard focus, just outside a shape, sharing the
/// centres of its corners. The parent must be `relative` and must not clip.
pub fn focus_ring(radius: Pixels, look: &Look) -> Div {
    let out = line::focus() + line::focus_gap();
    gpui::div()
        .absolute()
        .top(-out)
        .left(-out)
        .right(-out)
        .bottom(-out)
        .child(edge_layer(
            radius + out,
            Edge::closed(look.focus, line::focus()),
        ))
}
