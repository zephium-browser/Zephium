//! The same comparison where there is no room for columns: what is measured
//! stands over its values, and numbers are as long as they weigh.
use gpui::{div, App, IntoElement, ParentElement, RenderOnce, Styled, Window};

use super::living::amount;
use super::{words, Bar, Bars, Grid, GridCell};
use crate::tokens::{space, text, ActiveLook};

/// A column with less room than this breaks its words.
const LEAST: f32 = 104.;

#[derive(IntoElement)]
pub struct Tight(pub Grid);

impl Tight {
    /// Whether so many columns are too many for this width.
    pub fn fits(columns: usize, width: f32) -> bool {
        width < LEAST * columns as f32
    }
}

/// How long each is against the others, where all count the same thing.
fn longs(cells: &[GridCell]) -> Option<Vec<f32>> {
    let (_, before, after) = amount(cells.first()?.words.as_ref())?;
    let long = |cell: &GridCell| {
        let (n, b, a) = amount(&cell.words)?;
        (b == before && a == after).then_some(n as f32)
    };
    cells.iter().map(long).collect()
}

impl RenderOnce for Tight {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let grid = self.0;
        let s = grid.scale;
        let options = &grid.heads;
        let name = |i: usize| options.get(i + 1).cloned().unwrap_or_default();
        let rows = grid.rows.iter().enumerate().map(|(r, (measure, cells))| {
            let held = match longs(cells) {
                Some(longs) => Bars {
                    id: grid.id << 5 | r as u16,
                    bars: cells
                        .iter()
                        .zip(longs)
                        .enumerate()
                        .map(|(i, (cell, long))| Bar {
                            name: name(i),
                            value: cell.words.clone(),
                            long,
                            source: cell.source,
                            picked: grid.pick == Some(i + 1),
                            new: cell.new,
                        })
                        .collect(),
                    unit: Default::default(),
                    dense: true,
                    trace: grid.trace.clone(),
                    scale: s,
                }
                .into_any_element(),
                None => div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s4()))
                    .children(cells.iter().enumerate().map(|(i, cell)| {
                        let of = words(name(i), text::small(), 2, look.ink.tertiary, s);
                        let said = (grid.trace).words(
                            cell.words.clone(),
                            text::small(),
                            4,
                            look.ink.primary,
                            s,
                        );
                        div()
                            .flex()
                            .gap(s.of(space::s12()))
                            .child(of.flex_none().w(s.at(88.)))
                            .child(div().flex_1().min_w_0().child(said))
                    }))
                    .into_any_element(),
            };
            div()
                .flex()
                .flex_col()
                .gap(s.of(space::s4()))
                .child(words(
                    measure.clone(),
                    text::small(),
                    2,
                    look.ink.secondary,
                    s,
                ))
                .child(held)
        });
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .children(rows)
    }
}
