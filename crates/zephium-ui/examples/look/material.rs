//! The material: one sheet, one light. A shape is seen by its edge, and the
//! edge is lit by the way it faces.
//!
//! Along a straight side the light is constant. Around a corner it equals
//! `normal · light`, which is linear in position, so a corner is drawn exactly
//! by a two-stop gradient instead of many short strokes.

use std::f32::consts::{FRAC_PI_2, PI, SQRT_2};

use gpui::{
    canvas, linear_color_stop, linear_gradient, point, px, App, Bounds, Div, Hsla, IntoElement,
    ParentElement, PathBuilder, Pixels, Point, Styled, Window,
};

use crate::tokens::{light, line, EdgeStrength, Look};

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
            width: line::EDGE,
            light: light::REST,
        }
    }
}

impl Edge {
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
            light: light::REST,
        }
    }

    /// Only the side that faces the light, for a mark whose light travels.
    pub fn travelling(color: Hsla, rest: f32, width: Pixels, angle: f32) -> Self {
        Self {
            near: color,
            far: color.opacity(0.),
            base: color.opacity(rest),
            width,
            light: angle,
        }
    }

    /// Turns the light by `angle` from where it rests.
    pub fn turned(mut self, angle: f32) -> Self {
        self.light += angle;
        self
    }
}

type P = (f32, f32);

/// One part of an outline.
#[derive(Clone, Copy, Debug)]
enum Piece {
    /// A straight run; `out` points away from the material.
    Side { from: P, to: P, out: P },
    /// A quarter turn. `quarter` counts clockwise from the lower right.
    /// A hollow turn has the material outside its circle.
    Turn {
        centre: P,
        radius: f32,
        quarter: u8,
        hollow: bool,
    },
}

/// The line around a piece of material.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pieces: Vec<Piece>,
}

const RIGHT: P = (1., 0.);
const DOWN: P = (0., 1.);
const LEFT: P = (-1., 0.);
const UP: P = (0., -1.);

fn f(v: Pixels) -> f32 {
    f32::from(v)
}

impl Outline {
    /// A rectangle with round corners.
    pub fn rounded(bounds: Bounds<Pixels>, radius: Pixels) -> Self {
        let (x0, y0) = (f(bounds.left()), f(bounds.top()));
        let (x1, y1) = (f(bounds.right()), f(bounds.bottom()));
        let r = f(radius).min((x1 - x0) / 2.).min((y1 - y0) / 2.).max(0.);
        let mut pieces = Vec::with_capacity(8);
        if x1 - x0 > 2. * r {
            pieces.push(Piece::Side {
                from: (x0 + r, y0),
                to: (x1 - r, y0),
                out: UP,
            });
            pieces.push(Piece::Side {
                from: (x1 - r, y1),
                to: (x0 + r, y1),
                out: DOWN,
            });
        }
        if y1 - y0 > 2. * r {
            pieces.push(Piece::Side {
                from: (x1, y0 + r),
                to: (x1, y1 - r),
                out: RIGHT,
            });
            pieces.push(Piece::Side {
                from: (x0, y1 - r),
                to: (x0, y0 + r),
                out: LEFT,
            });
        }
        for (centre, quarter) in [
            ((x1 - r, y1 - r), 0),
            ((x0 + r, y1 - r), 1),
            ((x0 + r, y0 + r), 2),
            ((x1 - r, y0 + r), 3),
        ] {
            pieces.push(Piece::Turn {
                centre,
                radius: r,
                quarter,
                hollow: false,
            });
        }
        Self { pieces }
    }

    /// The edge of the window's material where a canvas is cut into it and the
    /// field hangs into the canvas from the top: one unbroken line.
    pub fn canvas_cut(cut: &CanvasCut) -> Self {
        let w = &cut.well;
        let (x0, y0) = (f(w.left()), f(w.top()));
        let (x1, y1) = (f(w.right()), f(w.bottom()));
        let r = f(cut.radius);
        let (a, b) = (f(cut.field_left), f(cut.field_right));
        let (s, fr, yb) = (f(cut.shoulder), f(cut.field_radius), f(cut.field_bottom));
        // The material lies outside the well, so its outward side points in.
        let pieces = vec![
            Piece::Side {
                from: (x0 + r, y0),
                to: (a - s, y0),
                out: DOWN,
            },
            Piece::Side {
                from: (b + s, y0),
                to: (x1 - r, y0),
                out: DOWN,
            },
            Piece::Side {
                from: (x1, y0 + r),
                to: (x1, y1 - r),
                out: LEFT,
            },
            Piece::Side {
                from: (x1 - r, y1),
                to: (x0 + r, y1),
                out: UP,
            },
            Piece::Side {
                from: (x0, y1 - r),
                to: (x0, y0 + r),
                out: RIGHT,
            },
            Piece::Side {
                from: (a, y0 + s),
                to: (a, yb - fr),
                out: LEFT,
            },
            Piece::Side {
                from: (a + fr, yb),
                to: (b - fr, yb),
                out: DOWN,
            },
            Piece::Side {
                from: (b, yb - fr),
                to: (b, y0 + s),
                out: RIGHT,
            },
            turn(x1 - r, y1 - r, r, 0, true),
            turn(x0 + r, y1 - r, r, 1, true),
            turn(x0 + r, y0 + r, r, 2, true),
            turn(x1 - r, y0 + r, r, 3, true),
            turn(a - s, y0 + s, s, 3, true),
            turn(b + s, y0 + s, s, 2, true),
            turn(a + fr, yb - fr, fr, 1, false),
            turn(b - fr, yb - fr, fr, 0, false),
        ];
        Self { pieces }
    }

    /// Draws the edge just inside the material.
    pub fn paint(&self, edge: &Edge, window: &mut Window) {
        let w = f(edge.width);
        let lit = (edge.light.cos(), edge.light.sin());
        if edge.base.a > 0. {
            let mut path = PathBuilder::fill();
            for piece in &self.pieces {
                piece.trace(w, &mut path);
            }
            fill(path, edge.base, window);
        }
        for piece in &self.pieces {
            match *piece {
                Piece::Side { out, .. } => {
                    let facing = out.0 * lit.0 + out.1 * lit.1;
                    let color = if facing > 0. { edge.near } else { edge.far };
                    let color = color.opacity(facing.abs());
                    if color.a > 0. {
                        let mut path = PathBuilder::fill();
                        piece.trace(w, &mut path);
                        fill(path, color, window);
                    }
                }
                Piece::Turn {
                    radius,
                    quarter,
                    hollow,
                    ..
                } => {
                    if radius <= 0. {
                        continue;
                    }
                    // `normal · light` at the ends and the middle of the turn.
                    let from = quarter as f32 * FRAC_PI_2;
                    let sign = if hollow { -1. } else { 1. };
                    let facing = |a: f32| sign * (a.cos() * lit.0 + a.sin() * lit.1);
                    let (mut low, mut high) = (f32::MAX, f32::MIN);
                    for a in [0., 0.25, 0.5, 0.75, 1.] {
                        let s = facing(from + a * FRAC_PI_2);
                        low = low.min(s);
                        high = high.max(s);
                    }
                    // Where the gradient stands: its line runs through the
                    // middle of the turn's square, towards the light.
                    let mid = from + FRAC_PI_2 / 2.;
                    let offset = -(mid.cos() * lit.0 + mid.sin() * lit.1) * SQRT_2 / 2.;
                    let outer = if hollow { radius + w } else { radius };
                    let at = |facing: f32| sign * facing * radius / outer + offset + 0.5;
                    let degrees = edge.light * 180. / PI + 90.;
                    let mut sweep = |color: Hsla, towards: f32| {
                        let mut path = PathBuilder::fill();
                        piece.trace(w, &mut path);
                        if let Ok(path) = path.build() {
                            let (zero, full) = (at(0.), at(towards));
                            let dark = color.opacity(0.);
                            let (first, second) = if zero < full {
                                (
                                    linear_color_stop(dark, zero),
                                    linear_color_stop(color, full),
                                )
                            } else {
                                (
                                    linear_color_stop(color, full),
                                    linear_color_stop(dark, zero),
                                )
                            };
                            window.paint_path(
                                path,
                                linear_gradient(degrees.rem_euclid(360.), first, second),
                            );
                        }
                    };
                    const SEEN: f32 = 0.01;
                    if high > SEEN && edge.near.a > 0. {
                        sweep(edge.near, 1.);
                    }
                    if low < -SEEN && edge.far.a > 0. {
                        sweep(edge.far, -1.);
                    }
                }
            }
        }
    }
}

fn turn(x: f32, y: f32, radius: f32, quarter: u8, hollow: bool) -> Piece {
    Piece::Turn {
        centre: (x, y),
        radius,
        quarter,
        hollow,
    }
}

fn at(p: P) -> Point<Pixels> {
    point(px(p.0), px(p.1))
}

fn fill(path: PathBuilder, color: Hsla, window: &mut Window) {
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

impl Piece {
    /// Adds the strip of this piece that lies inside the material.
    fn trace(&self, w: f32, path: &mut PathBuilder) {
        match *self {
            Self::Side { from, to, out } => {
                let inward = |p: P| at((p.0 - out.0 * w, p.1 - out.1 * w));
                path.move_to(at(from));
                path.line_to(at(to));
                path.line_to(inward(to));
                path.line_to(inward(from));
                path.close();
            }
            Self::Turn {
                centre,
                radius,
                quarter,
                hollow,
            } => {
                let other = if hollow {
                    radius + w
                } else {
                    (radius - w).max(0.)
                };
                let (a, b) = (
                    quarter as f32 * FRAC_PI_2,
                    (quarter as f32 + 1.) * FRAC_PI_2,
                );
                let on = |a: f32, r: f32| at((centre.0 + r * a.cos(), centre.1 + r * a.sin()));
                path.move_to(on(a, radius));
                path.arc_to(
                    point(px(radius), px(radius)),
                    px(0.),
                    false,
                    true,
                    on(b, radius),
                );
                path.line_to(on(b, other));
                if other > 0. {
                    path.arc_to(
                        point(px(other), px(other)),
                        px(0.),
                        false,
                        false,
                        on(a, other),
                    );
                }
                path.close();
            }
        }
    }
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
    pub fn paint_field(&self, top: Hsla, bottom: Hsla, window: &mut Window) {
        let y = self.well.top();
        let (s, r) = (self.shoulder, self.field_radius);
        let (a, b, yb) = (self.field_left, self.field_right, self.field_bottom);
        let mut path = PathBuilder::fill();
        path.move_to(point(a - s, y));
        path.arc_to(point(s, s), px(0.), false, true, point(a, y + s));
        path.line_to(point(a, yb - r));
        path.arc_to(point(r, r), px(0.), false, false, point(a + r, yb));
        path.line_to(point(b - r, yb));
        path.arc_to(point(r, r), px(0.), false, false, point(b, yb - r));
        path.line_to(point(b, y + s));
        path.arc_to(point(s, s), px(0.), false, true, point(b + s, y));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(
                path,
                linear_gradient(
                    180.,
                    linear_color_stop(top, 0.),
                    linear_color_stop(bottom, 1.),
                ),
            );
        }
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
    let out = line::FOCUS + line::EDGE;
    gpui::div()
        .absolute()
        .top(-out)
        .left(-out)
        .right(-out)
        .bottom(-out)
        .child(edge_layer(
            radius + out,
            Edge::closed(look.accent.solid, line::FOCUS),
        ))
}
