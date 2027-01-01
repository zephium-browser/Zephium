//! One or the other: both are seen, with the same questions between them, and
//! which of the two is better at each.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::Pane;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{px, IntoElement, RenderOnce};

#[derive(Clone, IntoElement)]
pub struct Duel {
    pub name: SharedString,
    pub of: [Held; 2],
    pub by: Vec<Measure>,
    /// What a price is for: "a night".
    pub per: SharedString,
    pub taken: Option<usize>,
    pub does: Option<Does>,
    pub wide: f32,
    pub scale: Scale,
}

const EDGE: f32 = 6.;
const IN: f32 = 20.;
/// How high they are seen for how wide that is.
const SEEN: f32 = 0.628;
const TICK: f32 = 20.;
const BETTER: f32 = 14.;
/// Over and under what one of them answers.
const AIR: f32 = 11.;

impl Duel {
    /// As wide as it is where there is room for all of it.
    pub const WIDE: f32 = 880.;

    /// What is asked of both stands between them.
    fn asks(&self) -> f32 {
        if self.wide < 720. {
            112.
        } else {
            168.
        }
    }

    fn side_wide(&self) -> f32 {
        ((self.wide - self.asks()) / 2.).floor()
    }

    fn room(&self) -> f32 {
        let around = if self.wide < 720. { 8. } else { IN };
        self.side_wide() - 2. * around
    }

    fn seen(&self) -> f32 {
        ((self.side_wide() - 2. * EDGE) * SEEN).round()
    }

    /// As far as a value goes before it takes another line.
    fn value(&self) -> f32 {
        let is_judged = self.by.iter().flat_map(|by| &by.cells).any(|c| c.best);
        let marks = if is_judged { 2. * (BETTER + 6.) } else { 0. };
        // Figures that stand under each other are a little wider.
        self.room() - marks - 8.
    }

    /// Whether one of them is there to be looked at, or may still be.
    fn is_seen(&self) -> bool {
        self.of.iter().any(|held| !held.picture.is_none())
    }

    fn name_room(&self) -> f32 {
        let tick = if self.taken.is_some() {
            2. * (TICK + 8.)
        } else {
            0.
        };
        self.room() - tick
    }

    fn head(&self, cx: &App) -> f32 {
        let seen = if self.is_seen() {
            EDGE + self.seen()
        } else {
            0.
        };
        let words = |held: &Held| {
            let name = lines(&held.name, text::heading(), self.name_room(), 2, cx).max(1);
            let why = lines(&held.why, text::body(), self.room(), 3, cx);
            let why = if why > 0 {
                6. + high(text::body(), why)
            } else {
                0.
            };
            high(text::heading(), name) + why
        };
        seen + IN + self.of.iter().map(words).fold(0., f32::max) + IN
    }

    fn step(by: &Measure) -> crate::tokens::Step {
        if by.loud {
            text::title()
        } else {
            text::body()
        }
    }

    fn row(&self, by: &Measure, cx: &App) -> f32 {
        let step = Self::step(by);
        let value = |cell: &Measured| {
            let value = cell.value.known();
            high(
                step,
                value.map_or(1, |v| lines(v, step, self.value(), 2, cx).max(1)),
            )
        };
        let asks = lines(&by.name, text::body(), self.asks() - 16., 2, cx).max(1);
        let per = by.loud && !self.per.is_empty();
        let per = if per { high(text::small(), 1) } else { 0. };
        let value = by.cells.iter().map(value).fold(0., f32::max) + per;
        value.max(high(text::body(), asks)) + 2. * AIR
    }

    pub fn height(&self, cx: &App) -> f32 {
        let rows: f32 = self.by.iter().map(|by| self.row(by, cx)).sum();
        name_high(&self.name) + self.head(cx) + rows + EDGE
    }

    /// As many of its rows as have room.
    #[must_use]
    pub fn within(mut self, high: f32, cx: &App) -> Self {
        /// Fewer say too little of two.
        const LEAST: usize = 5;
        while self.by.len() > LEAST && self.height(cx) > high {
            self.by.pop();
        }
        self
    }

    fn side(&self, at: usize, high: f32, look: &Look, cx: &App) -> gpui::AnyElement {
        let (s, held) = (self.scale, &self.of[at]);
        let name = fit(&held.name, text::heading(), self.name_room(), 2, cx);
        let most = lines(&held.name, text::heading(), self.name_room(), 2, cx).max(1);
        let why = fit(&held.why, text::body(), self.room(), 3, cx);
        let tick = (self.taken == Some(at)).then(|| {
            let tick = Glyph::new(Sign::Tick).size(s.at(14.));
            div()
                .flex_none()
                .size(s.at(TICK))
                .rounded_full()
                .bg(look.ink.primary)
                .flex()
                .items_center()
                .justify_center()
                .child(tick.color(look.ink.on_ink))
        });
        let pane = Pane {
            still: held.picture.clone(),
            corner: radius::card() - px(EDGE),
            scale: s,
        };
        let el = div()
            .w(s.at(self.side_wide()))
            .h(s.at(high))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .when(self.is_seen(), |el| {
                let place = div()
                    .w(s.at(self.side_wide() - 2. * EDGE))
                    .h(s.at(self.seen()))
                    .flex_none();
                el.pt(s.at(EDGE)).child(place.child(pane.whole()))
            })
            .child(
                div()
                    .mt(s.at(IN))
                    .max_w(s.at(self.room()))
                    .flex()
                    .items_center()
                    .gap(s.at(8.))
                    .children(tick)
                    .child(say(name, text::heading(), most, look.ink.primary, s).text_center()),
            )
            .when(!why.is_empty(), |el| {
                let wide = even(&why, text::body(), self.room(), cx);
                let why = say(why, text::body(), 3, look.ink.secondary, s).text_center();
                el.child(why.mt(s.at(6.)).w(s.at(wide)))
            });
        let called = held.name.clone();
        pressed(("side", at), called, el, Deed::Take(at), &self.does, look)
    }

    fn cell(&self, by: &Measure, cell: &Measured, look: &Look, cx: &App) -> Div {
        let (s, step) = (self.scale, Self::step(by));
        let ink = match cell.best || by.loud {
            true => look.ink.primary,
            false => look.ink.secondary,
        };
        let value = match &cell.value {
            Val::None => Some(say("not stated", text::small(), 1, look.ink.tertiary, s)),
            Val::Coming => val(&cell.value, step, ink, self.room() * 0.4, look, s),
            Val::Is(words) => {
                let most = lines(words, step, self.value(), 2, cx).max(1);
                Some(
                    say(words.clone(), step, most, ink, s)
                        .figures()
                        .text_center(),
                )
            }
        };
        let better = Glyph::new(Sign::Tick).size(s.at(BETTER));
        let better = better.color(look.ink.primary).into_any_element();
        let per = (by.loud && cell.value != Val::None && !self.per.is_empty())
            .then(|| say(self.per.clone(), text::small(), 1, look.ink.tertiary, s));
        div()
            .w(s.at(self.side_wide()))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .max_w(s.at(self.room()))
                    .flex()
                    .items_center()
                    .gap(s.at(6.))
                    .when(cell.best, |el| el.child(better))
                    .children(value),
            )
            .children(per)
    }
}

impl RenderOnce for Duel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let head = self.head(cx);
        let total = self.height(cx) - name_high(&self.name);
        let corner = s.of(radius::card());
        let taken = self.taken.map(|at| {
            let card = div().size_full().bg(look.fill.card);
            div()
                .absolute()
                .top_0()
                .left(s.at(at as f32 * (self.side_wide() + self.asks())))
                .w(s.at(self.side_wide()))
                .h_full()
                .child(card.lit(corner, look.edge(Relief::Raised, Reach::Control)))
        });
        let sides = [0, 1].map(|at| self.side(at, head, &look, cx));
        let [first, second] = sides;
        let rows = self.by.iter().map(|by| {
            let cells = by.cells.iter().map(|cell| self.cell(by, cell, &look, cx));
            let mut cells = cells.collect::<Vec<_>>().into_iter();
            let asks = div().w(s.at(self.asks())).px(s.at(8.)).flex_none();
            let named = match by.name.is_empty() {
                true => div().flex().justify_center().children(val(
                    &Val::Coming,
                    text::body(),
                    look.ink.tertiary,
                    self.asks() * 0.5,
                    &look,
                    s,
                )),
                false => say(by.name.clone(), text::body(), 2, look.ink.tertiary, s),
            };
            div()
                .h(s.at(self.row(by, cx)))
                .flex()
                .items_center()
                .border_t(line::edge())
                .border_color(look.guide)
                .children(cells.next())
                .child(asks.child(named.text_center()))
                .children(cells.next())
        });
        let rows: Vec<_> = rows.collect();
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .relative()
                    .h(s.at(total))
                    .children(taken)
                    .child(
                        div()
                            .relative()
                            .flex()
                            .child(first)
                            .child(div().w(s.at(self.asks())).flex_none())
                            .child(second),
                    )
                    .child(div().relative().flex().flex_col().children(rows)),
            )
    }
}
