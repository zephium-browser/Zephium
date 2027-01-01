//! How wide each column is: as wide as what it holds, between a least and a
//! most, unless a person has pulled it.

use gpui::{px, Pixels, SharedString, TextRun, Window};

use super::data::{figure, TableAlign, TableData};
use crate::tokens::{line, size, space, text, Step};

/// The longest words of a column, which alone decide how wide it has to be.
const TRIED: usize = 6;
/// As much of a cell as is ever shaped: more than the widest column shows.
pub(super) const SHOWN: usize = 160;

/// The first line of a cell, as much of it as can be seen.
pub(super) fn first_line(value: &str) -> &str {
    let value = value.split('\n').next().unwrap_or_default();
    match value.char_indices().nth(SHOWN) {
        Some((end, _)) => &value[..end],
        None => value,
    }
}

pub(super) struct Fit {
    /// The width each column asks for, in points at full size.
    natural: Vec<f32>,
    /// The columns that hold figures, which stand to the right.
    pub figures: Vec<bool>,
    /// Where each column begins as drawn, and after the last where they end.
    lefts: Vec<Pixels>,
    pub row: Pixels,
}

fn wide_of(words: &str, step: Step, window: &Window) -> f32 {
    if words.is_empty() {
        return 0.;
    }
    let mut font = step.font();
    font.features = crate::parts::tabular();
    let run = TextRun {
        len: words.len(),
        font,
        color: gpui::transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_line(
        SharedString::from(words.to_owned()),
        step.size,
        &[run],
        None,
    );
    f32::from(shaped.width)
}

/// How wide each column is in points at full size, and whether it stands to
/// the right, for a table that is only drawn.
pub fn column_widths(data: &TableData, window: &Window) -> Vec<(f32, bool)> {
    let fit = Fit::measure(data, window);
    let right = |at: usize| match data.columns[at].align {
        TableAlign::Auto => fit.figures[at],
        align => align == TableAlign::Right,
    };
    let columns = 0..data.columns.len();
    columns
        .map(|at| (fit.points(data, at), right(at)))
        .collect()
}

impl Fit {
    pub fn measure(data: &TableData, window: &Window) -> Self {
        let pad = f32::from(space::s12()) * 2. + f32::from(line::edge()) + 2.;
        // Room for the column's handle beside its name.
        let handle = f32::from(size::icon_s() + space::s6());
        let mark = f32::from(size::icon_s() + space::s4());
        let mut natural = Vec::with_capacity(data.columns.len());
        let mut figures = Vec::with_capacity(data.columns.len());
        for (at, column) in data.columns.iter().enumerate() {
            let (mut numbers, mut words) = (false, false);
            let mut longest: Vec<(usize, &str, bool)> = Vec::with_capacity(TRIED + 1);
            for row in &data.rows {
                let value = &row[at];
                if value.is_empty() {
                    continue;
                }
                match figure(value) {
                    Some(true) => numbers = true,
                    Some(false) => words = true,
                    None => {}
                }
                let first = first_line(value);
                let length = first.chars().count();
                if longest.len() < TRIED || longest[TRIED - 1].0 < length {
                    let place = longest.partition_point(|(other, ..)| *other >= length);
                    longest.insert(place, (length, first, first.len() < value.len()));
                    longest.truncate(TRIED);
                }
            }
            let cells = longest
                .iter()
                .map(|(_, first, more)| {
                    wide_of(first, text::body(), window) + if *more { mark } else { 0. }
                })
                .fold(0., f32::max);
            let name = wide_of(first_line(&column.name), text::label(), window) + handle;
            let least = f32::from(size::column_least());
            // With nothing in it yet, there is room to write.
            let least = if longest.is_empty() {
                least * 2.
            } else {
                least
            };
            let most = f32::from(size::column_most());
            natural.push((cells.max(name) + pad).ceil().clamp(least, most));
            figures.push(numbers && !words);
        }
        Self {
            natural,
            figures,
            lefts: Vec::new(),
            row: Pixels::ZERO,
        }
    }

    /// The width of a column in points at full size, as it stands.
    pub fn points(&self, data: &TableData, column: usize) -> f32 {
        let least = f32::from(size::column_least());
        let widest = f32::from(size::column_widest());
        match data.columns[column].width {
            Some(width) if width.is_finite() => width.clamp(least, widest),
            _ => self.natural[column],
        }
    }

    /// Places the columns as they are drawn at `scale`.
    pub fn lay(&mut self, data: &TableData, scale: f32, window: &Window) {
        let mut left = Pixels::ZERO;
        let mut lefts = vec![left];
        for column in 0..data.columns.len() {
            left += window.pixel_snap(px(self.points(data, column) * scale));
            lefts.push(left);
        }
        self.lefts = lefts;
        self.row = window.pixel_snap(size::row() * scale);
    }

    pub fn left(&self, column: usize) -> Pixels {
        let at = column.min(self.lefts.len().saturating_sub(1));
        self.lefts.get(at).copied().unwrap_or_default()
    }

    pub fn width(&self, column: usize) -> Pixels {
        self.left(column + 1) - self.left(column)
    }

    /// Where the last column ends.
    pub fn wide(&self) -> Pixels {
        self.lefts.last().copied().unwrap_or_default()
    }

    /// The column that `x`, counted from the table's start, falls in.
    pub fn column_at(&self, x: Pixels) -> usize {
        let after = self.lefts.partition_point(|left| *left <= x);
        after
            .saturating_sub(1)
            .min(self.lefts.len().saturating_sub(2))
    }
}
