//! The lines that tie what was found to what it is about.

use gpui::{canvas, point, App, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled, Window};

use super::Scale;
use crate::tokens::{line, radius};

/// A line through its points, with right angles and soft corners.
#[derive(Clone)]
pub struct Cable {
    pub points: Vec<Point<Pixels>>,
    pub ink: Hsla,
    /// It ends in a dot, where it meets something.
    pub dot: bool,
}

pub fn paint_cable(cable: &Cable, scale: Scale, window: &mut Window) {
    let [first, .., last] = cable.points.as_slice() else {
        return;
    };
    let length = |a: Point<Pixels>, b: Point<Pixels>| {
        f32::from(a.x - b.x).abs() + f32::from(a.y - b.y).abs()
    };
    let round = f32::from(scale.of(radius::card()));
    let mut path = PathBuilder::stroke(line::link());
    path.move_to(*first);
    for three in cable.points.windows(3) {
        let [a, corner, b] = [three[0], three[1], three[2]];
        let (before, after) = (length(a, corner), length(corner, b));
        let r = round.min(before / 2.).min(after / 2.);
        if r < 0.5 {
            path.line_to(corner);
            continue;
        }
        // The point `r` away from the corner, toward `to`.
        let off = |to: Point<Pixels>, far: f32| {
            let part = r / far;
            point(
                corner.x + (to.x - corner.x) * part,
                corner.y + (to.y - corner.y) * part,
            )
        };
        path.line_to(off(a, before));
        path.curve_to(off(b, after), corner);
    }
    path.line_to(*last);
    if let Ok(path) = path.build() {
        window.paint_path(path, cable.ink);
    }
    if cable.dot {
        let r = scale.of(line::dot()) * 1.25;
        let bounds = gpui::Bounds::new(point(last.x - r, last.y - r), gpui::size(r * 2., r * 2.));
        window.paint_quad(gpui::fill(bounds, cable.ink.opacity(1.)).corner_radii(r));
    }
}

/// All the cables of a map in one layer, under everything else.
pub fn cables(cables: Vec<Cable>, scale: Scale) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _: &mut App| {
            for mut cable in cables {
                for at in &mut cable.points {
                    *at = *at + bounds.origin;
                }
                paint_cable(&cable, scale, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
