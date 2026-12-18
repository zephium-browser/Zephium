//! The slip of material that lies under the chosen row of a list. There is one
//! for the whole list, so when the choice moves, the slip slides there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, fill, point, size as area, App, Bounds, ElementId, IntoElement, Pixels, RenderOnce,
    Styled, Window,
};

use super::slide::slide;
use crate::material::{Outline, Reach, Relief};
use crate::motion::Slab;
use crate::tokens::{ActiveLook, Look};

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
    Window,
    Menu,
    /// A line of a menu that takes something away.
    Danger,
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

/// Paints a slip of material.
fn paint_slip(
    bounds: Bounds<Pixels>,
    corner: Pixels,
    ground: Ground,
    lean: f32,
    look: &Look,
    window: &mut Window,
) {
    let tone = match ground {
        Ground::Window => look.fill.slip,
        Ground::Menu if look.is_dark() => look.fill.hover,
        Ground::Menu => look.fill.chosen,
        Ground::Danger => look.status.bad.wash,
    };
    // In a menu it is only a tone.
    let raised = ground == Ground::Window;
    if raised {
        window.paint_drop_shadows(
            bounds,
            gpui::Corners::all(corner),
            &look.shadow(look.slip_depth()),
        );
    }
    window.paint_quad(fill(bounds, tone).corner_radii(corner));
    if raised {
        let edge = look.edge(Relief::Raised, Reach::Panel).turned(lean);
        Outline::rounded(bounds, corner).paint(&edge, window);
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
                paint_slip(slip, corner, ground, at.lean(), &look, window);
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
