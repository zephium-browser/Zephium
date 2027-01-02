//! The weather over some days: how cold and how warm on one scale, and how
//! likely one gets wet. What is usual then is drawn softer than a forecast.

use super::*;
use crate::sign::{Glyph, Sign};
use gpui::{IntoElement, RenderOnce, Role};

#[derive(Clone)]
pub struct SkyDay {
    pub name: SharedString,
    pub sign: Sign,
    pub low: f32,
    pub high: f32,
    /// How likely it rains, from 0 to 1.
    pub rain: Option<f32>,
}

#[derive(Clone, IntoElement)]
pub struct Sky {
    pub place: SharedString,
    /// What it means for whoever goes out: "Mild, rain every other day".
    pub says: SharedString,
    /// None of it is forecast: it is what those days are like in most years.
    pub usual: bool,
    pub days: Vec<SkyDay>,
    /// It was asked for and is not there yet, or will not come.
    pub coming: bool,
    pub wide: f32,
    pub scale: Scale,
}

const SPAN: f32 = 84.;
const COLUMN: f32 = 76.;
const HEAD: f32 = 34.;
const FOOT: f32 = 24.;
/// The room a figure takes over and under its bar.
const FIGURE: f32 = 20.;

impl Sky {
    fn name(&self) -> f32 {
        high(text::heading(), 1) + 2. + high(text::body(), 1) + 18.
    }

    pub fn height(&self) -> f32 {
        self.name() + HEAD + SPAN + 2. * FIGURE + FOOT
    }

    fn column(&self) -> f32 {
        (self.wide / self.days.len().max(1) as f32).min(COLUMN * 1.4)
    }

    fn spoken(&self) -> SharedString {
        let day = |d: &SkyDay| format!("{}: {:.0} to {:.0} degrees", d.name, d.low, d.high);
        let days: Vec<_> = self.days.iter().map(day).collect();
        format!("{}. {}. {}", self.place, self.says, days.join(". ")).into()
    }
}

impl RenderOnce for Sky {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let column = self.column();
        let least = self
            .days
            .iter()
            .map(|d| d.low)
            .fold(f32::INFINITY, f32::min);
        let most = self
            .days
            .iter()
            .map(|d| d.high)
            .fold(f32::NEG_INFINITY, f32::max);
        // Days that are all alike are drawn alike and not blown up.
        let range = (most - least).max(8.);
        let y = |t: f32| (most - t) / range * SPAN;
        let blank = self
            .coming
            .then(|| (self.wide / COLUMN).floor().clamp(3., 7.) as usize);
        let words = match (&*self.says, self.coming) {
            (_, true) => waits(text::body(), 220., &look, s),
            (_, false) => say(self.says.clone(), text::body(), 1, look.ink.secondary, s),
        };
        let days = self.days.iter().enumerate().map(|(i, day)| {
            let (top, end) = (y(day.high), y(day.low));
            let figure = |t: f32, ink| say(format!("{t:.0}°"), text::label(), 1, ink, s).figures();
            let ink = look
                .ink
                .primary
                .opacity(if self.usual { 0.34 } else { 0.78 });
            let rain = day.rain.filter(|r| *r >= 0.15).map(|r| {
                let words = format!("{:.0}%", (r * 10.).round() * 10.);
                div()
                    .flex()
                    .items_center()
                    .gap(s.at(3.))
                    .child(
                        Glyph::new(Sign::Drop)
                            .size(s.at(12.))
                            .color(look.water.text),
                    )
                    .child(say(words, text::small(), 1, look.water.text, s).figures())
            });
            div()
                .id(("day", i))
                .w(s.at(column))
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .h(s.at(HEAD))
                        .flex()
                        .items_center()
                        .gap(s.at(6.))
                        .child(
                            Glyph::new(day.sign)
                                .size(s.at(18.))
                                .color(look.ink.secondary),
                        )
                        .child(say(
                            day.name.clone(),
                            text::small(),
                            1,
                            look.ink.tertiary,
                            s,
                        )),
                )
                .child(
                    div()
                        .relative()
                        .h(s.at(SPAN + 2. * FIGURE))
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(s.at(top))
                        .child(
                            div()
                                .h(s.at(FIGURE))
                                .child(figure(day.high, look.ink.primary)),
                        )
                        .child(
                            div()
                                .w(s.at(6.))
                                .h(s.at((end - top).max(6.)))
                                .rounded_full()
                                .bg(ink),
                        )
                        .child(
                            div()
                                .h(s.at(FIGURE))
                                .pt(s.at(2.))
                                .child(figure(day.low, look.ink.tertiary)),
                        ),
                )
                .child(div().h(s.at(FOOT)).flex().items_end().children(rain))
        });
        let days: Vec<_> = days.collect();
        let blank = (0..blank.unwrap_or_default()).map(|i| {
            let bar = look.ink.primary.opacity(0.06);
            let top = [0.3, 0.1, 0.24, 0.16, 0.34, 0.2, 0.28][i % 7];
            div()
                .w(s.at(self.wide / blank.unwrap_or(1) as f32))
                .h(s.at(HEAD + SPAN + 2. * FIGURE))
                .flex()
                .justify_center()
                .pt(s.at(HEAD + FIGURE + SPAN * top))
                .child(div().w(s.at(6.)).h(s.at(SPAN * 0.6)).rounded_full().bg(bar))
        });
        div()
            .id("sky")
            .role(Role::Image)
            .aria_label(self.spoken())
            .w(s.at(self.wide))
            .child(
                div()
                    .h(s.at(self.name()))
                    .child(say(
                        self.place.clone(),
                        text::heading(),
                        1,
                        look.ink.primary,
                        s,
                    ))
                    .child(words.mt(s.at(2.))),
            )
            .child(div().flex().children(days).children(blank))
    }
}
