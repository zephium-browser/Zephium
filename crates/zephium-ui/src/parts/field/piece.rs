//! What is on the piece beneath the line: where the words go on the left, who
//! answers in the middle, what is added on the right. And what Return does.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::parts::{Handler, Held, Tooltip, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{size, space, text, ActiveLook, Depth};

/// Between the piece's edge and what is on it.
pub(super) fn around() -> Pixels {
    (size::field_row() - size::control_m()) / 2.
}

/// How far from a button on it a menu stands, to lie as far from the piece as
/// what the words lead to.
pub fn gap() -> Pixels {
    around() + space::s8()
}

/// The three places on it. The middle stays in the middle whatever stands
/// beside it.
#[derive(Default)]
pub struct Piece {
    left: Vec<AnyElement>,
    middle: Option<AnyElement>,
    right: Vec<AnyElement>,
    /// How much of what stands at its sides is seen.
    sides: Option<f32>,
}

impl Piece {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn left(mut self, left: impl IntoElement) -> Self {
        self.left.push(left.into_any_element());
        self
    }
    pub fn middle(mut self, middle: impl IntoElement) -> Self {
        self.middle = Some(middle.into_any_element());
        self
    }
    pub fn right(mut self, right: impl IntoElement) -> Self {
        self.right.push(right.into_any_element());
        self
    }
    pub fn sides(mut self, part: f32) -> Self {
        self.sides = Some(part);
        self
    }
    /// One thing alone stands in the middle.
    pub fn draw(self) -> Div {
        let part = self.sides.unwrap_or(1.);
        let side = || {
            div()
                .opacity(part)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(space::s4())
        };
        div()
            .flex()
            .items_center()
            .size_full()
            // Their signs stand under the sign of the line.
            .px(space::s8() + space::s2())
            .pb(space::s2())
            .gap(space::s4())
            .child(side().when(part > 0., |el| el.children(self.left)))
            .children(self.middle.map(|middle| div().flex_none().child(middle)))
            .child(
                side()
                    .justify_end()
                    .when(part > 0., |el| el.children(self.right)),
            )
    }
}

/// A choice on the piece: a mark, what is chosen, and more about it. It opens
/// what there is to choose from.
#[derive(IntoElement)]
pub struct Choice {
    id: ElementId,
    /// What is chosen with it, for who can't see it.
    about: SharedString,
    name: SharedString,
    lead: Option<AnyElement>,
    detail: Option<SharedString>,
    /// Nothing is chosen yet: it only offers to.
    offers: bool,
    /// There is only room for the mark.
    short: bool,
    open: bool,
    press: Option<Handler>,
    /// It opens on the way down, as every menu does. Inside `Opens`
    /// that sees to it.
    opens: bool,
}

impl Choice {
    pub fn new(
        id: impl Into<ElementId>,
        about: impl Into<SharedString>,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            about: about.into(),
            name: name.into(),
            lead: None,
            detail: None,
            offers: false,
            short: false,
            open: false,
            press: None,
            opens: false,
        }
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn detail(mut self, detail: Option<SharedString>) -> Self {
        self.detail = detail;
        self
    }
    pub fn offers(mut self) -> Self {
        self.offers = true;
        self
    }
    pub fn short(mut self, short: bool) -> Self {
        self.short = short;
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    /// Opens something of its own, so the press can be held and taken to it.
    pub fn on_open(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.opens = true;
        self.on_press(press)
    }
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let round = size::control_m() / 2.;
        let tone = if self.open {
            look.fill.quiet_on
        } else {
            warm.tone(
                gpui::transparent_black(),
                look.fill.quiet_hover,
                look.fill.quiet_pressed,
            )
        };
        let ink = if self.offers && !self.open {
            warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary)
        } else {
            look.ink.primary
        };
        let help = self
            .short
            .then(|| Tooltip::new(format!("{}: {}", self.about, self.name)));
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("{}: {}", self.about, self.name))
            .aria_expanded(self.open)
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s6())
            .h(size::control_m())
            .pl(space::s8())
            .pr(if self.offers && !self.short {
                space::s12()
            } else {
                space::s8()
            })
            .rounded(round)
            .bg(tone)
            .whitespace_nowrap()
            .children(self.lead.map(|lead| div().flex_none().child(lead)))
            .when(!self.short, |el| {
                el.child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(text::label())
                        .text_color(ink)
                        .child(self.name),
                )
                .when_some(self.detail, |el, detail| {
                    el.child(
                        div()
                            .flex_none()
                            .step(text::label())
                            .text_color(look.ink.tertiary)
                            .child(detail),
                    )
                })
            })
            .when(!self.offers, |el| {
                el.child(
                    Glyph::new(Sign::Down)
                        .size(space::s12())
                        .color(look.ink.tertiary),
                )
            })
            .when_some(help, |el, help| {
                el.tooltip(move |_, cx| help.clone().view(cx))
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        match self.press {
            Some(press) if self.opens => touch.opens(
                el,
                Default::default(),
                Rc::new(move |_, window, cx| press(window, cx)),
            ),
            press => touch.wire(el, press),
        }
    }
}

/// Something that comes along with the question, and one press leaves out.
#[derive(IntoElement)]
pub struct Along {
    id: ElementId,
    name: SharedString,
    lead: AnyElement,
    short: bool,
    press: Handler,
}

impl Along {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        lead: impl IntoElement,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            lead: lead.into_any_element(),
            short: false,
            press: Rc::new(press),
        }
    }
    pub fn short(mut self, short: bool) -> Self {
        self.short = short;
        self
    }
}

impl RenderOnce for Along {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let high = size::control_s();
        let help = Tooltip::new(format!("Leave out {}", self.name));
        // The mark gives way to what a press does.
        let mark = div()
            .relative()
            .flex_none()
            .size(size::mark())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .opacity(1. - warm.heat)
                    .child(self.lead),
            )
            .child(
                div().absolute().top_0().left_0().opacity(warm.heat).child(
                    Glyph::new(Sign::Close)
                        .size(size::mark())
                        .color(look.ink.primary),
                ),
            );
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("Leave out {}", self.name))
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s6())
            .h(high)
            .px(space::s8())
            .rounded(high / 2.)
            .bg(warm.tone(
                look.fill.quiet,
                look.fill.quiet_hover,
                look.fill.quiet_pressed,
            ))
            .child(mark)
            .when(!self.short, |el| {
                el.child(
                    div()
                        .min_w_0()
                        .one_line()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .child(self.name),
                )
            })
            .tooltip(move |_, cx| help.clone().view(cx))
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(high / 2., &look))
            });
        touch.wire(el, Some(self.press))
    }
}

/// What Return does, at the end of the line. What costs nothing is a quiet
/// key; what costs is in ink and says how much.
#[derive(IntoElement)]
pub struct Return {
    name: SharedString,
    price: Option<SharedString>,
    press: Handler,
}

impl Return {
    pub fn new(
        name: impl Into<SharedString>,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            price: None,
            press: Rc::new(press),
        }
    }
    pub fn price(mut self, price: Option<SharedString>) -> Self {
        self.price = price;
        self
    }
}

impl RenderOnce for Return {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"field-return".into(), Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        // Its corners share their centres with the line's.
        let high = size::field_bar() - space::s6() * 2.;
        let round = high / 2.;
        let costs = self.price.is_some();
        let (sign, edge) = if costs {
            (look.ink.on_ink, look.main_edge())
        } else {
            (
                look.ink.secondary,
                look.edge(Relief::Raised, Reach::Control),
            )
        };
        let name = match &self.price {
            Some(price) => format!("{}, {price}", self.name),
            None => self.name.to_string(),
        };
        let el = div()
            .id("field-return")
            .role(Role::Button)
            .aria_label(name)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(space::s6())
            .h(high)
            .min_w(high)
            .rounded(round)
            .shadow(look.shadow(Depth::Slab))
            .map(|el| {
                if costs {
                    el.bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(look.main.top, 0.),
                        gpui::linear_color_stop(look.main.bottom, 1.),
                    ))
                } else {
                    el.bg(warm.tone(look.fill.slab, look.fill.slab_hover, look.fill.slab_hover))
                }
            })
            .lit(round, edge)
            .when_some(self.price, |el, price| {
                el.pl(space::s12()).pr(space::s8()).child(
                    div()
                        .step(text::label())
                        .figures()
                        .text_color(look.ink.on_ink)
                        .child(price),
                )
            })
            .child(Glyph::new(Sign::Return).size(size::mark()).color(sign))
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        touch.wire(el, Some(self.press))
    }
}

/// One plain line at the top of what the words lead to: something to know
/// before Return.
pub fn note(sign: Sign, words: impl Into<SharedString>, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::control_l())
        .px(space::s8())
        .step(text::body())
        .text_color(look.ink.secondary)
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(size::control_s())
                .child(
                    Glyph::new(sign)
                        .size(size::icon_s())
                        .color(look.ink.secondary),
                ),
        )
        .child(div().min_w_0().one_line().child(words.into()))
}
