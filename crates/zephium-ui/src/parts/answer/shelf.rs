//! Things to choose from, one to a row: what it looks like, what it is
//! called, and what decides. The one to take lies on a ground of its own.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, InteractiveElement as _, IntoElement, ParentElement, RenderImage, RenderOnce,
    SharedString, Styled, Window,
};

use super::{lifted, rule, site_mark, words, Cite, Hears, Prose, Run, Scale, Trace};
use crate::parts::found::{Pane, Still};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Look};

#[derive(Clone)]
pub struct Thing {
    pub name: Vec<Run>,
    /// What decides, in the order of the heads.
    pub cells: Vec<Vec<Run>>,
    pub picture: Still,
    pub source: Option<Cite>,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub picked: bool,
}

#[derive(IntoElement)]
pub struct Shelf {
    pub id: u16,
    /// What they are, then what decides between them.
    pub heads: Vec<SharedString>,
    pub things: Vec<Thing>,
    /// The words on the one to take.
    pub pick: SharedString,
    pub width: f32,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

/// How far the ground of the pick reaches past its words.
const OUT: f32 = 12.;
const PICTURE: (f32, f32) = (76., 58.);
/// Below this a row stands its values under its name.
const NARROW: f32 = 560.;

fn long(runs: &[Run]) -> usize {
    Prose::spoken(runs).chars().count()
}

/// A few letters with a number in them are what one looks for.
fn counts(runs: &[Run]) -> bool {
    let said = Prose::spoken(runs);
    said.chars().count() <= 18 && said.chars().any(|c| c.is_ascii_digit())
}

impl Shelf {
    /// How wide each column of what decides is. A number is never broken;
    /// words give way, and the name keeps its part.
    fn columns(&self) -> Vec<f32> {
        const LETTER: f32 = 7.8;
        const AIR: f32 = 16.;
        const NAME: f32 = 0.38;
        let many = self.heads.len().saturating_sub(1);
        let mut fixed = 0.;
        let mut each: Vec<(f32, bool)> = (0..many)
            .map(|col| {
                let cells = || self.things.iter().filter_map(|t| t.cells.get(col));
                let most = cells().map(|c| long(c)).max().unwrap_or(0) as f32;
                let head = self.heads.get(col + 1);
                let word = head.map_or(0, |h| h.split(' ').map(str::len).max().unwrap_or(0));
                let letters = head.map_or(0, |h| h.chars().count());
                let firm = cells().all(|c| counts(c));
                let wide = match firm {
                    // Its head takes two lines at most.
                    true => (most * LETTER).max(word.max(letters * 5 / 8) as f32 * 6.6),
                    false => (most * 6.6).clamp(76., 168.),
                } + AIR;
                fixed += if firm { wide } else { 0. };
                (wide, firm)
            })
            .collect();
        let left = (self.width * (1. - NAME) - fixed).max(0.);
        let soft: f32 = each.iter().filter(|c| !c.1).map(|c| c.0).sum();
        if soft > left {
            let part = left / soft;
            each.iter_mut()
                .filter(|c| !c.1)
                .for_each(|c| c.0 = (c.0 * part).max(64.));
        }
        each.into_iter().map(|c| c.0).collect()
    }

    fn cell(&self, runs: Vec<Run>, at: (usize, usize), look: &Look) -> impl IntoElement {
        let strong = counts(&runs);
        Prose {
            id: format!("thing-{}-{}-{}", self.id, at.0, at.1).into(),
            runs,
            step: if strong { text::label() } else { text::small() },
            ink: if strong {
                look.ink.primary
            } else {
                look.ink.secondary
            },
            lines: Some(3),
            trace: self.trace.clone(),
            open: self.open.clone(),
            scale: self.scale,
        }
    }

    /// The name, and under it whose page speaks for it.
    fn named(&self, thing: &Thing, i: usize, look: &Look) -> Div {
        let s = self.scale;
        let lit = self.trace.is(thing.source);
        let ink = if lit {
            look.ink.primary
        } else {
            look.ink.tertiary
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(s.of(space::s2()))
            .child(Prose {
                id: format!("name-{}-{i}", self.id).into(),
                runs: thing
                    .name
                    .iter()
                    .filter_map(|run| match run {
                        Run::Mark(_) => None,
                        Run::Strong(s) => Some(Run::Plain(s.clone())),
                        run => Some(run.clone()),
                    })
                    .collect(),
                step: text::title(),
                ink: look.ink.primary,
                lines: Some(2),
                trace: self.trace.clone(),
                open: self.open.clone(),
                scale: s,
            })
            .when(!thing.site.is_empty() || thing.picked, |el| {
                let best = thing.picked.then(|| best(self.pick.clone(), look, s));
                let site = (!thing.site.is_empty()).then(|| {
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(s.of(space::s6()))
                        .child(site_mark(thing.icon.clone(), &thing.site, 13., look, s))
                        .child(words(thing.site.clone(), text::small(), 1, ink, s))
                });
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s.of(space::s8()))
                        .children(best)
                        .children(site),
                )
            })
    }

    fn picture(thing: &Thing, look: &Look, s: Scale) -> Div {
        let place = div().flex_none().w(s.at(PICTURE.0)).h(s.at(PICTURE.1));
        if thing.picture.is_none() {
            return place
                .flex()
                .items_center()
                .justify_center()
                .rounded(s.of(radius::groove()))
                .bg(look.fill.quiet)
                .child(site_mark(thing.icon.clone(), &thing.site, 22., look, s));
        }
        place.child(Pane {
            still: thing.picture.clone(),
            corner: radius::groove(),
            scale: s,
        })
    }
}

fn best(name: SharedString, look: &Look, s: Scale) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(s.of(space::s4()))
        .px(s.of(space::s8()))
        .h(s.of(size::control_s()) * 0.8)
        .rounded_full()
        .bg(look.ink.primary)
        .child(
            Glyph::new(Sign::Tick)
                .size(s.of(size::key_sign()))
                .color(look.ink.on_ink),
        )
        .child(words(name, text::caption(), 1, look.ink.on_ink, s))
}

impl RenderOnce for Shelf {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let columns = self.columns();
        let narrow = self.width < NARROW;
        let wide = |col: usize| s.at(columns.get(col).copied().unwrap_or(0.));
        let pictured = self.things.iter().any(|t| !t.picture.is_none());
        let things = std::mem::take(&mut self.things);
        let last = things.len().saturating_sub(1);
        let hair = rule(&look);
        let mut heads = self.heads.clone().into_iter();
        let first = heads.next().unwrap_or_default();
        let titled = !first.is_empty();
        let deciders: Vec<SharedString> = heads.collect();
        let head = div()
            .flex()
            .items_end()
            .pb(s.of(space::s8()))
            .child(
                words(first, text::title(), 2, look.ink.primary, s)
                    .flex_1()
                    .min_w_0(),
            )
            .when(!narrow, |el| {
                el.children(deciders.iter().enumerate().map(|(i, name)| {
                    words(name.clone(), text::small(), 2, look.ink.tertiary, s)
                        .flex_none()
                        .w(wide(i))
                        .pl(s.of(space::s16()))
                }))
            });
        let picks: Vec<bool> = things.iter().map(|t| t.picked).collect();
        let rows = things.into_iter().enumerate().map(|(i, thing)| {
            let mut spoken = Prose::spoken(&thing.name);
            for (head, cell) in deciders.iter().zip(&thing.cells) {
                spoken.push_str(&format!(", {head}: {}", Prose::spoken(cell)));
            }
            let picked = thing.picked;
            // The ground of the pick parts it from the others already.
            let ruled = i < last && !picked && !picks.get(i + 1).copied().unwrap_or(false);
            let name = div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .when(pictured, |el| el.child(Self::picture(&thing, &look, s)))
                .child(self.named(&thing, i, &look));
            let source = thing.source;
            let row = if narrow {
                let facts = deciders.iter().zip(thing.cells).enumerate();
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s8()))
                    .child(name)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(s.of(space::s16()))
                            .gap_y(s.of(space::s6()))
                            .children(facts.map(|(c, (head, cell))| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .max_w_full()
                                    .child(words(
                                        head.clone(),
                                        text::caption(),
                                        1,
                                        look.ink.tertiary,
                                        s,
                                    ))
                                    .child(self.cell(cell, (i, c), &look))
                            })),
                    )
            } else {
                let cells = thing.cells.into_iter().enumerate();
                div()
                    .flex()
                    .items_center()
                    .child(name)
                    .children(cells.map(|(c, cell)| {
                        div()
                            .flex_none()
                            .w(wide(c))
                            .pl(s.of(space::s16()))
                            .child(self.cell(cell, (i, c), &look))
                    }))
            };
            let el = div()
                .id(("thing", (self.id as usize) << 8 | i))
                .relative()
                .py(s.of(space::s12()));
            let ground = picked.then(|| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(-s.at(OUT))
                    .right(-s.at(OUT))
                    .child(lifted(s.of(radius::row()), &look))
            });
            let el = el
                .children(ground)
                .child(div().relative().w_full().child(row));
            let corner = s.of(radius::row());
            div()
                .when(ruled, |el| el.border_b(line::edge()).border_color(hair))
                .child(self.trace.wire(el, source, spoken.into(), corner, &look))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .when(titled || (!narrow && !deciders.is_empty()), |el| {
                el.child(head)
            })
            .children(rows)
    }
}
