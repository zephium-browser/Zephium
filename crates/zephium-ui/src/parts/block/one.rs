//! One thing by itself: seen, named, and the few things worth knowing of it.

use super::*;
use crate::parts::found::Pane;
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, IntoElement)]
pub struct One {
    pub id: usize,
    pub name: SharedString,
    /// The number of its model.
    pub code: SharedString,
    /// What it is, in a few words.
    pub what: SharedString,
    pub words: SharedString,
    pub price: Val,
    pub picture: Still,
    pub facts: Vec<(SharedString, Val)>,
    pub of: Whose,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const SHAPE: f32 = 0.58;
const FACT: f32 = 32.;
const NAMES: f32 = 132.;
const WORDS: usize = 4;

impl One {
    fn seen(&self) -> f32 {
        match self.picture.is_none() {
            true => 0.,
            false => (self.wide * SHAPE).round(),
        }
    }

    fn body(&self, cx: &App) -> f32 {
        let told = |words: &SharedString, step, most, gap: f32| {
            let n = lines(words, step, self.wide, most, cx);
            if n > 0 {
                high(step, n) + gap
            } else {
                0.
            }
        };
        let price = if self.price == Val::None {
            0.
        } else {
            high(text::title(), 1) + 10.
        };
        told(&self.name, text::heading(), 2, 0.)
            + code_high(&self.code)
            + told(&self.what, text::body(), 1, 2.)
            + price
            + told(&self.words, text::body(), WORDS, 12.)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let seen = self.seen();
        let seen = if seen > 0. { seen + 16. } else { 0. };
        let facts = FACT * self.facts.len() as f32;
        let facts = if facts > 0. { facts + 16. } else { 0. };
        let of = if self.of.name.is_empty() {
            0.
        } else {
            high(text::small(), 1) + 12.
        };
        seen + self.body(cx) + facts + of
    }
}

impl RenderOnce for One {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let wide = self.wide;
        let seen = self.seen();
        let told = |words: &SharedString, step, most, ink| {
            let n = lines(words, step, wide, most, cx).max(1);
            say(fit(words, step, wide, most, cx), step, n, ink, s)
        };
        let pane = Pane {
            still: self.picture.clone(),
            corner: radius::card(),
            scale: s,
        };
        let facts = self.facts.iter().map(|(name, value)| {
            let value = val(value, text::body(), look.ink.primary, 80., &look, s);
            div()
                .h(s.at(FACT))
                .flex()
                .items_center()
                .border_t(line::edge())
                .border_color(look.guide)
                .child(
                    say(name.clone(), text::body(), 1, look.ink.tertiary, s)
                        .w(s.at(NAMES))
                        .flex_none(),
                )
                .children(value)
        });
        let facts: Vec<_> = facts.collect();
        let price = val(&self.price, text::title(), look.ink.primary, 80., &look, s);
        let el = div()
            .w(s.at(wide))
            .when(seen > 0., |el| {
                el.child(div().h(s.at(seen)).mb(s.at(16.)).child(pane.filled()))
            })
            .child(told(&self.name, text::heading(), 2, look.ink.primary))
            .children(code(&self.code, &look, s))
            .when(!self.what.is_empty(), |el| {
                el.child(told(&self.what, text::body(), 1, look.ink.tertiary).mt(s.at(2.)))
            })
            .children(price.map(|price| price.mt(s.at(10.))))
            .when(!self.words.is_empty(), |el| {
                let words = told(&self.words, text::body(), WORDS, look.ink.secondary);
                el.child(words.mt(s.at(12.)))
            })
            .when(!facts.is_empty(), |el| {
                el.child(div().mt(s.at(16.)).children(facts))
            })
            .when(!self.of.name.is_empty(), |el| {
                el.child(whose(&self.of, wide, &look, s, cx).mt(s.at(12.)))
            });
        let (id, deed) = (("one", self.id), Deed::Open(self.id));
        pressed(id, self.name.clone(), el, deed, &self.does, &look)
    }
}
