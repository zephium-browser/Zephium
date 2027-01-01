//! Many of a kind, one under the other. Any column puts them in its order,
//! and once more the other way round.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone)]
pub struct Entry {
    /// Which of all it is, in the order they were put up.
    pub at: usize,
    pub name: SharedString,
    pub cells: Vec<Val>,
    /// There is a page to go to.
    pub opens: bool,
    /// The one that is told of over it.
    pub lit: bool,
}

#[derive(Clone, IntoElement)]
pub struct Table {
    pub name: SharedString,
    pub columns: Vec<SharedString>,
    /// In the order they stand now.
    pub rows: Vec<Entry>,
    /// Which of the columns hold figures: those end at the right.
    pub figures: Vec<bool>,
    /// The column they are ordered by, and whether from the most down.
    pub by: Option<(usize, bool)>,
    /// How many there are beyond these. They come when it is pressed.
    pub more: usize,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const ROW: f32 = 36.;
const HEAD: f32 = 30.;
const GAP: f32 = 20.;
const SIGN: f32 = 12.;
const OVER: f32 = 10.;
/// A name is read with at least this much of it.
const NAME: f32 = 168.;

impl Table {
    /// How many stand there before one asks for all.
    pub const FIRST: usize = 10;

    pub fn height(&self) -> f32 {
        let more = if self.more > 0 { ROW } else { 0. };
        name_high(&self.name) + HEAD + ROW * self.rows.len() as f32 + more
    }

    /// Each as wide as its longest words, and all share what is left.
    fn widths(&self, cx: &App) -> Vec<f32> {
        let many = self.columns.len();
        let most = (self.wide - NAME - GAP * (many - 1) as f32) / (many.max(2) - 1) as f32;
        let cells = (1..many).map(|column| {
            let said = self
                .rows
                .iter()
                .filter_map(|row| row.cells.get(column - 1)?.known());
            let said = said.map(|words| room_for(words, text::body(), cx));
            let head = room_for(&self.columns[column], text::small(), cx) + SIGN + 4.;
            said.fold(head, f32::max).min(most).ceil() + 2.
        });
        let cells: Vec<_> = cells.collect();
        let rest = self.wide - cells.iter().sum::<f32>() - GAP * cells.len() as f32;
        let names = self
            .rows
            .iter()
            .map(|row| room_for(&row.name, text::label(), cx));
        let head = room_for(&self.columns[0], text::small(), cx) + SIGN + 4.;
        let names = names.fold(head, f32::max).ceil() + 2.;
        let more = (rest - names).max(0.) / many as f32;
        let cells = cells.into_iter().map(|wide| wide + more);
        std::iter::once(names.min(rest) + more)
            .chain(cells)
            .collect()
    }
}

impl RenderOnce for Table {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let widths = self.widths(cx);
        let is_figure = |column: usize| self.figures.get(column).copied().unwrap_or(false);
        let heads = self.columns.iter().enumerate().map(|(n, name)| {
            let by = self.by.filter(|(by, _)| *by == n);
            let ink = match by {
                Some(_) => look.ink.primary,
                None => look.ink.tertiary,
            };
            let sign = by.map(|(_, down)| {
                let round = if down { 0. } else { std::f32::consts::PI };
                let sign = Glyph::new(Sign::Down).turned(round);
                sign.size(s.at(SIGN)).color(ink)
            });
            let wide = widths[n] - SIGN - 4.;
            let el = div()
                .w(s.at(widths[n]))
                .h_full()
                .flex()
                .items_center()
                .gap(s.at(4.))
                .when(is_figure(n), |el| el.flex_row_reverse())
                .child(say(
                    fit(name, text::small(), wide, 1, cx),
                    text::small(),
                    1,
                    ink,
                    s,
                ))
                .children(sign);
            let said = match by {
                Some((_, true)) => format!("{name}, from the most down. Turn round"),
                Some((_, false)) => format!("{name}, from the least up. Turn round"),
                None => format!("Order by {name}"),
            };
            pressed(("by", n), said, el, Deed::Step(n), &self.does, &look)
        });
        let heads: Vec<_> = heads.collect();
        let row = || div().flex().items_center().gap(s.at(GAP));
        let lit = self.rows.iter().position(|entry| entry.lit);
        let rows = self.rows.iter().enumerate().map(|(n, entry)| {
            let (step, ink) = match entry.lit {
                true => (text::label(), look.ink.primary),
                false => (text::body(), look.ink.secondary),
            };
            let name = say(
                fit(&entry.name, step, widths[0], 1, cx),
                step,
                1,
                look.ink.primary,
                s,
            );
            let cells = entry.cells.iter().enumerate().map(|(n, cell)| {
                let wide = widths.get(n + 1).copied().unwrap_or(0.);
                let cell = match cell {
                    Val::Is(words) => Val::Is(fit(words, text::body(), wide, 1, cx)),
                    other => other.clone(),
                };
                let said = val(&cell, text::body(), ink, wide * 0.6, &look, s);
                div().w(s.at(wide)).flex().map(|el| match is_figure(n + 1) {
                    true => el.justify_end().children(said),
                    false => el.children(said),
                })
            });
            // Under the pointer it is lit a little beyond its words.
            let group = SharedString::from(format!("row-{}", entry.at));
            let ground = || {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(s.at(-OVER))
                    .right(s.at(-OVER))
                    .rounded(s.of(radius::groove()))
            };
            let warm = ground().group_hover(group.clone(), |el| el.bg(look.fill.quiet));
            // The one that is told of over it stands on a ground of its own,
            // and no line goes through that.
            let chosen = entry.lit.then(|| {
                let edge = look.edge(Relief::Raised, Reach::Control);
                let seen = div().size_full().bg(look.fill.card);
                ground().child(seen.lit(s.of(radius::groove()), edge))
            });
            let is_free = entry.lit || n > 0 && lit == Some(n - 1);
            let el = row()
                .h(s.at(ROW))
                .border_t(line::edge())
                .border_color(match is_free {
                    true => look.guide.opacity(0.),
                    false => look.guide,
                })
                .group(group)
                .relative()
                .children(chosen)
                .when(entry.opens && self.does.is_some(), |el| el.child(warm))
                .child(div().w(s.at(widths[0])).flex_none().child(name))
                .children(cells);
            let cells = entry
                .cells
                .iter()
                .map(Val::said)
                .filter(|said| !said.is_empty());
            let said = std::iter::once(entry.name.clone()).chain(cells);
            let said: Vec<_> = said.map(|said| said.to_string()).collect();
            let does = self.does.clone().filter(|_| entry.opens);
            pressed(
                ("row", entry.at),
                said.join(", "),
                el,
                Deed::Open(entry.at),
                &does,
                &look,
            )
        });
        let rows: Vec<_> = rows.collect();
        let more = (self.more > 0).then(|| {
            let says = SharedString::from(format!("{} more", self.more));
            let el = div()
                .h(s.at(ROW))
                .flex()
                .items_center()
                .border_t(line::edge())
                .border_color(look.guide)
                .child(say(says.clone(), text::body(), 1, look.ink.tertiary, s));
            pressed("more", says, el, Deed::Look(0), &self.does, &look)
        });
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(row().h(s.at(HEAD)).children(heads))
            .children(rows)
            .children(more)
    }
}
