//! What it wants to know or to do, with its own choices. The way to answer
//! is a press or the number that stands on it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::Scale;
use crate::look::text::mono;
use crate::material::{edge_layer, Lit as _, Reach, Relief};
use crate::parts::answer::words;
use crate::parts::{Handler, Typed as _};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Look};

#[derive(Clone)]
pub struct Answered {
    pub name: SharedString,
    pub note: SharedString,
    pub main: bool,
    pub press: Option<Handler>,
}

impl Answered {
    /// With the number that answers it, from 1.
    pub fn draw(self, n: usize, look: &Look, s: Scale) -> impl IntoElement {
        let h = s.at(32.);
        let m = look.main;
        let (ink, key) = match self.main {
            true => (look.ink.on_ink, look.ink.on_ink.opacity(0.6)),
            false => (look.ink.primary, look.ink.tertiary),
        };
        let hover = match self.main {
            true => m.hover_top,
            false => look.fill.quiet_hover,
        };
        let press = self.press.clone();
        div()
            .id(("answer", n))
            .role(Role::Button)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(s.of(space::s8()))
            .h(h)
            .pl(s.of(space::s12()))
            .pr(s.of(space::s12()))
            .rounded(h / 2.)
            .shadow(look.shadow(Depth::Control))
            .map(|el| match self.main {
                true => el.bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(m.top, 0.),
                    gpui::linear_color_stop(m.bottom, 1.),
                )),
                false => el.bg(look.fill.rest),
            })
            .child(words(self.name, text::label(), 1, ink, s))
            .child(words(n.to_string(), text::caption(), 1, key, s).figures())
            .when(!self.main, |el| {
                el.child(edge_layer(
                    h / 2.,
                    look.edge(Relief::Raised, Reach::Control),
                ))
            })
            .when_some(press, |el, press| {
                let key = press.clone();
                el.cursor_pointer()
                    .tab_index(0)
                    .hover(move |el| el.bg(hover))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        press(window, cx);
                    })
                    .on_key_down(move |e: &KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            key(window, cx);
                        }
                    })
            })
    }
}

#[derive(IntoElement)]
pub struct Asked {
    pub title: SharedString,
    /// Why, in its own words.
    pub why: SharedString,
    /// Exactly what it would do, as it would do it.
    pub exact: SharedString,
    /// Where it would do that.
    pub place: SharedString,
    pub answers: Vec<Answered>,
    pub scale: Scale,
}

impl RenderOnce for Asked {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = s.step(text::body());
        let dot = s.at(8.);
        let corner = s.of(radius::card());
        let notes = self.answers.iter().any(|a| !a.note.is_empty());
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .p(s.of(space::s16()))
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(s.of(space::s8()))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(s.of(text::title().line))
                            .child(div().size(dot).rounded_full().bg(look.status.wait.solid)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(words(self.title, text::title(), 4, look.ink.primary, s))
                            .when(!self.why.is_empty(), |el| {
                                el.child(
                                    words(self.why, text::body(), 4, look.ink.secondary, s)
                                        .pt(s.of(space::s4())),
                                )
                            }),
                    ),
            )
            .when(!self.exact.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s4()))
                        .rounded(s.of(radius::row()))
                        .bg(look.fill.quiet)
                        .px(s.of(space::s12()))
                        .py(s.of(space::s8()))
                        .child(
                            div()
                                .font_family(mono())
                                .text_size(step.size)
                                .line_height(step.line)
                                .text_color(look.ink.primary)
                                .child(self.exact),
                        )
                        .when(!self.place.is_empty(), |el| {
                            el.child(words(self.place, text::small(), 1, look.ink.tertiary, s))
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .when(notes, |el| el.flex_col().items_start())
                    .when(!notes, |el| el.flex_wrap())
                    .gap(s.of(space::s8()))
                    .children(self.answers.into_iter().enumerate().map(|(i, answer)| {
                        let note = answer.note.clone();
                        div()
                            .flex()
                            .max_w_full()
                            .items_center()
                            .gap(s.of(space::s12()))
                            .child(answer.draw(i + 1, &look, s))
                            .when(!note.is_empty(), |el| {
                                el.child(words(note, text::small(), 2, look.ink.tertiary, s))
                            })
                    })),
            )
            .min_h(s.of(size::control_l()))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}
