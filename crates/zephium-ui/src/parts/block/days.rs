//! A course of days, or of weeks: each a column that goes on from the one
//! before it, with the weather of that day where it is known and its stops in
//! the order they are made. Many that are alike, as the weeks of a training,
//! are one table instead.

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
    /// "10:00–18:00".
    pub open: SharedString,
}

#[derive(Clone, Default)]
pub struct Day {
    pub name: SharedString,
    /// What it is about, where it is about one thing. Nobody reads prose over
    /// what is to be done that day, so more than a line of it is left out.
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

/// The table: when and what it is about, and a column for each time.
const WHEN: f32 = 96.;
const ABOUT: f32 = 268.;
const TIME: f32 = 128.;
const ROW: f32 = 40.;
const TIMES: usize = 7;
/// Letters that fit beside each other in a column of it.
const LINE: usize = 15;

impl Days {
    /// The times that all of them are parted by, where they are so many and so
    /// alike that one reads down a column and not along a day.
    fn times(&self) -> Option<Vec<SharedString>> {
        const MANY: usize = 5;
        if self.days.len() < MANY || self.days.iter().any(|day| day.sky.is_some()) {
            return None;
        }
        let mut times: Vec<SharedString> = vec![];
        let mut cells = 0;
        for day in &self.days {
            for (i, stop) in day.stops.iter().enumerate() {
                let twice = day.stops[..i].iter().any(|s| s.at == stop.at);
                let long = stop.name.chars().count() > 2 * LINE || !stop.why.is_empty();
                if stop.at.is_empty() || twice || long || !stop.picture.is_none() {
                    return None;
                }
                if !times.contains(&stop.at) {
                    times.push(stop.at.clone());
                }
                cells += 1;
            }
        }
        let alike =
            (1..=TIMES).contains(&times.len()) && cells * 10 >= times.len() * self.days.len() * 6;
        alike.then_some(times)
    }

    /// As wide as it has to be.
    pub fn sized(mut self) -> Self {
        if let Some(times) = self.times() {
            self.wide = WHEN + ABOUT + TIME * times.len() as f32;
        }
        self
    }

    /// "Week 3 · first longer run" says when, and what it is about.
    fn parted(day: &Day) -> (SharedString, SharedString) {
        let parted = [" \u{b7} ", ": ", " \u{2013} ", " \u{2014} "];
        let parted = parted.iter().find_map(|by| day.name.split_once(by));
        match parted {
            Some((when, about)) => (
                when.trim().to_owned().into(),
                about.trim().to_owned().into(),
            ),
            None => (day.name.clone(), day.about.clone()),
        }
    }

    fn row(&self, day: &Day, cx: &App) -> f32 {
        let (_, about) = Self::parted(day);
        let room = ABOUT - 20.;
        let about = high(text::body(), lines(&about, text::body(), room, 2, cx));
        let most = day.stops.iter().map(|stop| {
            let room = TIME - 16.;
            high(text::body(), lines(&stop.name, text::body(), room, 2, cx))
        });
        (most.fold(about, f32::max) + 18.).max(ROW)
    }

    fn table(&self, times: &[SharedString], look: &Look, cx: &App) -> Div {
        let s = self.scale;
        let rule = || div().h(line::edge()).w_full().bg(look.guide);
        let head = div()
            .h(s.at(30.))
            .flex()
            .pl(s.at(WHEN + ABOUT))
            .children(times.iter().map(|time| {
                div()
                    .w(s.at(TIME))
                    .child(say(time.clone(), text::small(), 1, look.ink.tertiary, s))
            }));
        let mut first = 0;
        let mut before: Vec<SharedString> = vec![];
        let rows = self.days.iter().map(|day| {
            let (when, about) = Self::parted(day);
            let now: Vec<SharedString> = times
                .iter()
                .map(|time| {
                    let stop = day.stops.iter().find(|s| s.at == *time);
                    stop.map_or(SharedString::default(), |s| s.name.clone())
                })
                .collect();
            let cells = now.iter().enumerate().map(|(i, name)| {
                // What is as it was the week before steps back.
                let same = before.get(i).is_some_and(|before| before == name);
                let ink = if same {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                };
                let nth = day.stops.iter().position(|s| s.at == times[i]);
                let el = div()
                    .w(s.at(TIME))
                    .pr(s.at(16.))
                    .child(say(name.clone(), text::body(), 2, ink, s).figures());
                let none = None;
                let does = if nth.is_some() { &self.does } else { &none };
                let id = first + nth.unwrap_or(0);
                pressed(("stop", id), name.clone(), el, Deed::Open(id), does, look)
            });
            let cells: Vec<_> = cells.collect();
            let row = div()
                .h(s.at(self.row(day, cx)))
                .flex()
                .items_center()
                .child(
                    div()
                        .w(s.at(WHEN))
                        .flex_none()
                        .child(say(when, text::label(), 1, look.ink.primary, s).figures()),
                )
                .child(div().w(s.at(ABOUT)).flex_none().pr(s.at(20.)).child(say(
                    about,
                    text::body(),
                    2,
                    look.ink.secondary,
                    s,
                )))
                .children(cells);
            first += day.stops.len();
            before = now;
            div().child(rule()).child(row)
        });
        let rows: Vec<_> = rows.collect();
        div().child(head).children(rows)
    }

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

    /// Its number on the map, and when one is there.
    fn when(stop: &Stop) -> SharedString {
        match stop.number {
            Some(n) => format!("{n}  {}", stop.at).trim_end().to_owned().into(),
            None => stop.at.clone(),
        }
    }

    /// When it is open and what it costs.
    fn beside(stop: &Stop) -> SharedString {
        match (stop.open.is_empty(), stop.price.is_empty()) {
            (false, false) => format!("{}  \u{b7}  {}", stop.open, stop.price).into(),
            (true, _) => stop.price.clone(),
            (_, true) => stop.open.clone(),
        }
    }

    fn stop(&self, stop: &Stop, cx: &App) -> f32 {
        let room = self.column();
        let seen = self.seen(stop);
        let seen = if seen > 0. { seen + UNDER } else { 0. };
        let at = if Self::when(stop).is_empty() && Self::beside(stop).is_empty() {
            0.
        } else {
            high(text::small(), 1)
        };
        let name = high(text::label(), lines(&stop.name, text::label(), room, 2, cx));
        let why = high(text::small(), lines(&stop.why, text::small(), room, 3, cx));
        seen + at + name + why + BETWEEN
    }

    fn about<'a>(&self, day: &'a Day, cx: &App) -> Option<&'a SharedString> {
        let about = Some(&day.about).filter(|about| !about.is_empty());
        about.filter(|about| lines(about, text::small(), self.column(), 2, cx) == 1)
    }

    fn day(&self, day: &Day, cx: &App) -> f32 {
        let about = match self.about(day, cx) {
            Some(_) => high(text::small(), 1) + 8.,
            None => 0.,
        };
        HEAD + about + 12. + day.stops.iter().map(|s| self.stop(s, cx)).sum::<f32>()
    }

    fn rows(&self, cx: &App) -> Vec<f32> {
        let rows = self.days.chunks(self.columns());
        let high = rows.map(|row| row.iter().map(|d| self.day(d, cx)).fold(0., f32::max));
        high.collect()
    }

    pub fn height(&self, cx: &App) -> f32 {
        if self.times().is_some() {
            let rows = self.days.iter().map(|day| self.row(day, cx)).sum::<f32>();
            return name_high(&self.name) + 30. + rows;
        }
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
            let beside = Self::beside(stop);
            let when = Self::when(stop);
            let at = (!when.is_empty() || !beside.is_empty()).then(|| {
                let at = div().flex().justify_between().gap(s.at(8.));
                at.child(quiet(&when)).child(quiet(&beside).flex_none())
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
            let (id, called) = (first + i, stop.name.clone());
            pressed(("stop", id), called, el, Deed::Open(id), &self.does, look)
        });
        let about = self
            .about(day, cx)
            .map(|about| say(about.clone(), text::small(), 1, look.ink.secondary, s).mb(s.at(8.)));
        let head = div().flex_none().child(head).children(about);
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
        if let Some(times) = self.times() {
            return div()
                .w(s.at(self.wide))
                .children(name_of(&self.name, &look, s))
                .child(self.table(&times, &look, cx));
        }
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
