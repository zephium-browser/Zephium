//! One thing the person is told: who says it, what it is, and what can be
//! answered. It is the same row whether an agent, a page, a download or the
//! clock says it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::place::apart;
use super::{Handler, Held, Name, Pointer, Touch, Typed};
use crate::material::{focus_ring, Lit};
use crate::tokens::{opacity, radius, size, space, text, ActiveLook};

/// What was said may take this many lines, and what it means as many.
const LINES: usize = 3;

#[derive(IntoElement)]
pub struct TellRow {
    id: ElementId,
    words: SharedString,
    lead: Option<AnyElement>,
    over: Option<SharedString>,
    means: Option<SharedString>,
    facts: Vec<(SharedString, SharedString)>,
    about: Option<SharedString>,
    tools: Vec<AnyElement>,
    holds: Option<AnyElement>,
    answers: Vec<AnyElement>,
    own: Option<AnyElement>,
    shown: bool,
    press: Option<Handler>,
}

fn some(words: impl Into<SharedString>) -> Option<SharedString> {
    Some(words.into()).filter(|words| !words.is_empty())
}

impl TellRow {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            lead: None,
            over: None,
            means: None,
            facts: Vec::new(),
            about: None,
            tools: Vec::new(),
            holds: None,
            answers: Vec::new(),
            own: None,
            shown: false,
            press: None,
        }
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    /// Who asks and where, over a question that stands for itself.
    pub fn over(mut self, over: impl Into<SharedString>) -> Self {
        self.over = some(over);
        self
    }
    /// What an answer would do, or what came of it.
    pub fn means(mut self, means: impl Into<SharedString>) -> Self {
        self.means = some(means);
        self
    }
    /// Something to check before answering. It is never cut short.
    pub fn fact(mut self, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.facts.push((name.into(), value.into()));
        self
    }
    /// When it was, and where it belongs.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = some(about);
        self
    }
    /// A small button that shows while the pointer or the keyboard is here.
    pub fn tool(mut self, tool: impl IntoElement) -> Self {
        self.tools.push(tool.into_any_element());
        self
    }
    /// Shows the small buttons at any time, for a hand that cannot hover.
    pub fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }
    /// What is asked about, where words don't show it.
    pub fn holds(mut self, holds: impl IntoElement) -> Self {
        self.holds = Some(holds.into_any_element());
        self
    }
    pub fn answer(mut self, answer: impl IntoElement) -> Self {
        self.answers.push(answer.into_any_element());
        self
    }
    /// An answer in words of one's own, while it is written.
    pub fn own(mut self, own: impl IntoElement) -> Self {
        self.own = Some(own.into_any_element());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for TellRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let focused = touch.shows_focus(window);
        let here = self.shown || focused || touch.pointer(cx) != Pointer::Away;
        let presses = self.press.is_some();
        let small = || {
            div()
                .step(text::small())
                .text_color(look.ink.secondary)
                .min_w_0()
        };
        let tools = !self.tools.is_empty();
        let room = (size::control_s() + space::s2()) * self.tools.len() as f32;
        let about = (tools || self.about.is_some()).then(|| {
            div()
                .relative()
                .h(text::small().line)
                .when(tools && here, |el| el.pr(room))
                .child(
                    small()
                        .one_line()
                        .figures()
                        .text_color(look.ink.tertiary)
                        .children(self.about),
                )
                .when(tools, |el| {
                    // They hold their place, so nothing moves when they show.
                    el.child(
                        apart(div())
                            .absolute()
                            .right_0()
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .gap(space::s2())
                            .opacity(if here { 1. } else { 0. })
                            .children(self.tools),
                    )
                })
        });
        let spoken = match &self.over {
            Some(over) => format!("{over}: {}", self.words).into(),
            None => self.words.clone(),
        };
        let first = match self.over {
            Some(_) => text::small().line,
            None => text::body().line,
        };
        let el =
            div()
                .id(self.id)
                .role(Role::ListItem)
                .aria_label(spoken)
                .relative()
                .flex()
                .flex_none()
                .items_start()
                .gap(space::s8() + space::s2())
                .px(space::s12())
                .py(space::s8())
                .rounded(radius::groove())
                .when(presses, |el| {
                    el.cursor_pointer().bg(warm.tone(
                        gpui::transparent_black(),
                        look.fill.quiet.opacity(0.6),
                        look.fill.quiet_pressed,
                    ))
                })
                .children(self.lead.map(|lead| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(size::icon_m())
                        .h(first)
                        .child(lead)
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(space::s2())
                        .children(self.over.map(|over| {
                            small().text_color(look.ink.tertiary).child(Name::new(over))
                        }))
                        .child(
                            div()
                                .step(text::body())
                                .text_color(look.ink.primary)
                                // What asks for an answer is said in full.
                                .when(self.answers.is_empty(), |el| el.lines(LINES))
                                .child(self.words),
                        )
                        .children(self.means.map(|means| {
                            small()
                                .when(self.answers.is_empty(), |el| el.lines(LINES))
                                .child(means)
                        }))
                        .children(self.facts.into_iter().map(|(name, value)| {
                            div()
                                .flex()
                                .gap(space::s8())
                                .child(
                                    small()
                                        .flex_none()
                                        .text_color(look.ink.tertiary)
                                        .child(name),
                                )
                                .child(small().flex_1().text_color(look.ink.primary).child(value))
                        }))
                        .children(self.holds)
                        .children(about)
                        .when(!self.answers.is_empty(), |el| {
                            el.child(
                                apart(div())
                                    .flex()
                                    .flex_wrap()
                                    .gap(space::s6())
                                    .pt(space::s6())
                                    .children(self.answers),
                            )
                        })
                        .children(self.own.map(|own| apart(div()).pt(space::s6()).child(own))),
                )
                .when(presses && focused, |el| {
                    el.child(focus_ring(radius::groove(), &look))
                });
        if presses {
            touch.wire(el, self.press)
        } else {
            touch.near(el)
        }
    }
}

/// An answer too long for a button: all its words, on a line of its own.
#[derive(IntoElement)]
pub struct Reply {
    id: ElementId,
    words: SharedString,
    held: Held,
    press: Option<Handler>,
}

impl Reply {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            held: Held::default(),
            press: None,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.held.disabled = disabled;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Reply {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let ground = super::button::ground(warm, false, &look);
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.words.clone())
            .relative()
            .w_full()
            .px(space::s12())
            .py(space::s6())
            .rounded(radius::groove())
            .bg(ground.tone)
            .shadow(look.shadow(ground.depth))
            .when_some(ground.edge, |el, edge| el.lit(radius::groove(), edge))
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .step(text::body())
            .text_color(look.ink.primary)
            .child(self.words)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}
