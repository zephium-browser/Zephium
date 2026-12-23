//! A line of something that is still being filled in: it takes its height, and
//! gives it back, step by step, so that what stands under it goes along and
//! nothing jumps.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    size, AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId,
    GlobalElementId, InspectorElementId, LayoutId, Pixels, Style, Window,
};

use super::Scale;
use crate::tokens::motion;

/// How high each line is, or is on its way to be.
#[derive(Clone, Default)]
pub struct Heights(Rc<RefCell<HashMap<u64, Height>>>);

struct Height {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

/// A line that grows by less than this is only drawn at another size.
const STEP: f32 = 4.;

impl Height {
    fn now(&self) -> f32 {
        let part = self.since.map_or(1., part);
        self.from + (self.to - self.from) * part
    }

    fn moves(&self) -> bool {
        self.since.is_some_and(|at| at.elapsed() < motion::open())
    }

    fn go(&mut self, to: f32, still: bool) -> f32 {
        if (self.to - to).abs() > STEP && !still {
            (self.from, self.since) = (self.now(), Some(Instant::now()));
        }
        self.to = to;
        if still || !self.moves() {
            (self.from, self.since) = (to, None);
        }
        self.now()
    }
}

fn part(since: Instant) -> f32 {
    let gone = since.elapsed().as_secs_f32() / motion::open().as_secs_f32();
    1. - (1. - gone.min(1.)).powi(3)
}

impl Heights {
    /// How high this line is now that what is in it is `to` high.
    fn of(&self, key: u64, to: f32, still: bool) -> (f32, bool) {
        let mut all = self.0.borrow_mut();
        let new = Height {
            from: to,
            to,
            since: None,
        };
        let high = all.entry(key).or_insert(new);
        (high.go(to, still), high.moves())
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }
}

pub struct Settles {
    pub key: u64,
    pub heights: Heights,
    pub wide: Pixels,
    /// How much of its height it has as it comes in or goes.
    pub share: f32,
    pub still: bool,
    pub scale: Scale,
    pub child: AnyElement,
}

impl Element for Settles {
    type RequestLayoutState = gpui::Size<Pixels>;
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
    ) -> (LayoutId, gpui::Size<Pixels>) {
        let room = size(
            AvailableSpace::Definite(self.wide),
            AvailableSpace::MinContent,
        );
        let own = self.child.layout_as_root(room, window, cx);
        let one = f32::from(self.scale.at(1.));
        let (high, moves) = self
            .heights
            .of(self.key, f32::from(own.height) / one, self.still);
        if moves {
            window.request_animation_frame();
        }
        let style = Style {
            flex_shrink: 0.,
            size: size(
                self.wide.into(),
                self.scale.at(high * self.share.clamp(0., 1.)).into(),
            ),
            ..Style::default()
        };
        (window.request_layout(style, None, cx), own)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        own: &mut gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The child fills the line where it is higher than it needs to be.
        let high = bounds.size.height.max(own.height);
        let room = size(self.wide, high).map(AvailableSpace::Definite);
        (self.child).prepaint_as_root(bounds.origin, room, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        own: &mut gpui::Size<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let cut = f32::from(own.height - bounds.size.height) > 0.5;
        let mask = cut.then_some(ContentMask { bounds });
        window.with_content_mask(mask, |window| self.child.paint(window, cx));
    }
}

#[test]
fn a_line_goes_to_its_height_and_stays_there_when_it_is_only_seen_closer() {
    let heights = Heights::default();
    assert_eq!(heights.of(1, 40., false), (40., false));
    assert_eq!(heights.of(1, 41., false), (41., false));
    let (high, moves) = heights.of(1, 80., false);
    assert!(moves && high < 60.);
    assert_eq!(heights.of(1, 80., true), (80., false));
}
