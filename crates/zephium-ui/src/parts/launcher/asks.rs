//! A question whole, with its answers, where else the look of a thing is.

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::{glass, Do};
use crate::parts::{Button, ButtonSize, Typed};
use crate::tokens::{space, text};

#[derive(IntoElement)]
pub struct Asks {
    pub title: SharedString,
    pub lines: Vec<SharedString>,
    pub does: Vec<Do>,
}

impl RenderOnce for Asks {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = glass(cx);
        let said = self.lines.into_iter().filter(|line| !line.is_empty());
        div()
            .flex()
            .flex_col()
            .size_full()
            .p(space::s16())
            .gap(space::s6())
            .child(
                div()
                    .step(text::named())
                    .text_color(look.ink.primary)
                    .lines(2)
                    .child(self.title),
            )
            .children(said.map(|line| {
                div()
                    .step(text::about())
                    .text_color(look.ink.secondary)
                    .lines(3)
                    .child(line)
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(space::s8())
                    .children(self.does.into_iter().map(|does| {
                        let press = does.press;
                        Button::new(does.id, does.name)
                            .size(ButtonSize::Medium)
                            .kind(does.kind)
                            .on_press(move |window, cx| press(window, cx))
                    })),
            )
    }
}
