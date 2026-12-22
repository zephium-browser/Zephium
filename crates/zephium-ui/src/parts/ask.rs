//! A question that waits for the person: who asks and for what in the first
//! line, what it means under it, and the answers.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::{Avatar, Tone, Typed};
use crate::material::{Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Step};

/// One exact thing the answer is about: "To", "anna@mail.example".
#[derive(Clone)]
pub struct AskFact {
    pub name: SharedString,
    pub value: SharedString,
}

/// The same sheet wherever something asks. Over a page or the canvas it is a
/// raised panel; in a list of them it lies flat.
#[derive(IntoElement)]
pub struct Ask {
    id: ElementId,
    sign: Sign,
    /// Who it is about, in place of the sign.
    avatar: Option<Avatar>,
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
    tone: Tone,
    over: Option<SharedString>,
    asks: SharedString,
    means: Vec<SharedString>,
    facts: Vec<AskFact>,
    inside: Vec<AnyElement>,
    aside: Vec<AnyElement>,
    answers: Vec<AnyElement>,
    width: Option<Pixels>,
    lies: Lies,
}

/// What it lies on.
#[derive(Clone, Copy, PartialEq)]
enum Lies {
    Over,
    Flat,
    Bare,
}

impl Ask {
    pub fn new(id: impl Into<ElementId>, sign: Sign, asks: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            sign,
            avatar: None,
            picture: None,
            tone: Tone::Plain,
            over: None,
            asks: asks.into(),
            means: Vec::new(),
            facts: Vec::new(),
            inside: Vec::new(),
            aside: Vec::new(),
            answers: Vec::new(),
            width: None,
            lies: Lies::Over,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// Who it is about, seen large in place of its sign.
    pub fn avatar(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(avatar);
        self
    }
    /// The mark of the thing it is about, in its own shape.
    pub fn picture(mut self, picture: std::sync::Arc<gpui::RenderImage>) -> Self {
        self.picture = Some(picture);
        self
    }
    /// The work it comes from, over the question.
    pub fn over(mut self, over: impl Into<SharedString>) -> Self {
        self.over = Some(over.into());
        self
    }
    /// What an answer would mean, in a sentence of its own.
    pub fn means(mut self, means: impl Into<SharedString>) -> Self {
        let means = means.into();
        if !means.is_empty() {
            self.means.push(means);
        }
        self
    }
    pub fn fact(mut self, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.facts.push(AskFact {
            name: name.into(),
            value: value.into(),
        });
        self
    }
    /// Something to fill in.
    pub fn inside(mut self, inside: impl IntoElement) -> Self {
        self.inside.push(inside.into_any_element());
        self
    }
    /// A way out that is neither answer, at the other side.
    pub fn aside(mut self, aside: impl IntoElement) -> Self {
        self.aside.push(aside.into_any_element());
        self
    }
    /// The answers in reading order. The last stands in the corner, nearest
    /// to the hand: give the safe one last.
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// One of a list of them.
    pub fn flat(mut self) -> Self {
        self.lies = Lies::Flat;
        self
    }
    /// In a panel that is there already.
    pub fn bare(mut self) -> Self {
        self.lies = Lies::Bare;
        self
    }
}

impl RenderOnce for Ask {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (wash, ink) = match self.tone {
            Tone::Plain => (look.fill.quiet, look.ink.primary),
            Tone::Good => (look.status.good.wash, look.status.good.text),
            Tone::Wait => (look.status.wait.wash, look.status.wait.text),
            Tone::Bad => (look.status.bad.wash, look.status.bad.text),
        };
        let spoken = self.asks.clone();
        let plain = self.facts.is_empty() && self.inside.is_empty();
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(space::s4())
            .step(text::body())
            .text_color(look.ink.secondary)
            .children(self.over.map(|over| {
                div()
                    .one_line()
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(over)
            }))
            .child(
                div()
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.asks),
            )
            .children(self.means.into_iter().map(|means| div().child(means)))
            .when(!self.facts.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .mt(space::s4())
                        .px(space::s12())
                        .py(space::s6())
                        .rounded(radius::groove())
                        .bg(look.fill.quiet)
                        .children(self.facts.into_iter().map(|fact| {
                            div()
                                .flex()
                                .items_start()
                                .gap(space::s12())
                                .py(space::s2())
                                .child(
                                    div()
                                        .flex_none()
                                        .w(size::control_l())
                                        .step(Step {
                                            line: text::label().line,
                                            ..text::small()
                                        })
                                        .text_color(look.ink.tertiary)
                                        .child(fact.name),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .step(text::label())
                                        .text_color(look.ink.primary)
                                        .child(fact.value),
                                )
                        })),
                )
            })
            .children(
                self.inside
                    .into_iter()
                    .map(|inside| div().mt(space::s8()).child(inside)),
            );
        // In a list, a question that is only words has its answers beside it.
        let beside =
            self.lies == Lies::Flat && plain && self.aside.is_empty() && self.answers.len() < 3;
        let mut answers = self.answers;
        let near = beside.then(|| std::mem::take(&mut answers)).map(|near| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .self_center()
                .gap(space::s8())
                .children(near)
        });
        let foot = (!answers.is_empty() || !self.aside.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .pt(space::s4())
                .children(self.aside)
                .child(div().flex_1())
                .children(answers)
        });
        let el: Stateful<gpui::Div> = div()
            .id(self.id)
            .role(if self.lies == Lies::Flat {
                Role::Group
            } else {
                Role::AlertDialog
            })
            .aria_label(spoken)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s12())
            .p(space::s16())
            .when_some(self.width, |el, width| el.w(width))
            .child(
                div()
                    .flex()
                    .gap(space::s12())
                    .child(match (self.avatar, self.picture) {
                        (Some(avatar), _) => avatar.into_any_element(),
                        (None, Some(picture)) => gpui::img(picture)
                            .flex_none()
                            .size(size::control_l())
                            .into_any_element(),
                        (None, None) => div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(size::control_l())
                            .rounded(radius::groove())
                            .bg(wash)
                            .child(Glyph::new(self.sign).size(size::icon_l()).color(ink))
                            .into_any_element(),
                    })
                    .child(words)
                    .children(near),
            )
            .children(foot);
        let edge = look.edge(Relief::Raised, Reach::Panel);
        match self.lies {
            Lies::Bare => el,
            Lies::Flat => el.bg(look.tone.raised).lit(radius::card(), edge),
            Lies::Over => el
                .occlude()
                .bg(look.tone.overlay)
                .shadow(look.shadow(Depth::Overlay))
                .lit(radius::card(), edge),
        }
    }
}
