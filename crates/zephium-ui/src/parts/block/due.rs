//! When something is due and what comes after it, along a line of time. Where
//! nobody said the day it all counts from, it is set over the line, and every
//! day on it follows.

use super::*;
use crate::parts::answer::Dial;
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone)]
pub struct DueDay {
    pub when: SharedString,
    pub name: SharedString,
    pub note: SharedString,
    pub of: Whose,
}

#[derive(IntoElement)]
pub struct Due {
    pub name: SharedString,
    pub days: Vec<DueDay>,
    /// Which of them it is about. What is before that has been.
    pub main: usize,
    /// What sets the day they count from.
    pub dial: Option<Dial>,
    pub does: Option<Does>,
    pub scale: Scale,
}

const COLUMN: f32 = 236.;
const GAP: f32 = 28.;
const DIAL: f32 = 360.;
const DIAL_HIGH: f32 = 76.;
const UNDER: f32 = 32.;
const DOT: f32 = 11.;
const TOP: f32 = 14.;
const NOTE: usize = 3;

impl Due {
    pub fn wide(&self) -> f32 {
        let many = self.days.len() as f32;
        (many * (COLUMN + GAP) - GAP).max(DIAL)
    }

    fn day(day: &DueDay, cx: &App) -> f32 {
        let name = lines(&day.name, text::label(), COLUMN, 2, cx).max(1);
        let note = match lines(&day.note, text::body(), COLUMN, NOTE, cx) {
            0 => 0.,
            n => 4. + high(text::body(), n),
        };
        let of = match day.of.name.is_empty() {
            true => 0.,
            false => 8. + high(text::small(), 1),
        };
        high(text::title(), 1) + 4. + high(text::label(), name) + note + of
    }

    pub fn height(&self, cx: &App) -> f32 {
        let dial = self.dial.as_ref().map_or(0., |_| DIAL_HIGH + UNDER);
        let days = self.days.iter().map(|day| Self::day(day, cx));
        name_high(&self.name) + dial + DOT + TOP + days.fold(0., f32::max)
    }
}

impl RenderOnce for Due {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let wide = self.wide();
        let last = self.days.len().saturating_sub(1);
        let days = self.days.iter().enumerate().map(|(n, day)| {
            let is_main = n == self.main;
            let dot = div().size(s.at(DOT)).flex_none().rounded_full();
            let dot = match is_main {
                true => dot.bg(look.ink.primary),
                false => dot.border(line::mark()).border_color(look.ink.tertiary),
            };
            // The line of time goes on from one day to the next.
            let way = div()
                .absolute()
                .left(s.at(DOT + 6.))
                .right(s.at(6. - GAP))
                .top(s.at(DOT / 2.))
                .h(line::edge())
                .bg(look.guide);
            let ink = match is_main {
                true => look.ink.primary,
                false => look.ink.secondary,
            };
            let name = lines(&day.name, text::label(), COLUMN, 2, cx).max(1);
            let note = lines(&day.note, text::body(), COLUMN, NOTE, cx);
            let el = div()
                .relative()
                .w(s.at(COLUMN))
                .flex_none()
                .when(n < last, |el| el.child(way))
                .child(dot)
                .child(
                    say(day.when.clone(), text::title(), 1, ink, s)
                        .figures()
                        .mt(s.at(TOP)),
                )
                .child(say(day.name.clone(), text::label(), name, look.ink.primary, s).mt(s.at(4.)))
                .when(note > 0, |el| {
                    let words = fit(&day.note, text::body(), COLUMN, NOTE, cx);
                    let note = say(words, text::body(), note, look.ink.secondary, s).figures();
                    el.child(note.mt(s.at(4.)))
                })
                .when(!day.of.name.is_empty(), |el| {
                    el.child(whose(&day.of, COLUMN, &look, s, cx).mt(s.at(8.)))
                });
            let said = format!("{}: {}. {}", day.when, day.name, day.note);
            let does = self.does.clone().filter(|_| !day.of.name.is_empty());
            pressed(("due", n), said, el, Deed::Open(n), &does, &look)
        });
        let days: Vec<_> = days.collect();
        let dial = self.dial.map(|dial| {
            div()
                .w(s.at(DIAL))
                .h(s.at(DIAL_HIGH))
                .mb(s.at(UNDER))
                .child(dial)
        });
        div()
            .w(s.at(wide))
            .children(name_of(&self.name, &look, s))
            .children(dial)
            .child(div().flex().items_start().gap(s.at(GAP)).children(days))
    }
}
