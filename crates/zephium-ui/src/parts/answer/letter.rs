//! Words written for someone else, as they would go out. Nothing is sent from
//! here.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::{rule, words, Scale, Trace};
use crate::tokens::{line, radius, space, text, ActiveLook, Look};

#[derive(IntoElement)]
pub struct Letter {
    pub to: SharedString,
    pub subject: SharedString,
    pub body: SharedString,
    /// What can be done with it.
    pub act: AnyElement,
    pub trace: Trace,
    pub scale: Scale,
}

const NAMES: f32 = 64.;

fn head(
    name: &'static str,
    value: SharedString,
    trace: &Trace,
    look: &Look,
    s: Scale,
) -> gpui::Div {
    div()
        .flex()
        .items_baseline()
        .py(s.of(space::s8()))
        .border_b(line::edge())
        .border_color(rule(look))
        .child(
            words(name, text::small(), 1, look.ink.tertiary, s)
                .flex_none()
                .w(s.at(NAMES)),
        )
        .child((trace.words(value, text::label(), 2, look.ink.primary, s)).flex_1())
}

impl RenderOnce for Letter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let body: Vec<SharedString> = self
            .body
            .split('\n')
            .map(|line| line.trim_end().to_owned().into())
            .collect();
        div()
            .flex()
            .flex_col()
            .px(s.of(space::s16()))
            .pt(s.of(space::s8()))
            .pb(s.of(space::s12()))
            .rounded(s.of(radius::groove()))
            .bg(look.fill.quiet)
            .when(!self.to.is_empty(), |el| {
                el.child(head("To", self.to, &self.trace, &look, s))
            })
            .when(!self.subject.is_empty(), |el| {
                el.child(head("Subject", self.subject, &self.trace, &look, s))
            })
            .child(
                div()
                    .py(s.of(space::s12()))
                    .flex()
                    .flex_col()
                    .children(body.into_iter().map(|line| {
                        if line.is_empty() {
                            div().h(s.of(space::s12()))
                        } else {
                            (self.trace).words(line, text::reading(), 40, look.ink.primary, s)
                        }
                    })),
            )
            .child(div().flex().justify_end().child(self.act))
    }
}
