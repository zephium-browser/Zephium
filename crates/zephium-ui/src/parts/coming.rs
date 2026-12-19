//! A page on its way: a line of light that runs along the field's lower edge.
//! Nothing beside it moves.

use gpui::{canvas, point, px, IntoElement, PathBuilder, Pixels, Point, Styled};

use super::field::Hang;
use crate::tokens::{line, ActiveLook};

/// Points a corner is drawn with.
const TURN: usize = 10;

/// `part` of the edge is lit, from its left end, as strongly as `strong` says.
pub fn coming(hang: Hang, part: f32, strong: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let width = line::coming();
            let points = edge(hang, width / 2.);
            let whole: f32 = lengths(&points).sum();
            let mut left = whole * part.clamp(0., 1.);
            let mut path = PathBuilder::stroke(width);
            path.move_to(points[0]);
            for (pair, long) in points.windows(2).zip(lengths(&points)) {
                if left <= 0. {
                    break;
                }
                let t = (left / long.max(f32::EPSILON)).min(1.);
                path.line_to(pair[0] + (pair[1] - pair[0]) * t);
                left -= long;
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, cx.look().ink.secondary.opacity(strong));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn lengths(points: &[Point<Pixels>]) -> impl Iterator<Item = f32> + '_ {
    points
        .windows(2)
        .map(|p| f32::from(p[1].x - p[0].x).hypot(f32::from(p[1].y - p[0].y)))
}

/// The lower edge with its two corners, left to right, `inside` the field.
fn edge(hang: Hang, inside: Pixels) -> Vec<Point<Pixels>> {
    let at = hang.bounds();
    let round = hang.corner().min(at.size.height);
    let r = f32::from(round - inside).max(0.);
    let turn = |x: Pixels, from: f32| {
        (0..=TURN).map(move |n| {
            let angle = from - std::f32::consts::FRAC_PI_2 * n as f32 / TURN as f32;
            point(
                x + px(angle.cos() * r),
                at.bottom() - round + px(angle.sin() * r),
            )
        })
    };
    turn(at.left() + round, std::f32::consts::PI)
        .chain(turn(at.right() - round, std::f32::consts::FRAC_PI_2))
        .collect()
}
