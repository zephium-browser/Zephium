//! Several of a kind to settle on one of: where to sleep, which phone. The
//! one that is taken is what one looks at, large, with what speaks for it.
//! The others stand under it for changing one's mind, and whichever is taken
//! comes into the large place.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{width, Pane};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, motion};
use gpui::{px, Animation, AnimationExt as _, IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Pick {
    pub name: SharedString,
    /// Where it is, or what sets it apart.
    pub role: SharedString,
    pub why: SharedString,
    pub price: Val,
    /// The price as its page has it, where that is in another money.
    pub own: SharedString,
    pub rating: Val,
    pub facts: Vec<(SharedString, Val)>,
    pub picture: Still,
    pub of: Whose,
}

impl Pick {
    /// Whether there is a picture of it, or may still be.
    fn is_seen(&self) -> bool {
        !self.picture.is_none()
    }

    /// What it says of itself as one of the others.
    fn told_small(&self) -> &SharedString {
        match self.why.is_empty() {
            true => &self.role,
            false => &self.why,
        }
    }
}

#[derive(Clone, IntoElement)]
pub struct Choice {
    pub name: SharedString,
    pub all: Vec<Pick>,
    /// What a price is for: "a night".
    pub per: SharedString,
    pub taken: usize,
    pub does: Option<Does>,
    pub scale: Scale,
}

const WIDE: f32 = 880.;
const EDGE: f32 = 6.;
const GAP: f32 = 12.;
/// The picture of the one that is taken, and the least its card is high.
const SEEN: f32 = 424.;
const LEAST: f32 = 300.;
const IN: f32 = 28.;
const FACTS: usize = 5;
const FACT: f32 = 32.;
/// Between what a fact is called and what it says.
const ASIDE: f32 = 20.;
const FOOT: f32 = 48.;
/// One of the others.
const OTHER: f32 = 108.;
const SMALL: f32 = OTHER - 2. * EDGE;
/// The same where none of them is seen and none has a price.
const TOLD: f32 = 68.;

fn fact_high(lines: usize) -> f32 {
    FACT + high(text::body(), lines - 1)
}

impl Choice {
    pub const WIDE: f32 = WIDE;

    /// As high as it is with so many of them, before they are known.
    pub(super) fn least(count: usize) -> f32 {
        LEAST + Self::rows(count.saturating_sub(1)) as f32 * (OTHER + GAP)
    }

    fn columns(others: usize) -> usize {
        match others {
            1 | 2 | 4 => 2,
            _ => 3,
        }
    }

    fn rows(others: usize) -> usize {
        others.div_ceil(Self::columns(others))
    }

    /// The room for the words. Where there is a picture, or will be, they stand
    /// beside it. Without one they have half of it, and the facts the other.
    fn room(pick: &Pick) -> f32 {
        match pick.is_seen() {
            true => WIDE - EDGE - SEEN - 2. * IN,
            false if pick.facts.is_empty() => WIDE - 2. * IN,
            false => (WIDE - 3. * IN) / 2.,
        }
    }

    /// How much there is for what it costs and whose word it is. Alone, that
    /// is a line.
    fn under(pick: &Pick) -> f32 {
        match pick.is_seen() || pick.price != Val::None {
            true => FOOT,
            false => 32.,
        }
    }

    /// What a fact says, as it is set beside its name, and on how many lines.
    fn fact((name, value): &(SharedString, Val), room: f32, cx: &App) -> (SharedString, usize) {
        let Val::Is(value) = value else {
            return (SharedString::default(), 1);
        };
        let room = room - width(name, text::body(), cx) - ASIDE;
        let value = fit(value, text::body(), room, 2, cx);
        let on = lines(&value, text::body(), room, 2, cx).max(1);
        (value, on)
    }

    fn facts(pick: &Pick, cx: &App) -> f32 {
        let room = Self::room(pick);
        let high = |fact| {
            let (_, lines) = Self::fact(fact, room, cx);
            fact_high(lines)
        };
        pick.facts.iter().take(FACTS).map(high).sum()
    }

    fn words(pick: &Pick, cx: &App) -> f32 {
        let room = Self::room(pick);
        let role = match pick.role.is_empty() && pick.rating == Val::None {
            true => 0.,
            false => high(text::body(), 1) + 6.,
        };
        let name = lines(&pick.name, text::heading(), room, 2, cx);
        let why = lines(&pick.why, text::reading(), room, 4, cx);
        let why = high(text::reading(), why) + if why > 0 { 10. } else { 0. };
        let facts = Self::facts(pick, cx);
        let told = role + high(text::heading(), name) + why;
        let told = match pick.is_seen() {
            true if facts > 0. => told + facts + 18.,
            true => told,
            false => told.max(facts),
        };
        2. * IN + told + Self::under(pick)
    }

    /// How high the large one is. Those with a picture are all as high as the
    /// one that says the most, so that nothing moves when another is taken.
    fn first(&self, pick: &Pick, cx: &App) -> f32 {
        let seen = self.all.iter().filter(|p| p.is_seen());
        match pick.is_seen() {
            true => seen.map(|p| Self::words(p, cx)).fold(LEAST, f32::max),
            false => Self::words(pick, cx),
        }
    }

    /// How high the others are: as their picture, or as what they say.
    fn other(&self, columns: usize, cx: &App) -> f32 {
        let taken = self.taken.min(self.all.len().saturating_sub(1));
        let all = self.all.iter().enumerate();
        let others = || all.clone().filter(|(i, _)| *i != taken).map(|(_, p)| p);
        if others().any(Pick::is_seen) {
            return OTHER;
        }
        let has_foot = |p: &Pick| p.price != Val::None || p.rating != Val::None;
        let foot = match others().any(has_foot) {
            true => 24.,
            false => 0.,
        };
        let room = (WIDE - GAP * (columns as f32 - 1.)) / columns as f32 - 28.;
        let said = |p: &Pick| lines(p.told_small(), text::small(), room, 2, cx);
        let lines = others().map(said).max().unwrap_or(1);
        TOLD + foot + high(text::small(), lines.max(1)) - high(text::small(), 1)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let others = self.all.len().saturating_sub(1);
        let other = self.other(Self::columns(others), cx);
        let rows = Self::rows(self.all.len().saturating_sub(1)) as f32;
        let first = self.all.iter().map(|p| self.first(p, cx));
        let first = first.fold(0., f32::max);
        name_high(&self.name) + first + rows * (other + GAP)
    }

    /// The one that is taken.
    fn large(&self, at: usize, pick: &Pick, look: &Look, cx: &App) -> gpui::AnyElement {
        let s = self.scale;
        let room = Self::room(pick);
        let corner = s.of(radius::card());
        let (high, is_seen) = (self.first(pick, cx), pick.is_seen());
        let name = {
            let most = lines(&pick.name, text::heading(), room, 2, cx).max(1);
            let name = fit(&pick.name, text::heading(), room, 2, cx);
            say(name, text::heading(), most, look.ink.primary, s)
        };
        let why = fit(&pick.why, text::reading(), room, 4, cx);
        let said = !pick.role.is_empty() || pick.rating != Val::None;
        let over = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(s.at(12.))
            .mb(s.at(6.))
            .child(say(
                pick.role.clone(),
                text::body(),
                1,
                look.ink.tertiary,
                s,
            ))
            .children(rated(&pick.rating, look, s));
        let facts = pick.facts.iter().take(FACTS).enumerate();
        let facts = facts.map(|(n, fact)| {
            let (name, value) = fact;
            let (said, lines) = Self::fact(fact, room, cx);
            let value = match value {
                Val::Is(_) => {
                    let said = say(said, text::body(), lines, look.ink.primary, s);
                    Some(said.figures().text_right())
                }
                value => val(value, text::body(), look.ink.primary, 64., look, s),
            };
            div()
                .h(s.at(fact_high(lines)))
                .flex()
                .items_center()
                .justify_between()
                .gap(s.at(ASIDE - 2.))
                // Beside the words the first of them begins without a line.
                .when(is_seen || n > 0, |el| {
                    el.border_t(line::edge()).border_color(look.guide)
                })
                .child(say(name.clone(), text::body(), 1, look.ink.tertiary, s).flex_none())
                .children(value)
        });
        let facts: Vec<_> = facts.collect();
        let (beside, apart) = match is_seen {
            true => (facts, vec![]),
            false => (vec![], facts),
        };
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .p(s.at(IN))
            .when(said, |el| el.child(over))
            .child(name)
            .when(!why.is_empty(), |el| {
                el.child(say(why, text::reading(), 4, look.ink.secondary, s).mt(s.at(10.)))
            })
            .when(!beside.is_empty(), |el| {
                el.child(div().mt(s.at(18.)).children(beside))
            });
        let shown = match is_seen {
            true => {
                let place = div().flex_none().m(s.at(EDGE)).mr_0().w(s.at(SEEN));
                let words = words.child(self.foot(pick, room, look, cx));
                let shown = div().size_full().flex();
                shown.child(place.child(seen(pick, s))).child(words)
            }
            // What it costs and whose word it is stands under both halves.
            false => {
                let facts = div().w(s.at(room)).mt(s.at(IN)).mr(s.at(IN));
                let has_facts = !apart.is_empty();
                let halves = div().flex().child(words.pb_0());
                let halves =
                    halves.when(has_facts, |el| el.child(facts.flex_none().children(apart)));
                let foot = div().mt_auto().px(s.at(IN)).pb(s.at(IN));
                let foot = foot.child(self.foot(pick, WIDE - 2. * IN, look, cx));
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(halves)
                    .child(foot)
            }
        };
        // Another one comes into the place in one short breath.
        let shown = match look.reduce_motion {
            true => shown.into_any_element(),
            false => {
                let comes = Animation::new(motion::menu_seen());
                let shown = shown.with_animation(("taken", at), comes, |el, t| el.opacity(t));
                shown.into_any_element()
            }
        };
        let card = div()
            .w_full()
            .h(s.at(high))
            .rounded(corner)
            .bg(look.fill.card)
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(shown);
        let name = pick.name.clone();
        pressed(("pick", at), name, card, Deed::Open(at), &self.does, look)
    }

    /// What stands small behind a price: what it is for, and how its page has
    /// it where that is in another money.
    fn per(&self, pick: &Pick) -> Option<SharedString> {
        let both = (!self.per.is_empty(), !pick.own.is_empty());
        let says = match both {
            _ if pick.price == Val::None => return None,
            (false, false) => return None,
            (true, false) => self.per.clone(),
            (false, true) => pick.own.clone(),
            (true, true) => format!("{}  \u{b7}  {}", self.per, pick.own).into(),
        };
        Some(says)
    }

    fn foot(&self, pick: &Pick, room: f32, look: &Look, cx: &App) -> Div {
        let s = self.scale;
        let price = val(&pick.price, text::large(), look.ink.primary, 96., look, s);
        let per = self.per(pick);
        let per = per.map(|per| say(per, text::body(), 1, look.ink.tertiary, s));
        div()
            .mt_auto()
            .h(s.at(Self::under(pick)))
            .flex()
            .items_end()
            .justify_between()
            .gap(s.at(12.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(s.at(8.))
                    .children(price)
                    .children(per),
            )
            .child(whose(&pick.of, room * 0.45, look, s, cx).pb(s.at(7.)))
    }

    /// One of the others: enough of it to want it instead.
    fn small(
        &self,
        at: usize,
        (wide, high): (f32, f32),
        look: &Look,
        cx: &App,
    ) -> gpui::AnyElement {
        let s = self.scale;
        let pick = &self.all[at];
        let corner = s.of(radius::card());
        let is_seen = pick.is_seen();
        let aside = if is_seen { OTHER } else { 0. };
        let room = wide - aside - 2. * 14.;
        let price = val(&pick.price, text::label(), look.ink.primary, 48., look, s);
        let per = self.per(pick);
        let per = per.map(|per| say(per, text::small(), 1, look.ink.tertiary, s));
        let rating = rated(&pick.rating, look, s);
        let name = fit(&pick.name, text::label(), room, 1, cx);
        let why = fit(pick.told_small(), text::small(), room, 2, cx);
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .px(s.at(14.))
            .py(s.at(14.))
            .child(say(name, text::label(), 1, look.ink.primary, s))
            .child(say(why, text::small(), 2, look.ink.secondary, s).mt(s.at(2.)))
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .items_baseline()
                    .gap(s.at(6.))
                    .children(price)
                    .children(per)
                    .child(div().flex_1())
                    .children(rating),
            );
        let card = div()
            .w(s.at(wide))
            .h(s.at(high))
            .flex()
            .rounded(corner)
            .bg(look.fill.card)
            .hover(|el| el.bg(look.fill.on))
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .when(is_seen, |el| {
                let place = div().flex_none().m(s.at(EDGE)).mr_0();
                el.child(place.size(s.at(SMALL)).child(seen(pick, s)))
            })
            .child(words);
        let name = pick.name.clone();
        pressed(("pick", at), name, card, Deed::Take(at), &self.does, look)
    }
}

/// How it is rated, with its star.
fn rated(rating: &Val, look: &Look, s: Scale) -> Option<Div> {
    let rating = rating.known()?.clone();
    let star = Glyph::new(Sign::Star).size(s.at(12.));
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(s.at(4.))
            .child(star.color(look.ink.secondary))
            .child(say(rating, text::label(), 1, look.ink.primary, s).figures()),
    )
}

/// Its picture, whole.
fn seen(pick: &Pick, s: Scale) -> gpui::AnyElement {
    let pane = Pane {
        still: pick.picture.clone(),
        corner: radius::card() - px(EDGE),
        scale: s,
    };
    pane.whole().into_any_element()
}

impl RenderOnce for Choice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let taken = self.taken.min(self.all.len().saturating_sub(1));
        let others: Vec<_> = (0..self.all.len()).filter(|n| *n != taken).collect();
        let columns = Self::columns(others.len()) as f32;
        let wide = ((WIDE - GAP * (columns - 1.)) / columns).floor();
        let high = self.other(columns as usize, cx);
        let rows = others.chunks(columns as usize).map(|row| {
            let row = row
                .iter()
                .map(|at| self.small(*at, (wide, high), &look, cx));
            div().flex().gap(s.at(GAP)).children(row)
        });
        let rows: Vec<_> = rows.collect();
        let large = self
            .all
            .get(taken)
            .map(|pick| self.large(taken, pick, &look, cx));
        div()
            .w(s.at(WIDE))
            .children(name_of(&self.name, &look, s))
            .children(large)
            .children(rows.into_iter().map(|row| row.mt(s.at(GAP))))
    }
}
