//! A table a person writes in and an agent fills. It is chosen in and written
//! into as a spreadsheet is, and every change goes out as small steps that say
//! what was there before. Changes from elsewhere come in the same way, without
//! losing what is being written.

mod data;
mod draw;
mod fit;
mod history;
#[cfg(test)]
mod tests;
mod writing;

use gpui::{
    Action, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Global, KeyBinding, KeyDownEvent, Pixels, Point, ScrollHandle, ScrollStrategy,
    Subscription, UniformListScrollHandle, Window,
};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};

use super::inline::TextareaState;
use super::Flyout;
use data::{joined, moved_column, moved_row, separated, tidy};
pub use data::{TableAlign, TableColumn, TableData, TableStep, MOST_CELL, MOST_COLUMNS, MOST_ROWS};
pub use fit::column_widths;
use fit::Fit;
use history::History;
use writing::Writing;

/// A cell, or the name of a column where `row` is None.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableAt {
    pub row: Option<usize>,
    pub column: usize,
}

impl TableAt {
    pub fn cell(row: usize, column: usize) -> Self {
        Self {
            row: Some(row),
            column,
        }
    }
    pub fn name(column: usize) -> Self {
        Self { row: None, column }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableEvent {
    /// One thing the person did, as the steps it took: one thing to undo.
    Changed(Vec<TableStep>),
    /// A paste did not all fit within what a table may hold.
    CutShort,
    /// Escape with nothing left to let go of: the keyboard is the owner's.
    Left,
}

/// The same place counted down the screen: line 0 holds the names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pos {
    line: usize,
    column: usize,
}

impl From<TableAt> for Pos {
    fn from(at: TableAt) -> Self {
        Self {
            line: at.row.map_or(0, |row| row + 1),
            column: at.column,
        }
    }
}

impl From<Pos> for TableAt {
    fn from(at: Pos) -> Self {
        Self {
            row: at.line.checked_sub(1),
            column: at.column,
        }
    }
}

/// What a key asks for while cells are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Top,
    Bottom,
    First,
    Last,
    PageUp,
    PageDown,
    Next,
    Previous,
    Write,
    Back,
    Clear,
    Menu,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = data_table, no_json)]
struct Press {
    nav: Nav,
    /// The choice grows instead of moving.
    grows: bool,
}

const CONTEXT: &str = "DataTable";

struct KeysBound;

impl Global for KeysBound {}

fn press(keys: &'static str, nav: Nav, grows: bool) -> KeyBinding {
    KeyBinding::new(keys, Press { nav, grows }, Some(CONTEXT))
}

/// The key that commands, as each system has it.
macro_rules! command {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// Keys of its own, under its own name: a canvas around it binds the same ones,
/// and Delete in a cell must never delete the card.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    let at = Some(CONTEXT);
    let mut keys = Vec::new();
    for (key, grown, nav) in [
        ("up", "shift-up", Nav::Up),
        ("down", "shift-down", Nav::Down),
        ("left", "shift-left", Nav::Left),
        ("right", "shift-right", Nav::Right),
        (command!("up"), command!("shift-up"), Nav::Top),
        (command!("down"), command!("shift-down"), Nav::Bottom),
        (command!("left"), command!("shift-left"), Nav::First),
        (command!("right"), command!("shift-right"), Nav::Last),
        ("home", "shift-home", Nav::First),
        ("end", "shift-end", Nav::Last),
        ("pageup", "shift-pageup", Nav::PageUp),
        ("pagedown", "shift-pagedown", Nav::PageDown),
    ] {
        keys.push(press(key, nav, false));
        keys.push(press(grown, nav, true));
    }
    for (key, nav) in [
        ("tab", Nav::Next),
        ("shift-tab", Nav::Previous),
        ("enter", Nav::Write),
        ("shift-enter", Nav::Up),
        ("f2", Nav::Write),
        ("escape", Nav::Back),
        ("backspace", Nav::Clear),
        ("delete", Nav::Clear),
        ("shift-f10", Nav::Menu),
        ("menu", Nav::Menu),
    ] {
        keys.push(press(key, nav, false));
    }
    keys.extend([
        KeyBinding::new(command!("c"), Copy, at),
        KeyBinding::new(command!("x"), Cut, at),
        KeyBinding::new(command!("v"), Paste, at),
        KeyBinding::new(command!("a"), SelectAll, at),
        KeyBinding::new(command!("z"), Undo, at),
        KeyBinding::new(command!("shift-z"), Redo, at),
    ]);
    if !cfg!(target_os = "macos") {
        keys.push(KeyBinding::new("ctrl-y", Redo, at));
    }
    cx.bind_keys(keys);
}

/// What the pointer holds.
#[derive(Clone, Copy)]
enum Drag {
    Choose,
    Width {
        column: usize,
        from: Pixels,
        wide: f32,
        before: Option<f32>,
    },
}

pub struct Table {
    data: TableData,
    scale: f32,
    focus: FocusHandle,
    /// Where the choice began, and where it reaches.
    chosen: Option<(Pos, Pos)>,
    /// The column Return goes back to after some Tabs.
    home: Option<usize>,
    writing: Option<Writing>,
    drag: Option<Drag>,
    /// The column under the pointer.
    hover: Option<usize>,
    across: ScrollHandle,
    down: UniformListScrollHandle,
    flyout: Entity<Flyout>,
    menu: Option<Pos>,
    fit: Option<Fit>,
    history: History,
    /// It hears the pointer and the wheel.
    awake: bool,
    _watched: Subscription,
}

impl EventEmitter<TableEvent> for Table {}

impl Focusable for Table {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Table {
    pub fn new(data: TableData, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let flyout = cx.new(|cx| Flyout::new(cx));
        let watched = cx.observe(&flyout, |_, _, cx| cx.notify());
        Self {
            data: data.bounded(),
            scale: 1.,
            focus: cx.focus_handle().tab_stop(true),
            chosen: None,
            home: None,
            writing: None,
            drag: None,
            hover: None,
            across: ScrollHandle::new(),
            down: UniformListScrollHandle::new(),
            flyout,
            menu: None,
            fit: None,
            history: History::default(),
            awake: true,
            _watched: watched,
        }
    }

    pub fn data(&self) -> &TableData {
        &self.data
    }

    /// Every size follows it, as the canvas comes near or goes far.
    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        let scale = if scale.is_finite() {
            scale.clamp(0.25, 4.)
        } else {
            1.
        };
        if scale != self.scale {
            self.scale = scale;
            cx.notify();
        }
    }

    /// Asleep it is only looked at: the pointer and the wheel belong to what it
    /// lies on, and the marks that add to it are gone.
    pub fn set_awake(&mut self, awake: bool, cx: &mut Context<Self>) {
        if self.awake != awake {
            self.awake = awake;
            self.hover = None;
            cx.notify();
        }
    }

    /// The cell at a point of the window, or the nearest to it.
    pub fn at_point(&self, at: Point<Pixels>) -> Option<TableAt> {
        self.cell_at(at).map(Into::into)
    }

    /// Writes over the chosen cell with what is typed next, and gives the field
    /// that takes it.
    pub fn write_over(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TextareaState>> {
        let (at, _) = self.cursor();
        self.begin(at, Some(String::new()), window, cx);
        self.writing.as_ref().map(|writing| writing.input.clone())
    }

    /// The first and last corner of what is chosen.
    pub fn selected(&self) -> Option<(TableAt, TableAt)> {
        self.chosen.map(|_| {
            let (from, to) = self.block();
            (from.into(), to.into())
        })
    }

    /// The cell being written in.
    pub fn writing(&self) -> Option<TableAt> {
        self.writing.as_ref().map(|writing| writing.at.into())
    }

    /// Chooses a cell, or everything between two.
    pub fn choose(&mut self, from: TableAt, to: TableAt, cx: &mut Context<Self>) {
        self.chosen = Some((self.clamp(from.into()), self.clamp(to.into())));
        self.reveal(self.clamp(to.into()));
        cx.notify();
    }

    /// Writes in a cell, after what it holds.
    pub fn write(&mut self, at: TableAt, window: &mut Window, cx: &mut Context<Self>) {
        self.begin(self.clamp(at.into()), None, window, cx);
    }

    /// Shows the handle of a column whatever the pointer does, for the gallery.
    pub fn point_at(&mut self, column: Option<usize>, cx: &mut Context<Self>) {
        self.hover = column;
        cx.notify();
    }

    /// The menu of a cell, or of a column for its name, at a point of the
    /// window.
    pub fn open_menu(
        &mut self,
        at: TableAt,
        from: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit(window, cx);
        let at = self.clamp(at.into());
        let (first, last) = self.block();
        let inside = self.chosen.is_some()
            && (first.line..=last.line).contains(&at.line)
            && (first.column..=last.column).contains(&at.column);
        if !inside {
            self.chosen = Some((at, at));
        }
        self.menu = Some(at);
        window.focus(&self.focus, cx);
        self.flyout
            .update(cx, |flyout, cx| flyout.open_at(from, window, cx));
        cx.notify();
    }

    /// Plays steps from elsewhere, or back. Nothing is told of them, and what is
    /// being written stays: its row or column is put back if they take it away,
    /// which is told as a change of the person's own.
    pub fn apply(&mut self, steps: &[TableStep], window: &mut Window, cx: &mut Context<Self>) {
        let mut restored = Vec::new();
        for step in steps {
            let held = self.held_by(step);
            if !self.data.apply(step) {
                continue;
            }
            self.fit = None;
            match held {
                Some(back) => {
                    if self.data.apply(&back) {
                        restored.push(back);
                    }
                }
                None => self.follow(step),
            }
        }
        self.settle(restored, window, cx);
    }

    /// Takes the whole table anew, as when its file was written by others.
    pub fn set_data(&mut self, data: TableData, window: &mut Window, cx: &mut Context<Self>) {
        let mut data = data.bounded();
        // A file says nothing of widths; a person's stay with their columns.
        for (at, column) in data.columns.iter_mut().enumerate() {
            if column.width.is_none() {
                let named = |old: &&TableColumn| old.name == column.name;
                column.width = self
                    .data
                    .columns
                    .get(at)
                    .filter(named)
                    .or_else(|| self.data.columns.iter().find(named))
                    .and_then(|old| old.width);
            }
        }
        if data == self.data {
            return;
        }
        let old = std::mem::replace(&mut self.data, data);
        self.fit = None;
        self.drag = None;
        let restored = self.find_again(&old);
        self.settle(restored, window, cx);
    }

    fn settle(&mut self, restored: Vec<TableStep>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = self
            .chosen
            .map(|(from, to)| (self.clamp(from), self.clamp(to)));
        self.follow_value(window, cx);
        if !restored.is_empty() {
            cx.emit(TableEvent::Changed(restored));
        }
        cx.notify();
    }

    /// The step that would bring back what `step` takes from under the words
    /// being written.
    fn held_by(&self, step: &TableStep) -> Option<TableStep> {
        let at = self.writing.as_ref()?.at;
        match *step {
            TableStep::RowRemoved { at: row, .. } if at.line == row + 1 => {
                Some(TableStep::RowAdded {
                    at: row,
                    cells: self.data.rows.get(row)?.clone(),
                })
            }
            TableStep::ColumnRemoved { at: column, .. } if at.column == column => {
                Some(TableStep::ColumnAdded {
                    at: column,
                    column: self.data.columns.get(column)?.clone(),
                    cells: self.data.column_cells(column),
                })
            }
            _ => None,
        }
    }

    /// Keeps what is chosen and written on the same cells as they move.
    fn follow(&mut self, step: &TableStep) {
        let follow = |at: Pos| Pos {
            line: match at.line.checked_sub(1) {
                Some(row) => moved_row(row, step).unwrap_or(row) + 1,
                None => 0,
            },
            column: moved_column(at.column, step).unwrap_or(at.column),
        };
        self.chosen = self.chosen.map(|(from, to)| (follow(from), follow(to)));
        if let Some(writing) = &mut self.writing {
            writing.at = follow(writing.at);
        }
        if let Some(Drag::Width { column, .. }) = &mut self.drag {
            *column = moved_column(*column, step).unwrap_or(*column);
        }
    }

    /// Finds the cell being written in after the whole table was replaced, and
    /// puts its column or row back where neither can be told.
    fn find_again(&mut self, old: &TableData) -> Vec<TableStep> {
        let mut restored = Vec::new();
        let Some(mut at) = self.writing.as_ref().map(|writing| writing.at) else {
            return restored;
        };
        let was = at;
        let name = &old.columns[was.column].name;
        let same = |column: &TableColumn| column.name == *name;
        at.column = if self.data.columns.get(was.column).is_some_and(same) {
            was.column
        } else if let Some(found) = self
            .data
            .columns
            .iter()
            .position(|column| !name.is_empty() && same(column))
        {
            found
        } else if was.column < self.data.columns.len()
            && self.data.columns.len() >= old.columns.len()
        {
            // Renamed where it stands.
            was.column
        } else {
            let column = was.column.min(self.data.columns.len());
            let step = TableStep::ColumnAdded {
                at: column,
                column: old.columns[was.column].clone(),
                cells: old.column_cells(was.column),
            };
            if self.data.apply(&step) {
                restored.push(step);
            }
            column.min(self.data.columns.len() - 1)
        };
        if let Some(row) = was.line.checked_sub(1) {
            let held = &old.rows[row];
            // What else the row said, to know it by.
            let marks: Vec<&String> = held
                .iter()
                .enumerate()
                .filter(|(column, cell)| *column != was.column && !cell.is_empty())
                .map(|(_, cell)| cell)
                .collect();
            let rows = &self.data.rows;
            let keeps = |found: &Vec<String>| {
                !marks.is_empty() && marks.iter().all(|mark| found.contains(mark))
            };
            let near = || {
                (0..rows.len())
                    .filter(|found| keeps(&rows[*found]))
                    .min_by_key(|found| found.abs_diff(row))
            };
            let found = if rows.get(row).is_some_and(keeps) {
                Some(row)
            } else {
                near().or_else(|| {
                    let there = rows.get(row)?;
                    let stayed = rows.len() == old.rows.len()
                        || rows.len() > old.rows.len() && marks.is_empty()
                        || marks.iter().any(|mark| there.contains(mark));
                    stayed.then_some(row)
                })
            };
            let row = found.unwrap_or_else(|| {
                let at = row.min(self.data.rows.len());
                let mut cells = vec![String::new(); self.data.columns.len()];
                for (from, value) in held.iter().enumerate() {
                    let to = self
                        .data
                        .columns
                        .iter()
                        .position(|column| column.name == old.columns[from].name)
                        .filter(|_| !old.columns[from].name.is_empty())
                        .unwrap_or(from);
                    if let Some(cell) = cells.get_mut(to) {
                        cell.clone_from(value);
                    }
                }
                let step = TableStep::RowAdded { at, cells };
                if self.data.apply(&step) {
                    restored.push(step);
                }
                at.min(self.data.rows.len().saturating_sub(1))
            });
            at.line = row + 1;
        }
        let moved = self.clamp(at);
        if let Some(writing) = &mut self.writing {
            writing.at = moved;
        }
        self.chosen = Some((moved, moved));
        restored
    }

    fn value(&self, at: Pos) -> &str {
        match at.line.checked_sub(1) {
            Some(row) => &self.data.rows[row][at.column],
            None => &self.data.columns[at.column].name,
        }
    }

    fn clamp(&self, at: Pos) -> Pos {
        Pos {
            line: at.line.min(self.data.rows.len()),
            column: at.column.min(self.data.columns.len() - 1),
        }
    }

    /// Where the choice began and reaches: the first cell where nothing is
    /// chosen yet.
    fn cursor(&self) -> (Pos, Pos) {
        self.chosen.unwrap_or_else(|| {
            let first = self.clamp(Pos { line: 1, column: 0 });
            (first, first)
        })
    }

    /// The top left and bottom right of what is chosen.
    fn block(&self) -> (Pos, Pos) {
        let (a, b) = self.cursor();
        (
            Pos {
                line: a.line.min(b.line),
                column: a.column.min(b.column),
            },
            Pos {
                line: a.line.max(b.line),
                column: a.column.max(b.column),
            },
        )
    }

    fn go(&mut self, to: Pos, grows: bool, cx: &mut Context<Self>) {
        let to = self.clamp(to);
        let from = if grows { self.cursor().0 } else { to };
        self.chosen = Some((from, to));
        self.reveal(to);
        cx.notify();
    }

    /// Brings a cell into sight.
    fn reveal(&self, at: Pos) {
        if let Some(row) = at.line.checked_sub(1) {
            self.down.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        let Some(fit) = &self.fit else {
            return;
        };
        let (view, offset) = (self.across.bounds().size.width, self.across.offset());
        let (left, right) = (fit.left(at.column), fit.left(at.column + 1));
        if view <= Pixels::ZERO || right <= left {
            return;
        }
        let mut x = offset.x;
        if right + x > view {
            x = view - right;
        }
        if left + x < Pixels::ZERO {
            x = -left;
        }
        if x != offset.x {
            self.across.set_offset(gpui::point(x, offset.y));
        }
    }

    /// Plays steps of the person's own and tells them as one.
    fn change(&mut self, steps: Vec<TableStep>, cx: &mut Context<Self>) {
        let done: Vec<_> = steps
            .into_iter()
            .filter(|step| self.data.apply(step))
            .collect();
        if !done.is_empty() {
            self.fit = None;
            self.history.did(&done);
            cx.emit(TableEvent::Changed(done));
            cx.notify();
        }
    }

    /// The step that puts `value` in a cell, where that changes it.
    fn put(&self, at: Pos, value: String) -> Option<TableStep> {
        let before = self.value(at);
        (before != value).then(|| match at.line.checked_sub(1) {
            Some(row) => TableStep::Cell {
                row,
                column: at.column,
                before: before.to_owned(),
                after: value,
            },
            None => TableStep::Name {
                column: at.column,
                before: before.to_owned(),
                after: value,
            },
        })
    }

    fn add_row(&mut self, at: usize, cx: &mut Context<Self>) -> bool {
        let fits = self.data.rows.len() < MOST_ROWS;
        if fits {
            let cells = vec![String::new(); self.data.columns.len()];
            self.change(vec![TableStep::RowAdded { at, cells }], cx);
        }
        fits
    }

    fn add_column(&mut self, at: usize, cx: &mut Context<Self>) -> bool {
        let fits = self.data.columns.len() < MOST_COLUMNS;
        if fits {
            let step = TableStep::ColumnAdded {
                at,
                column: TableColumn::default(),
                cells: vec![String::new(); self.data.rows.len()],
            };
            self.change(vec![step], cx);
        }
        fits
    }

    fn remove_rows(&mut self, first: usize, last: usize, cx: &mut Context<Self>) {
        let steps = (first..=last)
            .rev()
            .filter_map(|at| {
                let cells = self.data.rows.get(at)?.clone();
                Some(TableStep::RowRemoved { at, cells })
            })
            .collect();
        self.change(steps, cx);
        self.chosen = self
            .chosen
            .map(|(from, to)| (self.clamp(from), self.clamp(to)));
    }

    fn remove_column(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(column) = self.data.columns.get(at).cloned() else {
            return;
        };
        let cells = self.data.column_cells(at);
        self.change(vec![TableStep::ColumnRemoved { at, column, cells }], cx);
        self.chosen = self
            .chosen
            .map(|(from, to)| (self.clamp(from), self.clamp(to)));
    }

    fn move_line(&mut self, step: TableStep, cx: &mut Context<Self>) {
        self.change(vec![step.clone()], cx);
        self.follow(&step);
    }

    /// Empties what is chosen. Names go only when they alone are chosen.
    fn clear(&mut self, cx: &mut Context<Self>) {
        let (first, last) = self.block();
        let top = if last.line == 0 { 0 } else { first.line.max(1) };
        let mut steps = Vec::new();
        for line in top..=last.line {
            for column in first.column..=last.column {
                steps.extend(self.put(Pos { line, column }, String::new()));
            }
        }
        self.change(steps, cx);
    }

    fn copied(&self) -> String {
        let (first, last) = self.block();
        joined((first.line..=last.line).map(|line| {
            (first.column..=last.column)
                .map(|column| self.value(Pos { line, column }))
                .collect()
        }))
    }

    /// Fills cells from text as a spreadsheet copies it, from the chosen one on,
    /// making the rows and columns it needs. One value fills all that is chosen.
    pub fn paste_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let block = separated(text);
        let wide = block.iter().map(Vec::len).max().unwrap_or(0);
        if wide == 0 {
            return;
        }
        let (first, mut last) = self.block();
        let mut done = Vec::new();
        let mut cut = false;
        let mut run = |table: &mut Self, step: Option<TableStep>| {
            if let Some(step) = step.filter(|step| table.data.apply(step)) {
                done.push(step);
            }
        };
        if block.len() == 1 && wide == 1 {
            for line in first.line..=last.line {
                for column in first.column..=last.column {
                    let step = self.put(Pos { line, column }, block[0][0].clone());
                    run(self, step);
                }
            }
        } else {
            let columns = (first.column + wide).min(MOST_COLUMNS);
            let lines = (first.line + block.len()).min(MOST_ROWS + 1);
            cut = columns < first.column + wide || lines < first.line + block.len();
            while self.data.columns.len() < columns {
                let step = TableStep::ColumnAdded {
                    at: self.data.columns.len(),
                    column: TableColumn::default(),
                    cells: vec![String::new(); self.data.rows.len()],
                };
                run(self, Some(step));
            }
            while self.data.rows.len() + 1 < lines {
                let step = TableStep::RowAdded {
                    at: self.data.rows.len(),
                    cells: vec![String::new(); self.data.columns.len()],
                };
                run(self, Some(step));
            }
            for (line, values) in (first.line..lines).zip(block) {
                for (column, value) in (first.column..columns).zip(values) {
                    let step = self.put(Pos { line, column }, value);
                    run(self, step);
                }
            }
            last = Pos {
                line: lines - 1,
                column: columns - 1,
            };
        }
        self.chosen = Some((first, last));
        if !done.is_empty() {
            self.fit = None;
            self.history.did(&done);
            cx.emit(TableEvent::Changed(done));
        }
        if cut {
            cx.emit(TableEvent::CutShort);
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.copied()));
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        self.copy(cx);
        self.clear(cx);
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(&text, window, cx);
        }
    }

    fn on_copy(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        self.copy(cx);
    }

    fn on_cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        self.cut(cx);
    }

    fn on_paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        self.paste(window, cx);
    }

    fn on_select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        let last = self.clamp(Pos {
            line: usize::MAX,
            column: usize::MAX,
        });
        self.chosen = Some((Pos { line: 0, column: 0 }, last));
        cx.notify();
    }

    fn on_press(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        let Press { nav, grows } = *press;
        // With no choice yet, the first key shows where one is.
        let (from, to) = self.cursor();
        let at = if grows { to } else { from };
        match nav {
            Nav::Next | Nav::Previous => self.tab(nav == Nav::Next, cx),
            Nav::Write => {
                self.home = None;
                self.begin(from, None, window, cx);
            }
            Nav::Back if from != to => self.go(from, false, cx),
            Nav::Back => {
                cx.emit(TableEvent::Left);
                cx.propagate();
            }
            Nav::Clear => self.clear(cx),
            Nav::Menu => {
                let point = self.corner_of(from);
                self.open_menu(from.into(), point, window, cx);
            }
            _ => {
                self.home = None;
                let page = self.page();
                let Pos { line, column } = at;
                let to = match nav {
                    Nav::Up => (line.saturating_sub(1), column),
                    Nav::Down => (line + 1, column),
                    Nav::Left => (line, column.saturating_sub(1)),
                    Nav::Right => (line, column + 1),
                    Nav::Top => (1.min(line), column),
                    Nav::Bottom => (usize::MAX, column),
                    Nav::First => (line, 0),
                    Nav::Last => (line, usize::MAX),
                    Nav::PageUp => (line.saturating_sub(page), column),
                    Nav::PageDown => (line.saturating_add(page), column),
                    _ => (line, column),
                };
                let (line, column) = to;
                self.go(Pos { line, column }, grows, cx);
            }
        }
    }

    /// Along the row and on to the next, as Tab goes through a spreadsheet. Past
    /// the last cell there is a new row.
    fn tab(&mut self, on: bool, cx: &mut Context<Self>) {
        let (at, _) = self.cursor();
        let home = self.home.unwrap_or(at.column);
        let last = self.data.columns.len() - 1;
        let Pos {
            mut line,
            mut column,
        } = at;
        if on {
            if column < last {
                column += 1;
            } else {
                if line == self.data.rows.len() && !self.add_row(line, cx) {
                    return;
                }
                line += 1;
                column = 0;
            }
        } else if column > 0 {
            column -= 1;
        } else if line > 0 {
            line -= 1;
            column = last;
        }
        self.home = Some(home);
        self.go(Pos { line, column }, false, cx);
    }

    fn on_type(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let keys = &event.keystroke;
        let held = keys.modifiers;
        // Control with Alt writes letters on many keyboards.
        if held.platform || held.function || (held.control && !held.alt) {
            return;
        }
        let Some(typed) = keys
            .key_char
            .as_deref()
            .filter(|typed| !typed.is_empty() && !typed.chars().any(char::is_control))
        else {
            return;
        };
        cx.stop_propagation();
        window.prevent_default();
        let (at, _) = self.cursor();
        let typed = tidy(typed);
        self.begin(at, Some(typed), window, cx);
    }

    /// How many rows a page is, from what is in sight.
    fn page(&self) -> usize {
        let view = self.down.0.borrow().base_handle.bounds().size.height;
        match &self.fit {
            Some(fit) if fit.row > Pixels::ZERO => ((view / fit.row) as usize).saturating_sub(1),
            _ => 0,
        }
        .max(1)
    }
}
