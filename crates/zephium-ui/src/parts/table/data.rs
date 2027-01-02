//! What a table holds, and the steps it changes by. Each step says what was
//! there before, so that it can be taken back or played somewhere else.

/// The most a table takes.
pub const MOST_ROWS: usize = 2_000;
pub const MOST_COLUMNS: usize = 64;
/// The most bytes in one cell.
pub const MOST_CELL: usize = 8 * 1024;

/// The side the words of a column stand on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableAlign {
    /// Figures to the right, everything else to the left.
    #[default]
    Auto,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableColumn {
    pub name: String,
    pub align: TableAlign,
    /// The width a person gave it, in points at full size. None fits it to
    /// what it holds.
    pub width: Option<f32>,
}

impl TableColumn {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

/// Columns and rows. Every row has a cell for each column, and there is always
/// at least one column.
#[derive(Clone, Debug, PartialEq)]
pub struct TableData {
    pub columns: Vec<TableColumn>,
    pub rows: Vec<Vec<String>>,
}

impl Default for TableData {
    /// A new one: three columns and three rows, nothing in them.
    fn default() -> Self {
        Self {
            columns: vec![TableColumn::default(); 3],
            rows: vec![vec![String::new(); 3]; 3],
        }
    }
}

/// One change. A row or column is counted from 0, the names not among the rows.
#[derive(Clone, Debug, PartialEq)]
pub enum TableStep {
    Cell {
        row: usize,
        column: usize,
        before: String,
        after: String,
    },
    Name {
        column: usize,
        before: String,
        after: String,
    },
    Align {
        column: usize,
        before: TableAlign,
        after: TableAlign,
    },
    Width {
        column: usize,
        before: Option<f32>,
        after: Option<f32>,
    },
    RowAdded {
        at: usize,
        cells: Vec<String>,
    },
    RowRemoved {
        at: usize,
        cells: Vec<String>,
    },
    RowMoved {
        from: usize,
        to: usize,
    },
    ColumnAdded {
        at: usize,
        column: TableColumn,
        /// One for each row.
        cells: Vec<String>,
    },
    ColumnRemoved {
        at: usize,
        column: TableColumn,
        cells: Vec<String>,
    },
    ColumnMoved {
        from: usize,
        to: usize,
    },
}

impl TableStep {
    /// The step that takes this one back.
    pub fn inverse(&self) -> Self {
        match self.clone() {
            Self::Cell {
                row,
                column,
                before,
                after,
            } => Self::Cell {
                row,
                column,
                before: after,
                after: before,
            },
            Self::Name {
                column,
                before,
                after,
            } => Self::Name {
                column,
                before: after,
                after: before,
            },
            Self::Align {
                column,
                before,
                after,
            } => Self::Align {
                column,
                before: after,
                after: before,
            },
            Self::Width {
                column,
                before,
                after,
            } => Self::Width {
                column,
                before: after,
                after: before,
            },
            Self::RowAdded { at, cells } => Self::RowRemoved { at, cells },
            Self::RowRemoved { at, cells } => Self::RowAdded { at, cells },
            Self::RowMoved { from, to } => Self::RowMoved { from: to, to: from },
            Self::ColumnAdded { at, column, cells } => Self::ColumnRemoved { at, column, cells },
            Self::ColumnRemoved { at, column, cells } => Self::ColumnAdded { at, column, cells },
            Self::ColumnMoved { from, to } => Self::ColumnMoved { from: to, to: from },
        }
    }

    /// The steps that take a whole change back, in the order to play them.
    pub fn undoing(steps: &[Self]) -> Vec<Self> {
        steps.iter().rev().map(Self::inverse).collect()
    }
}

/// Cuts a cell to what one may hold, with `\n` alone between its lines.
pub(super) fn tidy(value: &str) -> String {
    let mut value = if value.contains('\r') {
        value.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        value.to_owned()
    };
    if value.len() > MOST_CELL {
        let mut end = MOST_CELL;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        value.truncate(end);
    }
    value
}

impl TableData {
    /// Held to what a table may be, with every row as wide as the names.
    pub(super) fn bounded(mut self) -> Self {
        self.columns.truncate(MOST_COLUMNS);
        if self.columns.is_empty() {
            self.columns.push(TableColumn::default());
        }
        self.rows.truncate(MOST_ROWS);
        let wide = self.columns.len();
        for column in &mut self.columns {
            column.name = tidy(&column.name);
        }
        for row in &mut self.rows {
            row.resize(wide, String::new());
            for cell in row {
                if cell.len() > MOST_CELL || cell.contains('\r') {
                    *cell = tidy(cell);
                }
            }
        }
        self
    }

    /// Nothing is written in it, names included.
    pub(super) fn is_blank(&self) -> bool {
        self.columns.iter().all(|column| column.name.is_empty())
            && self.rows.iter().flatten().all(String::is_empty)
    }

    /// Whether what `step` says was there before is there.
    pub(super) fn stands(&self, step: &TableStep) -> bool {
        let named = |at: &usize| self.columns.get(*at);
        match step {
            TableStep::Cell {
                row,
                column,
                before,
                ..
            } => {
                let cell = self.rows.get(*row).and_then(|row| row.get(*column));
                cell.is_some_and(|cell| *cell == tidy(before))
            }
            TableStep::Name { column, before, .. } => {
                named(column).is_some_and(|column| column.name == tidy(before))
            }
            TableStep::Align { column, before, .. } => {
                named(column).is_some_and(|column| column.align == *before)
            }
            TableStep::Width { column, before, .. } => {
                named(column).is_some_and(|column| column.width == *before)
            }
            TableStep::RowRemoved { at, cells } => self.rows.get(*at) == Some(cells),
            TableStep::ColumnRemoved { at, column, cells } => {
                named(at).is_some_and(|there| there.name == column.name)
                    && self.column_cells(*at) == *cells
            }
            TableStep::RowAdded { .. }
            | TableStep::RowMoved { .. }
            | TableStep::ColumnAdded { .. }
            | TableStep::ColumnMoved { .. } => true,
        }
    }

    /// Plays one step. False where it does not fit what is here, and then
    /// nothing has changed.
    pub(super) fn apply(&mut self, step: &TableStep) -> bool {
        let (wide, long) = (self.columns.len(), self.rows.len());
        match step {
            TableStep::Cell {
                row, column, after, ..
            } => {
                let cell = self.rows.get_mut(*row).and_then(|row| row.get_mut(*column));
                cell.map(|cell| *cell = tidy(after)).is_some()
            }
            TableStep::Name { column, after, .. } => {
                let column = self.columns.get_mut(*column);
                column.map(|column| column.name = tidy(after)).is_some()
            }
            TableStep::Align { column, after, .. } => {
                let column = self.columns.get_mut(*column);
                column.map(|column| column.align = *after).is_some()
            }
            TableStep::Width { column, after, .. } => {
                let column = self.columns.get_mut(*column);
                column.map(|column| column.width = *after).is_some()
            }
            TableStep::RowAdded { at, cells } => {
                let fits = *at <= long && long < MOST_ROWS;
                if fits {
                    let mut row: Vec<String> = cells.iter().map(|cell| tidy(cell)).collect();
                    row.resize(wide, String::new());
                    self.rows.insert(*at, row);
                }
                fits
            }
            TableStep::RowRemoved { at, .. } => {
                let fits = *at < long;
                if fits {
                    self.rows.remove(*at);
                }
                fits
            }
            TableStep::RowMoved { from, to } => {
                let fits = *from < long && *to < long;
                if fits {
                    let row = self.rows.remove(*from);
                    self.rows.insert(*to, row);
                }
                fits
            }
            TableStep::ColumnAdded { at, column, cells } => {
                let fits = *at <= wide && wide < MOST_COLUMNS;
                if fits {
                    self.columns.insert(*at, column.clone());
                    for (n, row) in self.rows.iter_mut().enumerate() {
                        row.insert(*at, cells.get(n).map(|c| tidy(c)).unwrap_or_default());
                    }
                }
                fits
            }
            TableStep::ColumnRemoved { at, .. } => {
                let fits = *at < wide && wide > 1;
                if fits {
                    self.columns.remove(*at);
                    for row in &mut self.rows {
                        row.remove(*at);
                    }
                }
                fits
            }
            TableStep::ColumnMoved { from, to } => {
                let fits = *from < wide && *to < wide;
                if fits {
                    let column = self.columns.remove(*from);
                    self.columns.insert(*to, column);
                    for row in &mut self.rows {
                        let cell = row.remove(*from);
                        row.insert(*to, cell);
                    }
                }
                fits
            }
        }
    }

    /// The column as it stands, with what its rows hold.
    pub(super) fn column_cells(&self, at: usize) -> Vec<String> {
        self.rows.iter().map(|row| row[at].clone()).collect()
    }
}

/// Where a line or column at `at` is after `step`. None where it was removed.
pub(super) fn moved_row(at: usize, step: &TableStep) -> Option<usize> {
    match *step {
        TableStep::RowAdded { at: added, .. } => Some(at + usize::from(added <= at)),
        TableStep::RowRemoved { at: gone, .. } => (gone != at).then(|| at - usize::from(gone < at)),
        TableStep::RowMoved { from, to } => Some(shifted(at, from, to)),
        _ => Some(at),
    }
}

pub(super) fn moved_column(at: usize, step: &TableStep) -> Option<usize> {
    match *step {
        TableStep::ColumnAdded { at: added, .. } => Some(at + usize::from(added <= at)),
        TableStep::ColumnRemoved { at: gone, .. } => {
            (gone != at).then(|| at - usize::from(gone < at))
        }
        TableStep::ColumnMoved { from, to } => Some(shifted(at, from, to)),
        _ => Some(at),
    }
}

fn shifted(at: usize, from: usize, to: usize) -> usize {
    if at == from {
        to
    } else if from < at && at <= to {
        at - 1
    } else if to <= at && at < from {
        at + 1
    } else {
        at
    }
}

/// Whether a cell holds a figure: a number, with a currency or a unit at most.
/// None for a cell that says nothing either way.
pub(super) fn figure(value: &str) -> Option<bool> {
    let value = value.trim();
    if matches!(value, "" | "-" | "–" | "—" | "n/a" | "N/A") {
        return None;
    }
    let sign = |s: &str| {
        let s = s.strip_prefix(['~', '≈']).unwrap_or(s).trim_start();
        s.strip_prefix(['-', '+', '−']).unwrap_or(s).to_owned()
    };
    let mut words = sign(value);
    if let Some(after) = words.strip_prefix(['$', '€', '£', '¥', '₹']) {
        words = sign(after.trim_start());
    } else if let Some((code, after)) = words.split_once(' ') {
        // A currency by its three letters, as in "PLN 40".
        if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
            words = sign(after);
        }
    }
    let digits = words.strip_prefix('.').unwrap_or(&words);
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(false);
    }
    let parts = |c: char| matches!(c, '.' | ',' | ' ' | '\'' | '\u{a0}' | '\u{202f}');
    let end = words
        .find(|c: char| !c.is_ascii_digit() && !parts(c))
        .unwrap_or(words.len());
    let unit = words[end..].trim();
    Some(
        unit.chars().count() <= 6
            && !unit
                .chars()
                .any(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-' || c == ':'),
    )
}

/// Text copied out of a spreadsheet: tabs part the cells, and a cell with a tab
/// or a new line in it stands in quotes.
pub(super) fn separated(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut at = 0;
    while at < text.len() && rows.len() <= MOST_ROWS {
        let (value, end) = match quoted(&text[at..]) {
            Some((value, length)) => (value, at + length),
            None => {
                let end = text[at..]
                    .find(['\t', '\n', '\r'])
                    .map_or(text.len(), |end| at + end);
                (text[at..end].to_owned(), end)
            }
        };
        if row.len() <= MOST_COLUMNS {
            row.push(tidy(&value));
        }
        let tail = &text[end..];
        if tail.starts_with('\t') {
            at = end + 1;
            if at == text.len() {
                row.push(String::new());
            }
        } else {
            at = end + if tail.starts_with("\r\n") { 2 } else { 1 };
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// A field in quotes at the start of `text`, and how much of it that took.
fn quoted(text: &str) -> Option<(String, usize)> {
    let mut rest = text.strip_prefix('"')?;
    let mut value = String::new();
    loop {
        let close = rest.find('"')?;
        value.push_str(&rest[..close]);
        rest = &rest[close + 1..];
        if let Some(after) = rest.strip_prefix('"') {
            value.push('"');
            rest = after;
        } else if rest.is_empty() || rest.starts_with(['\t', '\n', '\r']) {
            return Some((value, text.len() - rest.len()));
        } else {
            return None;
        }
    }
}

/// The other way: rows as a spreadsheet takes them.
pub(super) fn joined<'a>(rows: impl Iterator<Item = Vec<&'a str>>) -> String {
    let cell = |value: &str| {
        if value.contains(['\t', '\n']) || value.starts_with('"') {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_owned()
        }
    };
    rows.map(|row| row.into_iter().map(cell).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}
