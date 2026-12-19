//! A day as it runs: what is when, how long it takes, and what stays free.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::{words, Cite, Scale, Trace};
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook};

#[derive(Clone)]
pub struct Event {
    /// Minutes after midnight.
    pub from: u16,
    pub to: u16,
    pub title: SharedString,
    pub source: Option<Cite>,
}

#[derive(IntoElement)]
pub struct Agenda {
    pub id: u16,
    pub events: Vec<Event>,
    pub trace: Trace,
    pub scale: Scale,
}

/// The hours' column, and how high an hour is.
const HOURS: f32 = 52.;
const HOUR: f32 = 30.;
const LOWEST: f32 = 36.;
const HIGHEST: f32 = 72.;
/// A break this long is worth saying.
const FREE: u16 = 30;

pub fn at(minute: u16) -> SharedString {
    format!("{:02}:{:02}", minute / 60, minute % 60).into()
}

/// "45 min", "1 h", "2 h 30 min".
pub fn lasts(minutes: u16) -> SharedString {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
    .into()
}

impl RenderOnce for Agenda {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let mut until = None;
        let mut rows = Vec::new();
        for (i, event) in self.events.into_iter().enumerate() {
            let free = until.map_or(0, |until: u16| event.from.saturating_sub(until));
            until = Some(event.to);
            if free >= FREE {
                rows.push(
                    div()
                        .pl(s.at(HOURS))
                        .py(s.of(space::s4()))
                        .child(words(
                            format!("{} free", lasts(free)),
                            text::small(),
                            1,
                            look.ink.tertiary,
                            s,
                        ))
                        .into_any_element(),
                );
            }
            let long = event.to.saturating_sub(event.from);
            let high = (f32::from(long) / 60. * HOUR).clamp(LOWEST, HIGHEST);
            let lit = self.trace.is(event.source);
            let spoken = format!("{} to {}: {}", at(event.from), at(event.to), event.title);
            let corner = s.of(radius::row());
            let block = div()
                .id(("event", (self.id as usize) << 8 | i))
                .flex_1()
                .min_w_0()
                .h(s.at(high))
                .px(s.of(space::s12()))
                .rounded(corner)
                .bg(if lit {
                    look.fill.quiet_on
                } else {
                    look.fill.quiet
                })
                .flex()
                // A short one is one line; a long one begins at its top.
                .when(high > LOWEST + 8., |el| {
                    el.items_start().pt(s.of(space::s8()))
                })
                .when(high <= LOWEST + 8., |el| el.items_center())
                .gap(s.of(space::s12()))
                .child(words(event.title, text::label(), 2, look.ink.primary, s).flex_1())
                .child(
                    words(lasts(long), text::small(), 1, look.ink.tertiary, s)
                        .figures()
                        .flex_none(),
                );
            rows.push(
                div()
                    .flex()
                    .child(
                        words(at(event.from), text::small(), 1, look.ink.secondary, s)
                            .figures()
                            .flex_none()
                            .w(s.at(HOURS))
                            .pt(s.of(space::s8())),
                    )
                    .child(
                        self.trace
                            .wire(block, event.source, spoken.into(), corner, &look),
                    )
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s4()))
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn how_long_is_said_in_the_fewest_words() {
        assert_eq!(super::lasts(45).as_ref(), "45 min");
        assert_eq!(super::lasts(60).as_ref(), "1 h");
        assert_eq!(super::lasts(150).as_ref(), "2 h 30 min");
    }
}
