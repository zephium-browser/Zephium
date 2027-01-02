//! What the person did to the table, to go back through and on again. What
//! others did meanwhile stays: a step is only taken back where what it made
//! still stands.

use gpui::{Context, Window};
use gpui_component::input::{Redo, Undo};

use super::data::TableStep;
use super::{Pos, Table, TableEvent};

/// So many changes can be taken back.
const MOST: usize = 256;

#[derive(Default)]
pub(super) struct History {
    done: Vec<Vec<TableStep>>,
    undone: Vec<Vec<TableStep>>,
}

impl History {
    pub fn did(&mut self, steps: &[TableStep]) {
        self.undone.clear();
        if self.done.len() == MOST {
            self.done.remove(0);
        }
        self.done.push(steps.to_vec());
    }
}

impl Table {
    /// Takes the person's last change back. Says whether there was one.
    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.commit(window, cx);
        while let Some(steps) = self.history.done.pop() {
            if self.replay(TableStep::undoing(&steps), cx) {
                self.history.undone.push(steps);
                return true;
            }
        }
        false
    }

    /// Does again what was taken back last.
    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.commit(window, cx);
        while let Some(steps) = self.history.undone.pop() {
            if self.replay(steps.clone(), cx) {
                self.history.done.push(steps);
                return true;
            }
        }
        false
    }

    /// Plays them where they still fit, and chooses where the first one was.
    fn replay(&mut self, steps: Vec<TableStep>, cx: &mut Context<Self>) -> bool {
        let mut played = Vec::new();
        for step in steps {
            if self.data.stands(&step) && self.data.apply(&step) {
                played.push(step);
            }
        }
        let Some(first) = played.first() else {
            return false;
        };
        let at = match *first {
            TableStep::Cell { row, column, .. } => Pos {
                line: row + 1,
                column,
            },
            TableStep::Name { column, .. }
            | TableStep::Align { column, .. }
            | TableStep::Width { column, .. } => Pos { line: 0, column },
            TableStep::RowAdded { at, .. } | TableStep::RowRemoved { at, .. } => Pos {
                line: at + 1,
                column: 0,
            },
            TableStep::RowMoved { to, .. } => Pos {
                line: to + 1,
                column: 0,
            },
            TableStep::ColumnAdded { at, .. } | TableStep::ColumnRemoved { at, .. } => Pos {
                line: 0,
                column: at,
            },
            TableStep::ColumnMoved { to, .. } => Pos {
                line: 0,
                column: to,
            },
        };
        self.fit = None;
        self.home = None;
        self.go(at, false, cx);
        cx.emit(TableEvent::Changed(played));
        true
    }

    pub(super) fn on_undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        self.undo(window, cx);
    }

    pub(super) fn on_redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return cx.propagate();
        }
        self.redo(window, cx);
    }
}
