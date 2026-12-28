//! Where everything of the day lies on its sheet, in the canvas's own points.
//! The same places serve the drawing, the arrow keys and the view.
//!
//! The day is one line: what was, where it is now, and what comes. Everything
//! on it begins at the same place, whoever does it.

use gpui::Pixels;
use zephium_canvas::model::{Point, Rect};
use zephium_ui::parts::ButtonSize;
use zephium_ui::tokens::{size, space, text, Step};

use super::gather::{Day, Mark};
use crate::shell::side::Peek;

/// The narrowest a tile is beside others, and the most in one line.
const TILE: f32 = 220.;
const TILES: usize = 3;
/// The most of what is over that is shown, the last of it.
const PAST: usize = 5;
/// How much of its size a letter is wide, on the whole.
const LETTER: f32 = 0.5;

/// The four stretches of the day that hold rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Past,
    Work,
    Ahead,
    Any,
}

impl Part {
    /// How many rows it shows before it says how many more there are.
    fn most(self) -> usize {
        match self {
            Self::Past => PAST,
            Self::Any => 5,
            Self::Work | Self::Ahead => 6,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Past => "day-past",
            Self::Work => "day-work",
            Self::Ahead => "day-ahead",
            Self::Any => "day-task",
        }
    }
    fn name(self) -> Option<&'static str> {
        match self {
            Self::Past => None,
            Self::Work => Some("At work"),
            Self::Ahead => Some("Next"),
            Self::Any => Some("Any time today"),
        }
    }
}

/// One thing on the sheet that can be chosen, by its number in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Item {
    Need(usize),
    MoreNeeds,
    /// What the free time could be for.
    Offer,
    Row(Part, usize),
    More(Part),
    Left(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plan {
    pub size: Point,
    pub heads: Vec<(Rect, &'static str)>,
    /// The hour it is now.
    pub now: Option<Rect>,
    /// The line, in the pieces between what stands on it, and whether each is
    /// still to come.
    pub line: Vec<(Point, f32, bool)>,
    /// In reading order.
    pub items: Vec<(Item, Rect)>,
    /// What is over stands in one row.
    folded: bool,
}

/// The middle of something on the line, and half of its height.
type Stop = (f32, f32);

fn f(length: Pixels) -> f32 {
    f32::from(length)
}

/// The room for an hour, before the line.
pub(super) fn hours() -> f32 {
    f(text::body().size * 3.2)
}
/// Where the line goes down.
pub(super) fn spine() -> f32 {
    hours() + f(space::s24())
}
/// Where the words begin.
pub(super) fn words() -> f32 {
    spine() + f(space::s24())
}
/// The height of the day's name and the line under it.
pub(super) fn title() -> f32 {
    f(text::heading().line + space::s4() + text::body().line)
}
pub(super) fn row() -> f32 {
    f(size::control_l() + space::s4())
}
pub(super) fn pad() -> f32 {
    f(space::s16())
}

/// How many of `all` are shown, and whether a line for the rest follows.
pub(super) fn listed(all: usize, most: usize) -> (usize, bool) {
    if all <= most {
        (all, false)
    } else {
        (most - 1, true)
    }
}

/// The most questions that are answered here; the rest is in the bell.
pub(super) const ASKED: usize = 3;

/// How many lines words take.
fn lines(words: &str, step: Step, wide: f32) -> usize {
    let a_line = (wide / (f(step.size) * LETTER)).max(8.) as usize;
    words.chars().count().div_ceil(a_line).clamp(1, 3)
}

/// The height of a question with its answers.
fn asked(asks: &str, means: &str, wide: f32) -> f32 {
    let wide = wide - pad() * 2.;
    let mut high = pad() * 2. + f(text::small().line + space::s6());
    high += f(text::title().line) * lines(asks, text::title(), wide) as f32;
    if !means.is_empty() {
        high += f(space::s4());
        high += f(text::body().line) * lines(means, text::body(), wide) as f32;
    }
    high + f(space::s12() + ButtonSize::Medium.height())
}

impl Plan {
    /// The day `wide` across. On a quiet day what the person ticked off folds
    /// into one row where that brings all of it into `room`.
    pub fn new(day: &Day, wide: f32, room: f32) -> Self {
        let plan = Self::laid(day, wide, false);
        let past = day.rows(Part::Past);
        let own = past.iter().all(|row| matches!(row.mark, Mark::Task(_)));
        if plan.size.y <= room || past.len() < 2 || !own || day.left.is_empty() {
            return plan;
        }
        let folded = Self::laid(day, wide, true);
        if folded.size.y <= room {
            folded
        } else {
            plan
        }
    }

    /// How many of `all` rows of a stretch are shown, and whether a line for
    /// the rest follows.
    pub fn shown(&self, part: Part, all: usize) -> (usize, bool) {
        let most = if self.folded && part == Part::Past {
            1
        } else {
            part.most()
        };
        listed(all, most)
    }

    fn laid(day: &Day, wide: f32, folded: bool) -> Self {
        let mut plan = Self {
            folded,
            ..Self::default()
        };
        let mut y = title() + f(space::s24());
        if day.is_first() {
            plan.size = Point::new(wide, title());
            return plan;
        }
        let mut stops: Vec<Stop> = Vec::new();
        y = plan.rows(day, Part::Past, wide, y, &mut stops);

        let line = f(text::label().line);
        plan.now = Some(Rect::new(0., y, wide, line));
        let now = y + line / 2.;
        stops.push((now, f(size::dot()) / 2.));
        y += line + f(space::s8());

        let inner = wide - words() + pad();
        let (count, more) = listed(day.needs.len(), ASKED);
        for (i, need) in day.needs.iter().take(count).enumerate() {
            let high = asked(&need.asks, &need.told(), inner);
            let at = Rect::new(words() - pad(), y, inner, high);
            plan.items.push((Item::Need(i), at));
            y += high + f(space::s8());
        }
        if more {
            plan.items
                .push((Item::MoreNeeds, Rect::new(0., y, wide, row())));
            y += row();
        }
        if day.offer.is_some() {
            let high = f(text::title().line + text::small().line + space::s12() * 2.);
            let at = Rect::new(words() - pad(), y, inner, high);
            plan.items.push((Item::Offer, at));
            y += high + f(space::s8());
        }
        if day.needs.is_empty() && day.offer.is_none() {
            y -= f(space::s8());
        } else {
            y += f(space::s8());
        }
        for part in [Part::Work, Part::Ahead, Part::Any] {
            y = plan.rows(day, part, wide, y, &mut stops);
        }
        plan.string(&stops, now);

        let across = (((wide + gap()) / (TILE + gap())) as usize).clamp(1, TILES);
        let tile = ((wide - gap() * (across as f32 - 1.)) / across as f32).floor();
        let left = day.left.len().min(across);
        if left > 0 {
            y += f(space::s8());
            plan.heads
                .push((Rect::new(0., y, wide, line), "Where you left off"));
            y += line + f(space::s12());
            let high = f(Peek::height(gpui::px(tile)));
            for i in 0..left {
                let x = (tile + gap()) * i as f32;
                plan.items
                    .push((Item::Left(i), Rect::new(x, y, tile, high)));
            }
            y += high + gap();
        }
        plan.size = Point::new(wide, y - gap());
        plan
    }

    /// One stretch, and where the next begins.
    fn rows(&mut self, day: &Day, part: Part, wide: f32, y: f32, stops: &mut Vec<Stop>) -> f32 {
        let all = day.rows(part).len();
        if all == 0 {
            return y;
        }
        let mut y = y;
        if let Some(name) = part.name() {
            let line = f(text::body().line);
            self.heads
                .push((Rect::new(words(), y, wide - words(), line), name));
            y += line + f(space::s4());
        }
        let (count, more) = self.shown(part, all);
        let rest = |plan: &mut Self, y: &mut f32| {
            let at = Rect::new(0., *y, wide, row());
            plan.items.push((Item::More(part), at));
            *y += row();
        };
        // What was longest ago is what can be left out.
        if more && part == Part::Past {
            if count == 0 {
                stops.push((y + row() / 2., f(size::mark()) / 2.));
            }
            rest(self, &mut y);
        }
        let skipped = if part == Part::Past { all - count } else { 0 };
        for i in 0..count {
            let at = Rect::new(0., y, wide, row());
            self.items.push((Item::Row(part, i + skipped), at));
            let mark = match day.rows(part)[i + skipped].mark {
                Mark::Task(_) => size::mark(),
                Mark::Sign(_) => size::icon_m(),
                Mark::Doer(..) => size::icon_l(),
            };
            stops.push((at.center().y, f(mark) / 2.));
            y += row();
        }
        if more && part != Part::Past {
            rest(self, &mut y);
        }
        y + f(space::s16())
    }

    /// The line from one thing to the next, with room around each.
    fn string(&mut self, stops: &[Stop], now: f32) {
        let around = f(space::s4());
        for pair in stops.windows(2) {
            let ((above, up), (below, down)) = (pair[0], pair[1]);
            let (from, to) = (above + up + around, below - down - around);
            if to > from {
                self.line
                    .push((Point::new(spine(), from), to - from, above >= now));
            }
        }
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

    fn day(needs: usize, rows: [usize; 4]) -> Day {
        Day::made(needs, rows)
    }

    #[test]
    fn nothing_lies_on_anything_else_and_all_of_it_on_the_sheet() {
        for wide in [300., 560., 720.] {
            for day in [day(5, [9, 9, 9, 9]), day(0, [1, 0, 2, 3]), day(1, [0; 4])] {
                let plan = Plan::new(&day, wide, 800.);
                let sheet = Rect::new(0., 0., plan.size.x, plan.size.y);
                for (n, (_, a)) in plan.items.iter().enumerate() {
                    assert!(a.end().x <= sheet.end().x + 0.5 && a.end().y <= sheet.end().y + 0.5);
                    for (_, b) in &plan.items[n + 1..] {
                        let apart = a.end().y <= b.origin.y + 0.1 || b.end().y <= a.origin.y + 0.1;
                        assert!(apart, "{a:?} and {b:?} at {wide}");
                    }
                }
            }
        }
    }

    #[test]
    fn of_what_was_the_latest_is_shown_and_the_rest_can_be_reached() {
        let plan = Plan::new(&day(0, [9, 9, 0, 0]), 720., 800.);
        assert!(plan.place(Item::Row(Part::Past, 8)).is_some());
        assert!(plan.place(Item::Row(Part::Past, 4)).is_none());
        assert!(plan.place(Item::More(Part::Past)).is_some());
        assert!(plan.place(Item::Row(Part::Work, 0)).is_some());
        assert!(plan.place(Item::More(Part::Work)).is_some());
    }

    #[test]
    fn the_arrow_keys_go_down_the_day() {
        let plan = Plan::new(&day(1, [1, 1, 0, 0]), 720., 800.);
        let past = Item::Row(Part::Past, 0);
        assert_eq!(plan.next(past, "down"), Some(Item::Need(0)));
        assert_eq!(
            plan.next(Item::Need(0), "down"),
            Some(Item::Row(Part::Work, 0))
        );
        assert_eq!(plan.next(Item::Need(0), "up"), Some(past));
        assert_eq!(plan.next(past, "up"), None);
    }
}
