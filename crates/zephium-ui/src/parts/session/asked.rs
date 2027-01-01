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
    /// The key that answers so, while it is in front.
    pub key: Option<usize>,
    pub press: Option<Handler>,
}

impl Answered {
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
            .children(
                self.key
                    .map(|n| words(n.to_string(), text::caption(), 1, key, s).figures()),
            )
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

/// Words that keep their height where the lines give way.
fn whole(words: impl IntoElement) -> gpui::Div {
    div().flex_none().child(words)
}

/// So many lines of what it would do are always seen.
const FEW: usize = 2;

/// About how many lines words take where so many signs stand in one.
fn takes(words: &str, across: usize, most: usize) -> f32 {
    words.chars().count().div_ceil(across).min(most) as f32
}

#[derive(IntoElement)]
pub struct Asked {
    pub title: SharedString,
    /// Exactly what it would do, as it would do it.
    pub exact: SharedString,
    /// How many lines of that are left out.
    pub more: usize,
    /// It is a change, line by line.
    pub change: bool,
    /// Where it would do that.
    pub place: SharedString,
    /// What is known of it from itself.
    pub facts: SharedString,
    pub who: SharedString,
    /// What the agent says about it, which may be wrong.
    pub claims: SharedString,
    /// One answer below the other, each with its note beside it.
    pub listed: bool,
    /// How high what it would do may stand before it is turned through.
    pub tall: gpui::Pixels,
    /// How high all of it may be. Its lines give way and are turned through,
    /// so that what is asked and the answers stay in sight.
    pub most: gpui::Pixels,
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
        let change = self.change;
        // A new file begins nowhere else.
        let lines = self.exact.lines();
        let lines = lines.filter(|line| !(change && line.starts_with("@@ -0,0 ")));
        let exact = lines.map(|line| {
            // Where a change begins, in words instead of signs for a program.
            let begins = line.strip_prefix("@@ -").filter(|_| change);
            let begins = begins.and_then(|l| l.split_once(" +")?.1.split([',', ' ']).next());
            if let Some(at) = begins {
                return div()
                    .text_color(look.ink.tertiary)
                    .child(format!("from line {at}"));
            }
            let ink = match line.chars().next() {
                Some('+') if change => look.status.good.text,
                Some('-') if change => look.status.bad.text,
                _ => look.ink.primary,
            };
            // An empty line is as high as the others.
            let line = if line.is_empty() { " " } else { line };
            div().text_color(ink).child(line.to_owned())
        });
        let exact: Vec<_> = exact.collect();
        let exact_lines = exact.len();
        let notes = self.listed && self.answers.iter().any(|a| !a.note.is_empty());
        // Side by side, what an answer means beyond its name stands below.
        let below = self.answers.iter().filter(|a| !notes && !a.note.is_empty());
        let below: Vec<_> = below.map(|a| format!("{}: {}.", a.name, a.note)).collect();
        // What stands around the lines is never cut, so where even a few of
        // them have no room beside it, all of it is as high as it has to be.
        let gap = space::s12();
        let around = [
            (&*self.title, text::title(), 36, 4),
            (&*self.facts, text::label(), 44, 4),
            (&*self.claims, text::body(), 48, 6),
            (&*below.join(" "), text::small(), 56, 4),
        ];
        let around = around.into_iter().filter(|(words, ..)| !words.is_empty());
        let around =
            around.map(|(words, step, across, most)| step.line * takes(words, across, most) + gap);
        let few = text::body().line * exact_lines.min(FEW) as f32 + space::s16();
        let answers = match notes {
            true => (size::control_m() + space::s8()) * self.answers.len() as f32,
            false => size::control_l(),
        };
        let around = around.fold(space::s16() * 2. + gap, |all, one| all + one);
        let most = self.most.max(s.of(around + few + answers));
        div()
            .flex()
            .flex_col()
            .max_h(most)
            .gap(s.of(space::s12()))
            .p(s.of(space::s16()))
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .child(
                div()
                    .flex()
                    .flex_none()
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
                    .child(div().flex_1().min_w_0().child(words(
                        self.title,
                        text::title(),
                        4,
                        look.ink.primary,
                        s,
                    ))),
            )
            .when(!self.exact.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_h(s.of(few))
                        .gap(s.of(space::s4()))
                        .rounded(s.of(radius::row()))
                        .bg(look.fill.quiet)
                        .px(s.of(space::s12()))
                        .py(s.of(space::s8()))
                        .child(
                            div()
                                .id("asked-exact")
                                .min_h_0()
                                .max_h(self.tall)
                                .overflow_y_scroll()
                                .occlude()
                                .font_family(mono())
                                .text_size(step.size)
                                .line_height(step.line)
                                .text_color(look.ink.primary)
                                .children(exact),
                        )
                        .when(self.more > 0, |el| {
                            let more = match self.more {
                                1 => "and more".into(),
                                n => format!("and {n} more lines"),
                            };
                            el.child(words(more, text::small(), 1, look.ink.tertiary, s))
                        })
                        .when(!self.place.is_empty(), |el| {
                            el.child(words(self.place, text::small(), 1, look.ink.tertiary, s))
                        }),
                )
            })
            .when(!self.facts.is_empty(), |el| {
                el.child(whole(words(
                    self.facts,
                    text::label(),
                    4,
                    look.ink.primary,
                    s,
                )))
            })
            .when(!self.claims.is_empty(), |el| {
                let says = format!("{} says “{}”", self.who, self.claims);
                el.child(whole(words(says, text::body(), 6, look.ink.secondary, s)))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .when(notes, |el| el.flex_col().items_start())
                    .when(!notes, |el| el.flex_wrap())
                    .gap(s.of(space::s8()))
                    .children(self.answers.into_iter().enumerate().map(|(i, answer)| {
                        let note = match notes {
                            true => answer.note.clone(),
                            false => SharedString::default(),
                        };
                        div()
                            .flex()
                            .max_w_full()
                            .items_center()
                            .gap(s.of(space::s12()))
                            .child(answer.draw(i, &look, s))
                            .when(!note.is_empty(), |el| {
                                el.child(words(note, text::small(), 2, look.ink.tertiary, s))
                            })
                    })),
            )
            .when(!below.is_empty(), |el| {
                let below = below.join(" ");
                el.child(whole(words(below, text::small(), 4, look.ink.tertiary, s)))
            })
            .min_h(s.of(size::control_l()))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}
