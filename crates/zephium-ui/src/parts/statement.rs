//! What an empty room says about itself: one heading, a sentence, and a few
//! facts under each other.

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::Typed;
use crate::sign::{Glyph, Sign};
use crate::tokens::{size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Statement {
    sign: Sign,
    name: SharedString,
    about: SharedString,
    facts: Vec<(SharedString, SharedString)>,
}

impl Statement {
    pub fn new(sign: Sign, name: impl Into<SharedString>, about: impl Into<SharedString>) -> Self {
        Self {
            sign,
            name: name.into(),
            about: about.into(),
            facts: Vec::new(),
        }
    }
    pub fn fact(mut self, name: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        self.facts.push((name.into(), value.into()));
        self
    }
}

impl RenderOnce for Statement {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let wide = size::ask();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(wide)
            .child(
                Glyph::new(self.sign)
                    .size(size::control_m())
                    .color(look.ink.secondary),
            )
            .child(
                div()
                    .mt(space::s16())
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(self.name),
            )
            .child(
                div()
                    .mt(space::s8())
                    .step(text::reading())
                    .text_color(look.ink.secondary)
                    .child(self.about),
            )
            .child(
                div()
                    .mt(space::s24())
                    .flex()
                    .flex_col()
                    .gap(space::s12())
                    .children(self.facts.into_iter().map(|(name, value)| {
                        div()
                            .flex()
                            .gap(space::s16())
                            .step(text::body())
                            .child(
                                div()
                                    .flex_none()
                                    .w(size::kept())
                                    .text_color(look.ink.tertiary)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(look.ink.primary)
                                    .child(value),
                            )
                    })),
            )
    }
}
