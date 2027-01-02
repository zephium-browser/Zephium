//! What goes out of sight at the top or the foot grows faint before it is
//! gone, so that no line cuts through the words. There is no ground of its own
//! under a conversation to fade into: the rows in the outermost strips are
//! drawn once more in a few slices, each a little fainter than the one before.

use std::rc::Rc;

use gpui::{
    div, point, px, AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, LayoutId,
    ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _, Window,
};
use zephium_ui::tokens::space;

use super::rows::Ends;

/// So many slices, each a little over three points high.
const SLICES: usize = 8;

/// The rows in the outermost strips, this high at the most.
pub(super) type Outer = Rc<dyn Fn(Pixels) -> Ends>;

/// Draws one of them once more.
pub(super) type Again = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

pub(super) fn reach() -> Pixels {
    space::s24() + space::s4()
}

pub(super) struct Softened {
    pub rows: AnyElement,
    pub outer: Outer,
    pub again: Again,
}

pub(super) struct Drawn {
    whole: Bounds<Pixels>,
    slices: Vec<(Bounds<Pixels>, AnyElement)>,
}

impl Element for Softened {
    type RequestLayoutState = ();
    type PrepaintState = Drawn;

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
        (self.rows.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        self.rows.prepaint(window, cx);
        let ends = (self.outer)(reach());
        let mut whole = bounds;
        whole.origin.y += ends.above;
        whole.size.height -= ends.above + ends.below;
        let mut slices = vec![];
        for slice in 0..SLICES * 2 {
            let (reach, up) = match slice < SLICES {
                true => (ends.above, true),
                false => (ends.below, false),
            };
            if reach <= px(0.) {
                continue;
            }
            // From the edge of the place inwards.
            let step = slice % SLICES;
            let high = reach / SLICES as f32;
            let mut there = bounds;
            there.origin.y = match up {
                true => bounds.top() + high * step as f32,
                false => bounds.bottom() - high * (step + 1) as f32,
            };
            there.size.height = high;
            let part = (step as f32 + 0.5) / SLICES as f32;
            for (row, at) in ends.rows.iter().filter(|(_, at)| at.intersects(&there)) {
                let mut again = div()
                    .id(("soft", row * SLICES * 2 + slice))
                    .w(at.size.width)
                    .opacity(part * part * (3. - 2. * part))
                    // Only to be seen. The row itself is there to be read out.
                    .role(gpui::Role::Group)
                    .a11y_synthetic_children(|copy| copy.parent_node().set_hidden())
                    .child((self.again)(*row, window, cx))
                    .into_any_element();
                let room = gpui::size(
                    AvailableSpace::Definite(at.size.width),
                    AvailableSpace::MinContent,
                );
                let origin = point(at.origin.x, at.origin.y);
                window.with_content_mask(Some(ContentMask { bounds: there }), |window| {
                    again.prepaint_as_root(origin, room, window, cx)
                });
                slices.push((there, again));
            }
        }
        Drawn { whole, slices }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = drawn.whole;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.rows.paint(window, cx)
        });
        for (bounds, slice) in &mut drawn.slices {
            let bounds = *bounds;
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                slice.paint(window, cx)
            });
        }
    }
}
