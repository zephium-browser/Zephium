//! Things held against each other by what decides: each a column that is seen
//! first, each measure a row, and a bar where more or less of it is better.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::Pane;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{relative, IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Held {
    pub name: SharedString,
    /// The number of its model.
    pub code: SharedString,
    /// Whose it is, or what kind.
    pub note: SharedString,
    /// When one would take it.
    pub why: SharedString,
    pub picture: Still,
    pub icon: Icon,
}

#[derive(Clone, Default)]
pub struct Measured {
    pub value: Val,
    /// What there is to say of it, under it.
    pub note: SharedString,
    /// How much of the most there is, where that can be drawn.
    pub part: Option<f32>,
    /// None of the others is better.
    pub best: bool,
    /// The sign of the page that says so.
    pub from: Icon,
    /// Several who answer, each on a line of its own. `value` says the same in
    /// one line.
    pub each: Vec<Each>,
}

/// One of them, with what it says.
#[derive(Clone)]
pub struct Each {
    pub from: Icon,
    pub name: SharedString,
    pub says: SharedString,
}

#[derive(Clone, Default)]
pub struct Measure {
    pub name: SharedString,
    pub cells: Vec<Measured>,
    /// The one that is read first, such as what it costs.
    pub loud: bool,
}

#[derive(Clone, IntoElement)]
pub struct Compare {
    pub id: u16,
    pub name: SharedString,
    pub of: Vec<Held>,
    pub by: Vec<Measure>,
    pub taken: Option<usize>,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const NAMES: f32 = 148.;
const WIDEST: f32 = 248.;
const IN: f32 = 12.;
const TOP: f32 = 10.;
const SHAPE: f32 = 0.62;
const BAR: f32 = 3.;

impl Compare {
    fn column(&self) -> f32 {
        let each = (self.wide - NAMES) / self.of.len().max(1) as f32;
        each.min(WIDEST).floor()
    }

    fn seen(&self) -> f32 {
        let any = self.of.iter().any(|h| !h.picture.is_none());
        if any {
            ((self.column() - 2. * IN) * SHAPE).round()
        } else {
            0.
        }
    }

    fn named(&self, cx: &App) -> f32 {
        let room = self.column() - 2. * IN;
        let name = |h: &Held| {
            let on = lines(&h.name, text::title(), room, 2, cx);
            high(text::title(), on) + code_high(&h.code)
        };
        let note = self.of.iter().any(|h| !h.note.is_empty());
        let note = if note {
            high(text::small(), 1) + 2.
        } else {
            0.
        };
        self.of.iter().map(name).fold(0., f32::max) + note
    }

    fn head(&self, cx: &App) -> f32 {
        let seen = self.seen();
        let seen = if seen > 0. { seen + 12. } else { 0. };
        TOP + seen + self.named(cx) + 14.
    }

    fn row(&self, by: &Measure, cx: &App) -> f32 {
        let room = self.column() - 2. * IN;
        let step = if by.loud { text::title() } else { text::body() };
        let cell = |c: &Measured| {
            let value = c
                .value
                .known()
                .map_or(1, |v| lines(v, step, room, 2, cx).max(1));
            let note = high(text::small(), lines(&c.note, text::small(), room, 2, cx));
            let bar = if c.part.is_some() { BAR + 8. } else { 0. };
            high(step, value) + note + bar
        };
        by.cells.iter().map(cell).fold(0., f32::max) + 20.
    }

    pub fn height(&self, cx: &App) -> f32 {
        let rows: f32 = self.by.iter().map(|by| self.row(by, cx)).sum();
        name_high(&self.name) + self.head(cx) + rows + TOP
    }
}

impl RenderOnce for Compare {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let column = self.column();
        let room = column - 2. * IN;
        let (seen, head) = (self.seen(), self.head(cx));
        let total = self.height(cx) - name_high(&self.name);
        let corner = s.of(radius::card());
        let taken = self.taken.map(|at| {
            div()
                .absolute()
                .top_0()
                .left(s.at(NAMES + at as f32 * column))
                .w(s.at(column))
                .h_full()
                .child(
                    div()
                        .size_full()
                        .bg(look.fill.card)
                        .lit(corner, look.edge(Relief::Raised, Reach::Control)),
                )
        });
        let heads = self.of.iter().enumerate().map(|(i, held)| {
            let is_taken = self.taken == Some(i);
            let pane = Pane {
                still: held.picture.clone(),
                corner: radius::row(),
                scale: s,
            };
            let most = lines(&held.name, text::title(), room, 2, cx);
            let name = fit(&held.name, text::title(), room, 2, cx);
            let note = fit(&held.note, text::small(), room, 1, cx);
            let el = div()
                .w(s.at(column))
                .h(s.at(head))
                .flex_none()
                .px(s.at(IN))
                .pt(s.at(TOP))
                .flex()
                .flex_col()
                .when(seen > 0., |el| {
                    el.child(
                        div()
                            .h(s.at(seen))
                            .mb(s.at(12.))
                            .flex_none()
                            .child(pane.whole()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(s.at(6.))
                        .child(say(name, text::title(), most, look.ink.primary, s))
                        .when(is_taken, |el| {
                            let tick = Glyph::new(Sign::Tick).size(s.at(14.));
                            let tick = tick.color(look.ink.on_ink);
                            let side = s.at(20.);
                            el.child(
                                div()
                                    .flex_none()
                                    .size(side)
                                    .rounded_full()
                                    .bg(look.ink.primary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(tick),
                            )
                        }),
                )
                .children(code(&held.code, &look, s))
                .when(!note.is_empty(), |el| {
                    el.child(say(note, text::small(), 1, look.ink.tertiary, s).mt(s.at(2.)))
                });
            let called = held.name.clone();
            pressed(("held", i), called, el, Deed::Take(i), &self.does, &look)
        });
        let heads: Vec<_> = heads.collect();
        let rows = self.by.iter().map(|by| {
            let step = if by.loud { text::title() } else { text::body() };
            let names = say(by.name.clone(), text::body(), 2, look.ink.tertiary, s);
            let cells = by.cells.iter().map(|cell| {
                let ink = match (by.loud || cell.best, cell.part.is_some()) {
                    (true, _) | (false, false) => look.ink.primary,
                    _ => look.ink.secondary,
                };
                let value = match &cell.value {
                    Val::None => Some(say("not stated", text::small(), 1, look.ink.tertiary, s)),
                    Val::Coming => val(&cell.value, step, ink, room * 0.5, &look, s),
                    Val::Is(words) => {
                        let most = lines(words, step, room, 2, cx);
                        Some(say(words.clone(), step, most, ink, s).figures())
                    }
                };
                let bar = cell.part.map(|part| {
                    let ink = if cell.best {
                        look.ink.primary
                    } else {
                        look.ink.faint
                    };
                    let filled = div().h_full().w(relative(part.clamp(0.02, 1.)));
                    div()
                        .mt(s.at(8.))
                        .h(s.at(BAR))
                        .w_full()
                        .rounded_full()
                        .bg(look.ink.primary.opacity(0.05))
                        .child(filled.rounded_full().bg(ink))
                });
                let note = (!cell.note.is_empty())
                    .then(|| say(cell.note.clone(), text::small(), 2, look.ink.tertiary, s));
                div()
                    .w(s.at(column))
                    .flex_none()
                    .px(s.at(IN))
                    .children(value)
                    .children(note)
                    .children(bar)
            });
            div()
                .h(s.at(self.row(by, cx)))
                .flex()
                .items_start()
                .pt(s.at(10.))
                .border_t(line::edge())
                .border_color(look.guide)
                .child(div().w(s.at(NAMES)).flex_none().pr(s.at(12.)).child(names))
                .children(cells)
        });
        let rows: Vec<_> = rows.collect();
        div()
            .w(s.at(NAMES + column * self.of.len() as f32))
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
                            .child(div().w(s.at(NAMES)).flex_none())
                            .children(heads),
                    )
                    .child(div().relative().flex().flex_col().children(rows)),
            )
    }
}
