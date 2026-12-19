//! Things in their order: the days of a trip, or what to do first.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::{words, Cite, Scale, Trace};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, space, text, ActiveLook};

#[derive(Clone)]
pub struct Step {
    /// What it is about, where its words begin with that.
    pub name: SharedString,
    pub words: SharedString,
    pub source: Option<Cite>,
}

/// Steps on one line, each where it comes.
#[derive(IntoElement)]
pub struct Plan {
    pub id: u16,
    pub steps: Vec<Step>,
    /// Each is a day of its own.
    pub days: bool,
    /// Things to do, and whether they are on the person's list already.
    pub tasks: Option<bool>,
    pub trace: Trace,
    pub scale: Scale,
}

const MARK: f32 = 22.;

impl RenderOnce for Plan {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let last = self.steps.len().saturating_sub(1);
        let trace = self.trace;
        let (days, tasks) = (self.days, self.tasks);
        // The middle of a mark lies on the middle of the first line.
        let drop = (f32::from(text::title().line) - MARK) / 2.;
        div()
            .flex()
            .flex_col()
            .children(self.steps.into_iter().enumerate().map(|(i, step)| {
                let lit = trace.is(step.source);
                let spoken: SharedString = if days {
                    format!("Day {}: {} {}", i + 1, step.name, step.words)
                } else {
                    format!("{}. {} {}", i + 1, step.name, step.words)
                }
                .into();
                let mark = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(s.at(MARK))
                    .mt(s.at(drop))
                    .rounded_full();
                let mark = match tasks {
                    Some(true) => mark.bg(look.status.good.wash).child(
                        Glyph::new(Sign::Tick)
                            .size(s.at(14.))
                            .color(look.status.good.text),
                    ),
                    Some(false) => mark
                        .border(s.of(line::link()))
                        .border_color(look.check_line()),
                    None => mark.bg(look.fill.quiet_on).child(
                        words((i + 1).to_string(), text::caption(), 1, look.ink.primary, s)
                            .figures(),
                    ),
                };
                let named = !step.name.is_empty();
                let said = div()
                    .id(("plan", (self.id as usize) << 8 | i))
                    .flex_1()
                    .min_w_0()
                    .pb(s.of(if i == last {
                        space::s4()
                    } else {
                        space::s16() + space::s4()
                    }))
                    .when(named, |el| {
                        el.child(words(step.name, text::title(), 2, look.ink.primary, s))
                    })
                    .child(words(
                        step.words,
                        text::reading(),
                        6,
                        if lit || !named {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        },
                        s,
                    ));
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
                            .child(mark)
                            .when(i < last, |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .w(line::link())
                                        .my(s.of(space::s4()))
                                        .bg(look.link),
                                )
                            }),
                    )
                    .child(trace.wire(said, step.source, spoken, s.of(radius::mark()), &look))
            }))
    }
}
