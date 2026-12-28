//! What the launcher over other apps is made of, on the window's own
//! material: the line one types in, the few things of this hour, the first
//! thing found when it has more to show than words, and the foot.

mod piece;

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, ElementId, Entity, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};
use gpui_component::input::{Input, InputState};

use super::field::under::{corner, pad};
use crate::material::{edge_layer, Reach, Relief};
use crate::parts::card::pane_edge;
use crate::parts::{Changed, Handler, Held, KeyHint, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

pub use piece::{Piece, PieceLook};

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
        }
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
    }
}

/// One of the few things offered before anything is typed.
pub struct Tile {
    pub name: SharedString,
    /// Drawn [`size::launcher_app`] large.
    pub mark: AnyElement,
}

/// The things of this hour, one press each.
#[derive(IntoElement)]
pub struct Tiles {
    id: ElementId,
    tiles: Vec<Tile>,
    chosen: Option<usize>,
    over: Option<Changed<usize>>,
    press: Option<Changed<usize>>,
}

impl Tiles {
    /// How many stand beside each other.
    pub const MANY: usize = 8;

    pub fn new(id: impl Into<ElementId>, tiles: Vec<Tile>) -> Self {
        Self {
            id: id.into(),
            tiles,
            chosen: None,
            over: None,
            press: None,
        }
    }
    pub fn chosen(mut self, chosen: Option<usize>) -> Self {
        self.chosen = chosen;
        self
    }
    pub fn on_over(mut self, over: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.over = Some(Rc::new(over));
        self
    }
    pub fn on_press(mut self, press: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Tiles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = radius::groove();
        let (over, press, chosen, id) = (self.over, self.press, self.chosen, self.id.clone());
        let many = self.tiles.len();
        let tiles: Vec<_> = self
            .tiles
            .into_iter()
            .enumerate()
            .map(|(i, tile)| {
                let key = (id.clone(), SharedString::from(i.to_string())).into();
                let touch = Touch::new(&key, Held::default(), window, cx).part();
                let press = press
                    .clone()
                    .map(|press| -> Handler { Rc::new(move |window, cx| press(i, window, cx)) });
                let here = chosen == Some(i);
                let over = over.clone().filter(|_| !here);
                let el = div()
                    .id(("tile", i))
                    .role(Role::ListItem)
                    .aria_label(tile.name.clone())
                    .aria_selected(here)
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .pt(space::s12())
                    .pb(space::s8())
                    .px(space::s4())
                    .gap(space::s8())
                    .rounded(corner)
                    .when(here, |el| el.bg(look.fill.slip))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(size::launcher_app())
                            .child(tile.mark),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .step(text::small())
                            .text_color(if here {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            })
                            .child(div().min_w_0().one_line().child(tile.name)),
                    );
                div()
                    .id(("tile-place", i))
                    .flex_1()
                    .min_w_0()
                    .when_some(over, |el, over| {
                        el.on_mouse_move(move |_, window, cx| over(i, window, cx))
                    })
                    .child(touch.wire(el, press))
            })
            .collect();
        div()
            .id(self.id)
            .role(Role::List)
            .flex()
            .flex_none()
            .gap(space::s2())
            .children(tiles)
            // Fewer keep the size they have when there are more.
            .children((many..Self::MANY).map(|_| div().flex_1().min_w_0()))
    }
}

/// The first thing found, when a picture of it says more than its name.
#[derive(IntoElement)]
pub struct First {
    pub picture: Arc<RenderImage>,
    pub name: SharedString,
    /// Where it is now.
    pub about: SharedString,
    pub detail: SharedString,
    /// What Return does with it.
    pub act: SharedString,
    pub chosen: bool,
    pub press: Handler,
}

impl First {
    pub fn height() -> Pixels {
        size::launcher_picture().1 + space::s8() * 2.
    }
}

impl RenderOnce for First {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"first".into(), Held::default(), window, cx);
        let (wide, high) = size::launcher_picture();
        let inner = radius::inner(corner(), space::s4());
        let el = div()
            .id("first")
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_none()
            .h(Self::height())
            .p(space::s8())
            .gap(space::s16())
            .rounded(corner())
            .when(self.chosen, |el| el.bg(look.fill.slip))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(wide)
                    .h(high)
                    .rounded(inner)
                    .overflow_hidden()
                    .child(
                        img(self.picture)
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .rounded(inner),
                    )
                    .child(edge_layer(inner, pane_edge(&look))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(space::s2())
                    .child(
                        div()
                            .step(text::title())
                            .text_color(look.ink.primary)
                            .lines(2)
                            .child(self.name),
                    )
                    .child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.secondary)
                            .one_line()
                            .child(self.about),
                    )
                    .child(
                        div()
                            .step(text::body())
                            .text_color(look.ink.tertiary)
                            .one_line()
                            .child(self.detail),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .self_end()
                    .children(self.chosen.then(|| act(self.act, cx))),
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
