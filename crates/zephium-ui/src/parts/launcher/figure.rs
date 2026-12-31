//! What was worked out: the answer itself, large, on the piece.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, px, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::Row;
use crate::parts::Typed;
use crate::tokens::{size, space, text};

#[derive(IntoElement)]
pub struct Figure {
    pub value: SharedString,
    /// Quieter, after it.
    pub unit: SharedString,
    pub about: SharedString,
    pub chosen: bool,
    /// The same in what is next to it, as rows.
    pub others: Vec<Row>,
}

impl RenderOnce for Figure {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = super::glass(cx);
        let long = self.value.chars().count() + self.unit.chars().count();
        // With others beside it there is room for less.
        let step = match long + if self.others.is_empty() { 0 } else { 4 } {
            0..=14 => text::figure(),
            15..=22 => text::display(),
            23..=36 => text::heading(),
            _ => text::lead(),
        };
        let inset = size::launcher_in();
        div()
            .flex()
            .size_full()
            .p(inset)
            .pb(px(0.))
            .gap(inset)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h(size::launcher_face().1)
                    .justify_center()
                    .items_center()
                    .px(space::s16())
                    .rounded(super::inner())
                    .when(self.chosen, |el| el.bg(look.fill.slip))
                    .child(
                        div()
                            .flex()
                            .max_w_full()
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
                    .when(!self.about.is_empty(), |el| {
                        el.child(
                            div()
                                .pt(space::s4())
                                .step(text::about())
                                .text_color(look.ink.secondary)
                                .child(self.about),
                        )
                    }),
            )
            .children((!self.others.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(size::launcher_face().0)
                    .children(self.others)
            }))
    }
}
