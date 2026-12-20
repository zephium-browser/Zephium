//! Where everything of the day lies on its sheet, in the canvas's own points.
//! The same places serve the drawing, the arrow keys and the view.

use gpui::Pixels;
use zephium_canvas::model::{Point, Rect};
use zephium_ui::parts::card::frame;
use zephium_ui::tokens::{size, space, text};

use crate::shell::side::Peek;

/// How many lines of one kind it shows before it says how many more there are.
const LINES: usize = 4;
/// The narrowest a list is beside another, and a tile beside others.
const LIST: f32 = 340.;
const TILE: f32 = 232.;
/// The most tiles in one line.
const TILES: usize = 3;
/// How many results it shows before it says how many more there are.
pub(super) const RESULTS: usize = 6;

/// One thing on the sheet that can be chosen, by its number in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Item {
    Need(usize),
    MoreNeeds,
    Task(usize),
    MoreTasks,
    Done(usize),
    MoreDone,
    Left(usize),
    Change(usize),
}

/// How many of each there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub needs: usize,
    pub tasks: usize,
    pub done: usize,
    pub left: usize,
    pub changes: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plan {
    pub size: Point,
    /// The pieces two of the lists lie on, with their names.
    pub lists: Vec<(Rect, &'static str)>,
    pub heads: Vec<(Rect, &'static str)>,
    /// In reading order.
    pub items: Vec<(Item, Rect)>,
}

fn f(length: Pixels) -> f32 {
    f32::from(length)
}

/// The height of the day's name and the line under it.
fn title() -> f32 {
    f(text::heading().line + space::s4() + text::body().line)
}

pub(super) const RESULT_LINES: usize = 3;

/// Match the tile's two gaps and padding, even when both type and spacing grow.
pub(super) fn result() -> f32 {
    f((frame() + space::s8() + space::s2()) * 2.
        + text::label().line
        + text::small().line * RESULT_LINES as f32
        + text::caption().line)
}

/// How many of `all` are listed, and whether a line for the rest follows.
pub(super) fn listed(all: usize) -> (usize, bool) {
    if all <= LINES {
        (all, false)
    } else {
        (LINES - 1, true)
    }
}

impl Plan {
    pub fn new(count: Counts, wide: f32) -> Self {
        let mut plan = Self::default();
        let mut y = title() + f(space::s16());
        y = plan.lists(count, wide, y);
        if count.changes > 0 {
            let row = f(size::table_row());
            plan.heads
                .push((Rect::new(0., y, wide, row), "What changed"));
            y += row;
            for i in 0..count.changes {
                plan.items
                    .push((Item::Change(i), Rect::new(0., y, wide, row)));
                y += row;
            }
            y += f(space::s24());
        }
        let across = (((wide + gap()) / (TILE + gap())) as usize).clamp(1, TILES);
        let tile = ((wide - gap() * (across as f32 - 1.)) / across as f32).floor();
        let tiles = |plan: &mut Self, y, name, count, high, item| {
            plan.tiles((across, tile), y, name, (count, high), item)
        };
        let (done, more) = if count.done > RESULTS {
            (RESULTS, true)
        } else {
            (count.done, false)
        };
        y = tiles(&mut plan, y, "Finished", done, result(), Item::Done);
        if more {
            let row = f(size::control_l());
            let top = y - f(space::s16()) + f(space::s8());
            plan.items
                .push((Item::MoreDone, Rect::new(0., top, tile, row)));
            y = top + row + f(space::s24());
        }
        let board = f(Peek::height(gpui::px(tile)));
        let left = count.left.min(across);
        y = tiles(&mut plan, y, "Where you left off", left, board, Item::Left);
        plan.size = Point::new(wide, y - f(space::s16()));
        plan
    }

    /// Tiles under their name, as many in a row as there is room for. Says
    /// where the next part begins.
    fn tiles(
        &mut self,
        (across, wide): (usize, f32),
        y: f32,
        name: &'static str,
        (count, high): (usize, f32),
        item: fn(usize) -> Item,
    ) -> f32 {
        if count == 0 {
            return y;
        }
        let line = f(text::label().line);
        let whole = (wide + gap()) * across as f32 - gap();
        self.heads.push((Rect::new(0., y, whole, line), name));
        let top = y + line + f(space::s12());
        self.items.extend((0..count).map(|i| {
            let (column, row) = ((i % across) as f32, (i / across) as f32);
            let (x, y) = ((wide + gap()) * column, top + (high + gap()) * row);
            (item(i), Rect::new(x, y, wide, high))
        }));
        let rows = count.div_ceil(across) as f32;
        top + (high + gap()) * rows - gap() + f(space::s16())
    }

    /// What needs the person beside what is due today, where there is room.
    fn lists(&mut self, count: Counts, wide: f32, y: f32) -> f32 {
        let list = |name, all, item: fn(usize) -> Item, more| (name, listed(all), item, more);
        let lists: Vec<_> = [
            list("Today’s plan", count.tasks, Item::Task, Item::MoreTasks),
            list("Needs you", count.needs, Item::Need, Item::MoreNeeds),
        ]
        .into_iter()
        .filter(|(_, (shown, _), ..)| *shown > 0)
        .collect();
        if lists.is_empty() {
            return y;
        }
        let (row, pad) = (f(size::table_row()), f(space::s8()));
        let head = f(size::control_l());
        let high = |lines: usize| head + row * lines as f32 + pad;
        let lines = |(shown, more): (usize, bool)| shown + usize::from(more);
        let beside = lists.len() > 1 && wide >= LIST * 2. + gap();
        let across = if beside { (wide - gap()) / 2. } else { wide };
        let tallest = lists.iter().map(|(_, shown, ..)| lines(*shown)).max();
        let (mut x, mut at) = (0., y);
        for (name, shown, item, more) in lists {
            let tall = high(if beside {
                tallest.unwrap_or_default()
            } else {
                lines(shown)
            });
            self.lists.push((Rect::new(x, at, across, tall), name));
            for i in 0..lines(shown) {
                let item = if i < shown.0 { item(i) } else { more };
                let top = at + head + row * i as f32;
                let row = Rect::new(x + pad, top, across - pad * 2., row);
                self.items.push((item, row));
            }
            if beside {
                x += across + gap();
            } else {
                at += tall + gap();
            }
        }
        let end = if beside {
            y + high(tallest.unwrap_or_default())
        } else {
            at - gap()
        };
        end + f(space::s16())
    }

    pub fn place(&self, item: Item) -> Option<Rect> {
        self.items
            .iter()
            .find(|(it, _)| *it == item)
            .map(|(_, at)| *at)
    }

    /// The next thing from `from` the way an arrow key points, else `None`.
    pub fn next(&self, from: Item, key: &str) -> Option<Item> {
        let here = self.place(from)?;
        let middle = here.center();
        let sideways = matches!(key, "left" | "right");
        let ahead = self.items.iter().filter_map(|(item, at)| {
            let way = match key {
                "down" => at.origin.y - here.end().y,
                "up" => here.origin.y - at.end().y,
                "right" => at.origin.x - here.end().x,
                "left" => here.origin.x - at.end().x,
                _ => return None,
            };
            // What is in the same line or column goes first.
            let (off, inline) = if sideways {
                let inline = at.origin.y < here.end().y && here.origin.y < at.end().y;
                ((at.center().y - middle.y).abs(), inline)
            } else {
                let inline = at.origin.x < here.end().x && here.origin.x < at.end().x;
                ((at.center().x - middle.x).abs(), inline)
            };
            // Rows touch, and a fraction of a point is no step back.
            (way > -1. && *item != from).then_some((*item, !inline, way.max(0.).round(), off))
        });
        ahead
            .min_by(|a, b| {
                let order = a.1.cmp(&b.1).then(a.2.total_cmp(&b.2));
                order.then(a.3.total_cmp(&b.3))
            })
            .map(|(item, ..)| item)
    }
}

fn gap() -> f32 {
    f(space::s16())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Counts = Counts {
        needs: 2,
        tasks: 7,
        done: 2,
        left: 3,
        changes: 0,
    };

    #[test]
    fn everything_finished_is_reached_however_narrow_it_is() {
        for wide in [300., 560., 960.] {
            let many = Counts {
                done: 9,
                changes: 3,
                ..FULL
            };
            let plan = Plan::new(many, wide);
            assert!(plan.place(Item::Done(RESULTS - 1)).is_some());
            assert!(plan.place(Item::MoreDone).is_some());
            assert!(plan.place(Item::Change(2)).is_some());
            let few = Plan::new(FULL, wide);
            assert!(few.place(Item::Done(1)).is_some() && few.place(Item::MoreDone).is_none());
        }
    }

    #[test]
    fn nothing_lies_on_anything_else_and_all_of_it_on_the_sheet() {
        let many = Counts { done: 8, ..FULL };
        for (count, wide) in [300., 560., 760., 960.]
            .into_iter()
            .flat_map(|wide| [(FULL, wide), (many, wide)])
        {
            let plan = Plan::new(count, wide);
            let sheet = Rect::new(0., 0., plan.size.x, plan.size.y);
            for (n, (_, a)) in plan.items.iter().enumerate() {
                assert!(a.end().x <= sheet.end().x + 0.5 && a.end().y <= sheet.end().y + 0.5);
                for (_, b) in &plan.items[n + 1..] {
                    let apart = a.end().x <= b.origin.x + 0.1
                        || b.end().x <= a.origin.x + 0.1
                        || a.end().y <= b.origin.y + 0.1
                        || b.end().y <= a.origin.y + 0.1;
                    assert!(apart, "{a:?} and {b:?} at {wide}");
                }
            }
        }
    }

    #[test]
    fn a_long_list_ends_in_a_line_for_the_rest() {
        let plan = Plan::new(FULL, 960.);
        assert!(plan.place(Item::MoreTasks).is_some());
        assert!(plan.place(Item::Task(LINES - 1)).is_none());
        assert!(plan.place(Item::MoreNeeds).is_none());
    }

    #[test]
    fn the_arrow_keys_go_where_they_point() {
        let plan = Plan::new(FULL, 960.);
        let go = |from, key| plan.next(from, key);
        assert_eq!(go(Item::Need(0), "down"), Some(Item::Need(1)));
        assert_eq!(go(Item::Need(0), "left"), Some(Item::Task(0)));
        assert_eq!(go(Item::Task(1), "right"), Some(Item::Need(1)));
        assert_eq!(go(Item::Need(1), "down"), Some(Item::Done(1)));
        assert_eq!(go(Item::Done(0), "down"), Some(Item::Left(0)));
        assert_eq!(go(Item::Left(0), "right"), Some(Item::Left(1)));
        assert_eq!(go(Item::Left(0), "down"), None);
        assert_eq!(go(Item::Need(0), "up"), None);
    }
}
