use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    actions, div, point, AppContext as _, Context, Entity, Focusable as _, InteractiveElement,
    IntoElement, KeyBinding, Modifiers, MouseButton, ParentElement, Pixels, Point, Render, Styled,
    TestAppContext, VisualTestContext, Window,
};

use super::data::{figure, joined, separated};
use super::*;
use crate::tokens::{size, space};

actions!(table_tests, [RemoveCard, Back]);

/// A canvas around the table, which binds keys of its own.
struct Canvas {
    table: Entity<Table>,
    removed: Rc<Cell<usize>>,
    backed: Rc<Cell<usize>>,
}

impl Render for Canvas {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (removed, backed) = (self.removed.clone(), self.backed.clone());
        div()
            .size_full()
            .key_context("Canvas")
            .on_action(move |_: &RemoveCard, _, _| removed.set(removed.get() + 1))
            .on_action(move |_: &Back, _, _| backed.set(backed.get() + 1))
            .child(self.table.clone())
    }
}

struct Open {
    table: Entity<Table>,
    told: Rc<RefCell<Vec<TableEvent>>>,
    removed: Rc<Cell<usize>>,
    backed: Rc<Cell<usize>>,
}

impl Open {
    /// What has been told since this was last asked.
    fn changes(&self) -> Vec<Vec<TableStep>> {
        self.told
            .borrow_mut()
            .drain(..)
            .filter_map(|event| match event {
                TableEvent::Changed(steps) => Some(steps),
                _ => None,
            })
            .collect()
    }

    fn data(&self, cx: &mut VisualTestContext) -> TableData {
        self.table.read_with(cx, |table, _| table.data().clone())
    }

    fn chosen(&self, cx: &mut VisualTestContext) -> (TableAt, TableAt) {
        let chosen = self.table.read_with(cx, |table, _| table.selected());
        chosen.expect("something is chosen")
    }

    fn at(&self, cx: &mut VisualTestContext) -> TableAt {
        self.chosen(cx).1
    }

    fn writing(&self, cx: &mut VisualTestContext) -> Option<TableAt> {
        self.table.read_with(cx, |table, _| table.writing())
    }

    fn does<T>(
        &self,
        cx: &mut VisualTestContext,
        act: impl FnOnce(&mut Table, &mut Window, &mut Context<Table>) -> T,
    ) -> T {
        let out = cx.update(|window, cx| self.table.update(cx, |table, cx| act(table, window, cx)));
        cx.run_until_parked();
        out
    }

    /// The middle of a cell, where the pointer presses it.
    fn spot(&self, cx: &mut VisualTestContext, at: TableAt) -> Point<Pixels> {
        self.table.read_with(cx, |table, _| {
            let at = Pos::from(at);
            let fit = table.fit.as_ref().expect("it has been drawn");
            let corner = table.corner_of(at);
            point(
                corner.x + fit.width(at.column) / 2.,
                corner.y - fit.row / 2.,
            )
        })
    }

    fn press(&self, cx: &mut VisualTestContext, at: TableAt, keys: Modifiers) {
        let spot = self.spot(cx, at);
        cx.simulate_click(spot, keys);
    }
}

fn words(rows: &[&[&str]]) -> TableData {
    TableData {
        columns: rows[0].iter().map(|name| TableColumn::new(*name)).collect(),
        rows: rows[1..]
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect(),
    }
}

fn prices() -> TableData {
    words(&[
        &["Name", "Price", "Size"],
        &["Air", "$999", "13\""],
        &["Pro", "$1,599", "14\""],
        &["Studio", "$1,999", "16\""],
    ])
}

fn open(cx: &mut TestAppContext, data: TableData) -> (Open, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.bind_keys([
            KeyBinding::new("backspace", RemoveCard, Some("Canvas")),
            KeyBinding::new("delete", RemoveCard, Some("Canvas")),
            KeyBinding::new("escape", Back, Some("Canvas")),
        ]);
    });
    let held: Rc<RefCell<Option<Entity<Table>>>> = Rc::default();
    let (removed, backed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (keep, gone, went) = (held.clone(), removed.clone(), backed.clone());
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let table = cx.new(|cx| Table::new(data, cx));
        *keep.borrow_mut() = Some(table.clone());
        let canvas = cx.new(|_| Canvas {
            table,
            removed: gone,
            backed: went,
        });
        gpui_component::Root::new(canvas, window, cx)
    });
    let table = held.borrow().clone().expect("the table was made");
    let told: Rc<RefCell<Vec<TableEvent>>> = Rc::default();
    let log = told.clone();
    cx.update(|window, cx| {
        cx.subscribe(&table, move |_, event: &TableEvent, _| {
            log.borrow_mut().push(event.clone())
        })
        .detach();
        window.focus(&table.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    (
        Open {
            table,
            told,
            removed,
            backed,
        },
        cx,
    )
}

#[gpui::test]
fn typing_writes_and_return_moves_down(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, TableData::default());
    cx.simulate_keystrokes("right down h i");
    assert_eq!(open.writing(cx), Some(TableAt::cell(1, 1)));
    assert!(
        open.changes().is_empty(),
        "nothing is told until it is done"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(open.writing(cx), None);
    assert_eq!(open.data(cx).rows[1][1], "hi");
    assert_eq!(open.at(cx), TableAt::cell(2, 1));
    assert_eq!(
        open.changes(),
        [vec![TableStep::Cell {
            row: 1,
            column: 1,
            before: String::new(),
            after: "hi".into(),
        }]]
    );
}

#[gpui::test]
fn tab_runs_along_and_return_goes_back_under_the_start(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, TableData::default());
    cx.simulate_keystrokes("a tab b tab c enter");
    assert_eq!(open.data(cx).rows[0], ["a", "b", "c"]);
    assert_eq!(open.at(cx), TableAt::cell(1, 0));
    assert_eq!(open.changes().len(), 3);
}

#[gpui::test]
fn tab_past_the_last_cell_adds_a_row(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    open.does(cx, |table, _, cx| {
        table.choose(TableAt::cell(2, 2), TableAt::cell(2, 2), cx)
    });
    cx.simulate_keystrokes("tab");
    assert_eq!(open.data(cx).rows.len(), 4);
    assert_eq!(open.at(cx), TableAt::cell(3, 0));
    assert_eq!(
        open.changes(),
        [vec![TableStep::RowAdded {
            at: 3,
            cells: vec![String::new(); 3],
        }]]
    );
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(open.at(cx), TableAt::cell(2, 2));
}

#[gpui::test]
fn return_writes_after_what_is_there_and_escape_leaves_it(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("enter");
    assert_eq!(open.writing(cx), Some(TableAt::cell(0, 0)));
    cx.simulate_keystrokes("s left left x enter");
    assert_eq!(
        open.data(cx).rows[0][0],
        "Aixrs",
        "the arrows move the caret"
    );
    cx.simulate_keystrokes("enter y escape");
    assert_eq!(open.writing(cx), None);
    assert_eq!(open.data(cx).rows[1][0], "Pro");
    assert_eq!(open.backed.get(), 0, "Escape in a cell goes no further");
}

#[gpui::test]
fn arrows_move_on_from_a_cell_typed_over(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("x right");
    assert_eq!(open.data(cx).rows[0][0], "x");
    assert_eq!(open.at(cx), TableAt::cell(0, 1));
    assert_eq!(open.writing(cx), None);
    cx.simulate_keystrokes("7 down");
    assert_eq!(open.data(cx).rows[0][1], "7");
    assert_eq!(open.at(cx), TableAt::cell(1, 1));
}

#[gpui::test]
fn new_lines_and_moving_up(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("down a alt-enter b shift-enter");
    assert_eq!(open.data(cx).rows[1][0], "a\nb");
    assert_eq!(open.at(cx), TableAt::cell(0, 0));
}

#[gpui::test]
fn names_are_written_like_cells(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("up K i n d enter");
    assert_eq!(open.data(cx).columns[0].name, "Kind");
    assert_eq!(open.at(cx), TableAt::cell(0, 0));
    assert_eq!(
        open.changes(),
        [vec![TableStep::Name {
            column: 0,
            before: "Name".into(),
            after: "Kind".into(),
        }]]
    );
}

#[gpui::test]
fn delete_empties_the_choice_and_never_the_card(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("shift-down shift-right backspace");
    assert_eq!(open.removed.get(), 0);
    let data = open.data(cx);
    assert_eq!(data.rows[0], ["", "", "13\""]);
    assert_eq!(data.rows[1], ["", "", "14\""]);
    assert_eq!(open.changes().len(), 1, "one thing to undo");
    // In the field the keys are the field's.
    cx.simulate_keystrokes("a b backspace enter");
    assert_eq!(open.removed.get(), 0);
    // Names stay when rows are emptied with them.
    cx.simulate_keystrokes("secondary-a delete");
    #[cfg(not(target_os = "macos"))]
    cx.simulate_keystrokes("ctrl-a delete");
    let data = open.data(cx);
    assert_eq!(data.columns[0].name, "Name");
    assert!(data.rows.iter().flatten().all(String::is_empty));
}

#[gpui::test]
fn escape_lets_go_of_the_choice_and_then_of_the_table(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("shift-down escape");
    let (from, to) = open.chosen(cx);
    assert_eq!((from, to), (TableAt::cell(0, 0), TableAt::cell(0, 0)));
    assert_eq!(open.backed.get(), 0);
    cx.simulate_keystrokes("escape");
    assert!(open.told.borrow().contains(&TableEvent::Left));
    assert_eq!(open.backed.get(), 1, "the owner hears the key too");
}

#[gpui::test]
fn the_pointer_chooses_drags_and_writes(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    open.press(cx, TableAt::cell(1, 1), Modifiers::default());
    assert_eq!(open.at(cx), TableAt::cell(1, 1));
    open.press(cx, TableAt::cell(2, 2), Modifiers::shift());
    assert_eq!(open.chosen(cx), (TableAt::cell(1, 1), TableAt::cell(2, 2)));
    let from = open.spot(cx, TableAt::cell(0, 0));
    let to = open.spot(cx, TableAt::cell(2, 1));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(open.chosen(cx), (TableAt::cell(0, 0), TableAt::cell(2, 1)));
    // Twice on one cell writes in it, and a press elsewhere keeps what was written.
    let spot = open.spot(cx, TableAt::cell(0, 0));
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent {
            position: spot,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_mouse_up(spot, MouseButton::Left, Modifiers::default());
    }
    assert_eq!(open.writing(cx), Some(TableAt::cell(0, 0)));
    cx.simulate_keystrokes("!");
    open.press(cx, TableAt::cell(2, 2), Modifiers::default());
    assert_eq!(open.writing(cx), None);
    assert_eq!(open.data(cx).rows[0][0], "Air!");
}

#[gpui::test]
fn a_paste_fills_and_grows_as_one_change_that_can_be_taken_back(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    let before = open.data(cx);
    open.does(cx, |table, window, cx| {
        table.choose(TableAt::cell(2, 2), TableAt::cell(2, 2), cx);
        table.paste_text("a\t\"two\nlines\"\r\nb\tc\n", window, cx);
    });
    let data = open.data(cx);
    assert_eq!((data.columns.len(), data.rows.len()), (4, 4));
    assert_eq!(data.rows[2][2..], ["a", "two\nlines"]);
    assert_eq!(data.rows[3][2..], ["b", "c"]);
    assert_eq!(open.chosen(cx), (TableAt::cell(2, 2), TableAt::cell(3, 3)));
    let changes = open.changes();
    assert_eq!(changes.len(), 1);
    open.does(cx, |table, window, cx| {
        table.apply(&TableStep::undoing(&changes[0]), window, cx)
    });
    assert_eq!(open.data(cx), before);
    assert!(
        open.changes().is_empty(),
        "what comes from outside is not told"
    );
    open.does(cx, |table, window, cx| table.apply(&changes[0], window, cx));
    assert_eq!(open.data(cx), data);
    // One value fills all that is chosen.
    open.does(cx, |table, window, cx| {
        table.choose(TableAt::cell(0, 0), TableAt::cell(1, 1), cx);
        table.paste_text("z", window, cx);
    });
    assert_eq!(open.data(cx).rows[1][..2], ["z", "z"]);
}

#[gpui::test]
fn a_paste_is_held_to_what_a_table_may_be(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, TableData::default());
    let row = vec!["x"; MOST_COLUMNS + 3].join("\t");
    let text = format!("{row}\n").repeat(3);
    open.does(cx, |table, window, cx| table.paste_text(&text, window, cx));
    assert_eq!(open.data(cx).columns.len(), MOST_COLUMNS);
    assert!(open.told.borrow().contains(&TableEvent::CutShort));
    let long = "y\n".repeat(MOST_ROWS + 50);
    open.does(cx, |table, window, cx| table.paste_text(&long, window, cx));
    assert_eq!(open.data(cx).rows.len(), MOST_ROWS);
    cx.simulate_keystrokes("secondary-down tab");
    let big = "é".repeat(MOST_CELL);
    open.does(cx, |table, window, cx| table.paste_text(&big, window, cx));
    let data = open.data(cx);
    assert!(data.rows.iter().flatten().all(|c| c.len() <= MOST_CELL));
}

#[gpui::test]
fn changes_from_outside_keep_what_is_being_written(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("down enter !");
    let added = TableStep::RowAdded {
        at: 0,
        cells: vec!["Mini".into()],
    };
    let filled = TableStep::Cell {
        row: 2,
        column: 1,
        before: "$1,599".into(),
        after: "$1,499".into(),
    };
    open.does(cx, |table, window, cx| {
        table.apply(&[added, filled], window, cx)
    });
    assert_eq!(open.writing(cx), Some(TableAt::cell(2, 0)));
    cx.simulate_keystrokes("?");
    // The same cell, changed by others while it is being written in.
    let theirs = TableStep::Cell {
        row: 2,
        column: 0,
        before: "Pro".into(),
        after: "Pro 2".into(),
    };
    open.does(cx, |table, window, cx| table.apply(&[theirs], window, cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(open.data(cx).rows[2][0], "Pro!?");
    assert_eq!(
        open.changes(),
        [vec![TableStep::Cell {
            row: 2,
            column: 0,
            before: "Pro 2".into(),
            after: "Pro!?".into(),
        }]]
    );
}

#[gpui::test]
fn an_untouched_field_follows_and_does_not_write_back(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("enter");
    let theirs = TableStep::Cell {
        row: 0,
        column: 0,
        before: "Air".into(),
        after: "Air 15".into(),
    };
    open.does(cx, |table, window, cx| table.apply(&[theirs], window, cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(open.data(cx).rows[0][0], "Air 15");
    assert!(open.changes().is_empty());
}

#[gpui::test]
fn a_row_taken_away_under_the_words_comes_back(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("down enter !");
    let gone = TableStep::RowRemoved {
        at: 1,
        cells: vec![],
    };
    open.does(cx, |table, window, cx| table.apply(&[gone], window, cx));
    assert_eq!(open.data(cx).rows.len(), 3);
    assert_eq!(open.changes().len(), 1, "it is told as the person's own");
    cx.simulate_keystrokes("enter");
    assert_eq!(open.data(cx).rows[1][0], "Pro!");
    // The same for its column.
    cx.simulate_keystrokes("up enter ?");
    let column = TableStep::ColumnRemoved {
        at: 0,
        column: TableColumn::default(),
        cells: vec![],
    };
    open.does(cx, |table, window, cx| table.apply(&[column], window, cx));
    cx.simulate_keystrokes("enter");
    let data = open.data(cx);
    assert_eq!(data.columns.len(), 3);
    assert_eq!(data.rows[1][0], "Pro!?");
}

#[gpui::test]
fn a_table_replaced_whole_is_searched_for_the_cell(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("down enter !");
    // Sorted, a column put before, and a price changed.
    let sorted = words(&[
        &["Rank", "Name", "Price", "Size"],
        &["1", "Studio", "$1,999", "16\""],
        &["2", "Air", "$999", "13\""],
        &["3", "Pro", "$1,599", "14\""],
    ]);
    open.does(cx, |table, window, cx| {
        table.set_data(sorted.clone(), window, cx)
    });
    assert_eq!(open.writing(cx), Some(TableAt::cell(2, 1)));
    assert!(open.changes().is_empty());
    // And now without the row at all.
    let without = words(&[
        &["Rank", "Name", "Price", "Size"],
        &["1", "Mini", "$599", ""],
    ]);
    open.does(cx, |table, window, cx| table.set_data(without, window, cx));
    assert_eq!(open.changes().len(), 1);
    cx.simulate_keystrokes("enter");
    let data = open.data(cx);
    assert_eq!(data.rows.len(), 2);
    assert_eq!(data.rows[0][1], "Mini");
    assert_eq!(data.rows[1][1..], ["Pro!", "$1,599", "14\""]);
}

#[gpui::test]
fn the_menu_takes_its_own_keys(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("up shift-f10");
    cx.run_until_parked();
    // The first line renames.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(open.writing(cx), Some(TableAt::name(0)));
    assert_eq!(open.data(cx).rows.len(), 3);
}

#[gpui::test]
fn the_marks_at_the_ends_add_and_begin_writing(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    let end = |open: &Open, cx: &mut VisualTestContext, row: bool| {
        open.table.read_with(cx, |table, _| {
            let fit = table.fit.as_ref().unwrap();
            let origin = table.across.bounds().origin;
            let half = fit.row / 2.;
            if row {
                origin + point(half, fit.row * 4. + half)
            } else {
                origin + point(fit.wide() + table.scale * size::control_l() / 2., half)
            }
        })
    };
    let spot = end(&open, cx, true);
    cx.simulate_click(spot, Modifiers::default());
    assert_eq!(open.data(cx).rows.len(), 4);
    assert_eq!(open.writing(cx), Some(TableAt::cell(3, 0)));
    cx.simulate_keystrokes("M i n i");
    let spot = end(&open, cx, false);
    cx.simulate_click(spot, Modifiers::default());
    let data = open.data(cx);
    assert_eq!(data.columns.len(), 4);
    assert_eq!(data.rows[3][0], "Mini");
    assert_eq!(open.writing(cx), Some(TableAt::name(3)));
}

#[gpui::test]
fn rows_go_and_move_from_the_menu(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    let pick = |cx: &mut VisualTestContext, downs: usize| {
        cx.simulate_keystrokes("shift-f10");
        cx.run_until_parked();
        for _ in 0..downs {
            cx.simulate_keystrokes("down");
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    // Cut, Copy, Paste, Insert above, Insert below, Move up, Move down: Move
    // up is off on the first row, so it is not stopped on.
    pick(cx, 6);
    assert_eq!(open.data(cx).rows[1][0], "Air");
    assert_eq!(open.at(cx), TableAt::cell(1, 0), "the choice goes along");
    // With two rows chosen both go.
    cx.simulate_keystrokes("shift-down shift-f10");
    cx.run_until_parked();
    cx.simulate_keystrokes("up up enter");
    cx.run_until_parked();
    assert_eq!(open.data(cx).rows.len(), 1);
    assert_eq!(open.data(cx).rows[0][0], "Pro");
}

#[gpui::test]
fn a_width_survives_the_file_being_read_again(cx: &mut TestAppContext) {
    let mut data = prices();
    data.columns[1].width = Some(222.);
    let (open, cx) = open(cx, data);
    let mut read = prices();
    read.rows.pop();
    open.does(cx, |table, window, cx| table.set_data(read, window, cx));
    assert_eq!(open.data(cx).columns[1].width, Some(222.));
    assert_eq!(open.data(cx).rows.len(), 2);
    assert!(open.changes().is_empty());
}

#[gpui::test]
fn a_column_is_pulled_wider_and_fits_again(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    let edge = |open: &Open, cx: &mut VisualTestContext| {
        open.table.read_with(cx, |table, _| {
            let fit = table.fit.as_ref().unwrap();
            let corner = table.corner_of(Pos { line: 0, column: 0 });
            point(
                corner.x + fit.width(0) - space::s2(),
                corner.y - fit.row / 2.,
            )
        })
    };
    let from = edge(&open, cx);
    let to = from + point(space::s32() + space::s32(), space::s32() + space::s8());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    let wide = open.data(cx).columns[0].width.expect("it keeps the width");
    assert_eq!(
        open.changes(),
        [vec![TableStep::Width {
            column: 0,
            before: None,
            after: Some(wide),
        }]]
    );
    let spot = edge(&open, cx);
    cx.simulate_event(gpui::MouseDownEvent {
        position: spot,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_mouse_up(spot, MouseButton::Left, Modifiers::default());
    assert_eq!(open.data(cx).columns[0].width, None);
}

#[gpui::test]
fn only_the_rows_in_sight_are_built_and_each_is_named(cx: &mut TestAppContext) {
    let mut data = prices();
    data.rows = (0..MOST_ROWS)
        .map(|n| vec![format!("item {n}"), format!("${n}"), String::new()])
        .collect();
    let (_, cx) = open(cx, data);
    cx.simulate_accessibility_activation();
    let tree = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.debug_a11y_tree_json().expect("there is a tree")
        })
    };
    let shown = tree(cx);
    for role in ["Table", "Row", "ColumnHeader", "Cell"] {
        assert!(shown.contains(&format!("\"{role}\"")), "{role}: {shown}");
    }
    assert!(shown.contains("Name, row 1: item 0"));
    assert!(!shown.contains("item 1000"));
    assert!(shown.matches("\"Cell\"").count() < 200);
    cx.simulate_keystrokes("secondary-down");
    let shown = tree(cx);
    assert!(
        shown.contains("item 1999"),
        "the choice is brought in sight"
    );
    assert!(!shown.contains("item 0\""));
}

#[gpui::test]
fn a_new_table_and_what_each_size_follows(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, TableData::default());
    let at = |open: &Open, cx: &mut VisualTestContext, scale| {
        open.does(cx, |table, window, cx| {
            table.set_scale(scale, cx);
            table.natural_size(window)
        })
    };
    let one = at(&open, cx, 1.);
    // Three empty columns with room to write, and the place that adds one.
    let columns = size::column_least() * 2. * 3.;
    assert_eq!(one.width, columns + size::control_l());
    assert_eq!(one.height, size::row() * 5.);
    let two = at(&open, cx, 2.);
    assert_eq!(two.width, one.width * 2.);
    assert_eq!(two.height, one.height * 2.);
}

#[test]
fn every_step_is_undone_by_its_inverse() {
    let start = prices();
    let column = TableColumn::new("New");
    let steps = [
        TableStep::Cell {
            row: 0,
            column: 0,
            before: "Air".into(),
            after: "A".into(),
        },
        TableStep::Name {
            column: 0,
            before: "Name".into(),
            after: "N".into(),
        },
        TableStep::Align {
            column: 1,
            before: TableAlign::Auto,
            after: TableAlign::Center,
        },
        TableStep::Width {
            column: 1,
            before: None,
            after: Some(200.),
        },
        TableStep::RowAdded {
            at: 1,
            cells: vec!["x".into(), String::new(), String::new()],
        },
        TableStep::RowRemoved {
            at: 1,
            cells: start.rows[1].clone(),
        },
        TableStep::RowMoved { from: 0, to: 2 },
        TableStep::ColumnAdded {
            at: 3,
            column: column.clone(),
            cells: vec!["1".into(), "2".into(), "3".into()],
        },
        TableStep::ColumnRemoved {
            at: 0,
            column: start.columns[0].clone(),
            cells: start.column_cells(0),
        },
        TableStep::ColumnMoved { from: 2, to: 0 },
    ];
    for step in &steps {
        let mut data = start.clone();
        assert!(data.apply(step), "{step:?}");
        assert_ne!(data, start, "{step:?}");
        assert!(data.apply(&step.inverse()), "{step:?}");
        assert_eq!(data, start, "{step:?}");
    }
    let mut data = start.clone();
    assert!(!data.apply(&TableStep::RowRemoved {
        at: 9,
        cells: vec![]
    }));
    assert!(!data.apply(&TableStep::ColumnMoved { from: 0, to: 9 }));
    assert_eq!(data, start);
}

#[test]
fn figures_are_told_from_words() {
    for value in [
        "1",
        "-2.5",
        "$1,299",
        "€1.299,00",
        "1 299 zł",
        "PLN 40",
        "13\"",
        "256 GB",
        "45%",
        "~3 kg",
        ".5",
        "12/mo",
    ] {
        assert_eq!(figure(value), Some(true), "{value}");
    }
    for value in [
        "Air",
        "M3",
        "2027-01-01",
        "10:30",
        "3 of the best",
        "$",
        "v1.2",
    ] {
        assert_eq!(figure(value), Some(false), "{value}");
    }
    for value in ["", "  ", "—", "n/a"] {
        assert_eq!(figure(value), None, "{value}");
    }
}

#[test]
fn copied_cells_read_back_as_they_were() {
    let rows = [
        vec!["a", "two\nlines", "with\ttab"],
        vec!["\"quoted\"", "", "z"],
    ];
    let text = joined(rows.iter().cloned());
    assert_eq!(separated(&text), rows);
    assert_eq!(separated("one, two\n"), [["one, two"]]);
}

#[gpui::test]
fn what_was_done_goes_back_and_comes_again(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    let before = open.data(cx);
    cx.simulate_keystrokes("down enter ! enter");
    let written = open.data(cx);
    assert_ne!(before, written);
    open.does(cx, |table, _, cx| table.remove_rows(0, 1, cx));
    let removed = open.data(cx);
    assert_eq!(removed.rows.len() + 2, written.rows.len());
    let (undo, redo) = if cfg!(target_os = "macos") {
        ("cmd-z", "cmd-shift-z")
    } else {
        ("ctrl-z", "ctrl-shift-z")
    };
    cx.simulate_keystrokes(undo);
    assert_eq!(open.data(cx), written);
    cx.simulate_keystrokes(undo);
    assert_eq!(open.data(cx), before);
    // There is nothing more, and nobody else hears of it.
    cx.simulate_keystrokes(undo);
    assert_eq!(open.data(cx), before);
    cx.simulate_keystrokes(redo);
    cx.simulate_keystrokes(redo);
    assert_eq!(open.data(cx), removed);
}

#[gpui::test]
fn what_others_wrote_over_it_stays(cx: &mut TestAppContext) {
    let (open, cx) = open(cx, prices());
    cx.simulate_keystrokes("down enter ! enter");
    let mine = open.data(cx).rows[1][0].clone();
    let theirs = TableStep::Cell {
        row: 1,
        column: 0,
        before: mine,
        after: "Theirs".into(),
    };
    open.does(cx, |table, window, cx| table.apply(&[theirs], window, cx));
    open.does(cx, |table, window, cx| {
        table.undo(window, cx);
    });
    assert_eq!(open.data(cx).rows[1][0], "Theirs");
}
