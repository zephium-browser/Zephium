//! What was worked out: the answer itself, large, on the piece.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
};

use super::row::deeds;
use super::Do;
use crate::parts::Typed;
use crate::tokens::{size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Figure {
    pub value: SharedString,
    /// Quieter, after it.
    pub unit: SharedString,
    pub about: SharedString,
    pub does: Vec<Do>,
    pub held: bool,
}

impl Figure {
    pub fn height() -> Pixels {
        text::figure().line + space::s16() * 2.
    }
}

impl RenderOnce for Figure {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let long = self.value.chars().count() + self.unit.chars().count();
        let step = match long {
            0..=14 => text::figure(),
            15..=22 => text::display(),
            23..=36 => text::heading(),
            _ => text::lead(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(Self::height())
            .pl(size::launcher_edge())
            .pr(size::launcher_in() + space::s6())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(size::launcher_lead())
                    .mr(size::launcher_words() - size::launcher_edge() - size::launcher_lead())
                    .step(text::large())
                    .text_color(look.ink.tertiary)
                    .child("="),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(space::s12())
                    .step(step)
                    .figures()
                    .text_color(look.ink.primary)
                    .child(div().min_w_0().one_line().child(self.value))
                    .when(!self.unit.is_empty(), |el| {
                        el.child(div().text_color(look.ink.secondary).child(self.unit))
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .mx(space::s16())
                    .step(text::about())
                    .text_color(look.ink.secondary)
                    .child(self.about),
            )
            .child(deeds(self.does, self.held))
    }
}
