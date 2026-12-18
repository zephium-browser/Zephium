//! The quiet slip that lies under the chosen row of a list. There is one
//! for the whole list, so when the choice moves, the slip slides there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, fill, point, size as area, App, Bounds, ElementId, Hsla, IntoElement, Pixels,
    RenderOnce, Styled, Window,
};

use super::slide::slide;
use crate::material::{Outline, Reach, Relief};
use crate::motion::Slab;
use crate::tokens::{ActiveLook, Look, Pieces};

/// Where the chosen row lies. The row says so as it is laid out.
#[derive(Clone, Default)]
pub struct Place(Rc<Cell<Option<Spot>>>);

/// A row and where it lies.
type Spot = (usize, Bounds<Pixels>);

impl Place {
    /// Laid over the chosen row. `row` is which of them it is.
    pub fn here(&self, row: usize) -> impl IntoElement {
        let place = self.0.clone();
        canvas(
            move |bounds, _, _| place.set(Some((row, bounds))),
            |_, _, _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// What the list lies on, and what kind of row is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Sidebar,
    Window,
    Menu,
    /// A line of a menu that takes something away.
    Danger,
}

impl Ground {
    /// Lies on its list and is not only a tone.
    fn raised(self, look: &Look) -> bool {
        self == Self::Sidebar && look.sidebar_pieces == Pieces::Raised
    }
    fn tone(self, look: &Look) -> Hsla {
        match self {
            Self::Sidebar if self.raised(look) => look.raised.slip,
            Self::Sidebar | Self::Window => look.fill.slip,
            Self::Menu => look.fill.quiet_hover,
            Self::Danger => look.status.bad.wash,
        }
    }
}

/// The layer under the rows, as large as their list and painted before them.
#[derive(IntoElement)]
pub struct Slip {
    id: ElementId,
    place: Place,
    corner: Pixels,
    ground: Ground,
    /// Goes there without sliding, for a move the pointer has made already.
    at_once: bool,
}

impl Slip {
    pub fn new(id: impl Into<ElementId>, place: &Place, corner: Pixels) -> Self {
        Self {
            id: id.into(),
            place: place.clone(),
            corner,
            ground: Ground::Window,
            at_once: false,
        }
    }
    pub fn ground(mut self, ground: Ground) -> Self {
        self.ground = ground;
        self
    }
    pub fn at_once(mut self, at_once: bool) -> Self {
        self.at_once = at_once;
        self
    }
}

impl RenderOnce for Slip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let slab = window.use_keyed_state((self.id.clone(), "slab"), cx, |_, _| None::<Slab>);
        let last = window.use_keyed_state((self.id, "row"), cx, |_, _| None::<usize>);
        let (seen, place) = (self.place.0.clone(), self.place.0);
        let (corner, ground, at_once) = (self.corner, self.ground, self.at_once);
        canvas(
            // The rows are laid out after this, and the chosen one tells.
            move |_, _, _| seen.set(None),
            move |bounds, _, window, cx| {
                let Some((which, row)) = place.get() else {
                    slab.update(cx, |slab, _| *slab = None);
                    return;
                };
                let top = row.top() - bounds.top();
                let same = last.update(cx, |last, _| last.replace(which) == Some(which));
                // When only the list has moved, the slip moves with its row.
                let rests = slab.read(cx).is_some_and(|slab| !slab.moving());
                if at_once || same && rests {
                    slab.update(cx, |slab, _| {
                        if let Some(slab) = slab {
                            slab.jump(top, row.size.height);
                        }
                    });
                }
                let at = slide(&slab, top, row.size.height, window, cx);
                let slip = Bounds::new(
                    point(row.left(), bounds.top() + at.left()),
                    area(row.size.width, at.width()),
                );
                let look = cx.look();
                if ground.raised(&look) {
                    let corners = gpui::Corners::all(corner);
                    window.paint_drop_shadows(slip, corners, &look.shadow(look.slip_depth()));
                }
                window.paint_quad(fill(slip, ground.tone(&look)).corner_radii(corner));
                if ground.raised(&look) {
                    let edge = look.edge(Relief::Raised, Reach::Panel).turned(at.lean());
                    Outline::rounded(slip, corner).paint(&edge, window);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
