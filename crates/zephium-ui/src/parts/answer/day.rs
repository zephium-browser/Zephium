//! A day as it runs: what is when, how long it takes, and what stays free.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::{rule, words, Cite, Scale, Trace};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook};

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

/// The hours' column.
const HOURS: f32 = 60.;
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
        let hair = rule(&look);
        let step = text::reading();
        let mut until = None;
        let mut rows = Vec::new();
        for (i, event) in self.events.into_iter().enumerate() {
            let free = until.map_or(0, |until: u16| event.from.saturating_sub(until));
            until = Some(event.to);
            if free >= FREE {
                let free = format!("{} free", lasts(free));
                rows.push(
                    div()
                        .pl(s.at(HOURS))
                        .pb(s.of(space::s8()))
                        .child(words(free, text::small(), 1, look.ink.tertiary, s))
                        .into_any_element(),
                );
            }
            let long = event.to.saturating_sub(event.from);
            let spoken = format!("{} to {}: {}", at(event.from), at(event.to), event.title);
            // The small words stand on the line of the large ones.
            let small = |el: gpui::Div| el.flex_none().line_height(s.of(step.line));
            let row = div()
                .id(("event", (self.id as usize) << 8 | i))
                .flex()
                .items_start()
                .py(s.of(space::s8()))
                .child(
                    small(words(
                        at(event.from),
                        text::body(),
                        1,
                        look.ink.secondary,
                        s,
                    ))
                    .figures()
                    .w(s.at(HOURS)),
                )
                .child(words(event.title, step, 4, look.ink.primary, s).flex_1())
                .child(
                    small(words(lasts(long), text::small(), 1, look.ink.tertiary, s))
                        .figures()
                        .pl(s.of(space::s12())),
                );
            let corner = s.of(radius::mark());
            rows.push(
                div()
                    .when(i > 0, |el| el.border_t(line::edge()).border_color(hair))
                    .child(
                        self.trace
                            .wire(row, event.source, spoken.into(), corner, &look),
                    )
                    .into_any_element(),
            );
        }
        div().flex().flex_col().children(rows)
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
