//! A course of days, or of weeks: each a column that goes on from the one
//! before it, with the weather of that day where it is known and its stops in
//! the order they are made.

use super::*;
use crate::parts::found::Pane;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Stop {
    /// "10:00", "Evening".
    pub at: SharedString,
    pub name: SharedString,
    pub why: SharedString,
    pub picture: Still,
    /// What it is called on the map beside it.
    pub number: Option<usize>,
    pub price: SharedString,
}

#[derive(Clone, Default)]
pub struct Day {
    pub name: SharedString,
    /// What it is about, where it is about one thing.
    pub about: SharedString,
    pub sky: Option<(Sign, SharedString)>,
    pub stops: Vec<Stop>,
}

#[derive(Clone, IntoElement)]
pub struct Days {
    pub name: SharedString,
    pub days: Vec<Day>,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const LEAST: f32 = 228.;
const GAP: f32 = 28.;
const HEAD: f32 = 34.;
/// A stop that can be seen is a picture over its words, as wide as its day.
const SHAPE: f32 = 0.42;
const UNDER: f32 = 10.;
const BETWEEN: f32 = 22.;
const ROWS: f32 = 40.;

impl Days {
    pub fn columns(&self) -> usize {
        let fits = ((self.wide + GAP) / (LEAST + GAP)).floor().max(1.) as usize;
        fits.min(self.days.len().max(1))
    }

    fn column(&self) -> f32 {
        let columns = self.columns() as f32;
        ((self.wide - GAP * (columns - 1.)) / columns)
            .min(LEAST * 1.4)
            .floor()
    }

    fn seen(&self, stop: &Stop) -> f32 {
        match stop.picture.is_none() {
            true => 0.,
            false => (self.column() * SHAPE).round(),
        }
    }

    fn stop(&self, stop: &Stop, cx: &App) -> f32 {
        let room = self.column();
        let seen = self.seen(stop);
        let seen = if seen > 0. { seen + UNDER } else { 0. };
        let at = if stop.at.is_empty() {
            0.
        } else {
            high(text::small(), 1)
        };
        let name = high(text::label(), lines(&stop.name, text::label(), room, 2, cx));
        let why = high(text::small(), lines(&stop.why, text::small(), room, 3, cx));
        seen + at + name + why + BETWEEN
    }

    fn day(&self, day: &Day, cx: &App) -> f32 {
        let about = lines(&day.about, text::small(), self.column(), 2, cx);
        let about = if about > 0 {
            high(text::small(), about) + 8.
        } else {
            0.
        };
        HEAD + about + 12. + day.stops.iter().map(|s| self.stop(s, cx)).sum::<f32>()
    }

    fn rows(&self, cx: &App) -> Vec<f32> {
        let rows = self.days.chunks(self.columns());
        let high = rows.map(|row| row.iter().map(|d| self.day(d, cx)).fold(0., f32::max));
        high.collect()
    }

    pub fn height(&self, cx: &App) -> f32 {
        let rows = self.rows(cx);
        let gaps = ROWS * rows.len().saturating_sub(1) as f32;
        name_high(&self.name) + rows.iter().sum::<f32>() + gaps - BETWEEN
    }

    fn drawn(&self, day: &Day, first: usize, look: &Look, cx: &App) -> Div {
        let s = self.scale;
        let (column, count) = (self.column(), day.stops.len());
        let sky = day.sky.clone().map(|(sign, words)| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(s.at(4.))
                .child(Glyph::new(sign).size(s.at(16.)).color(look.ink.secondary))
                .child(say(words, text::small(), 1, look.ink.tertiary, s).figures())
        });
        let head = div()
            .h(s.at(HEAD))
            .flex()
            .items_start()
            .gap(s.at(12.))
            .child(say(day.name.clone(), text::title(), 1, look.ink.primary, s).flex_none())
            .child(div().flex_1().h(line::edge()).mt(s.at(10.)).bg(look.guide))
            .children(sky);
        let stops = day.stops.iter().enumerate().map(|(i, stop)| {
            let seen = self.seen(stop);
            let pane = Pane {
                still: stop.picture.clone(),
                corner: radius::groove(),
                scale: s,
            };
            let most = lines(&stop.name, text::label(), column, 2, cx);
            let name = say(stop.name.clone(), text::label(), most, look.ink.primary, s);
            let why = fit(&stop.why, text::small(), column, 3, cx);
            let quiet = |words: &SharedString| {
                say(words.clone(), text::small(), 1, look.ink.tertiary, s).figures()
            };
            let at = (!stop.at.is_empty()).then(|| {
                let at = div().flex().justify_between().child(quiet(&stop.at));
                at.child(quiet(&stop.price).flex_none())
            });
            let el = div()
                .h(s.at(self.stop(stop, cx)))
                .when(seen > 0., |el| {
                    el.child(div().h(s.at(seen)).mb(s.at(UNDER)).child(pane.filled()))
                })
                .children(at)
                .child(name)
                .when(!why.is_empty(), |el| {
                    el.child(say(why, text::small(), 3, look.ink.secondary, s))
                });
            pressed(("stop", first + i), el, Deed::Open(first + i), &self.does)
        });
        let about = fit(&day.about, text::small(), column, 2, cx);
        let head = div().flex_none().child(head).when(!about.is_empty(), |el| {
            el.child(say(about, text::small(), 2, look.ink.secondary, s).mb(s.at(8.)))
        });
        let stops: Vec<_> = stops.collect();
        div().w(s.at(column)).flex_none().child(head).child(
            div()
                .pt(s.at(if count > 0 { 12. } else { 0. }))
                .children(stops),
        )
    }
}

impl RenderOnce for Days {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let mut first = 0;
        let mut rows = vec![];
        let high = self.rows(cx);
        for (row, high) in self.days.chunks(self.columns()).zip(high) {
            let days = row.iter().map(|day| {
                let el = self.drawn(day, first, &look, cx);
                first += day.stops.len();
                el
            });
            rows.push(
                div()
                    .h(s.at(high))
                    .flex()
                    .gap(s.at(GAP))
                    .children(days.collect::<Vec<_>>()),
            );
        }
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(div().flex().flex_col().gap(s.at(ROWS)).children(rows))
    }
}
