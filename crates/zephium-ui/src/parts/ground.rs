//! What everything stands on: the window's material, the canvas cut into it
//! with its dots, and the lines between cards.

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, size as area, AnyElement,
    App, Bounds, ContentMask, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Point, Size,
    Styled, TransformationMatrix, Window,
};

use crate::sign;
use crate::tokens::{line, radius, size, space, ActiveLook, Look};

/// The canvas inside a window, beside as much of the sidebar as shows, from 0
/// to 1.
pub fn well(window: Size<Pixels>, sidebar: f32) -> Bounds<Pixels> {
    let left = size::rim() + (size::sidebar() - size::rim()) * sidebar;
    Bounds::from_corners(
        point(left.round(), size::rim()),
        point(window.width - size::rim(), window.height - size::rim()),
    )
}

/// Where the system draws the window's own buttons, so their middle lies on
/// the line of the closed field.
pub fn window_buttons() -> Point<Pixels> {
    let down = size::rim() + (size::field_bar() - size::window_button()) / 2.;
    point(space::s16() + space::s2(), down)
}

/// The window's material. Over the sidebar the desktop comes through a
/// little; from the canvas on, the material is whole. `corner` rounds it
/// where no system window does.
pub fn material(
    window: Size<Pixels>,
    well: Bounds<Pixels>,
    corner: Pixels,
    look: &Look,
) -> impl IntoElement {
    let tone = look.tone.material;
    let clear = tone.opacity(look.sidebar_cover);
    let layer = || div().absolute().top_0().h_full();
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(layer().left_0().w(well.left()).rounded_l(corner).bg(clear))
        .child(
            layer()
                .left(well.left())
                .right_0()
                .rounded_r(corner)
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(clear, 0.),
                    linear_color_stop(tone, (size::sidebar() / window.width).min(1.)),
                )),
        )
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
    let ink = cx.look().grid;
    let mut near = near.max(f32::EPSILON);
    let step = f32::from(size::grid());
    while step * near < CLOSEST {
        near *= 2.;
    }
    if near != 1. {
        return paint_near_dots(well, pan, near, ink, window);
    }
    let side = sign::dots_side();
    let first = |pan: Pixels| px(f32::from(pan).rem_euclid(f32::from(side))) - side;
    // The rim of the canvas stays free.
    let rim = point(line::dot(), line::dot());
    let mask = Bounds::from_corners(well.origin + rim, well.bottom_right());
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        let mut y = well.top() + first(pan.y);
        while y < well.bottom() {
            let mut x = well.left() + first(pan.x);
            while x < well.right() {
                // A drawing that can't be read leaves its place empty.
                let _ = window.paint_svg(
                    Bounds::new(point(x, y), area(side, side)),
                    sign::dots(),
                    None,
                    TransformationMatrix::default(),
                    ink,
                    cx,
                );
                x += side;
            }
            y += side;
        }
    });
}

/// The dots one by one, for a canvas on its way between two sizes: a drawing
/// for every size it passes would never be used again.
fn paint_near_dots(
    well: Bounds<Pixels>,
    pan: Point<Pixels>,
    near: f32,
    ink: Hsla,
    window: &mut Window,
) {
    let step = size::grid() * near;
    let side = line::dot();
    let first = |pan: Pixels| px(f32::from(pan).rem_euclid(f32::from(step)));
    let (left, top) = (well.left() + first(pan.x), well.top() + first(pan.y));
    let many = |room: Pixels| (room / step).ceil().max(0.) as usize;
    for down in 0..many(well.bottom() - top) {
        for along in 0..many(well.right() - left) {
            let at = point(left + step * along as f32, top + step * down as f32);
            window.paint_quad(fill(Bounds::new(at, area(side, side)), ink).corner_radii(side / 2.));
        }
    }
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
