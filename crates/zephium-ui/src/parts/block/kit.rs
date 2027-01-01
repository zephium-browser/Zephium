//! Things that make one whole: what each is here for, what they come to, and
//! whether they go together. Another one in the place of any of them changes
//! all of it.

use super::*;
use crate::sign::{Glyph, Sign};
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Sum {
    pub says: SharedString,
    pub comes_to: Val,
    /// What is left of what they have, or by how much it is too much.
    pub left: SharedString,
    pub over: bool,
}

/// Something that has to hold for the whole.
#[derive(Clone)]
pub struct Check {
    pub says: SharedString,
    /// Nobody can tell yet, or it does, or it does not.
    pub holds: Option<bool>,
}

#[derive(Clone, IntoElement)]
pub struct Kit {
    pub name: SharedString,
    pub sum: Sum,
    pub pieces: Vec<Piece>,
    /// How much of the sum each is, from 0 to 1.
    pub shares: Vec<f32>,
    pub checks: Vec<Check>,
    /// They are amounts and nothing to look at, so each is a line.
    pub plain: bool,
    /// The one that is pointed at.
    pub over: Option<usize>,
    pub wide: f32,
    pub scale: Scale,
}

const LEAST: f32 = 208.;
const GAP: f32 = 12.;
const BAR: f32 = 6.;
const BESIDE: f32 = 32.;
const CHECK: f32 = 24.;
const LINE: f32 = 52.;
/// The mark that says which share of the bar a line is.
const SHARE: f32 = 8.;

impl Kit {
    pub fn columns(&self) -> usize {
        let fits = ((self.wide + GAP) / (LEAST + GAP)).floor().max(1.) as usize;
        let count = self.pieces.len().max(1);
        // No row with a single one under a full one, where that can be helped.
        (2..=fits.min(count))
            .rev()
            .find(|n| count.is_multiple_of(*n) || count % n > n / 2)
            .unwrap_or(fits.min(count))
    }

    fn tile(&self) -> f32 {
        let columns = self.columns() as f32;
        ((self.wide - GAP * (columns - 1.)) / columns).floor()
    }

    /// How strong a share is drawn: the dearest is the strongest.
    fn tone(&self, at: usize, look: &Look) -> Hsla {
        let share = self.shares.get(at).copied().unwrap_or(0.);
        let on = self.over.is_none_or(|over| over == at);
        look.ink
            .primary
            .opacity(if on { 0.16 + 0.66 * share.sqrt() } else { 0.1 })
    }

    fn line(&self, piece: &Piece, at: usize, look: &Look, cx: &App) -> gpui::AnyElement {
        let s = self.scale;
        let price = val(&piece.price, text::label(), look.ink.primary, 56., look, s);
        let room = self.wide - 180.;
        let name = piece.name.known().cloned().unwrap_or_default();
        let name = fit(&name, text::label(), room, 1, cx);
        let why = fit(&piece.why, text::small(), room, 1, cx);
        let el = div()
            .h(s.at(LINE))
            .flex()
            .items_center()
            .gap(s.at(12.))
            .border_t(line::edge())
            .border_color(look.guide)
            .when(!self.shares.is_empty(), |el| {
                let mark = div().size(s.at(SHARE)).flex_none().rounded_full();
                el.child(mark.bg(self.tone(at, look)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(say(name, text::label(), 1, look.ink.primary, s))
                    .when(!why.is_empty(), |el| {
                        el.child(say(why, text::small(), 1, look.ink.tertiary, s).figures())
                    }),
            )
            .children(price);
        let (id, deed) = (("piece", piece.id), Deed::Open(piece.id));
        pressed(id, piece.name.said(), el, deed, &piece.does, look)
    }

    fn rows(&self, cx: &App) -> Vec<f32> {
        let wide = self.tile();
        let each = self.pieces.chunks(self.columns());
        let high = each.map(|row| {
            let high = row.iter().map(|p| Piece { wide, ..p.clone() }.height(cx));
            high.fold(0., f32::max)
        });
        high.collect()
    }

    fn head(&self) -> f32 {
        let sum = match self.sum.comes_to == Val::None {
            true => 0.,
            false => high(text::display(), 1) + f32::from(text::body().line) + 4.,
        };
        let checks = self.checks.len() as f32 * CHECK;
        sum.max(checks)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let rows = match self.plain {
            true => vec![],
            false => self.rows(cx),
        };
        let lines = if self.plain {
            LINE * self.pieces.len() as f32
        } else {
            0.
        };
        let head = self.head();
        let bar = if self.shares.is_empty() {
            0.
        } else {
            BAR + 18.
        };
        let head = if head > 0. { head + 18. } else { 0. };
        let gaps = GAP * rows.len().saturating_sub(1) as f32;
        name_high(&self.name) + head + bar + lines + rows.iter().sum::<f32>() + gaps
    }
}

impl RenderOnce for Kit {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (wide, columns) = (self.tile(), self.columns());
        let rows = if self.plain { vec![] } else { self.rows(cx) };
        let head = self.head();
        let left = if self.sum.over {
            look.status.wait.text
        } else {
            look.ink.secondary
        };
        let sum = val(
            &self.sum.comes_to,
            text::display(),
            look.ink.primary,
            220.,
            &look,
            s,
        );
        let sum = sum.map(|sum| {
            div().flex_none().child(sum).child(
                div()
                    .mt(s.at(4.))
                    .flex()
                    .gap(s.at(8.))
                    .child(say(
                        self.sum.says.clone(),
                        text::body(),
                        1,
                        look.ink.tertiary,
                        s,
                    ))
                    .child(say(self.sum.left.clone(), text::body(), 1, left, s).figures()),
            )
        });
        let checks = self.checks.iter().map(|check| {
            let (sign, ink) = match check.holds {
                Some(true) => (Sign::Tick, look.status.good.text),
                Some(false) => (Sign::Warning, look.status.wait.text),
                None => (Sign::Minus, look.ink.tertiary),
            };
            let words = match check.holds {
                Some(false) => look.ink.primary,
                _ => look.ink.secondary,
            };
            div()
                .h(s.at(CHECK))
                .flex()
                .items_center()
                .gap(s.at(8.))
                .child(Glyph::new(sign).size(s.at(14.)).color(ink))
                .child(say(check.says.clone(), text::body(), 1, words, s).figures())
        });
        let checks = div().flex().flex_col().justify_end().children(checks);
        let many = self.shares.len() as f32;
        let run = self.wide - (many - 1.).max(0.) * 3.;
        let bar = self.shares.iter().enumerate().map(|(i, share)| {
            let part = div().h_full().w(s.at((run * share).max(2.))).flex_none();
            part.rounded_full().bg(self.tone(i, &look))
        });
        let bar: Vec<_> = bar.collect();
        let lines = self.pieces.iter().enumerate();
        let lines = lines.filter(|_| self.plain);
        let lines: Vec<_> = lines.map(|(i, p)| self.line(p, i, &look, cx)).collect();
        let mut pieces = self.pieces.into_iter();
        let mut tiles = vec![];
        for high in rows {
            let row = pieces.by_ref().take(columns).map(|p| Piece {
                wide,
                high,
                scale: s,
                ..p
            });
            let row: Vec<_> = row.collect();
            tiles.push(div().flex().gap(s.at(GAP)).children(row));
        }
        div()
            .w(s.at(self.wide))
            .flex()
            .flex_col()
            .children(name_of(&self.name, &look, s))
            .when(head > 0., |el| {
                el.child(
                    div()
                        .h(s.at(head))
                        .mb(s.at(18.))
                        .flex()
                        .items_end()
                        .justify_between()
                        .gap(s.at(BESIDE))
                        .children(sum)
                        .child(checks),
                )
            })
            .when(!self.shares.is_empty(), |el| {
                let bar = div()
                    .h(s.at(BAR))
                    .mb(s.at(18.))
                    .flex()
                    .gap(s.at(3.))
                    .children(bar);
                el.child(bar)
            })
            .children(lines)
            .child(div().flex().flex_col().gap(s.at(GAP)).children(tiles))
    }
}
