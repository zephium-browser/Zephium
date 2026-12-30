//! How things in the conversation change their place. Whatever opens or gives
//! way takes its room with it, so nothing below it jumps, and a thing that
//! stands elsewhere now goes there.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    point, size, AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, Style,
    Styled as _, Window,
};
use zephium_ui::tokens::{motion, space};

/// `child`, this wide, with only `part` of its height, and as faint as that.
pub(super) fn folded(part: f32, wide: Pixels, child: impl IntoElement) -> AnyElement {
    if part >= 1. {
        return child.into_any_element();
    }
    let seen = ((part - 0.35) / 0.65).clamp(0., 1.);
    let child = gpui::div().w_full().opacity(seen).child(child);
    Folded {
        part: part.max(0.),
        wide,
        child: child.into_any_element(),
    }
    .into_any_element()
}

struct Folded {
    part: f32,
    wide: Pixels,
    child: AnyElement,
}

impl Element for Folded {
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
        let room = size(
            AvailableSpace::Definite(self.wide),
            AvailableSpace::MinContent,
        );
        let whole = self.child.layout_as_root(room, window, cx);
        let style = Style {
            flex_shrink: 0.,
            size: size(self.wide.into(), (whole.height * self.part).into()),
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
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.prepaint_at(bounds.origin, window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.paint(window, cx)
        });
    }
}

#[derive(Clone, Copy)]
struct Spot {
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    since: Option<Instant>,
    /// The frame it was drawn in last.
    seen: u64,
}

/// Where each thing stands that may go elsewhere. It goes only while
/// something happens: whoever scrolls moves nothing.
#[derive(Default)]
pub(super) struct Spots {
    all: HashMap<u64, Spot>,
    stirs: Option<Instant>,
    frame: u64,
    still: bool,
}

fn eased(since: Instant) -> f32 {
    let part = since.elapsed().as_secs_f32() / motion::open().as_secs_f32();
    let left = 1. - part.clamp(0., 1.);
    1. - left * left * left
}

fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, part: f32) -> Bounds<Pixels> {
    let mid = |a: Pixels, b: Pixels| a + (b - a) * part;
    Bounds::new(
        point(
            mid(from.origin.x, to.origin.x),
            mid(from.origin.y, to.origin.y),
        ),
        size(
            mid(from.size.width, to.size.width),
            mid(from.size.height, to.size.height),
        ),
    )
}

impl Spot {
    fn now(&self) -> Bounds<Pixels> {
        self.since
            .map_or(self.to, |since| between(self.from, self.to, eased(since)))
    }
}

impl Spots {
    /// Something happened. What stands elsewhere now goes there.
    pub fn stir(&mut self) {
        self.stirs = Some(Instant::now());
    }

    /// A new frame. Whether anything is on its way.
    pub fn frame(&mut self, still: bool) -> bool {
        (self.frame, self.still) = (self.frame + 1, still);
        let frame = self.frame;
        self.all.retain(|_, spot| spot.seen + 2 >= frame);
        let goes = |since: Instant| since.elapsed() < motion::open();
        if self.stirs.is_some_and(|since| !goes(since)) {
            self.stirs = None;
        }
        !still && (self.stirs.is_some() || self.all.values().any(|s| s.since.is_some_and(goes)))
    }

    fn go(&mut self, key: u64, to: Bounds<Pixels>) -> Bounds<Pixels> {
        let (frame, still) = (self.frame, self.still || self.stirs.is_none());
        let spot = self.all.entry(key).or_insert(Spot {
            from: to,
            to,
            since: None,
            seen: frame,
        });
        spot.seen = frame;
        let far = |a: Pixels, b: Pixels| (a - b).abs() > space::s2();
        let moved = far(spot.to.origin.x, to.origin.x)
            || far(spot.to.origin.y, to.origin.y)
            || far(spot.to.size.height, to.size.height);
        if moved && !still {
            let now = spot.now();
            let since = match spot.since {
                // Its end moves while it is on its way there. It is not
                // begun anew for that.
                Some(since) if since.elapsed() < motion::open() => since,
                _ => {
                    spot.from = now;
                    Instant::now()
                }
            };
            spot.since = Some(since);
        }
        spot.to = to;
        if self.still || spot.since.is_some_and(|s| s.elapsed() >= motion::open()) {
            spot.since = None;
        }
        spot.now()
    }
}

/// `child`, which fills the place it is given, on its way there from where it
/// was.
pub(super) struct Goes {
    pub key: u64,
    pub size: gpui::Size<Pixels>,
    pub spots: Rc<RefCell<Spots>>,
    pub child: AnyElement,
}

impl Element for Goes {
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
        let now = self.spots.borrow_mut().go(self.key, bounds);
        let room = now.size.map(AvailableSpace::Definite);
        self.child.prepaint_as_root(now.origin, room, window, cx);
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

/// A place in which a thing can be found again.
pub(super) fn key(of: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn a_thing_goes_only_when_something_happened() {
        let at = |y: f32| Bounds::new(point(px(0.), px(y)), size(space::s32(), space::s32()));
        let mut spots = Spots::default();
        spots.frame(false);
        assert_eq!(spots.go(1, at(10.)), at(10.));
        // Somebody scrolls.
        assert_eq!(spots.go(1, at(200.)), at(200.));
        spots.stir();
        assert!(spots.frame(false));
        let on_the_way = spots.go(1, at(0.));
        assert!(on_the_way.origin.y > space::s32());
        // With less movement it is there.
        assert!(!spots.frame(true));
        assert_eq!(spots.go(1, at(0.)), at(0.));
    }
}
