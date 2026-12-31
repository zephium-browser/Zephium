//! A page that is seen large while it is read stands small at the foot once
//! there is an answer. It goes there, so nobody has to look for it again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    point, px, size, AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window,
};
use zephium_ui::tokens::motion;

use super::super::layer::eased;
use super::super::{Camera, Point, Rect};

/// Something that is put further away than this goes there. Less is how it
/// comes in, or a line of words more above it.
const STEP: f32 = 7.;

struct Spot {
    from: Rect,
    to: Rect,
    since: Option<Instant>,
}

/// Where each thing of an answer stands on the canvas.
#[derive(Default)]
pub(in crate::shell::answer) struct Spots(HashMap<u64, Spot>);

impl Spots {
    /// Where the thing is now that it is to stand at `to`.
    pub(super) fn go(&mut self, key: u64, to: Rect, still: bool) -> Rect {
        let spot = self.0.entry(key).or_insert(Spot {
            from: to,
            to,
            since: None,
        });
        let now = spot.now();
        let far = |a: Point, b: Point| (a.x - b.x).abs().max((a.y - b.y).abs());
        let step = far(spot.to.origin, to.origin).max(far(spot.to.size, to.size));
        if step > STEP && !still {
            (spot.from, spot.since) = (now, Some(Instant::now()));
        }
        spot.to = to;
        if still || !spot.moves() {
            spot.since = None;
        }
        spot.now()
    }

    pub fn moving(&self) -> bool {
        self.0.values().any(Spot::moves)
    }

    /// Notes where something stands that does not go anywhere.
    pub fn note(&mut self, key: u64, at: Rect) {
        let since = None;
        self.0.insert(
            key,
            Spot {
                from: at,
                to: at,
                since,
            },
        );
    }

    /// Where a thing stands once it has arrived.
    pub fn of(&self, key: u64) -> Option<Rect> {
        self.0.get(&key).map(|s| s.to)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Spot {
    fn moves(&self) -> bool {
        self.since.is_some_and(|at| at.elapsed() < motion::open())
    }

    fn now(&self) -> Rect {
        let Some(part) = self.since.map(eased) else {
            return self.to;
        };
        let mid = |a: Point, b: Point| a + (b - a).scaled(part);
        Rect {
            origin: mid(self.from.origin, self.to.origin),
            size: mid(self.from.size, self.to.size),
        }
    }
}

/// `child` in a place of a known size, on its way there from where it was.
pub(super) struct Glide {
    pub key: u64,
    pub size: gpui::Size<Pixels>,
    pub spots: Rc<RefCell<Spots>>,
    pub sight: (Camera, Rect),
    pub still: bool,
    /// What it stands in moves it.
    pub rides: bool,
    pub child: AnyElement,
}

impl Element for Glide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            flex_shrink: 0.,
            size: size(self.size.width.into(), self.size.height.into()),
            ..Style::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (camera, view) = self.sight;
        let zoom = camera.zoom();
        let at = |p: gpui::Point<Pixels>| Point::new(p.x.into(), p.y.into());
        let to = Rect {
            origin: camera.world(at(bounds.origin), view),
            size: Point::new(bounds.size.width.into(), bounds.size.height.into())
                .scaled(zoom.recip()),
        };
        let now = match self.rides {
            true => {
                self.spots.borrow_mut().note(self.key, to);
                to
            }
            false => self.spots.borrow_mut().go(self.key, to, self.still),
        };
        let (origin, room) = if now == to {
            (bounds.origin, bounds.size)
        } else {
            let now = camera.project(now, view);
            (
                point(px(now.origin.x), px(now.origin.y)),
                size(px(now.size.x), px(now.size.y)),
            )
        };
        let room = room.map(AvailableSpace::Definite);
        self.child.prepaint_as_root(origin, room, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_goes_only_where_it_is_put_anew() {
        let mut spots = Spots::default();
        let (large, small) = (
            Rect::new(0., 80., 540., 340.),
            Rect::new(0., 500., 176., 160.),
        );
        assert_eq!(spots.go(1, large, false), large);
        let nudged = Rect::new(0., 82., 540., 340.);
        assert_eq!(spots.go(1, nudged, false), nudged);
        assert!(!spots.moving());
        let on_the_way = spots.go(1, small, false);
        assert!(spots.moving() && on_the_way.origin.y < 300.);
        assert_eq!(spots.of(1), Some(small));
        assert_eq!(spots.go(1, large, true), large);
        assert!(!spots.moving());
    }
}
