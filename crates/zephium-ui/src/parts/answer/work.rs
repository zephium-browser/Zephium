//! A run while it works: what was asked, the plan for it, and the lines of
//! work that came out of it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::{words, Scale};
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::{RunMark, RunState, Typed as _};
use crate::tokens::{line, radius, space, text, ActiveLook, Depth};

/// What was asked, with what happens now.
#[derive(IntoElement)]
pub struct Asked {
    pub question: SharedString,
    pub state: RunState,
    /// What it does now, or what happened.
    pub now: SharedString,
    /// What was kept, when it did not finish.
    pub kept: SharedString,
    pub plan: Vec<SharedString>,
    /// What the person can do about it.
    pub acts: Vec<AnyElement>,
    pub scale: Scale,
}

impl RenderOnce for Asked {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let live = matches!(self.state, RunState::Working(_) | RunState::Starting);
        let (now_step, now_ink) = if live {
            (text::body(), look.ink.secondary)
        } else {
            (text::reading(), look.ink.primary)
        };
        let last = self.plan.len().saturating_sub(1);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .p(s.at(20.))
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .child(words(self.question, text::title(), 6, look.ink.primary, s))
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
                            .h(s.of(now_step.line))
                            .child(RunMark::new(self.state).size(s.at(14.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(s.of(space::s2()))
                            .child(words(self.now, now_step, 4, now_ink, s))
                            .when(!self.kept.is_empty(), |el| {
                                el.child(words(self.kept, text::small(), 3, look.ink.tertiary, s))
                            }),
                    ),
            )
            .when(!self.acts.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(s.of(space::s8()))
                        .children(self.acts),
                )
            })
            .when(!self.plan.is_empty(), |el| {
                el.child(
                    div()
                        .pt(s.of(space::s12()))
                        .border_t(line::edge())
                        .border_color(super::rule(&look))
                        .flex()
                        .flex_col()
                        .children(self.plan.into_iter().enumerate().map(|(i, step)| {
                            div()
                                .flex()
                                .items_stretch()
                                .gap(s.of(space::s12()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_none()
                                        .items_center()
                                        .w(s.at(14.))
                                        .child(
                                            words(
                                                (i + 1).to_string(),
                                                text::caption(),
                                                1,
                                                look.ink.tertiary,
                                                s,
                                            )
                                            .figures()
                                            .mt(s.of(space::s2())),
                                        )
                                        .when(i < last, |el| {
                                            el.child(
                                                div()
                                                    .flex_1()
                                                    .w(line::link())
                                                    .my(s.of(space::s2()))
                                                    .bg(look.link),
                                            )
                                        }),
                                )
                                .child(
                                    words(step, text::body(), 3, look.ink.secondary, s)
                                        .flex_1()
                                        .pb(s.of(if i < last { space::s8() } else { space::s2() })),
                                )
                        })),
                )
            })
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}

/// The name of one line of work, with how far it is.
#[derive(IntoElement)]
pub struct WorkLine {
    pub name: SharedString,
    pub state: RunState,
    /// Such as how much it read.
    pub end: SharedString,
    pub scale: Scale,
}

impl RenderOnce for WorkLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let live = matches!(self.state, RunState::Working(_));
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .when(live, |el| {
                el.child(RunMark::new(self.state).size(s.at(14.)))
            })
            .child(
                words(
                    self.name,
                    text::title(),
                    1,
                    if live {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    },
                    s,
                )
                .flex_1(),
            )
            .child(
                words(self.end, text::small(), 1, look.ink.tertiary, s)
                    .flex_none()
                    .figures(),
            )
    }
}
