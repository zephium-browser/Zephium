//! What those who tested them name as the best: the one to take, large and
//! with what it costs, and under it two or three others with the one reason to
//! take them instead.

use super::sheet::width;
use super::*;
use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::tokens::{radius, text, ActiveLook};
use gpui::{px, relative, IntoElement, RenderOnce, Window};

#[derive(Clone, IntoElement)]
pub struct Best {
    /// For whom it is the best.
    pub role: SharedString,
    pub name: SharedString,
    pub why: SharedString,
    /// Who says so, and their signs before that.
    pub by: SharedString,
    pub marks: Vec<Arc<RenderImage>>,
    pub price: SharedString,
    /// The same as it was said, where that is in another money.
    pub costs: SharedString,
    pub picture: Still,
    /// None of them is there yet.
    pub coming: bool,
    /// The one they would take, or one of the others.
    pub first: bool,
    /// Its picture is there or on its way.
    pub seen: bool,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

const MARK: f32 = 15.;
/// Between a picture and the edge of its card.
const EDGE: f32 = 6.;
const SEEN: f32 = 240.;
/// So high the picture is at least.
const LEAST: f32 = 196.;
const FOOT: f32 = 40.;
const LOW: f32 = 28.;

impl Best {
    fn inside(&self) -> f32 {
        if self.first {
            20.
        } else {
            14.
        }
    }

    fn room(&self) -> f32 {
        let seen = if self.seen { SEEN + EDGE } else { 0. };
        self.wide - seen - 2. * self.inside()
    }

    /// Why one would take it. Of the others one reads the one reason.
    fn says(&self) -> (&SharedString, crate::tokens::Step, usize) {
        match self.first {
            true => (&self.why, text::reading(), 3),
            false if self.role.is_empty() => (&self.why, text::small(), 2),
            false => (&self.role, text::small(), 2),
        }
    }

    fn name_step(&self) -> crate::tokens::Step {
        match self.first {
            true => text::heading(),
            false => text::label(),
        }
    }

    fn has_foot(&self) -> bool {
        !self.price.is_empty() || !self.by.is_empty()
    }

    pub fn height(&self, cx: &App) -> f32 {
        let (room, step) = (self.room(), self.name_step());
        let (why, why_step, most) = self.says();
        let count = |words: &SharedString, step, most| {
            let words = fit(words, step, room, most, cx);
            lines(&words, step, room, most, cx)
        };
        let (name, why) = match self.coming {
            true => (1, most),
            false => (
                count(&self.name, step, 2).max(1),
                count(why, why_step, most),
            ),
        };
        let role = match self.first && !self.role.is_empty() {
            true => high(text::body(), 1) + 4.,
            false => 0.,
        };
        let why = high(why_step, why) + if self.first && why > 0 { 8. } else { 0. };
        let foot = match (self.first, self.coming || self.has_foot()) {
            (_, false) => 0.,
            (true, _) => FOOT,
            (false, _) => LOW,
        };
        let words = role + high(step, name) + why + foot + 2. * self.inside();
        let seen = if self.seen { LEAST + 2. * EDGE } else { 0. };
        words.max(seen)
    }

    /// What it costs, and whose word all of it is.
    fn foot(&self, look: &Look, cx: &App) -> Div {
        let s = self.scale;
        let step = if self.first {
            text::title()
        } else {
            text::label()
        };
        let price = Some(&self.price).filter(|price| !price.is_empty());
        let price = price.map(|price| say(price.clone(), step, 1, look.ink.primary, s).figures());
        let costs = Some(&self.costs).filter(|costs| !costs.is_empty());
        let costs =
            costs.map(|costs| say(costs.clone(), text::small(), 1, look.ink.tertiary, s).figures());
        let marks = self.marks.iter().cloned();
        let marks: Vec<_> = marks
            .map(|mark| site_mark(Some(mark), MARK, look, s))
            .collect();
        let taken = width(&self.price, step, cx) + width(&self.costs, text::small(), cx);
        let left = self.room() - taken - marks.len() as f32 * (MARK + 6.) - 28.;
        // Of the others their signs are enough, where they have some.
        let named = (self.first || marks.is_empty()) && left > 40.;
        let by = named.then(|| {
            let by = fit(&self.by, text::small(), left, 1, cx);
            say(by, text::small(), 1, look.ink.tertiary, s)
        });
        div()
            .mt_auto()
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
                    .children(costs),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(s.at(6.))
                    .children(marks)
                    .children(by),
            )
    }
}

impl RenderOnce for Best {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let (room, step) = (self.room(), self.name_step());
        let (why, why_step, most) = self.says();
        let bar = |part: f32, step: crate::tokens::Step| {
            let bar = div().h(s.of(step.size) * 0.62).w(relative(part));
            let bar = bar.rounded_full().bg(look.ink.primary.opacity(0.06));
            div().h(s.of(step.line)).flex().items_center().child(bar)
        };
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .p(s.at(self.inside()));
        let words = match self.coming {
            true => words
                .child(bar(0.46, step))
                .children((0..most).map(|i| bar(0.94 - 0.2 * i as f32, why_step))),
            false => {
                let name = fit(&self.name, step, room, 2, cx);
                let why = fit(why, why_step, room, most, cx);
                let role = (self.first && !self.role.is_empty()).then(|| {
                    let role = fit(&self.role, text::body(), room, 1, cx);
                    say(role, text::body(), 1, look.ink.tertiary, s).mb(s.at(4.))
                });
                words
                    .children(role)
                    .child(say(name, step, 2, look.ink.primary, s))
                    .when(!why.is_empty(), |el| {
                        let why = say(why, why_step, most, look.ink.secondary, s);
                        el.child(why.when(self.first, |el| el.mt(s.at(8.))))
                    })
                    .when(self.has_foot(), |el| el.child(self.foot(&look, cx)))
            }
        };
        let picture = Pane {
            still: match self.coming {
                true => Still::Coming,
                false => self.picture.clone(),
            },
            corner: radius::card() - px(EDGE),
            scale: s,
        };
        let over = self.shelf.over || self.shelf.open;
        div()
            .relative()
            .size_full()
            .flex()
            .rounded(corner)
            .bg(if over { look.fill.on } else { look.fill.card })
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .when(self.seen, |el| {
                let place = div().flex_none().w(s.at(SEEN)).m(s.at(EDGE)).mr_0();
                el.child(place.child(picture.whole()))
            })
            .child(words)
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
