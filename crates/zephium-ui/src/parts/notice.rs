//! A small line that says what just happened or is happening, with at most a
//! button or two. It asks nothing.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::name::with_ending;
use super::{Handler, Held, Progress, Tone, Touch, Typed};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Notice {
    id: ElementId,
    sign: Sign,
    tone: Tone,
    words: SharedString,
    keeps_ending: bool,
    detail: Option<SharedString>,
    /// From 0 to 1, for something under way.
    part: Option<f32>,
    width: Option<Pixels>,
    set_in: bool,
    actions: Vec<AnyElement>,
    press: Option<Handler>,
}

impl Notice {
    pub fn new(id: impl Into<ElementId>, sign: Sign, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            sign,
            tone: Tone::Plain,
            words: words.into(),
            keeps_ending: false,
            detail: None,
            part: None,
            width: None,
            set_in: false,
            actions: Vec::new(),
            press: None,
        }
    }
    /// The words are a file's name, and its ending stays in sight.
    pub fn keeps_ending(mut self) -> Self {
        self.keeps_ending = true;
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn part(mut self, part: f32) -> Self {
        self.part = Some(part);
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// It lies in the sidebar, as the apps do, and not over the window.
    pub fn set_in(mut self) -> Self {
        self.set_in = true;
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = match self.tone {
            Tone::Plain => look.ink.secondary,
            Tone::Good => look.status.good.text,
            Tone::Wait => look.status.wait.text,
            Tone::Bad => look.status.bad.text,
        };
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let presses = self.press.is_some();
        let level = look.edge(Relief::Raised, Reach::Panel);
        let lit = level.gain(look.edge.hover_gain);
        let edge = if presses {
            warm.edge(level, lit, lit)
        } else {
            level
        };
        let corner = if self.set_in {
            radius::groove()
        } else {
            radius::card()
        };
        let spoken = match &self.detail {
            Some(detail) => format!("{}, {detail}", self.words).into(),
            None => self.words.clone(),
        };
        let el = div()
            .id(self.id)
            .role(if presses { Role::Button } else { Role::Status })
            .aria_label(spoken)
            .relative()
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8() + space::s2())
            .min_h(size::control_l())
            .pl(space::s12())
            .pr(if self.actions.is_empty() {
                space::s12()
            } else {
                space::s6()
            })
            .py(space::s6())
            .when_some(self.width, |el, width| el.w(width))
            .map(|el| {
                if self.set_in {
                    let piece = &look.raised;
                    el.bg(warm.tone(piece.tile, piece.tile_hover, piece.tile_pressed))
                        .shadow(look.shadow(look.slip_depth()))
                } else {
                    el.bg(look.tone.overlay).shadow(look.shadow(Depth::Overlay))
                }
            })
            .lit(corner, edge)
            .child(Glyph::new(self.sign).color(ink))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child({
                        let words = div().step(text::body()).text_color(look.ink.primary);
                        match self.keeps_ending {
                            true => words.child(with_ending(self.words)),
                            false => words.one_line().child(self.words),
                        }
                    })
                    .when_some(self.detail, |el, detail| {
                        el.child(
                            div()
                                .one_line()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .child(detail),
                        )
                    })
                    .when_some(self.part, |el, part| {
                        el.child(
                            div()
                                .pt(space::s4())
                                .pb(space::s2())
                                .child(Progress::new(part)),
                        )
                    }),
            )
            .when(!self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(self.actions),
                )
            })
            .when(presses && touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        if presses {
            touch.wire(el, self.press)
        } else {
            el
        }
    }
}
