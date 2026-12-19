//! The lines that hold the map together: to each branch, to the subject's
//! parts, between searches, and to what was kept.

use super::draw::Sight;
use super::*;
use gpui::{point, px, Pixels};
use zephium_ui::material::mix;
use zephium_ui::parts::found::Cable;

impl SearchLayer {
    /// The lines of the map, the pointed one bright and over the others.
    pub(super) fn lines(&self, sight: &Sight) -> Vec<Cable> {
        let look = &sight.look;
        let on = self.path.and_then(Self::arm_of);
        let map = &self.laid.map;
        // Solid, so lines that share a way do not add up.
        let solid = |ink: gpui::Hsla| look.tone.well.blend(ink);
        let link = solid(look.link);
        let mut out: Vec<(bool, Cable)> = Vec::new();
        let on_screen = |points: &[Point]| {
            points
                .iter()
                .map(|p| {
                    sight.point(
                        self.world(Rect {
                            origin: *p,
                            size: Point::default(),
                        })
                        .origin,
                    )
                })
                .collect::<Vec<_>>()
        };
        for (a, arm) in map.arms.iter().enumerate() {
            let t = self.arrived(Spot::Cell(a, 0), look);
            let Some(head) = self.head(a) else { continue };
            let off = head.origin.y - arm.head.origin.y;
            let mut points = arm.cable.clone();
            // Its end follows the heading while that glides.
            if points.len() > 2 {
                for p in points.iter_mut().rev().take(2) {
                    p.y += off;
                }
            }
            let bright = on == Some(a);
            let ink = if bright {
                mix(link, solid(look.ink.secondary), self.back.part())
            } else {
                let rest = if on.is_some() {
                    self.light(Some(a))
                } else {
                    1.
                };
                solid(look.link.opacity(rest * t))
            };
            out.push((
                bright,
                Cable {
                    points: on_screen(&points),
                    ink,
                    dot: true,
                },
            ));
        }
        out.sort_by_key(|(bright, _)| *bright);
        let quiet = |points: Vec<gpui::Point<Pixels>>| Cable {
            points,
            ink: link,
            dot: false,
        };
        let mut all: Vec<Cable> = Vec::new();
        if let Some((top, end)) = map.stem {
            // Down along the parts, and over to each row of them.
            let left = map.parts[0].origin.x;
            for rect in map.parts.iter().filter(|r| r.origin.x == left) {
                let at = Point::new(top.x, rect.center().y);
                let over = Point::new(left - 2., at.y);
                all.push(quiet(on_screen(&if at.y == end.y {
                    vec![top, at, over]
                } else {
                    vec![at, over]
                })));
            }
        }
        all.extend(
            map.past
                .iter()
                .filter(|p| p.1.len() > 1)
                .map(|(_, c)| quiet(on_screen(c))),
        );
        all.extend(out.into_iter().map(|(_, cable)| cable));
        // Cards kept from the map stay tied to what they came from.
        for (key, card) in &self.pulled {
            if let Some(from) = self.slot_of(*key) {
                all.push(Cable {
                    points: tie(sight.at(from), sight.at(*card))
                        .into_iter()
                        .map(|p| point(px(p.x), px(p.y)))
                        .collect(),
                    ink: link,
                    dot: true,
                });
            }
        }
        all
    }
}

/// A right-angled way from one thing to another, leaving and arriving at the
/// sides that face each other.
fn tie(a: Rect, b: Rect) -> Vec<Point> {
    let (from, to) = (a.center(), b.center());
    if b.end().y <= a.origin.y || b.origin.y >= a.end().y {
        let down = b.origin.y >= a.end().y;
        let y0 = if down { a.end().y } else { a.origin.y };
        let y1 = if down { b.origin.y } else { b.end().y };
        let middle = (y0 + y1) / 2.;
        vec![
            Point::new(from.x, y0),
            Point::new(from.x, middle),
            Point::new(to.x, middle),
            Point::new(to.x, y1),
        ]
    } else {
        let right = b.origin.x >= a.end().x;
        let x0 = if right { a.end().x } else { a.origin.x };
        let x1 = if right { b.origin.x } else { b.end().x };
        let middle = (x0 + x1) / 2.;
        vec![
            Point::new(x0, from.y),
            Point::new(middle, from.y),
            Point::new(middle, to.y),
            Point::new(x1, to.y),
        ]
    }
}
