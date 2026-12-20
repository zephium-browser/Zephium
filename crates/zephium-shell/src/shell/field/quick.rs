//! A single copy target, with room for both sides of a conversion.
use super::{Pick, Shell};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Role,
    StatefulInteractiveElement, Styled,
};
use zephium_search::Quick;
use zephium_ui::parts::{KeyHint, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

impl Shell {
    pub(super) fn quick_card(
        &self,
        answer: &Quick,
        width: Pixels,
        cx: &Context<Self>,
    ) -> (AnyElement, Pixels) {
        let look = cx.look();
        let narrow = width < size::field_closed() + space::s32();
        let pair = answer.from.is_some();
        let stacked = pair && (narrow || answer.value.chars().count() > 13);
        let big = if pair || narrow || answer.value.chars().count() > 16 {
            text::heading()
        } else {
            text::display()
        };
        let value = |label: &str, value: &str| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_1()
                .when(!label.is_empty(), |el| {
                    el.child(
                        div()
                            .step(text::small())
                            .one_line()
                            .text_color(look.ink.secondary)
                            .child(label.to_owned()),
                    )
                })
                .child(
                    div()
                        .step(big)
                        .figures()
                        .one_line()
                        .text_color(look.ink.primary)
                        .child(value.to_owned()),
                )
        };
        let label = if answer.label.is_empty() {
            gpui::px(0.)
        } else {
            text::small().line
        };
        let line = big.line + label;
        let height = space::s16() * 2.
            + if stacked {
                line * 2. + space::s12()
            } else {
                line
            };
        let copy = Pick::Copy(Box::new(answer.clone()));
        let press = self.on_shell(cx, move |s, w, cx| s.pick(copy.clone(), w, cx));
        let body = div()
            .flex()
            .min_w_0()
            .flex_1()
            .gap(space::s12())
            .when(stacked, |el| el.flex_col())
            .when(!stacked, |el| el.items_center())
            .when_some(answer.from.as_ref(), |el, (label, v)| {
                el.child(value(label, v)).when(!stacked, |el| {
                    el.child(
                        Glyph::new(Sign::Next)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
                })
            })
            .child(value(&answer.label, &answer.value));
        let card = div()
            .id("copy-answer")
            .role(Role::Button)
            .aria_label(format!("Copy {}", answer.copy))
            .flex()
            .flex_none()
            .h(height)
            .px(space::s16())
            .items_center()
            .gap(space::s12())
            .bg(look.fill.quiet)
            .rounded(radius::groove())
            .cursor_pointer()
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s6())
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child("Copy")
                    .child(KeyHint("↩".into())),
            )
            .on_click(move |_, w, cx| press(w, cx));
        (card.into_any_element(), height)
    }
}
