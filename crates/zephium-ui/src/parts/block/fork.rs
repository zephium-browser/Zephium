//! A question at a time until one knows: what was said stays to be seen and
//! can be said differently, and at the end stands what to do.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::Pane;
use crate::sign::{Glyph, Sign};
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct ForkEnd {
    pub says: SharedString,
    pub does: SharedString,
    pub of: Whose,
}

#[derive(Clone, IntoElement)]
pub struct Fork {
    pub name: SharedString,
    /// What was asked, and what they said.
    pub said: Vec<(SharedString, SharedString)>,
    pub asks: SharedString,
    /// How one finds out, where one has to look.
    pub how: SharedString,
    pub answers: Vec<SharedString>,
    pub picture: Still,
    pub end: Option<ForkEnd>,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const ROW: f32 = 26.;
const ANSWER: f32 = 42.;
const GAP: f32 = 8.;
const PICTURE: f32 = 150.;

impl Fork {
    fn room(&self) -> f32 {
        self.wide
            - if self.picture.is_none() {
                0.
            } else {
                PICTURE + 24.
            }
    }

    pub fn height(&self, cx: &App) -> f32 {
        let room = self.room();
        let said = self.said.len() as f32 * ROW + if self.said.is_empty() { 0. } else { 14. };
        let told =
            |words: &SharedString, step, most| high(step, lines(words, step, room, most, cx));
        let body = match &self.end {
            Some(end) => {
                told(&end.says, text::heading(), 3) + 8. + told(&end.does, text::reading(), 6) + 28.
            }
            None => {
                let how = told(&self.how, text::body(), 3);
                let how = if how > 0. { how + 6. } else { 0. };
                told(&self.asks, text::heading(), 3)
                    + how
                    + 18.
                    + (ANSWER + GAP) * self.answers.len() as f32
            }
        };
        let seen = if self.picture.is_none() { 0. } else { PICTURE };
        name_high(&self.name) + said + body.max(seen)
    }
}

impl RenderOnce for Fork {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let room = self.room();
        let corner = s.of(radius::groove());
        let said = self.said.iter().enumerate().map(|(i, (asked, said))| {
            let el = div()
                .h(s.at(ROW))
                .flex()
                .items_center()
                .gap(s.at(8.))
                .child(
                    Glyph::new(Sign::Tick)
                        .size(s.at(12.))
                        .color(look.ink.tertiary),
                )
                .child(say(asked.clone(), text::body(), 1, look.ink.tertiary, s))
                .child(say(said.clone(), text::label(), 1, look.ink.secondary, s).flex_none());
            let called = format!("{asked} {said}");
            pressed(("said", i), called, el, Deed::Step(i), &self.does, &look)
        });
        let said: Vec<_> = said.collect();
        let told = |words: &SharedString, step, most: usize, ink| {
            let most = lines(words, step, room, most, cx).max(1);
            say(words.clone(), step, most, ink, s)
        };
        let body = match &self.end {
            Some(end) => div()
                .child(told(&end.says, text::heading(), 3, look.ink.primary))
                .child(told(&end.does, text::reading(), 6, look.ink.secondary).mt(s.at(8.)))
                .child(whose(&end.of, room, &look, s, cx).mt(s.at(10.))),
            None => {
                let answers = self.answers.iter().enumerate().map(|(i, words)| {
                    let el = div()
                        .h(s.at(ANSWER))
                        .px(s.at(16.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .bg(look.fill.card)
                        .hover(|el| el.bg(look.fill.quiet_hover))
                        .lit(corner, look.edge(Relief::Raised, Reach::Control))
                        .child(say(words.clone(), text::label(), 1, look.ink.primary, s))
                        .child(
                            Glyph::new(Sign::Next)
                                .size(s.at(14.))
                                .color(look.ink.tertiary),
                        );
                    let (id, words) = (("answer", i), words.clone());
                    pressed(id, words, el, Deed::Say(i), &self.does, &look)
                });
                div()
                    .child(told(&self.asks, text::heading(), 3, look.ink.primary))
                    .when(!self.how.is_empty(), |el| {
                        let how = told(&self.how, text::body(), 3, look.ink.secondary);
                        el.child(how.mt(s.at(6.)))
                    })
                    .child(
                        div()
                            .mt(s.at(18.))
                            .flex()
                            .flex_col()
                            .gap(s.at(GAP))
                            .children(answers.collect::<Vec<_>>()),
                    )
            }
        };
        let seen = (!self.picture.is_none()).then(|| {
            let pane = Pane {
                still: self.picture.clone(),
                corner: radius::card(),
                scale: s,
            };
            div().size(s.at(PICTURE)).flex_none().child(pane.filled())
        });
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .when(!said.is_empty(), |el| {
                el.child(div().mb(s.at(14.)).children(said))
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(24.))
                    .child(div().w(s.at(room)).flex_none().child(body))
                    .children(seen),
            )
    }
}
