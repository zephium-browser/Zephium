//! What everything stands on: the window's material, the canvas cut into it
//! with its dots, and the lines between cards.

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, pattern_dots, point, AnyElement, App,
    Bounds, ContentMask, Div, IntoElement, ParentElement as _, PathBuilder, Pixels, Point, Size,
    Styled, Window,
};

use crate::material::{Frame, Sheet};
use crate::tokens::{line, radius, size, space, ActiveLook, Look};

/// The top of the canvas beside the field. Whatever slides under it goes at
/// one height over the whole width, and softly.
pub fn top(look: &Look) -> Div {
    let tone = look.tone.well;
    let fades = linear_gradient(
        180.,
        linear_color_stop(tone, 0.),
        linear_color_stop(tone.opacity(0.), 1.),
    );
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .child(div().w_full().h(size::field_bar()).bg(tone))
        .child(div().w_full().h(space::s16()).bg(fades))
}

/// Where the parts of a window stand. What the window draws and what the
/// system draws for it are both fed from here.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub window: Size<Pixels>,
    /// How wide the sidebar is.
    pub card: Pixels,
    /// Where the system's buttons end, where they stand at the left.
    pub corner: Option<Pixels>,
    /// How far the sidebar has come out, and how much room it keeps for
    /// itself, from 0 to 1.
    pub out: f32,
    pub kept: f32,
    /// How much room the agent has, and how far its place has come out.
    pub agent: f32,
    pub aside: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            window: Size::default(),
            card: size::card(),
            corner: None,
            out: 0.,
            kept: 0.,
            agent: 0.,
            aside: 0.,
        }
    }
}

impl Layout {
    /// The canvas: right of the line of tools and of as much of the sidebar as
    /// is kept, left of the agent.
    pub fn well(&self) -> Bounds<Pixels> {
        self.between(self.kept, self.agent)
    }

    /// As much of it as the sides leave free. What stands in it stays in its
    /// place while a side only comes out over it.
    pub fn seen(&self) -> Bounds<Pixels> {
        self.between(self.kept.max(self.out), self.agent.max(self.aside))
    }

    fn between(&self, side: f32, agent: f32) -> Bounds<Pixels> {
        let left = size::tools() + (self.card + size::rim()) * side;
        let right = size::rim() + (size::agent() + size::rim()) * agent;
        Bounds::from_corners(
            point(left.round(), size::rim()),
            point(
                (self.window.width - right).round().max(left.round()),
                self.window.height - size::rim(),
            ),
        )
    }

    /// The sidebar, always the same air away from the canvas.
    pub fn sheet(&self) -> Sheet {
        let seen = self.seen();
        let from = point(size::tools(), size::rim());
        let to = point(
            (seen.left() - size::rim()).max(from.x),
            self.window.height - size::rim(),
        );
        Sheet {
            bounds: Bounds::from_corners(from, to),
            radius: radius::well(),
            corner: self
                .corner
                .map(|end| point(end, size::rim() + size::field_bar())),
            tip: radius::window(),
        }
    }
}

/// Where the system draws the window's own buttons, so their middle lies on
/// the line of the closed field.
pub fn window_buttons() -> Point<Pixels> {
    let down = size::rim() + (size::field_bar() - size::window_button()) / 2.;
    point(space::s16() + space::s2(), down)
}

/// A solid fallback or one even cover over the system material.
pub fn material(corner: Pixels, look: &Look) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .size_full()
        .rounded(corner)
        .bg(Frame::of(look).cover)
}

/// The colour the canvas had goes softly over into the one it has.
pub fn turning(well: Bounds<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            if let Some(from) = crate::theme::transition(window, cx) {
                window.paint_quad(fill(well, from).corner_radii(radius::well()));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The canvas's dots, which move and grow with it. `near` is 1 at its natural
/// size.
pub fn dots(well: Bounds<Pixels>, pan: Point<Pixels>, near: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| paint_dots(well, pan, near, window, cx),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The fewest points between two dots. Nearer than that, every other one goes.
const CLOSEST: f32 = 14.;

pub fn paint_dots(
    well: Bounds<Pixels>,
    pan: Point<Pixels>,
    near: f32,
    window: &mut Window,
    cx: &App,
) {
    use crate::recipe::Pattern;
    let pattern = crate::tokens::recipe().pattern;
    if pattern == Pattern::Plain {
        return;
    }
    let ink = cx.look().grid;
    let mut near = near.max(f32::EPSILON);
    let step = f32::from(size::grid());
    while step * near < CLOSEST {
        near *= 2.;
    }
    let pitch = step * near;
    let detail = ((pitch - CLOSEST) / (step - CLOSEST)).clamp(0., 1.);
    paint_pattern(well, pan, pitch, detail, pattern, ink, window);
}

pub(super) fn paint_pattern(
    well: Bounds<Pixels>,
    pan: Point<Pixels>,
    pitch: f32,
    detail: f32,
    pattern: crate::recipe::Pattern,
    ink: gpui::Hsla,
    window: &mut Window,
) {
    use crate::recipe::Pattern;
    if pattern == Pattern::Plain {
        return;
    }
    let scale = window.scale_factor();
    let radius = f32::from(line::dot()) / 2.;
    // Keep parity across a wrap, so the surviving dots never change places.
    let phase = [pan.x, pan.y].map(|p| (f32::from(p).rem_euclid(2. * pitch) + radius) * scale);
    let dots = pattern_dots(ink, pitch * scale, radius * scale, phase, detail);
    let rim = point(line::dot(), line::dot());
    let mask = Bounds::from_corners(well.origin + rim, well.bottom_right());
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        if pattern == Pattern::Dots {
            window.paint_quad(fill(well, dots).corner_radii(radius::well()));
            return;
        }
        let hair = gpui::px(1. / scale);
        for vertical in [true, false] {
            let (origin, span) = if vertical {
                (pan.x, well.size.width)
            } else {
                (pan.y, well.size.height)
            };
            let mut off = f32::from(origin).rem_euclid(pitch * 2.);
            if off >= pitch {
                off -= pitch;
            }
            while off < f32::from(span) {
                let x = gpui::px((off * scale).round() / scale);
                let mut strip = well;
                if vertical {
                    strip.origin.x += x;
                    strip.size.width = hair;
                } else {
                    strip.origin.y += x;
                    strip.size.height = hair;
                }
                let odd = ((off - f32::from(origin)) / pitch).round() as i32 & 1 != 0;
                window.paint_quad(fill(strip, ink.opacity(if odd { detail } else { 1. })));
                off += pitch;
            }
        }
    });
}

/// A line from one card to the next: straight out, one soft bend each way.
pub fn paint_link(from: Point<Pixels>, to: Point<Pixels>, window: &mut Window, cx: &App) {
    let ink = cx.look().link;
    let middle = (from.x + to.x) / 2.;
    let down = if to.y > from.y { 1. } else { -1. };
    let right = if to.x > from.x { 1. } else { -1. };
    let r = radius::groove()
        .min((to.y - from.y).abs() / 2.)
        .min((to.x - from.x).abs() / 2.);
    let mut path = PathBuilder::stroke(line::link());
    path.move_to(from);
    path.line_to(point(middle - r * right, from.y));
    path.curve_to(point(middle, from.y + r * down), point(middle, from.y));
    path.line_to(point(middle, to.y - r * down));
    path.curve_to(point(middle + r * right, to.y), point(middle, to.y));
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

pub fn links(pairs: Vec<(Point<Pixels>, Point<Pixels>)>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| {
            for (from, to) in pairs {
                paint_link(from, to, window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where a line meets a card.
pub fn link_end(at: Point<Pixels>, look: &Look) -> AnyElement {
    let side = size::dot();
    div()
        .absolute()
        .left(at.x - side / 2.)
        .top(at.y - side / 2.)
        .size(side)
        .rounded(side / 2.)
        .bg(look.link_end)
        .into_any_element()
}
