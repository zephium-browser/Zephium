//! A collection as a folder: the pages in it look out at the top, and its
//! front, which carries the name, has a little of their light on it. It opens
//! under the pointer and for what is carried onto it. A folder that isn't there
//! yet is its own outline.

mod paper;

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, point, px, AnyElement, App, Bounds, Div, ElementId, Entity, Hsla,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, Point, RenderImage,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _,
    Window,
};

use super::place::apart;
use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, mix, Lit as _, Reach, Relief};
use crate::movement::Spring;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, motion, radius, size, space, text, ActiveLook as _, Depth, Look};
use paper::Papers;

/// How many pages look out of one.
pub const OUT: usize = 3;

/// What is on the front of one.
enum Front {
    /// It is there.
    Kept,
    /// It is only offered, so nothing of it is solid but the pages.
    Offered,
    /// A press makes one.
    New,
}

fn gap() -> Pixels {
    space::s16()
}

/// How many stand beside each other in a wide place, and how wide each is.
pub fn across(room: Pixels) -> (usize, Pixels) {
    let least = size::menu_wide();
    let many = ((room + gap()) / (least + gap())).floor().max(2.);
    (many as usize, (room - gap() * (many - 1.)) / many)
}

/// Two beside each other, in a card.
pub fn two(room: Pixels) -> (usize, Pixels) {
    (2, (room - space::s8()) / 2.)
}

/// One line of them, in a card or in a wide place.
pub fn line(folders: Vec<AnyElement>, card: bool) -> Div {
    let gap = if card { space::s8() } else { gap() };
    div().flex().gap(gap).pb(gap).children(folders)
}

#[derive(IntoElement)]
pub struct Folder {
    id: ElementId,
    wide: Pixels,
    name: SharedString,
    under: SharedString,
    pages: Vec<Option<Arc<RenderImage>>>,
    front: Front,
    editor: Option<AnyElement>,
    actions: Vec<AnyElement>,
    /// Something that fits is held over it.
    over: bool,
    cursor: bool,
    ring: bool,
    press: Option<Handler>,
}

/// What a folder this wide is made of, from its upper edge down.
#[derive(Clone, Copy)]
struct Shape {
    wide: Pixels,
    high: Pixels,
    /// Where its back begins beside the tab, and where its front does.
    shoulder: Pixels,
    front: Pixels,
    round: Pixels,
}

impl Shape {
    fn of(wide: Pixels) -> Self {
        let words = text::label().line + text::small().line + space::s2();
        let front = words + space::s12() * 2.;
        let shoulder = (wide * 0.055).max(space::s6()).round();
        let above = (wide * 0.33).round() + shoulder;
        Self {
            wide,
            high: above + front,
            shoulder,
            front: above,
            round: radius::card(),
        }
    }

    /// The back, with its tab at the left.
    fn back(self, at: Point<Pixels>, inset: Pixels, path: &mut PathBuilder) {
        let round = self.round - inset;
        let (left, top) = (at.x + inset, at.y + inset);
        let (right, bottom) = (at.x + self.wide - inset, at.y + self.high - inset);
        let shoulder = at.y + self.shoulder + inset;
        let (tab, slope) = (at.x + self.wide * 0.34, self.shoulder * 2.4);
        let arc = point(round, round);
        path.move_to(point(left, bottom - round));
        path.line_to(point(left, top + round));
        path.arc_to(arc, px(0.), false, true, point(left + round, top));
        path.line_to(point(tab, top));
        path.cubic_bezier_to(
            point(tab + slope, shoulder),
            point(tab + slope * 0.5, top),
            point(tab + slope * 0.5, shoulder),
        );
        path.line_to(point(right - round, shoulder));
        path.arc_to(arc, px(0.), false, true, point(right, shoulder + round));
        path.line_to(point(right, bottom - round));
        path.arc_to(arc, px(0.), false, true, point(right - round, bottom));
        path.line_to(point(left + round, bottom));
        path.arc_to(arc, px(0.), false, true, point(left, bottom - round));
        path.close();
    }
}

impl Folder {
    pub fn new(
        id: impl Into<ElementId>,
        wide: Pixels,
        name: impl Into<SharedString>,
        under: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            wide,
            name: name.into(),
            under: under.into(),
            pages: Vec::new(),
            front: Front::Kept,
            editor: None,
            actions: Vec::new(),
            over: false,
            cursor: false,
            ring: false,
            press: None,
        }
    }
    /// The outline of one that a press makes.
    pub fn none_yet(id: impl Into<ElementId>, wide: Pixels, name: impl Into<SharedString>) -> Self {
        Self {
            front: Front::New,
            ..Self::new(id, wide, name, SharedString::default())
        }
    }
    /// The pages that look out, the first of them in front. One that nobody
    /// has a picture of is a blank paper.
    pub fn pages(mut self, pages: Vec<Option<Arc<RenderImage>>>) -> Self {
        self.pages = pages;
        self.pages.truncate(OUT);
        self
    }
    /// It isn't there yet: a press on what stands under it makes it.
    pub fn offered(mut self) -> Self {
        self.front = Front::Offered;
        self
    }
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn over(mut self, over: bool) -> Self {
        self.over = over;
        self
    }
    pub fn cursor(mut self, cursor: bool, ring: bool) -> Self {
        self.cursor = cursor;
        self.ring = ring;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }

    pub fn height(wide: Pixels) -> Pixels {
        Shape::of(wide).high
    }
}

/// How far it is open, and where that is going.
fn opening(id: &ElementId, to: f32, window: &mut Window, cx: &mut App) -> f32 {
    let state: Entity<Spring> = window.use_keyed_state((id.clone(), "opens"), cx, |_, _| {
        Spring::at(to, motion::lift())
    });
    let (now, reduce) = (cx.background_executor().now(), cx.look().reduce_motion);
    let (at, moving) = state.update(cx, |spring, _| {
        spring.aim(to, motion::lift(), reduce);
        let moving = spring.step(now);
        (spring.value(), moving)
    });
    if moving {
        window.request_animation_frame();
    }
    at
}

fn outline(shape: Shape, ink: Hsla, dashed: bool) -> impl IntoElement {
    let wide = if dashed { line::link() } else { line::edge() };
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut path = PathBuilder::stroke(wide);
            if dashed {
                path = path.dash_array(&[space::s4(), space::s4()]);
            }
            shape.back(bounds.origin, wide / 2., &mut path);
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .absolute()
    .inset_0()
}

fn back(shape: Shape, tone: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let mut path = PathBuilder::fill();
            shape.back(bounds.origin, px(0.), &mut path);
            if let Ok(path) = path.build() {
                window.paint_path(path, tone);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A page that looks out, already turned as it lies. `part` says how far the
/// folder is open.
fn page(papers: &Papers, n: usize, shape: Shape, part: f32) -> Option<impl IntoElement> {
    let paper = papers.pages.get(n)?;
    let (wide, high) = papers.size;
    // The first in the middle, the others behind it at both sides.
    let (side, up) = match (n, papers.pages.len()) {
        (0, 2) => (-0.42, 0.),
        (1, 2) => (0.42, 0.06),
        (0, _) => (0., 0.),
        (1, _) => (-1., 0.3),
        _ => (1., 0.38),
    };
    let reach = shape.wide * 0.225 + space::s4() * part;
    let left = (shape.wide - wide) / 2. + reach * side;
    // Two that lie side by side in front have less of the way.
    let top = shape.shoulder * 0.9 + shape.wide * 0.09 * up - space::s8() * part;
    Some(
        img(paper.clone())
            .absolute()
            .left(left)
            .top(top - (high - papers.flat) / 2.)
            .w(wide)
            .h(high),
    )
}

/// How much lighter the front is than what else is raised.
const LIFTED: f32 = 0.07;

fn front(shape: Shape, papers: Option<&Papers>, offered: bool, part: f32, look: &Look) -> Div {
    let top = shape.front + space::s4() * part;
    let round = shape.round;
    let base = div()
        .absolute()
        .left_0()
        .right_0()
        .top(top)
        .bottom_0()
        .rounded(round);
    let light = papers.and_then(|papers| papers.light.clone());
    base.when(!offered, |el| {
        el.bg(mix(look.tone.raised, look.ink.primary, LIFTED))
            .shadow(look.shadow(Depth::Control))
    })
    .when(offered, |el| el.bg(look.tone.raised))
    .children(light.map(|light| {
        img(light)
            .absolute()
            .top_0()
            .left_0()
            .w(shape.wide)
            .h(shape.high - shape.front)
            .object_fit(gpui::ObjectFit::Fill)
            .rounded(round)
    }))
    .when(!offered, |el| {
        el.child(edge_layer(round, look.edge(Relief::Raised, Reach::Panel)))
    })
}

impl RenderOnce for Folder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let here = touch.pointer(cx) != Pointer::Away || self.cursor;
        let shape = Shape::of(self.wide);
        let new = matches!(self.front, Front::New);
        let offered = matches!(self.front, Front::Offered);
        let open = match (self.over, here && !new) {
            (true, _) => 1.6,
            (_, true) => 1.,
            _ => 0.,
        };
        let part = opening(&self.id, open, window, cx);
        let papers = Papers::of(&self.id, self.pages, self.wide, window, cx);
        // They come up out of it once they are drawn.
        let out = papers.as_ref().map_or(0., |papers| papers.out);
        let dashes = super::offer::dashes(warm, &look);
        let name = match self.editor {
            Some(editor) => div().child(editor),
            None => div().one_line().child(self.name.clone()),
        };
        let words = div()
            .absolute()
            .left(space::s12())
            .right(space::s12())
            .bottom(space::s12())
            .child(
                div()
                    .step(text::label())
                    .text_color(if new {
                        look.ink.secondary
                    } else {
                        look.ink.primary
                    })
                    .when(new, |el| {
                        el.flex().flex_col().gap(space::s6()).child(
                            Glyph::new(Sign::Add)
                                .size(size::icon_m())
                                .color(look.ink.secondary),
                        )
                    })
                    .child(name),
            )
            .when(!self.under.is_empty(), |el| {
                el.child(
                    div()
                        .pt(space::s2())
                        .one_line()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(self.under),
                )
            });
        let sheet = div().absolute().inset_0().map(|el| match self.front {
            Front::Kept => {
                el.child(back(shape, look.fill.rest))
                    .child(outline(shape, look.ink.faint, false))
            }
            _ => el.child(outline(shape, dashes, true)),
        });
        // What looks out never reaches past the front's lower edge.
        let inside = div()
            .absolute()
            .left_0()
            .right_0()
            .top(-space::s16())
            .h(shape.front + space::s16() + shape.round)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(space::s16() + shape.wide * 0.3 * (1. - out))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .opacity(out)
                    .children(papers.as_ref().into_iter().flat_map(|papers| {
                        (0..papers.pages.len())
                            .rev()
                            .filter_map(move |n| page(papers, n, shape, part))
                    })),
            );
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name)
            .aria_selected(self.cursor)
            .relative()
            .flex_none()
            .w(shape.wide)
            .h(shape.high)
            .child(sheet)
            .when(!new, |el| {
                el.child(inside)
                    .child(front(shape, papers.as_ref(), offered, part, &look))
            })
            .child(words)
            .when(offered, |el| {
                // The dashes go on over the pages, so it reads as one shape.
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(shape.front + space::s4() * part)
                        .bottom_0()
                        .rounded(shape.round)
                        .border_1()
                        .border_dashed()
                        .border_color(dashes),
                )
            })
            .when(self.ring, |el| el.child(focus_ring(shape.round, &look)))
            .when(here && !self.actions.is_empty(), |el| {
                el.child(
                    div().absolute().top(space::s6()).right(space::s6()).child(
                        apart(div())
                            .flex()
                            .gap(space::s2())
                            .p(space::s2())
                            .bg(look.tone.overlay)
                            .shadow(look.shadow(Depth::Control))
                            .lit(radius::groove(), look.edge(Relief::Raised, Reach::Control))
                            .children(self.actions),
                    ),
                )
            });
        touch.wire(el, self.press)
    }
}
