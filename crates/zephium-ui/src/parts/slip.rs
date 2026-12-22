//! The quiet slip that lies under the chosen row of a list. There is one
//! for the whole list, so when the choice moves, the slip slides there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, fill, point, size as area, App, Bounds, ContentMask, ElementId, Hsla, IntoElement,
    Pixels, RenderOnce, Styled, Window,
};

use super::slide::slide;
use crate::material::{Outline, Reach, Relief};
use crate::movement::Slab;
use crate::tokens::{space, ActiveLook, Look, Pieces};

/// Where the chosen row lies. The row says so as it is laid out.
#[derive(Clone, Default)]
pub struct Place(Rc<Cell<Option<Spot>>>);

/// A row, where it lies and where its list ends.
#[derive(Clone, Copy)]
struct Spot {
    row: u128,
    bounds: Bounds<Pixels>,
    list: Bounds<Pixels>,
}

impl Place {
    /// Laid over the chosen row. `row` is which of them it is.
    pub fn here(&self, row: u128) -> impl IntoElement {
        let place = self.0.clone();
        canvas(
            move |bounds, window, _| {
                let list = window.content_mask().bounds;
                place.set(Some(Spot { row, bounds, list }));
            },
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
    /// The line of tools.
    Tools,
}

impl Ground {
    /// Lies on its list and is not only a tone.
    fn raised(self, look: &Look) -> bool {
        self == Self::Tools || self == Self::Sidebar && look.chosen_row == Pieces::Raised
    }
    fn tone(self, look: &Look) -> Hsla {
        match self {
            Self::Sidebar if self.raised(look) => look.raised.slip,
            Self::Sidebar | Self::Window => look.fill.slip,
            Self::Menu => look.fill.quiet_hover,
            Self::Danger => look.status.bad.wash,
            Self::Tools => look.fill.plate,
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
        let last =
            window.use_keyed_state((self.id, "row"), cx, |_, _| None::<(u128, Bounds<Pixels>)>);
        let (seen, place) = (self.place.0.clone(), self.place.0);
        let (corner, ground, at_once) = (self.corner, self.ground, self.at_once);
        canvas(
            // The rows are laid out after this, and the chosen one tells.
            move |_, _, _| seen.set(None),
            move |bounds, _, window, cx| {
                let Some(Spot {
                    row: which,
                    bounds: row,
                    list,
                }) = place.get()
                else {
                    slab.update(cx, |slab, _| *slab = None);
                    return;
                };
                let top = row.top() - bounds.top();
                let before = *last.read(cx);
                let same = before.is_some_and(|(row, _)| row == which);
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
                // Between two lists it is seen in both.
                let moves = slab.read(cx).is_some_and(|slab| slab.moving());
                let ends = match before.filter(|_| moves) {
                    Some((_, before)) => before.union(&list),
                    None => list,
                };
                last.update(cx, |last, _| *last = Some((which, ends)));
                let slip = Bounds::new(
                    point(row.left(), bounds.top() + at.left()),
                    area(row.size.width, at.width()),
                );
                let look = cx.look();
                let raised = ground.raised(&look);
                // Let a fully visible sidebar row cast past the list's ends.
                // A row scrolling out of view still stops at the viewport.
                let bounds = if raised && ends.intersect(&slip) == slip {
                    ends.dilate(space::s8())
                } else {
                    ends
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    if raised && ground != Ground::Tools {
                        let corners = gpui::Corners::all(corner);
                        window.paint_drop_shadows(slip, corners, &look.shadow(look.slip_depth()));
                    }
                    window.paint_quad(fill(slip, ground.tone(&look)).corner_radii(corner));
                    if raised {
                        let reach = if ground == Ground::Tools {
                            Reach::Control
                        } else {
                            Reach::Panel
                        };
                        let edge = look.edge(Relief::Raised, reach).turned(at.lean());
                        Outline::rounded(slip, corner).paint(&edge, window);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}
