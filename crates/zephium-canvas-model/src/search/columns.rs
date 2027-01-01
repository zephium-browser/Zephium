//! Several things beside each other, each in a column of its own.

/// Between the names of the rows and the first column, and between the two.
const LABEL: f32 = 24.;
const BETWEEN: f32 = 32.;
const TIGHT: f32 = 16.;
/// How wide the names of the rows are where they stand before them.
const NAMES: f32 = 128.;

/// Where each of several columns begins, for as many things as there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    /// The names of the rows stand before them, or over them.
    pub before: bool,
    pub names: f32,
    pub at: Vec<f32>,
    pub wide: f32,
    pub between: f32,
}

impl Columns {
    pub fn of(whole: f32, before: bool, things: usize) -> Self {
        let from = if before { NAMES + LABEL } else { 0. };
        // Three of them beside a page leave each other less air.
        let between = if before || things < 3 { BETWEEN } else { TIGHT };
        let n = things.max(1) as f32;
        let wide = ((whole - from - between * (n - 1.)) / n).floor();
        Self {
            before,
            names: if before { NAMES } else { whole },
            at: (0..things.max(1))
                .map(|i| from + i as f32 * (wide + between))
                .collect(),
            wide,
            between,
        }
    }
}
