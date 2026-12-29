//! What the launcher over other apps is made of, on the window's own
//! material: the line one types in, a page at a glance, something that was
//! copied, and the foot. All of it has one size that never changes.

mod keys;
mod list;
mod piece;

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, Entity, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};
use gpui_component::input::{Input, InputState};

use super::field::under::{corner, pad};
use crate::material::{edge_layer, Reach, Relief};
use crate::parts::card::pane_edge;
use crate::parts::{Handler, Held, KeyHint, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

pub use keys::KeyCaps;
pub use list::{Choice, Kept, KeptDay};
pub use piece::{Origin, Piece, PieceLook};

/// The whole launcher: its light, and the ground where the system has no
/// material of its own.
pub fn sheet(cx: &App) -> Div {
    let look = cx.look();
    let ground = look.tone.material.opacity(look.sidebar_cover);
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .rounded(radius::window())
        .overflow_hidden()
        .when(look.sidebar_cover > 0., |el| el.bg(ground))
        .child(div().absolute().inset_0().child(edge_layer(
            radius::window(),
            look.edge(Relief::Raised, Reach::Window),
        )))
}

/// The line one types in. What Return leads to goes on after the words, so
/// the list is only read when it is something else.
#[derive(IntoElement)]
pub struct Line {
    input: Entity<InputState>,
    lead: AnyElement,
    typed: SharedString,
    rest: SharedString,
    hint: SharedString,
    /// The hint is news.
    says: bool,
    about: Option<Chip>,
    end: Option<AnyElement>,
}

/// What the line is about, before the words. A press lets it go.
pub struct Chip {
    /// Drawn [`size::icon_m`] large.
    pub mark: AnyElement,
    pub name: SharedString,
    pub press: Handler,
}

impl Line {
    pub fn new(input: Entity<InputState>, lead: impl IntoElement) -> Self {
        Self {
            input,
            lead: lead.into_any_element(),
            typed: "".into(),
            rest: "".into(),
            hint: "".into(),
            says: false,
            about: None,
            end: None,
        }
    }
    /// What stands at the end of it.
    pub fn end(mut self, end: Option<AnyElement>) -> Self {
        self.end = end;
        self
    }
    /// The words, and how what they lead to goes on after them.
    pub fn words(mut self, typed: impl Into<SharedString>, rest: impl Into<SharedString>) -> Self {
        self.typed = typed.into();
        self.rest = rest.into();
        self
    }
    /// What it says while nothing is typed.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = hint.into();
        self
    }
    pub fn says(mut self, says: bool) -> Self {
        self.says = says;
        self
    }
    pub fn about(mut self, about: Option<Chip>) -> Self {
        self.about = about;
        self
    }
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let about = self.about.map(|chip| {
            let touch = Touch::new(&"launcher-about".into(), Held::default(), window, cx);
            let el = div()
                .id("launcher-about")
                .role(Role::Button)
                .aria_label(chip.name.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s8())
                .h(size::control_m())
                .max_w(size::launcher() * 0.4)
                .pl(space::s8())
                .pr(space::s12())
                .rounded(radius::row())
                .bg(look.fill.slip)
                .step(text::label())
                .text_color(look.ink.primary)
                .child(div().flex_none().child(chip.mark))
                .child(div().min_w_0().one_line().child(chip.name));
            touch.wire(el, Some(chip.press))
        });
        let over = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .whitespace_nowrap()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s12())
            .h(size::launcher_line())
            .pl(space::s16())
            .pr(space::s16())
            .step(text::lead())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::launcher_mark())
                    .child(self.lead),
            )
            .children(about)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .when(self.typed.is_empty(), |el| {
                        el.child(
                            over()
                                .text_color(if self.says {
                                    look.ink.primary
                                } else {
                                    look.ink.tertiary
                                })
                                .child(self.hint.clone()),
                        )
                    })
                    .when(!self.typed.is_empty() && !self.rest.is_empty(), |el| {
                        el.child(
                            over()
                                .text_color(look.ink.tertiary)
                                // The words themselves only take their room.
                                .child(div().flex_none().invisible().child(self.typed.clone()))
                                .child(div().min_w_0().one_line().child(self.rest)),
                        )
                    })
                    .child(
                        over().text_color(look.ink.primary).child(
                            Input::new(&self.input)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(text::lead().line)
                                .text_size(text::lead().size)
                                .aria_label(self.hint),
                        ),
                    ),
            )
            .children(self.end.map(|end| div().flex_none().child(end)))
    }
}

/// The chosen page as it was seen last, in the room that a short list leaves.
#[derive(IntoElement)]
pub struct Glimpse {
    pub picture: Arc<RenderImage>,
    pub name: SharedString,
    /// Where it is, or how it is known.
    pub about: Vec<SharedString>,
    pub press: Handler,
}

impl Glimpse {
    pub fn height() -> Pixels {
        size::launcher_picture().1 + space::s8()
    }
}

impl RenderOnce for Glimpse {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"glimpse".into(), Held::default(), window, cx);
        let (wide, high) = size::launcher_picture();
        let picture = div()
            .relative()
            .flex_none()
            .w(wide)
            .h(high)
            .rounded(corner())
            .overflow_hidden()
            .child(
                img(self.picture)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded(corner()),
            )
            .child(edge_layer(corner(), pane_edge(&look)));
        let el = div()
            .id("glimpse")
            .flex()
            .flex_none()
            .items_end()
            .gap(space::s16())
            .h(Self::height())
            .pb(space::s8())
            .child(picture)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .pb(space::s4())
                    .gap(space::s2())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .lines(3)
                            .child(self.name),
                    )
                    .children(self.about.into_iter().map(|about| {
                        div()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .one_line()
                            .child(about)
                    })),
            );
        touch.wire(el, Some(self.press))
    }
}

/// What Return does with the chosen thing.
pub fn act(name: SharedString, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s6())
        .step(text::small())
        .text_color(cx.look().ink.secondary)
        .when(!name.is_empty(), |el| el.child(name))
        .child(KeyHint("↩".into()))
}

/// An amount worked out here, as large as it is long.
#[derive(IntoElement)]
pub struct Figure {
    /// What it was made from, where that has a name of its own.
    pub from: Option<(SharedString, SharedString)>,
    pub label: SharedString,
    pub value: SharedString,
    pub chosen: bool,
    pub press: Handler,
}

impl RenderOnce for Figure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"figure".into(), Held::default(), window, cx);
        let there = self.chosen && !self.value.is_empty();
        let long = self.value.chars().count() + self.from.as_ref().map_or(0, |f| f.1.len());
        let step = if long > 24 {
            text::heading()
        } else {
            text::display()
        };
        let side = |label: SharedString, value: SharedString, ink| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(space::s2())
                .child(
                    div()
                        .step(step)
                        .figures()
                        .one_line()
                        .text_color(ink)
                        .child(value),
                )
                .when(!label.is_empty(), |el| {
                    el.child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .one_line()
                            .child(label),
                    )
                })
        };
        let el = div()
            .id("figure")
            .role(Role::Button)
            .aria_label(self.value.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s24())
            .px(space::s16())
            .py(space::s24())
            .rounded(corner())
            .bg(if self.chosen {
                look.fill.slip
            } else {
                look.fill.quiet
            })
            .when_some(self.from, |el, (label, value)| {
                el.child(side(label, value, look.ink.secondary)).child(
                    Glyph::new(Sign::Forward)
                        .size(size::icon_l())
                        .color(look.ink.tertiary),
                )
            })
            .child(side(self.label, self.value, look.ink.primary).flex_1())
            // It is worked out a moment later where today's rates are needed.
            .when(there, |el| el.child(act("Copy".into(), cx)));
        touch.wire(el, Some(self.press))
    }
}

/// How high [`foot`] is.
pub fn foot_high() -> Pixels {
    size::control_l() + space::s4()
}

/// The line at the bottom, a tone apart from what lies above it.
pub fn foot(left: Vec<AnyElement>, right: Option<AnyElement>, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .h(foot_high())
        .px(pad())
        .border_t_1()
        .border_color(look.ink.primary.opacity(look.picture_line))
        .step(text::small())
        .text_color(look.ink.tertiary)
        .child(div().flex().items_center().gap(space::s2()).children(left))
        .children(right)
}

/// Something to do with the words, whatever was found, and its key.
#[derive(IntoElement)]
pub struct Deed {
    pub id: &'static str,
    pub name: SharedString,
    pub sign: Sign,
    pub keys: SharedString,
    pub press: Handler,
}

impl RenderOnce for Deed {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id.into(), Held::default(), window, cx);
        let near = touch.pointer(cx) != crate::parts::Pointer::Away;
        let ink = if near {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .h(size::control_s() + space::s4())
            .px(space::s8())
            .rounded(radius::row())
            .when(near, |el| el.bg(look.fill.quiet))
            .text_color(ink)
            .child(Glyph::new(self.sign).size(size::icon_s()).color(ink))
            .child(self.name)
            .child(KeyHint(self.keys));
        touch.wire(el, Some(self.press))
    }
}
