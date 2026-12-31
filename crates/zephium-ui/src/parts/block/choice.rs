//! Several of a kind to settle on one of: where to sleep, where to eat, which
//! phone. One looks at them first, so the picture is large, and the one that
//! is taken says so itself.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::Pane;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{px, IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Pick {
    pub name: SharedString,
    /// Where it is, or what sets it apart.
    pub role: SharedString,
    pub why: SharedString,
    pub price: Val,
    pub rating: Val,
    pub facts: Vec<(SharedString, Val)>,
    pub picture: Still,
    pub of: Whose,
}

#[derive(Clone, IntoElement)]
pub struct Choice {
    pub name: SharedString,
    pub all: Vec<Pick>,
    /// What a price is for: "a night".
    pub per: SharedString,
    pub taken: usize,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const GAP: f32 = 14.;
const EDGE: f32 = 6.;
const IN: f32 = 16.;
const SHAPE: f32 = 0.66;
const TICK: f32 = 24.;
const FACTS: usize = 3;
const FACT: f32 = 22.;
const FOOT: f32 = 40.;

impl Choice {
    fn tile(&self) -> f32 {
        let many = self.all.len().max(1) as f32;
        ((self.wide - GAP * (many - 1.)) / many).floor()
    }

    fn seen(&self) -> f32 {
        ((self.tile() - 2. * EDGE) * SHAPE).round()
    }

    fn words(&self, pick: &Pick, cx: &App) -> f32 {
        let room = self.tile() - 2. * IN;
        let role = match pick.role.is_empty() && pick.rating == Val::None {
            true => 0.,
            false => high(text::label(), 1) + 2.,
        };
        let name = match pick.picture.is_none() {
            true => 0.,
            false => high(text::title(), lines(&pick.name, text::title(), room, 2, cx)),
        };
        let why = lines(&pick.why, text::body(), room, 3, cx);
        let why = high(text::body(), why) + if why > 0 { 6. } else { 0. };
        let facts = pick.facts.len().min(FACTS) as f32 * FACT;
        let facts = if facts > 0. { facts + 10. } else { 0. };
        role + name + why + facts
    }

    pub fn height(&self, cx: &App) -> f32 {
        let words = self.all.iter().map(|p| self.words(p, cx));
        let words = words.fold(0., f32::max);
        name_high(&self.name) + EDGE + self.seen() + 14. + words + FOOT + 14.
    }

    fn pick(&self, at: usize, pick: &Pick, look: &Look, cx: &App) -> gpui::AnyElement {
        let s = self.scale;
        let wide = self.tile();
        let room = wide - 2. * IN;
        let corner = s.of(radius::card());
        let is_taken = at == self.taken;
        // The place stays as large where none could be had.
        let bare = matches!(pick.picture, Still::None | Still::Away);
        let picture = match bare {
            true => named(&pick.name, &pick.of, wide - 2. * EDGE, look, s, cx).into_any_element(),
            false => Pane {
                still: pick.picture.clone(),
                corner: radius::card() - px(EDGE),
                scale: s,
            }
            .whole()
            .into_any_element(),
        };
        let mark = div()
            .absolute()
            .top(s.at(10.))
            .right(s.at(10.))
            .size(s.at(TICK))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(look.ink.primary)
            .child(
                Glyph::new(Sign::Tick)
                    .size(s.at(TICK * 0.6))
                    .color(look.ink.on_ink),
            );
        let rating = pick.rating.known().map(|rating| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(s.at(4.))
                .child(
                    Glyph::new(Sign::Star)
                        .size(s.at(12.))
                        .color(look.ink.secondary),
                )
                .child(say(rating.clone(), text::label(), 1, look.ink.primary, s).figures())
        });
        let facts = pick.facts.iter().take(FACTS).map(|(name, value)| {
            let value = val(value, text::small(), look.ink.primary, 40., look, s);
            div()
                .h(s.at(FACT))
                .flex()
                .items_center()
                .justify_between()
                .gap(s.at(12.))
                .child(say(name.clone(), text::small(), 1, look.ink.tertiary, s))
                .children(value.map(|v| v.flex_none()))
        });
        let facts: Vec<_> = facts.collect();
        let price = val(&pick.price, text::heading(), look.ink.primary, 64., look, s);
        let per = (pick.price != Val::None && !self.per.is_empty())
            .then(|| say(self.per.clone(), text::small(), 1, look.ink.tertiary, s));
        let foot = div()
            .mt_auto()
            .h(s.at(FOOT))
            .flex()
            .items_end()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(s.at(6.))
                    .children(price)
                    .children(per),
            )
            .child(whose(&pick.of, room * 0.4, look, s, cx).pb(s.at(4.)));
        let name = fit(&pick.name, text::title(), room, 2, cx);
        let why = fit(&pick.why, text::body(), room, 3, cx);
        let words = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(s.at(IN))
            .pt(s.at(14.))
            .pb(s.at(14.))
            .when(!pick.role.is_empty() || rating.is_some(), |el| {
                let role = say(pick.role.clone(), text::small(), 1, look.ink.tertiary, s);
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(s.at(10.))
                        .mb(s.at(2.))
                        .child(role)
                        .children(rating),
                )
            })
            .when(!bare, |el| {
                el.child(say(name, text::title(), 2, look.ink.primary, s))
            })
            .when(!why.is_empty(), |el| {
                el.child(say(why, text::body(), 3, look.ink.secondary, s).mt(s.at(6.)))
            })
            .when(!facts.is_empty(), |el| {
                el.child(div().mt(s.at(10.)).children(facts))
            })
            .child(foot);
        let tile = div()
            .relative()
            .w(s.at(wide))
            .h_full()
            .flex()
            .flex_col()
            .rounded(corner)
            .bg(if is_taken {
                look.fill.on
            } else {
                look.fill.card
            })
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(
                div()
                    .flex_none()
                    .m(s.at(EDGE))
                    .mb_0()
                    .h(s.at(self.seen()))
                    .child(picture),
            )
            .child(words)
            .when(is_taken && self.all.len() > 1, |el| {
                el.border(line::edge())
                    .border_color(look.ink.secondary)
                    .child(mark)
            });
        let deed = match is_taken {
            true => Deed::Open(at),
            false => Deed::Take(at),
        };
        pressed(("pick", at), tile, deed, &self.does)
    }
}

impl RenderOnce for Choice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let high = self.height(cx) - name_high(&self.name);
        let all = self.all.iter().enumerate();
        let all: Vec<_> = all.map(|(i, p)| self.pick(i, p, &look, cx)).collect();
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(div().h(s.at(high)).flex().gap(s.at(GAP)).children(all))
    }
}
