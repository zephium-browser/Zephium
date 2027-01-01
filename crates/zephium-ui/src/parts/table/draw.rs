//! The table on screen. Only the rows in sight are built, and of a wide one
//! only the columns in sight.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, size as area, uniform_list, AccessibleAction, AnyElement, App, Context,
    CursorStyle, DispatchPhase, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Overflow, ParentElement, Pixels, Point, Render, Role,
    SharedString, Size, StatefulInteractiveElement, Styled, Window,
};

use super::data::{TableAlign, TableStep, MOST_COLUMNS, MOST_ROWS};
use super::fit::{first_line, Fit};
use super::{Drag, Pos, Table, CONTEXT};
use crate::material::{Edge, Lit};
use crate::parts::{menu_at, Menu, MenuItem, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth, Look, Near};

/// What a line of a menu does to the table.
type Act = dyn Fn(&mut Table, &mut Window, &mut Context<Table>);

/// What every cell of one frame is drawn by.
struct Scene {
    look: Look,
    near: Near,
    /// The keyboard is at the table, so the choice is shown.
    shown: bool,
    anchor: Pos,
    first: Pos,
    last: Pos,
    blank: bool,
}

impl Scene {
    fn holds(&self, at: Pos) -> bool {
        self.shown
            && (self.first.line..=self.last.line).contains(&at.line)
            && (self.first.column..=self.last.column).contains(&at.column)
    }

    fn several(&self) -> bool {
        self.first != self.last
    }
}

/// A press on a mark is its own: it neither carries the card nor moves the
/// keyboard before the mark has acted.
fn held(_: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    window.prevent_default();
}

/// What a column is called where it is spoken of.
fn called(name: &str, column: usize) -> SharedString {
    match first_line(name) {
        "" => format!("Column {}", column + 1).into(),
        name => name.to_owned().into(),
    }
}

impl Table {
    /// How large the whole table would be, at its scale, for whoever gives it
    /// a place.
    pub fn natural_size(&mut self, window: &Window) -> Size<Pixels> {
        let fit = self.fitted(window);
        let (wide, row) = (fit.wide(), fit.row);
        // The names, the rows and the line that adds one.
        let lines = self.data.rows.len() + 2;
        area(wide + self.plus(), row * lines as f32)
    }

    fn fitted(&mut self, window: &Window) -> &mut Fit {
        let fit = self
            .fit
            .get_or_insert_with(|| Fit::measure(&self.data, window));
        fit.lay(&self.data, self.scale, window);
        fit
    }

    /// The room at the end that adds a column.
    fn plus(&self) -> Pixels {
        Near(self.scale).of(size::control_l())
    }

    fn scene(&self, window: &Window, cx: &App) -> Scene {
        let (anchor, _) = self.cursor();
        let (first, last) = self.block();
        Scene {
            look: cx.look(),
            near: Near(self.scale),
            shown: self.focus.is_focused(window)
                || self.writing.is_some()
                || self.flyout.read(cx).is_open(),
            anchor,
            first,
            last,
            blank: self.data.is_blank() && self.writing.is_none(),
        }
    }

    /// The columns in sight, and one past them on either side.
    fn in_sight(&self, fit: &Fit, window: &Window) -> Range<usize> {
        let view = self.across.bounds().size.width;
        let view = if view > Pixels::ZERO {
            view
        } else {
            window.viewport_size().width
        };
        let margin = size::column_most() * self.scale;
        let from = -self.across.offset().x;
        let first = fit.column_at((from - margin).max(Pixels::ZERO));
        let last = fit.column_at(from + view + margin);
        first..(last + 1).min(self.data.columns.len())
    }

    /// The cell a point of the window falls on, or the nearest one.
    pub(super) fn cell_at(&self, at: Point<Pixels>) -> Option<Pos> {
        let fit = self.fit.as_ref()?;
        let bounds = self.across.bounds();
        let column = fit.column_at(at.x - bounds.left() - self.across.offset().x);
        let y = at.y - bounds.top();
        let line = if y < fit.row || fit.row <= Pixels::ZERO {
            0
        } else {
            let offset = self.down.0.borrow().base_handle.offset().y;
            ((y - fit.row - offset) / fit.row) as usize + 1
        };
        Some(self.clamp(Pos { line, column }))
    }

    /// Where a cell's lower left corner is in the window.
    pub(super) fn corner_of(&self, at: Pos) -> Point<Pixels> {
        let bounds = self.across.bounds();
        let Some(fit) = &self.fit else {
            return bounds.origin;
        };
        point(
            bounds.left() + self.across.offset().x + fit.left(at.column),
            bounds.top() + self.top_of(at.line) + fit.row,
        )
    }

    /// Where a line begins, counted from the table's top.
    fn top_of(&self, line: usize) -> Pixels {
        let row = self.fit.as_ref().map(|fit| fit.row).unwrap_or_default();
        match line {
            0 => Pixels::ZERO,
            line => row * line as f32 + self.down.0.borrow().base_handle.offset().y,
        }
    }

    fn add_at_end(&mut self, row: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        window.focus(&self.focus, cx);
        let (at, added) = if row {
            let at = self.data.rows.len();
            let line = at + 1;
            (Pos { line, column: 0 }, self.add_row(at, cx))
        } else {
            let column = self.data.columns.len();
            (Pos { line: 0, column }, self.add_column(column, cx))
        };
        if added {
            self.begin(at, None, window, cx);
        }
    }

    fn pressed(
        &mut self,
        at: Pos,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.prevent_default();
        self.commit(window, cx);
        window.focus(&self.focus, cx);
        self.home = None;
        if event.click_count >= 2 && !event.modifiers.shift {
            self.begin(at, None, window, cx);
            return;
        }
        let from = if event.modifiers.shift {
            self.cursor().0
        } else {
            at
        };
        self.chosen = Some((from, self.clamp(at)));
        self.drag = Some(Drag::Choose);
        cx.notify();
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            return self.released(cx);
        }
        match self.drag {
            Some(Drag::Choose) => {
                if let Some(at) = self.cell_at(event.position)
                    && self.writing.is_none()
                    && self.cursor().1 != at
                {
                    self.go(at, true, cx);
                }
            }
            Some(Drag::Width {
                column, from, wide, ..
            }) => {
                let pulled = f32::from(event.position.x - from) / self.scale;
                let least = f32::from(size::column_least());
                let widest = f32::from(size::column_widest());
                if let Some(column) = self.data.columns.get_mut(column) {
                    column.width = Some((wide + pulled).round().clamp(least, widest));
                    cx.notify();
                }
            }
            None => {}
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if let Some(Drag::Width { column, before, .. }) = self.drag.take() {
            let after = self.data.columns.get(column).and_then(|c| c.width);
            if after != before {
                // Already so on screen; only the telling is left.
                let steps = vec![TableStep::Width {
                    column,
                    before,
                    after,
                }];
                self.history.did(&steps);
                cx.emit(super::TableEvent::Changed(steps));
            }
        }
        cx.notify();
    }

    fn set_width(&mut self, column: usize, after: Option<f32>, cx: &mut Context<Self>) {
        let before = self.data.columns.get(column).and_then(|c| c.width);
        if before != after {
            self.change(
                vec![TableStep::Width {
                    column,
                    before,
                    after,
                }],
                cx,
            );
        }
    }

    fn cell(&self, at: Pos, scene: &Scene, cx: &mut Context<Self>) -> AnyElement {
        let fit = self.fit.as_ref();
        let (look, near) = (&scene.look, scene.near);
        let value = self.value(at);
        let first = first_line(value);
        let column = &self.data.columns[at.column];
        let align = match column.align {
            TableAlign::Auto if fit.is_some_and(|fit| fit.figures[at.column]) => TableAlign::Right,
            align => align,
        };
        let name = called(&column.name, at.column);
        let said: SharedString = match (at.line, value.is_empty()) {
            (0, false) => name.clone(),
            (0, true) => format!("{name}, no name").into(),
            (line, false) => format!("{name}, row {line}: {first}").into(),
            (line, true) => format!("{name}, row {line}: empty").into(),
        };
        let hint: Option<SharedString> = match at.line {
            0 if value.is_empty() => Some(format!("Column {}", at.column + 1).into()),
            1 if at.column == 0 && scene.blank => Some("Type or paste".into()),
            _ => None,
        };
        // What only invites is lighter than a name that was given.
        let step = near.step(if at.line == 0 && hint.is_none() {
            text::label()
        } else {
            text::body()
        });
        let ink = if at.line == 0 {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        let wide = fit.map(|fit| fit.width(at.column)).unwrap_or_default();
        div()
            .id((if at.line == 0 { "name" } else { "cell" }, at.column))
            .role(if at.line == 0 {
                Role::ColumnHeader
            } else {
                Role::Cell
            })
            .aria_label(said)
            .aria_row_index(at.line)
            .aria_column_index(at.column)
            .aria_selected(scene.holds(at))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(near.of(space::s4()))
            .w(wide)
            .h_full()
            .px(near.of(space::s12()))
            .border_r(line::edge())
            .border_color(look.guide)
            .step(step)
            .figures()
            .text_color(ink)
            .when(align == TableAlign::Right, |el| el.justify_end())
            .when(align == TableAlign::Center, |el| el.justify_center())
            .when(scene.holds(at) && scene.several(), |el| {
                el.bg(look.fill.quiet)
            })
            .map(|el| match hint {
                Some(hint) => el.child(
                    div()
                        .min_w_0()
                        .one_line()
                        .text_color(look.ink.tertiary)
                        .child(hint),
                ),
                None => el.child(div().min_w_0().one_line().child(first.to_owned())),
            })
            // More lines than the one that shows.
            .when(first.len() < value.len() && value.contains('\n'), |el| {
                el.child(
                    Glyph::new(Sign::Return)
                        .size(near.of(size::icon_s()))
                        .color(look.ink.tertiary),
                )
            })
            .when(scene.shown && scene.anchor == at, |el| {
                let corner = near.of(radius::mark());
                let edge = Edge::closed(look.focus, near.of(line::focus()));
                let ring = div().size_full().lit(corner, edge);
                el.child(div().absolute().inset_0().child(ring))
            })
            .when(self.awake, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |table, event, window, cx| {
                        table.pressed(at, event, window, cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |table, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        table.open_menu(at.into(), event.position, window, cx);
                    }),
                )
            })
            .on_a11y_action(AccessibleAction::Click, {
                let table = cx.weak_entity();
                move |_, window, cx| {
                    table
                        .update(cx, |table, cx| {
                            table.commit(window, cx);
                            window.focus(&table.focus, cx);
                            if table.chosen == Some((at, at)) {
                                table.begin(at, None, window, cx);
                            } else {
                                table.go(at, false, cx);
                            }
                        })
                        .ok();
                }
            })
            .into_any_element()
    }

    /// A name, with the handle of its column's menu and the edge that is pulled.
    fn heading(&self, column: usize, scene: &Scene, cx: &mut Context<Self>) -> AnyElement {
        let (look, near) = (&scene.look, scene.near);
        let at = Pos { line: 0, column };
        let fit = self.fit.as_ref();
        let wide = fit.map(|fit| fit.width(column)).unwrap_or_default();
        let high = fit.map(|fit| fit.row).unwrap_or_default();
        let asked = self.flyout.read(cx).is_open() && self.menu.is_some_and(|m| m.column == column);
        // It stands where the name leaves room.
        let right = match self.data.columns[column].align {
            TableAlign::Auto => fit.is_some_and(|fit| fit.figures[column]),
            align => align == TableAlign::Right,
        };
        let side = near.of(size::control_s() - space::s4());
        let handle = (self.hover == Some(column) || asked).then(|| {
            let name = called(&self.data.columns[column].name, column);
            div()
                .id(("handle", column))
                .role(Role::Button)
                .aria_label(format!("{name} column options"))
                .absolute()
                .top((high - side) / 2.)
                .map(|el| {
                    let inset = near.of(space::s6());
                    if right {
                        el.left(inset / 2.)
                    } else {
                        el.right(inset)
                    }
                })
                .flex()
                .items_center()
                .justify_center()
                .size(side)
                .rounded(near.of(radius::mark()))
                .bg(look.tone.raised)
                .hover(|el| el.bg(look.fill.hover))
                .child(
                    Glyph::new(Sign::Down)
                        .size(near.of(size::icon_s()))
                        .color(look.ink.secondary),
                )
                .on_mouse_down(MouseButton::Left, held)
                .on_click(cx.listener(move |table, _, window, cx| {
                    let from = table.corner_of(at);
                    table.open_menu(at.into(), from, window, cx);
                }))
        });
        let edge = self.awake.then(|| {
            div()
                .id(("edge", column))
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(near.of(space::s6()))
                .flex()
                .justify_end()
                .cursor(CursorStyle::ResizeColumn)
                .group("edge")
                .child(
                    div()
                        .w(line::focus())
                        .h_full()
                        .group_hover("edge", |el| el.bg(look.ink.faint)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |table, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        table.commit(window, cx);
                        if event.click_count >= 2 {
                            // Back to what its words ask for.
                            table.drag = None;
                            table.set_width(column, None, cx);
                            return;
                        }
                        let Some(fit) = &table.fit else {
                            return;
                        };
                        table.drag = Some(Drag::Width {
                            column,
                            from: event.position.x,
                            wide: fit.points(&table.data, column),
                            before: table.data.columns[column].width,
                        });
                        cx.notify();
                    }),
                )
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .w(wide)
            .h_full()
            .child(self.cell(at, scene, cx))
            .children(handle)
            .children(edge)
            .into_any_element()
    }

    fn names(&self, sight: Range<usize>, scene: &Scene, cx: &mut Context<Self>) -> AnyElement {
        let (look, near) = (&scene.look, scene.near);
        let fit = self.fit.as_ref();
        let (before, after, row) = fit.map_or_else(Default::default, |fit| {
            (
                fit.left(sight.start),
                fit.wide() - fit.left(sight.end),
                fit.row,
            )
        });
        let add = (self.awake && self.data.columns.len() < MOST_COLUMNS).then(|| {
            div()
                .id("add-column")
                .role(Role::Button)
                .aria_label("Add column")
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded(near.of(radius::mark()))
                .hover(|el| el.bg(look.fill.quiet))
                .child(
                    Glyph::new(Sign::Add)
                        .size(near.of(size::icon_s()))
                        .color(look.ink.tertiary),
                )
                .on_mouse_down(MouseButton::Left, held)
                .on_click(cx.listener(|table, _, window, cx| table.add_at_end(false, window, cx)))
        });
        let cells: Vec<_> = sight.map(|at| self.heading(at, scene, cx)).collect();
        div()
            .id("names")
            .role(Role::Row)
            .aria_row_index(0)
            .flex()
            .flex_none()
            .h(row)
            .border_b(line::edge())
            .border_color(look.ink.faint)
            .child(div().flex_none().w(before))
            .children(cells)
            .child(div().flex_none().w(after))
            .child(div().flex_none().w(self.plus()).h_full().children(add))
            .into_any_element()
    }

    /// The rows in sight, and after the last the line that adds one.
    fn lines(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let scene = self.scene(window, cx);
        let Some(fit) = self.fit.as_ref() else {
            return Vec::new();
        };
        let sight = self.in_sight(fit, window);
        let (before, row, wide) = (fit.left(sight.start), fit.row, fit.wide());
        let (look, near) = (&scene.look, scene.near);
        range
            .map(|at| {
                if at < self.data.rows.len() {
                    let cells: Vec<_> = sight
                        .clone()
                        .map(|column| {
                            let line = at + 1;
                            self.cell(Pos { line, column }, &scene, cx)
                        })
                        .collect();
                    return div()
                        .id(("row", at))
                        .role(Role::Row)
                        .aria_row_index(at + 1)
                        .flex()
                        .h(row)
                        .w(wide)
                        .border_b(line::edge())
                        .border_color(look.guide)
                        .child(div().flex_none().w(before))
                        .children(cells)
                        .into_any_element();
                }
                let full = !self.awake || self.data.rows.len() >= MOST_ROWS;
                // The mark stays in sight however far the table is pushed.
                let pushed = (-self.across.offset().x).max(Pixels::ZERO);
                div()
                    .h(row)
                    .w(wide)
                    .when(!full, |el| {
                        el.child(
                            div()
                                .id("add-row")
                                .role(Role::Button)
                                .aria_label("Add row")
                                .flex()
                                .items_center()
                                .size_full()
                                .pl(pushed + near.of(space::s12()))
                                .rounded(near.of(radius::mark()))
                                .hover(|el| el.bg(look.fill.quiet))
                                .child(
                                    Glyph::new(Sign::Add)
                                        .size(near.of(size::icon_s()))
                                        .color(look.ink.tertiary),
                                )
                                .on_mouse_down(MouseButton::Left, held)
                                .on_click(cx.listener(|table, _, window, cx| {
                                    table.add_at_end(true, window, cx)
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// The field over the cell being written in. It grows with its lines, up
    /// from the cell's foot where there is no room below, and never lies over
    /// the names.
    fn field(&self, scene: &Scene, cx: &mut Context<Self>) -> Option<AnyElement> {
        let writing = self.writing.as_ref()?;
        let fit = self.fit.as_ref()?;
        let (look, near) = (&scene.look, scene.near);
        let at = writing.at;
        let step = near.step(if at.line == 0 {
            text::label()
        } else {
            text::body()
        });
        let left = fit.left(at.column) + self.across.offset().x;
        let above = if at.line == 0 { Pixels::ZERO } else { fit.row };
        let top = self.top_of(at.line) - above;
        let view = self.across.bounds().size.height - above;
        let upward = at.line > 0 && top + fit.row * 3. > view && top > view / 2.;
        let name = called(&self.data.columns[at.column].name, at.column);
        let name: SharedString = match at.line {
            0 => format!("Name of {name}").into(),
            line => format!("{name}, row {line}").into(),
        };
        let inside = fit.row - line::edge();
        let held = div()
            .absolute()
            .left(left)
            .map(|el| {
                if upward {
                    el.bottom(view - top - fit.row)
                } else {
                    el.top(top)
                }
            })
            .w(fit.width(at.column))
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .w_full()
                    .min_h(fit.row)
                    .px(near.of(space::s12()))
                    .py(((inside - step.line) / 2.).max(Pixels::ZERO))
                    .bg(look.tone.overlay)
                    .shadow(near.shadows(look.shadow(Depth::Card)))
                    .lit(
                        near.of(radius::mark()),
                        Edge::closed(look.focus, near.of(line::focus())),
                    )
                    .step(step)
                    .figures()
                    .text_color(look.ink.primary)
                    .child(crate::parts::inline::lines(&writing.input, name, step)),
            );
        let held = self.field_keys(held, self.quick(), cx);
        Some(
            div()
                .absolute()
                .top(above)
                .bottom_0()
                .left_0()
                .right_0()
                .overflow_hidden()
                .child(held)
                .into_any_element(),
        )
    }

    fn menu_of(&self, at: Pos, cx: &mut Context<Self>) -> Menu {
        let table = cx.weak_entity();
        // A line that does `act` to the table.
        let item = |id: &'static str, name: SharedString, act: Box<Act>| {
            let table = table.clone();
            MenuItem::new(id, name).on_press(move |window, cx| {
                table.update(cx, |table, cx| act(table, window, cx)).ok();
            })
        };
        let column = at.column;
        let columns = self.data.columns.len();
        let full = columns >= MOST_COLUMNS;
        let across = vec![
            item(
                "column-before",
                "Insert column left".into(),
                Box::new(move |table, window, cx| {
                    if table.add_column(column, cx) {
                        table.begin(Pos { line: 0, column }, None, window, cx);
                    }
                }),
            )
            .disabled(full),
            item(
                "column-after",
                "Insert column right".into(),
                Box::new(move |table, window, cx| {
                    let column = column + 1;
                    if table.add_column(column, cx) {
                        table.begin(Pos { line: 0, column }, None, window, cx);
                    }
                }),
            )
            .disabled(full),
        ];
        let drop = item(
            "column-delete",
            "Delete column".into(),
            Box::new(move |table, _, cx| table.remove_column(column, cx)),
        )
        .danger()
        .disabled(columns == 1);
        let menu = Menu::new("table-menu", size::menu_wide());
        if at.line == 0 {
            let aligned = self.data.columns[column].align;
            let align = [
                ("align-auto", "Automatic", TableAlign::Auto),
                ("align-left", "Left", TableAlign::Left),
                ("align-center", "Centre", TableAlign::Center),
                ("align-right", "Right", TableAlign::Right),
            ]
            .into_iter()
            .map(|(id, name, after)| {
                let line = item(
                    id,
                    name.into(),
                    Box::new(move |table, _, cx| {
                        let before = table.data.columns[column].align;
                        if before != after {
                            let step = TableStep::Align {
                                column,
                                before,
                                after,
                            };
                            table.change(vec![step], cx);
                        }
                    }),
                );
                if aligned == after {
                    line.ticked()
                } else {
                    line
                }
            })
            .collect();
            let mut order = vec![
                item(
                    "column-left",
                    "Move left".into(),
                    Box::new(move |table, _, cx| {
                        let to = column.saturating_sub(1);
                        table.move_line(TableStep::ColumnMoved { from: column, to }, cx);
                    }),
                )
                .disabled(column == 0),
                item(
                    "column-right",
                    "Move right".into(),
                    Box::new(move |table, _, cx| {
                        let to = column + 1;
                        table.move_line(TableStep::ColumnMoved { from: column, to }, cx);
                    }),
                )
                .disabled(column + 1 == columns),
            ];
            if self.data.columns[column].width.is_some() {
                order.push(item(
                    "column-fit",
                    "Fit width to words".into(),
                    Box::new(move |table, _, cx| table.set_width(column, None, cx)),
                ));
            }
            return menu
                .group(vec![item(
                    "rename",
                    "Rename".into(),
                    Box::new(move |table, window, cx| table.begin(at, None, window, cx)),
                )])
                .titled("Align", align)
                .group(across.into_iter().chain(order).collect())
                .group(vec![drop]);
        }
        let row = at.line - 1;
        let rows = self.data.rows.len();
        let (first, last) = self.block();
        let (top, bottom) = (first.line.max(1) - 1, last.line.saturating_sub(1));
        let several = bottom > top;
        let add = |id, name: &'static str, at: usize| {
            item(
                id,
                name.into(),
                Box::new(move |table, window, cx| {
                    if table.add_row(at, cx) {
                        let line = at + 1;
                        table.begin(Pos { line, column }, None, window, cx);
                    }
                }),
            )
            .disabled(rows >= MOST_ROWS)
        };
        let shift = |id, name: &'static str, to: usize| {
            item(
                id,
                name.into(),
                Box::new(move |table, _, cx| {
                    table.move_line(TableStep::RowMoved { from: row, to }, cx);
                }),
            )
        };
        menu.group(vec![
            item("cut", "Cut".into(), Box::new(|table, _, cx| table.cut(cx))),
            item(
                "copy",
                "Copy".into(),
                Box::new(|table, _, cx| table.copy(cx)),
            ),
            item(
                "paste",
                "Paste".into(),
                Box::new(|table, window, cx| table.paste(window, cx)),
            ),
        ])
        .group(vec![
            add("row-above", "Insert row above", row),
            add("row-below", "Insert row below", row + 1),
            shift("row-up", "Move row up", row.saturating_sub(1)).disabled(row == 0),
            shift("row-down", "Move row down", row + 1).disabled(row + 1 >= rows),
        ])
        .group(across)
        .group(vec![
            item(
                "row-delete",
                if several {
                    format!("Delete {} rows", bottom - top + 1).into()
                } else {
                    "Delete row".into()
                },
                Box::new(move |table, _, cx| table.remove_rows(top, bottom, cx)),
            )
            .danger(),
            drop,
        ])
    }
}

impl Render for Table {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (plus, awake) = (self.plus(), self.awake);
        let fit = self.fitted(window);
        let wide = fit.wide() + plus;
        let scene = self.scene(window, cx);
        let sight = self
            .fit
            .as_ref()
            .map_or(0..0, |fit| self.in_sight(fit, window));
        let names = self.names(sight, &scene, cx);
        let field = self.field(&scene, cx);
        if !self.flyout.read(cx).is_out() {
            self.menu = None;
        }
        let menu = self.menu.and_then(|at| {
            let menu = self.menu_of(self.clamp(at), cx);
            menu_at(&self.flyout, menu, window, cx)
        });
        // While the pointer holds something it is followed everywhere.
        let follows = self.drag.map(|_| {
            let table = cx.entity();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let moved = table.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            moved.update(cx, |table, cx| table.dragged(event, cx));
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                            table.update(cx, |table, cx| table.released(cx));
                        }
                    });
                },
            )
            .absolute()
        });
        let count = self.data.rows.len() + 1;
        let focused = self.focus.is_focused(window);
        div()
            .id("data-table")
            .role(Role::Table)
            .aria_label("Table")
            .aria_row_count(count)
            .aria_column_count(self.data.columns.len())
            .track_focus(&self.focus)
            // A menu or a field inside it has its own keys.
            .when(focused, |el| el.key_context(CONTEXT))
            .on_action(cx.listener(Self::on_press))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_key_down(cx.listener(Self::on_type))
            .on_mouse_move(cx.listener(|table, event: &MouseMoveEvent, _, cx| {
                let over = table.cell_at(event.position).map(|at| at.column);
                let end = table.across.bounds().left()
                    + table.across.offset().x
                    + table.fit.as_ref().map(Fit::wide).unwrap_or_default();
                let over = over.filter(|_| table.awake && event.position.x < end);
                if over != table.hover {
                    table.hover = over;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|table, inside: &bool, _, cx| {
                if !inside && table.hover.take().is_some() {
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .id("across")
                    .size_full()
                    .map(|el| match awake {
                        true => el.overflow_x_scroll(),
                        false => el.overflow_x_hidden(),
                    })
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.across)
                    .child(
                        div().flex().flex_col().h_full().w(wide).child(names).child(
                            uniform_list("rows", count, cx.processor(Self::lines))
                                .track_scroll(&self.down)
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                // A swipe to the side is not one down.
                                .map(|mut list| {
                                    list.style().restrict_scroll_to_axis = Some(true);
                                    if !awake {
                                        list.style().overflow.y = Some(Overflow::Hidden);
                                    }
                                    list
                                }),
                        ),
                    ),
            )
            .children(field)
            .children(menu)
            .children(follows)
    }
}
