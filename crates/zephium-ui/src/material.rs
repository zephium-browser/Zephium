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
    Level,
    Sunken,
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
            Relief::Level => e.level,
            Relief::Sunken => e.sunken,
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
        self.towards_cs((x, y), part, self.light.cos(), self.light.sin())
    }

    fn towards_cs(&self, (x, y): Way, part: f32, cos_l: f32, sin_l: f32) -> Hsla {
        let facing = x * cos_l + y * sin_l;
        let lit = if facing > 0. { self.near } else { self.far };
        over(lit.opacity(facing.abs() * part), self.base)
    }

    /// How much of the light is left where a side of `length` meets the corner
    /// that points to `(x, y)`. All of it at the corner the light falls on, and
    /// less the further a side has run from there.
    fn left_at(&self, (x, y): Way, length: Pixels, cos_l: f32, sin_l: f32) -> f32 {
        let facing = x * cos_l + y * sin_l;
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
            Self::Cut(cut) => {
                let w = &cut.well;
                let (x0, y0) = (grid.to(w.left()), grid.to(w.top()));
                let (x1, y1) = (grid.to(w.right()), grid.to(w.bottom()));
                let r = grid.to(cut.radius);
                let (a, b) = (grid.to(cut.field_left), grid.to(cut.field_right));
                let s = grid.to(cut.shoulder);
                let fr = grid.to(cut.field_radius);
                let yb = grid.to(cut.field_bottom);
                // The material lies outside the well, so its outward side
                // points in.
                each(side(x0 + r, y0, a - s, y0, DOWN));
                each(side(b + s, y0, x1 - r, y0, DOWN));
                each(side(x1, y0 + r, x1, y1 - r, LEFT));
                each(side(x0 + r, y1, x1 - r, y1, UP));
                each(side(x0, y0 + r, x0, y1 - r, RIGHT));
                each(side(a, y0 + s, a, yb - fr, LEFT));
                each(side(a + fr, yb, b - fr, yb, DOWN));
                each(side(b, y0 + s, b, yb - fr, RIGHT));
                each(turn(x1 - r, y1 - r, r, 0, true));
                each(turn(x0 + r, y1 - r, r, 1, true));
                each(turn(x0 + r, y0 + r, r, 2, true));
                each(turn(x1 - r, y0 + r, r, 3, true));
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
        if let Self::Cut(_) = self {
            // It winds in and out, so no corner of it is the lit one.
            edge.fall = 1.;
        }
        let straight = self.straight(grid);
        let (cos_l, sin_l) = (edge.light.cos(), edge.light.sin());
        let edge_key = edge.key();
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
                    let first = edge.left_at((out.0 - along.0, out.1 - along.1), length, cos_l, sin_l);
                    let last = edge.left_at((out.0 + along.0, out.1 + along.1), length, cos_l, sin_l);
                    let (first, last) = (
                        edge.towards_cs(out, first, cos_l, sin_l),
                        edge.towards_cs(out, last, cos_l, sin_l),
                    );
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
                Piece::Turn { x, y, turn } => {
                    let ends = (
                        edge.left_at(turn.way(), straight.0, cos_l, sin_l),
                        edge.left_at(turn.way(), straight.1, cos_l, sin_l),
                    );
                    let picture = corners::edge(turn, w, &edge, edge_key, ends);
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
            Self::Cut(_) => (px(0.), px(0.)),
        }
    }

    fn bounds(&self) -> Bounds<Pixels> {
        match self {
            Self::Rounded(bounds, _) => *bounds,
            Self::Cut(cut) => cut.well,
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
}

impl CanvasCut {
    /// Fills the field where it hangs into the well.
    pub fn paint_field(&self, tone: Hsla, window: &mut Window) {
        let grid = Grid::of(window);
        let (a, b) = (grid.to(self.field_left), grid.to(self.field_right));
        let (y, s) = (grid.to(self.well.top()), grid.to(self.shoulder));
        let body = grid.bounds(a, y, b, grid.to(self.field_bottom));
        window.paint_quad(gpui::fill(body, tone).corner_radii(gpui::Corners {
            bottom_left: self.field_radius,
            bottom_right: self.field_radius,
            ..gpui::Corners::default()
        }));
        for (x, quarter) in [(a - s, 3), (b + s, 2)] {
            let turn = Turn {
                radius: s as u16,
                quarter,
                hollow: true,
            };
            place(corners::fill(turn, tone), x, y + s, turn, grid, window);
        }
    }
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
