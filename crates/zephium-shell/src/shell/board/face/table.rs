//! A table from afar: the same columns and lines as from near, drawn onto the
//! window without any part that could be pressed.

use std::cell::OnceCell;

use gpui::{fill, point, px, size as area, App, Bounds, FontWeight, Pixels, SharedString, Window};
use zephium_core::notes::table::Table;
use zephium_ui::parts::table::{column_widths, TableData};
use zephium_ui::tokens::{line, size, space, text, Look};

use super::{least_line, Plan, Words};
use crate::shell::note::table::{data_of, head};

#[derive(Debug)]
pub(super) struct Afar {
    title: SharedString,
    data: TableData,
    /// How wide its columns are at full size, and which stand to the right.
    /// Measured once, when it is first drawn.
    columns: OnceCell<Vec<(f32, bool)>>,
}

impl Afar {
    pub fn of(words: &str) -> Option<Self> {
        let kept = Table::whole(words)?;
        Some(Self {
            data: data_of(&kept),
            title: kept.title.into(),
            columns: OnceCell::new(),
        })
    }

    pub fn paint(&self, plan: &Plan, look: &Look, window: &mut Window, cx: &mut App) {
        let near = plan.near;
        let card = plan.card;
        let pad = space::s12() * near;
        let (title, ink) = match self.title.is_empty() {
            true => ("Table".into(), look.ink.tertiary),
            false => (self.title.clone(), look.ink.primary),
        };
        let step = text::heading();
        Words {
            words: title,
            at: (card.left() + pad, card.top() + head() * near / 2.),
            size: plan.text(step).min(card.size.height * 0.75),
            weight: FontWeight(step.weight),
            ink,
            room: card.size.width - pad * 2.,
        }
        .paint(window, cx);
        let columns = self
            .columns
            .get_or_init(|| column_widths(&self.data, window));
        let row = size::row() * near;
        let top = card.top() + head() * near;
        let all: f32 = columns.iter().map(|(wide, _)| wide).sum();
        let plus = size::control_l();
        let right = (card.left() + (px(all) + plus) * near).min(card.right());
        let hair = line::edge();
        let lines = self.data.rows.len() + 1;
        for at in 0..lines {
            let y = top + row * at as f32;
            // A line that is only partly in the card is left out.
            if y + row > card.bottom() {
                break;
            }
            let mut x = card.left();
            for (column, (wide, to_right)) in columns.iter().enumerate() {
                let wide = px(*wide) * near;
                if x >= card.right() {
                    break;
                }
                let words = match at.checked_sub(1) {
                    Some(at) => &self.data.rows[at][column],
                    None => &self.data.columns[column].name,
                };
                let room = wide.min(card.right() - x) - pad * 2.;
                let cell = Cell {
                    words,
                    from: x + pad,
                    middle: y + row / 2.,
                    room,
                    to_right: *to_right,
                    near,
                    named: at == 0,
                };
                cell.paint(look, window, cx);
                x += wide;
            }
            let under = Bounds::new(
                point(card.left(), y + row - hair),
                area(right - card.left(), hair),
            );
            let ink = if at == 0 { look.ink.faint } else { look.guide };
            window.paint_quad(fill(under, ink));
        }
        let foot = (top + row * lines as f32).min(card.bottom());
        let mut x = card.left();
        for (wide, _) in columns {
            x += px(*wide) * near;
            if x >= card.right() {
                break;
            }
            let beside = Bounds::from_corners(point(x - hair, top), point(x, foot));
            window.paint_quad(fill(beside, look.guide));
        }
    }
}

struct Cell<'a> {
    words: &'a str,
    from: Pixels,
    middle: Pixels,
    room: Pixels,
    to_right: bool,
    near: f32,
    named: bool,
}

impl Cell<'_> {
    fn paint(self, look: &Look, window: &mut Window, cx: &mut App) {
        let words = self.words.lines().next().unwrap_or_default();
        if words.is_empty() || self.room <= px(0.) {
            return;
        }
        let (step, ink) = match self.named {
            true => (text::label(), look.ink.secondary),
            false => (text::body(), look.ink.primary),
        };
        let size = step.size * self.near;
        if size < least_line() {
            let wide = (size * words.chars().count() as f32 * 0.5).min(self.room);
            let from = match self.to_right {
                true => self.from + self.room - wide,
                false => self.from,
            };
            let bar = Bounds::new(
                point(from, self.middle - size * 0.3),
                area(wide, size * 0.6),
            );
            let ink = look.fill.quiet_on;
            window.paint_quad(fill(bar, ink).corner_radii(size * 0.3));
            return;
        }
        let line = |from, ink| Words {
            words: words.to_owned().into(),
            at: (from, self.middle),
            size,
            weight: FontWeight(step.weight),
            ink,
            room: self.room,
        };
        let from = match self.to_right {
            true => {
                let wide = line(self.from, gpui::transparent_black()).paint_wide(window, cx);
                self.from + (self.room - wide).max(px(0.))
            }
            false => self.from,
        };
        line(from, ink).paint(window, cx);
    }
}
