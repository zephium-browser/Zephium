//! Where what a search found stands: its name over one list of pages, with
//! what else there is beside them. Searches lie under each other in one
//! column, the oldest first, and all but one are folded to a line.
//! Coordinates begin at the column's top left corner.

mod fit;
pub mod form;
mod pair;
mod steps;
mod stills;
pub mod wall;

use crate::{Point, Rect};
pub use fit::{fit, Fit};
pub use pair::{pair, pair_in, Columns, Halves, PairPlace, PairPlan};
pub use steps::{steps, Cells, StepsPlan, UNDER};
pub use stills::{stills, stills_high};

/// How wide a search is at most. Wider lines are harder to read.
const WIDE: f32 = 1028.;
/// The pages, in one column with one edge for the eye to follow.
const LIST: f32 = 664.;
/// A narrower search has no room for anything beside its pages.
const BOTH: f32 = 780.;
const LEAST: f32 = 420.;
/// What is known of a thing stands beside its words with this much room, and
/// else under them.
const KNOWN: f32 = 280.;
/// Days that tell little each stand beside the hours in a narrower one too,
/// as long as the hours are this wide.
const DAYS: f32 = 240.;
const HOURS: f32 = 290.;
/// The most a card is wide, and the least before a row holds fewer.
const CARD: f32 = 508.;
const THIN: f32 = 220.;
/// The widest the card of something to watch is. A page of results has its
/// still small, and beyond this it says nothing more.
pub const WATCH: f32 = 340.;
/// How far the ground of a row reaches past its words.
pub const PAD: f32 = 12.;
/// The mark of a site, and the words after it.
pub const MARK: f32 = 36.;

/// A picture's height in the band, and the least and most it may be.
const BAND: f32 = 190.;
const LOW: f32 = 150.;
const HIGH: f32 = 236.;
/// How much too high a row of a few pictures may be to still fill the width.
const FEW: f32 = 1.1;
pub const NEAR: f32 = 12.;
const APART: f32 = 28.;
/// Between two columns, and between the pages and what is beside them.
const COLUMN: f32 = 34.;
const NEXT: f32 = 44.;
const HEAD: f32 = 18.;
const JUMP: f32 = 28.;
const FIGURE: f32 = 36.;
const FIGURES: f32 = 32.;
const FOOT: f32 = 32.;
/// Between the list and a page open beside it.
pub const BESIDE: f32 = 40.;
/// How wide the list still is then. Its rows keep their places and heights,
/// and only their lines end earlier.
pub const SLIM: f32 = 400.;
/// Around the search that is open.
pub const AROUND: f32 = 32.;

/// How wide the parts of a search are. All searches share it, so each lies
/// exactly under the last, and all stand whole at their natural size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breadth {
    pub whole: f32,
    pub list: f32,
    /// What stands beside the pages, or under the cards in columns.
    pub side: f32,
    /// How many of those columns there are.
    columns: usize,
}

impl Default for Breadth {
    fn default() -> Self {
        Self::of(WIDE)
    }
}

fn share(whole: f32, n: usize) -> f32 {
    ((whole - COLUMN * (n as f32 - 1.)) / n as f32).floor()
}

impl Breadth {
    pub fn of(room: f32) -> Self {
        if room < BOTH {
            let whole = room.clamp(LEAST, LIST).floor();
            return Self {
                whole,
                list: whole,
                side: share(whole, 2),
                columns: 2,
            };
        }
        let whole = room.min(WIDE).floor();
        let side = share(whole, 3);
        Self {
            whole,
            list: whole - side - NEXT,
            side,
            columns: 3,
        }
    }

    /// How wide each of `groups` is when they stand in columns. One alone lays
    /// its rows across them.
    pub fn column(self, groups: usize) -> f32 {
        match groups {
            0 | 1 => self.side,
            n => share(self.whole, n.min(self.columns)),
        }
    }

    /// Nothing stands beside the pages.
    pub fn is_one(self) -> bool {
        self.columns == 2
    }

    /// How wide what is known of a thing is beside its words. Without it that
    /// stands under them, in all the width.
    pub fn known(self) -> Option<f32> {
        (!self.is_one() && self.side >= KNOWN).then_some(self.side)
    }

    /// How many cards stand in a row, and how wide each is, when there are
    /// `first` of them.
    pub fn cards(self, first: usize) -> (usize, f32) {
        let first = first.max(1);
        let wide = |n: usize| (self.whole - NEAR * (n as f32 - 1.)) / n as f32;
        let most = (1..=first).take_while(|n| *n == 1 || wide(*n) >= THIN);
        let most = most.last().unwrap_or(1);
        // Two rows are as full as they can be.
        let rows = first.div_ceil(most);
        let across = first.div_ceil(rows);
        (across, wide(across).min(CARD))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    /// The heights of its rows.
    pub rows: Vec<f32>,
    /// Its rows are cards that stand beside each other under its name.
    pub across: bool,
    /// It stands over the pages, in all the width.
    pub leads: bool,
    /// Its rows are cards: one alone says enough, where a line of words wants
    /// a second.
    pub cards: bool,
}

/// How many cards of something to watch stand across this width, and how wide
/// each is. None is narrower than a still says something at, where there is
/// room for that.
pub fn watched(wide: f32) -> (usize, f32) {
    let n = ((wide + COLUMN) / (THIN + COLUMN)).floor().clamp(1., 3.);
    (n as usize, share(wide, n as usize).min(WATCH))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPlan {
    pub name: f32,
    /// What is known of it, in a line of figures under its name.
    pub facts: f32,
    /// What it is in a few lines. It stands under the pictures, and what is
    /// known at its side.
    pub words: f32,
    /// The width of each picture over its height.
    pub shots: Vec<f32>,
    /// How many of them, from the first, are sharp enough to stand alone.
    pub large: usize,
    /// Pictures are what was searched for, so they fill the sheet.
    pub wall: bool,
    /// Pictures of the thing are on their way, and how each is shaped is not
    /// known before. Their place is there.
    pub awaited: bool,
    /// How much lower than usual they stand.
    pub low: f32,
    /// The widths of the ways into it. They stand in one line, and those with
    /// no room there wait behind one more.
    pub jumps: Vec<f32>,
    /// How wide that one is, and whether the person asked for all of them.
    pub rest: f32,
    pub all_jumps: bool,
    /// They belong to the first page.
    pub own: bool,
    pub pages: Vec<f32>,
    /// The pages are cards in rows, for the thing itself is what is looked
    /// at. What else there is stands in columns under them.
    pub cards: Option<Cards>,
    /// How wide the name is, and each figure at the end of its line.
    pub named: f32,
    pub marks: Vec<f32>,
    /// How far under the first line that end is.
    pub level: f32,
    /// How something goes over a time, and beside it the rows of the days it
    /// can be seen for.
    pub course: f32,
    pub days: Group,
    /// Each of the days is short, so they need little room.
    pub short: bool,
    /// The widths of what stands under the pages.
    pub foot: Vec<f32>,
    pub side: Vec<Group>,
    /// The size of an open page beside the list. What else stands there goes
    /// under it, so the list does not move.
    pub beside: Point,
    pub breadth: Breadth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cards {
    /// How many there are before more are asked for, which says how wide
    /// each is.
    pub first: usize,
    /// How wide the way to its own page is, which is the first of the pages.
    pub own: f32,
    /// The page after it tells what the thing is, where the words stand.
    pub tells: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPlace {
    pub name: Rect,
    pub marks: Vec<Rect>,
    pub facts: Rect,
    pub words: Rect,
    pub course: Rect,
    /// The name of the days and their rows.
    pub days: (Rect, Vec<Rect>),
    pub shots: Vec<Rect>,
    pub jumps: Vec<Rect>,
    /// What shows the ways that have no room, or puts them away again.
    pub rest: Option<Rect>,
    pub pages: Vec<Rect>,
    pub foot: Vec<Rect>,
    /// The name of each group and its rows.
    pub side: Vec<(Rect, Vec<Rect>)>,
    pub beside: Rect,
    pub size: Point,
}

fn row(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(x - PAD, y, width + 2. * PAD, height)
}

/// Lays pictures in rows as wide as the sheet, each as high as fits it. At
/// most `most` rows. A few that would become too high for that are cut a
/// little, and fewer still end early.
pub fn band(ratios: &[f32], width: f32, most: usize) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    let mut y = 0.;
    let mut rest: Vec<f32> = ratios.iter().map(|r| r.clamp(0.4, 2.6)).collect();
    for _ in 0..most {
        if rest.is_empty() {
            break;
        }
        let high = |n: usize| {
            let wide: f32 = rest[..n].iter().sum();
            (width - NEAR * (n as f32 - 1.)) / wide
        };
        let off = |n: &usize| (high(*n) - BAND).abs();
        let n = (1..=rest.len())
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or(1);
        let full = high(n);
        let height = full.clamp(LOW, HIGH);
        let full = if full > HIGH * FEW { HIGH } else { full };
        let mut x = 0.;
        for ratio in rest.drain(..n) {
            let wide = (ratio * full).min(width - x);
            out.push(Rect::new(x, y, wide, height));
            x += wide + NEAR;
        }
        y += height + NEAR;
    }
    out
}

fn line(widths: &[f32], x: f32, y: f32, end: f32, gap: f32, high: f32) -> Vec<Rect> {
    let (mut at, mut top) = (x, y);
    widths
        .iter()
        .map(|w| {
            if at > x && at + w > end {
                at = x;
                top += high + 8.;
            }
            let rect = Rect::new(at, top, *w, high);
            at += w + gap;
            rect
        })
        .collect()
}

/// The ways into a thing, and what leads to the rest of them.
fn ways(plan: &SheetPlan, lead: Option<f32>, at: Point, end: f32) -> (Vec<Rect>, Option<Rect>) {
    let all: Vec<f32> = lead.into_iter().chain(plan.jumps.clone()).collect();
    let mut rects = line(&all, at.x, at.y, f32::INFINITY, 8., JUMP);
    if rects.last().is_none_or(|r| r.end().x <= end) {
        return (rects, None);
    }
    if plan.all_jumps {
        let all = [all, vec![plan.rest]].concat();
        let mut rects = line(&all, at.x, at.y, end, 8., JUMP);
        let rest = rects.pop();
        return (rects, rest);
    }
    let fits = |r: &&Rect| r.end().x + 8. + plan.rest <= end;
    rects.truncate(rects.iter().take_while(fits).count());
    let x = rects.last().map_or(at.x, |r| r.end().x + 8.);
    (rects, Some(Rect::new(x, at.y, plan.rest, JUMP)))
}

/// Figures stand at the end of the name's line, or under it where that has no
/// room for them.
fn marks(plan: &SheetPlan, width: f32) -> (Vec<Rect>, f32) {
    let all = plan.marks.iter().sum::<f32>() + FIGURES * (plan.marks.len() as f32 - 1.);
    if plan.marks.is_empty() {
        (Vec::new(), 0.)
    } else if plan.named + FIGURES + all <= width {
        let y = 4. + plan.level;
        (
            line(&plan.marks, width - all, y, width + 1., FIGURES, FIGURE),
            0.,
        )
    } else {
        let y = plan.name + 16.;
        let rects = line(&plan.marks, 0., y, width, FIGURES, FIGURE);
        let end = rects.last().map_or(y, |r| r.end().y);
        (rects, end - plan.name)
    }
}

/// The pages as cards, what stands under them, and what else there is in
/// columns.
fn spread(plan: &SheetPlan, of: Cards, mut y: f32, place: &mut SheetPlace) {
    let width = place.name.size.x;
    let own = place.pages.len();
    let (across, wide) = plan.breadth.cards(of.first);
    if plan.pages.len() > own {
        y += APART;
        for row in plan.pages[own..].chunks(across) {
            let high = row.iter().copied().fold(0., f32::max);
            let at = |i| Rect::new((wide + NEAR) * i as f32, y, wide, high);
            place.pages.extend((0..row.len()).map(at));
            y += high + NEAR;
        }
        y -= NEAR;
    }
    if !plan.foot.is_empty() {
        // Under a card it is that near, and under the ways not so near.
        y += if plan.pages.len() > own { 8. } else { PAD + 8. };
        place.foot = line(&plan.foot, -PAD, y, width, 4., FOOT);
        y = place.foot.last().map_or(y, |r| r.end().y);
    }
    let Breadth { side, columns, .. } = plan.breadth;
    let mut top = y + APART - PAD;
    // Cards that stand across have all the width, over the columns: in one of
    // those they would be too high to stay in the window.
    let (across, left): (Vec<usize>, Vec<usize>) = (0..plan.side.len())
        .filter(|g| !plan.side[*g].leads)
        .partition(|g| plan.side[*g].across);
    for g in across {
        let (stands, end) = stand(&plan.side[g], 0., top, width);
        place.side[g] = stands;
        y = end;
        top = end + APART - PAD;
    }
    let mut ends = vec![top; columns];
    if let [only] = left[..] {
        let group = &plan.side[only];
        // One alone uses the width.
        let head = Rect::new(0., ends[0] + PAD, side, HEAD);
        let mut y = head.end().y + 6.;
        let mut rows = Vec::new();
        for line in group.rows.chunks(columns) {
            let high = line.iter().copied().fold(0., f32::max);
            let x = |i| (side + COLUMN) * i as f32;
            rows.extend(line.iter().enumerate().map(|(i, h)| row(x(i), y, side, *h)));
            y += high;
        }
        place.side[only] = (head, rows);
        place.size = Point::new(width, y);
        return;
    }
    let side = plan.breadth.column(left.len());
    ends.truncate(left.len().max(1));
    for g in left {
        // Where there is the most room, the first of them if it is the same.
        let (column, top) = ends
            .iter()
            .copied()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or_default();
        let x = (side + COLUMN) * column as f32;
        let (stands, end) = stand(&plan.side[g], x, top, side);
        place.side[g] = stands;
        ends[column] = end + APART - PAD;
        y = y.max(end);
    }
    place.size = Point::new(width, y);
}

/// A name over its rows, or over its cards where they stand across. Where it
/// all stands, and where it ends.
fn stand(group: &Group, x: f32, top: f32, wide: f32) -> ((Rect, Vec<Rect>), f32) {
    // Its name lines up with the first page's own words.
    let head = Rect::new(x, top + PAD, wide, HEAD);
    if !group.across {
        let (rows, end) = under(group, head, wide);
        return ((head, rows), end);
    }
    let (n, card) = watched(wide);
    let mut y = head.end().y + 6.;
    let mut cards = Vec::with_capacity(group.rows.len());
    for line in group.rows.chunks(n) {
        let high = line.iter().copied().fold(0., f32::max);
        let at = |i| row(x + (card + COLUMN) * i as f32, y, card, high);
        cards.extend((0..line.len()).map(at));
        y += high;
    }
    ((head, cards), y)
}

/// The rows of a group under its name, and where they end.
fn under(group: &Group, head: Rect, wide: f32) -> (Vec<Rect>, f32) {
    let mut y = head.end().y + 6.;
    let rows = group.rows.iter().map(|high| {
        let rect = row(head.origin.x, y, wide, *high);
        y += high;
        rect
    });
    (rows.collect(), y)
}

/// The course of something and its days, side by side where there is room.
fn course(plan: &SheetPlan, y: f32, open: bool, place: &mut SheetPlace) -> f32 {
    if plan.course <= 0. && plan.days.rows.is_empty() {
        return y;
    }
    let breadth = plan.breadth;
    let slim = breadth.whole - COLUMN - DAYS;
    let (list, side) = if open {
        (SLIM, SLIM)
    } else if !breadth.is_one() {
        (breadth.list, breadth.side)
    } else if plan.short && slim >= HOURS {
        (slim, DAYS)
    } else {
        (breadth.list, breadth.list)
    };
    let one = side == list || plan.course <= 0.;
    let top = y + APART;
    let mut end = top;
    if plan.course > 0. {
        place.course = Rect::new(0., top, list, plan.course);
        end = top + plan.course;
    }
    if !plan.days.rows.is_empty() {
        let (x, wide) = if one {
            (0., list)
        } else {
            (breadth.whole - side, side)
        };
        let gap = if plan.course > 0. { APART } else { 0. };
        let from = if one { end + gap } else { top };
        let head = Rect::new(x, from, wide, HEAD);
        let (rows, last) = under(&plan.days, head, wide);
        place.days = (head, rows);
        end = end.max(last);
    }
    end
}

/// The ways into a thing, its pictures and what it is, between its name and
/// its pages.
fn thing(plan: &SheetPlan, mut y: f32, place: &mut SheetPlace) -> f32 {
    let breadth = plan.breadth;
    let width = breadth.whole;
    let told = plan.words > 0. || plan.cards.is_some_and(|cards| cards.tells);
    if plan.facts > 0. && !told {
        y += 14.;
        place.facts = Rect::new(0., y, width, plan.facts);
        y += plan.facts;
    }
    let lead = plan.cards.map_or(0., |cards| cards.own);
    if (plan.cards.is_some() || !plan.own) && (lead > 0. || !plan.jumps.is_empty()) {
        y += 16.;
        let own = (lead > 0.).then_some(lead);
        let (mut ways, rest) = ways(plan, own, Point::new(0., y), width);
        y = rest
            .iter()
            .chain(ways.last())
            .fold(y, |y, r| y.max(r.end().y));
        place.rest = rest;
        if own.is_some() && !ways.is_empty() {
            place.pages.push(ways.remove(0));
        }
        place.jumps = ways;
    }
    if plan.wall && !plan.shots.is_empty() {
        y += if plan.name > 0. { 20. } else { 0. };
        y = shots(plan, y, width, 12, place);
    } else if plan.awaited || !plan.shots.is_empty() {
        y += 22.;
        let high = stills_high(width) - plan.low;
        let all = stills(&plan.shots, plan.large, width, high).into_iter();
        place.shots = all.map(|r| r.translated(Point::new(0., y))).collect();
        y += high;
    }
    let teller = plan.cards.filter(|cards| cards.tells);
    let teller = teller.and_then(|_| plan.pages.get(place.pages.len()));
    let words = teller.copied().unwrap_or(plan.words);
    if words > 0. {
        y += 20.;
        let at = Rect::new(0., y, breadth.list, words);
        match teller {
            Some(_) => place.pages.push(at),
            None => place.words = at,
        }
        let end = y + words;
        let (x, top, wide) = match breadth.known() {
            Some(known) => (width - known, y, known),
            None => (0., end + 14., width),
        };
        y = end;
        if plan.facts > 0. {
            place.facts = Rect::new(x, top, wide, plan.facts);
            y = y.max(top + plan.facts);
        }
    }
    y
}

fn shots(plan: &SheetPlan, y: f32, width: f32, rows: usize, place: &mut SheetPlace) -> f32 {
    let band = band(&plan.shots, width, rows).into_iter();
    place.shots = band.map(|r| r.translated(Point::new(0., y))).collect();
    place.shots.last().map_or(y, |r| r.end().y)
}

/// The same under its pages, beside one of them that is open.
fn thing_under(plan: &SheetPlan, mut y: f32, place: &mut SheetPlace) -> f32 {
    if !plan.shots.is_empty() {
        y = shots(plan, y + APART, SLIM, 2, place);
    }
    if plan.words > 0. {
        y += 20.;
        place.words = Rect::new(0., y, SLIM, plan.words);
        y += plan.words;
    }
    if plan.facts > 0. {
        y += 14.;
        place.facts = Rect::new(0., y, SLIM, plan.facts);
        y += plan.facts;
    }
    y
}

pub fn sheet(plan: &SheetPlan) -> SheetPlace {
    let breadth = plan.breadth;
    let width = breadth.whole;
    let open = plan.beside.y > 0.;
    let mut place = SheetPlace {
        name: Rect::new(0., 0., width, plan.name),
        side: vec![Default::default(); plan.side.len()],
        ..SheetPlace::default()
    };
    let (figures, more) = marks(plan, width);
    place.marks = figures;
    let mut y = plan.name + more;
    if !open {
        y = thing(plan, y, &mut place);
        y = course(plan, y, false, &mut place);
    }
    for (g, group) in plan.side.iter().enumerate().filter(|(_, g)| g.leads) {
        let (stands, end) = stand(group, 0., y + APART - PAD, width);
        place.side[g] = stands;
        y = end;
    }
    if let Some(cards) = plan.cards {
        spread(plan, cards, y, &mut place);
        return place;
    }
    // Beside a page it stays right under its answer, unless the pages do.
    let first = open && plan.pages.is_empty();
    let top = y;
    if first {
        y = course(plan, y, true, &mut place);
    }
    let mut left = y + if plan.pages.is_empty() {
        0.
    } else {
        APART - PAD
    };
    let top = if first { top } else { left };
    let list = if open { SLIM } else { breadth.list };
    for (i, height) in plan.pages.iter().enumerate() {
        place.pages.push(row(0., left, list, *height));
        left += height;
        if i == 0 && plan.own && !plan.jumps.is_empty() {
            (place.jumps, place.rest) = ways(plan, None, Point::new(MARK, left + 2.), list);
            let last = place.rest.iter().chain(place.jumps.last());
            left = last.fold(left, |y, r| y.max(r.end().y)) + PAD;
        }
    }
    let under = breadth.is_one() || open;
    let beside = || plan.side.iter().enumerate().filter(|(_, g)| !g.leads);
    if !under {
        let mut right = top.max(y);
        for (g, group) in beside() {
            let (stands, end) = stand(group, width - breadth.side, right, breadth.side);
            place.side[g] = stands;
            right = end + APART - PAD;
        }
    }
    let ends = |place: &SheetPlace| {
        let rows = place.side.iter().flat_map(|(_, rows)| rows);
        rows.map(|row| row.end().y).fold(0., f32::max)
    };
    let right = ends(&place);
    if !plan.foot.is_empty() {
        left += 8.;
        let x = if plan.pages.is_empty() { 0. } else { MARK } - PAD;
        // It goes on under what stands beside the pages.
        let end = if !under && right <= left { width } else { list };
        place.foot = line(&plan.foot, x, left, end, 4., FOOT);
        left = place.foot.last().map_or(left, |r| r.end().y);
    }
    if open {
        let at = Point::new(SLIM + BESIDE, top);
        place.beside = Rect::new(at.x, at.y, plan.beside.x, plan.beside.y);
        left = thing_under(plan, left, &mut place);
        if !first {
            left = course(plan, left, true, &mut place);
        }
    }
    if under {
        let mut under = left + APART;
        for (g, group) in beside() {
            let (stands, end) = stand(group, 0., under, list);
            place.side[g] = stands;
            under = end + APART - PAD;
        }
    }
    let end = left.max(ends(&place)).max(place.beside.end().y);
    place.size = Point::new(width, end);
    place
}

/// One search in the column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub height: f32,
    pub open: bool,
    /// It continues the one over it.
    pub follows: bool,
}

/// Where each search begins, under the one before it and clear of what
/// already lies in the column.
pub fn stack(lines: &[Line], width: f32, taken: &[Rect]) -> Vec<f32> {
    let mut y = 0.;
    let mut before: Option<&Line> = None;
    lines
        .iter()
        .map(|line| {
            y += match before {
                None => 0.,
                Some(b) if b.open || line.open => AROUND,
                Some(_) if line.follows => 0.,
                Some(_) => 6.,
            };
            // What the person laid here keeps its place, and the column goes
            // on under it.
            while let Some(end) = taken
                .iter()
                .filter(|t| t.overlaps(Rect::new(-PAD, y, width + 2. * PAD, line.height)))
                .map(|t| t.end().y + AROUND)
                .reduce(f32::max)
            {
                y = end;
            }
            let at = y;
            y += line.height;
            before = Some(line);
            at
        })
        .collect()
}

/// The place nearest to `wanted` that covers none of `taken`, with `gap`
/// around it.
pub fn free_place(wanted: Rect, taken: &[Rect], gap: f32) -> Rect {
    let taken: Vec<Rect> = taken
        .iter()
        .map(|r| r.expand(Point::new(gap, gap)))
        .collect();
    let free = |r: &Rect| !taken.iter().any(|t| t.overlaps(*r));
    if free(&wanted) {
        return wanted;
    }
    // The nearest one touches something on one side at least.
    let mut xs = vec![wanted.origin.x];
    let mut ys = vec![wanted.origin.y];
    for t in &taken {
        xs.extend([t.origin.x - wanted.size.x, t.end().x]);
        ys.extend([t.origin.y - wanted.size.y, t.end().y]);
    }
    let far = |r: &Rect| {
        let off = r.origin - wanted.origin;
        off.x * off.x + off.y * off.y
    };
    xs.iter()
        .flat_map(|x| {
            ys.iter()
                .map(|y| Rect::new(*x, *y, wanted.size.x, wanted.size.y))
        })
        .filter(free)
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap_or(wanted)
}

/// One thing that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    /// Try again, or whatever else the name asks for.
    Name,
    Shot(usize),
    Page(usize),
    Jump(usize),
    /// The ways that have no room in their line, or fewer of them again.
    Rest,
    /// A figure, where a page gives it.
    Mark(usize),
    /// One of the days something can be seen for.
    Day(usize),
    /// One of the times two sides meet.
    Meet(usize),
    /// What only the person knows is missing.
    Missing,
    /// The way to the steps of what was asked how to do.
    Steps,
    /// One of those steps, one of the ways to do it, and the film of it.
    Step(usize),
    Kind(usize),
    Film,
    /// A row of a group beside the pages.
    Side(usize, usize),
    /// One of two that are held against each other.
    Half(usize),
    /// What a page says of one of them: which row, and which of the two.
    Held(usize, usize),
    Foot(usize),
    /// The picture of the thing itself, which is its own page seen before it
    /// is opened.
    Own,
    /// All there is of one branch.
    Grow(usize),
    /// One of all there are, once a branch has grown.
    Piece(usize),
    /// Somebody who is in it.
    Cast(usize),
    /// What is asked next.
    Turn(usize),
    /// An earlier search.
    Past(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// What an arrow key leads to: the nearest thing that way. Nothing that way
/// stays where it is.
pub fn next(spots: &[(Spot, Rect)], from: Spot, way: Way) -> Spot {
    let Some((_, at)) = spots.iter().find(|(s, _)| *s == from) else {
        return from;
    };
    let reach = |r: Rect| {
        let (gap, aside) = match way {
            Way::Right => (r.origin.x - at.end().x, apart(at, &r, false)),
            Way::Left => (at.origin.x - r.end().x, apart(at, &r, false)),
            Way::Down => (r.origin.y - at.end().y, apart(at, &r, true)),
            Way::Up => (at.origin.y - r.end().y, apart(at, &r, true)),
        };
        // Up and down stay in their column, sideways goes to what is level.
        let near = matches!(way, Way::Left | Way::Right) || aside < 1.;
        (gap > -2. * PAD - 1. && near).then_some(gap.max(0.) + aside * 2.)
    };
    let ahead = |r: Rect| {
        let (a, b) = (at.center(), r.center());
        match way {
            Way::Right => b.x > a.x,
            Way::Left => b.x < a.x,
            Way::Down => b.y > a.y,
            Way::Up => b.y < a.y,
        }
    };
    spots
        .iter()
        .filter(|(spot, r)| *spot != from && ahead(*r))
        .filter_map(|(spot, r)| Some((*spot, reach(*r)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(from, |(spot, _)| spot)
}

/// How far two are from sharing a column, or a line.
fn apart(a: &Rect, b: &Rect, column: bool) -> f32 {
    let (a, b) = if column {
        ((a.origin.x, a.end().x), (b.origin.x, b.end().x))
    } else {
        ((a.origin.y, a.end().y), (b.origin.y, b.end().y))
    };
    (b.0 - a.1).max(a.0 - b.1).max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(rows: Vec<f32>) -> Group {
        Group {
            rows,
            ..Group::default()
        }
    }

    #[test]
    fn films_that_lead_stand_three_across_over_the_pages() {
        let mut plan = plan();
        let films = Group {
            rows: vec![250.; 3],
            across: true,
            leads: true,
            cards: true,
        };
        plan.side = vec![group(vec![60.; 3]), films];
        let place = sheet(&plan);
        let (_, cards) = &place.side[1];
        assert_eq!(cards.len(), 3);
        assert!(cards.iter().all(|c| c.origin.y == cards[0].origin.y));
        assert!(cards
            .windows(2)
            .all(|two| two[0].end().x <= two[1].origin.x));
        assert!(cards[0].size.x - 2. * PAD >= THIN);
        assert!(place.pages[0].origin.y >= cards[0].end().y);
        // What stands beside the pages stays beside them.
        assert!(place.side[0].1[0].origin.x > place.pages[0].end().x);
    }

    #[test]
    fn under_a_thing_films_that_follow_stand_in_one_line_over_the_columns() {
        let mut plan = plan();
        plan.cards = Some(Cards {
            own: 0.,
            tells: false,
            first: 3,
        });
        let films = Group {
            rows: vec![250.; 3],
            across: true,
            leads: false,
            cards: true,
        };
        plan.side = vec![group(vec![60.; 3]), films];
        let place = sheet(&plan);
        let cards = &place.side[1].1;
        assert!(cards.iter().all(|c| c.origin.y == cards[0].origin.y));
        assert!(place.side[0].0.origin.y >= cards[0].end().y);
    }

    #[test]
    fn a_card_is_wide_enough_to_be_seen() {
        for width in [400., 420., 520., 664., 780., 1028.] {
            let (n, wide) = watched(width);
            assert!((THIN..=WATCH).contains(&wide), "{width}: {n} of {wide}");
            assert!(wide * n as f32 + COLUMN * (n as f32 - 1.) <= width);
        }
        assert_eq!(watched(1028.).0, 3);
    }

    fn plan() -> SheetPlan {
        SheetPlan {
            name: 44.,
            pages: vec![110., 74., 60., 60., 74.],
            foot: vec![80., 90.],
            side: vec![group(vec![60.; 3]), group(vec![34.; 4])],
            ..SheetPlan::default()
        }
    }

    fn all(place: &SheetPlace) -> Vec<(Spot, Rect)> {
        let each = |rects: &[Rect], spot: fn(usize) -> Spot| {
            rects
                .iter()
                .enumerate()
                .map(|(i, r)| (spot(i), *r))
                .collect::<Vec<_>>()
        };
        let mut out = each(&place.shots, Spot::Shot);
        out.extend(each(&place.pages, Spot::Page));
        out.extend(each(&place.jumps, Spot::Jump));
        out.extend(place.rest.map(|r| (Spot::Rest, r)));
        out.extend(each(&place.marks, Spot::Mark));
        out.extend(each(&place.foot, Spot::Foot));
        out.extend(each(&place.days.1, Spot::Day));
        for (g, (_, rows)) in place.side.iter().enumerate() {
            out.extend(rows.iter().enumerate().map(|(i, r)| (Spot::Side(g, i), *r)));
        }
        out
    }

    #[test]
    fn nothing_covers_anything_else() {
        for (room, own, shots) in [(1200., true, 0), (500., true, 0), (900., false, 12)] {
            let place = sheet(&SheetPlan {
                breadth: Breadth::of(room),
                own,
                jumps: vec![90.; 6],
                rest: 70.,
                facts: 40.,
                shots: vec![0.67, 1.5, 1.78, 0.7, 1.33, 1., 1.5, 0.7][..shots.min(8)].to_vec(),
                ..plan()
            });
            let all = all(&place);
            for (i, (a, ar)) in all.iter().enumerate() {
                assert!(ar.end().y <= place.size.y + 0.01, "{a:?} hangs out");
                assert!(ar.end().x <= place.size.x + PAD + 0.01, "{a:?} hangs out");
                for (b, br) in &all[i + 1..] {
                    assert!(!ar.overlaps(*br), "{a:?} covers {b:?}");
                }
            }
        }
    }

    #[test]
    fn ways_stand_in_one_line_and_the_rest_waits() {
        let of = |room: f32, all_jumps| {
            let place = sheet(&SheetPlan {
                breadth: Breadth::of(room),
                jumps: vec![160.; 6],
                rest: 70.,
                all_jumps,
                ..plan()
            });
            let lines: std::collections::BTreeSet<i32> =
                place.jumps.iter().map(|r| r.origin.y as i32).collect();
            (place.jumps.len(), lines.len(), place.rest.is_some())
        };
        assert_eq!(of(3000., false), of(3000., true));
        let (few, lines, rest) = of(700., false);
        assert!(few < 6 && lines == 1 && rest);
        let (all, lines, rest) = of(700., true);
        assert!(all == 6 && lines > 1 && rest);
    }

    #[test]
    fn a_course_stands_beside_its_days_or_over_them() {
        for (room, beside) in [(1200., false), (560., false), (1200., true)] {
            let plan = SheetPlan {
                breadth: Breadth::of(room),
                course: 264.,
                days: group(vec![30.; 8]),
                beside: if beside {
                    Point::new(800., 600.)
                } else {
                    Point::default()
                },
                pages: Vec::new(),
                side: Vec::new(),
                ..plan()
            };
            let place = sheet(&plan);
            let (course, (head, days)) = (place.course, &place.days);
            assert_eq!(days.len(), 8);
            let level = head.origin.y == course.origin.y;
            assert_eq!(level, room > BOTH && !beside, "{room}");
            // Both end together when they stand side by side.
            assert!(!level || days[7].end().y == course.end().y);
            let all = [course].into_iter().chain(days.iter().copied());
            let all: Vec<Rect> = all.chain(place.foot.iter().copied()).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(a.end().y <= place.size.y + 0.01);
                assert!(all[i + 1..].iter().all(|b| !a.overlaps(*b)));
            }
        }
    }

    #[test]
    fn a_search_fills_the_room_it_has() {
        for room in 420..1400 {
            let breadth = Breadth::of(room as f32);
            assert!(breadth.whole <= room as f32);
            assert!(breadth.list <= LIST && breadth.side >= 190.);
            let (across, wide) = breadth.cards(5);
            assert!(across as f32 * (wide + NEAR) - NEAR <= breadth.whole + 0.01);
        }
        // Side by side when it can be, and never one card alone in a row.
        assert_eq!(Breadth::of(1028.).cards(4).0, 4);
        assert_eq!(Breadth::of(850.).cards(4).0, 2);
        assert_eq!(Breadth::of(664.).list, 664.);
    }

    #[test]
    fn a_thing_stands_over_its_pages_in_a_row() {
        let rooms = [(1200., 5), (850., 5), (850., 3), (600., 5), (600., 1)];
        for (tells, (room, first)) in [false, true].map(|t| rooms.map(|r| (t, r))).concat() {
            let breadth = Breadth::of(room);
            // Its own page, and the one that says what it is.
            let lead = 1 + usize::from(tells);
            let of = |pages: usize| {
                sheet(&SheetPlan {
                    breadth,
                    own: true,
                    jumps: vec![90.; 6],
                    rest: 70.,
                    shots: vec![0.7, 1.5, 1.5, 1.8],
                    named: 200.,
                    marks: vec![80.; 3],
                    cards: Some(Cards {
                        first,
                        own: 110.,
                        tells,
                    }),
                    pages: [
                        [vec![0.], vec![66.; lead - 1]].concat(),
                        (0..pages).map(|i| 64. + i as f32).collect(),
                    ]
                    .concat(),
                    side: vec![group(vec![40.; 3]), group(vec![40.])],
                    ..plan()
                })
            };
            let (few, many) = (of(first), of(first + 4));
            let all: Vec<Rect> = all(&few).into_iter().map(|(_, r)| r).collect();
            for (i, a) in all.iter().chain(&few.marks).enumerate() {
                assert!(a.end().x <= few.size.x + PAD && a.end().y <= few.size.y);
                assert!(all[(i + 1).min(all.len())..]
                    .iter()
                    .all(|b| !a.overlaps(*b)));
            }
            // More of them keep the first ones as wide as they were.
            let (across, wide) = breadth.cards(first);
            assert!(few.pages[lead..].iter().all(|r| r.size.x == wide));
            let kept = lead + first - first % across;
            assert_eq!(few.pages[..kept], many.pages[..kept]);
            if tells {
                let said = few.pages[1];
                assert_eq!(said.size, Point::new(breadth.list, 66.));
                let below = few.shots.iter().all(|r| r.end().y <= said.origin.y);
                assert!(below && few.pages[2].origin.y >= said.end().y);
            }
        }
    }

    #[test]
    fn more_pages_push_only_what_is_below_them() {
        let first = sheet(&plan());
        let mut more = plan();
        more.pages.extend([60.; 5]);
        let more = sheet(&more);
        assert_eq!(first.pages, more.pages[..5]);
        assert_eq!(first.side, more.side);
        assert_eq!(more.foot[0].origin.y - first.foot[0].origin.y, 300.);
    }

    #[test]
    fn a_page_opened_beside_the_list_does_not_move_it() {
        let shut = sheet(&plan());
        let open = sheet(&SheetPlan {
            beside: Point::new(928., 696.),
            ..plan()
        });
        // Its rows are cut shorter, and stay where they were.
        let rows = |sheet: &SheetPlace| {
            let rows = sheet.pages.iter().chain(&sheet.foot);
            rows.map(|r| (r.origin, r.size.y)).collect::<Vec<_>>()
        };
        assert_eq!(rows(&shut), rows(&open));
        // Pictures and words go under it, and leave the name where it was.
        let seen = sheet(&SheetPlan {
            beside: Point::new(928., 696.),
            shots: vec![1.5; 5],
            words: 60.,
            facts: 40.,
            ..plan()
        });
        assert_eq!(rows(&seen), rows(&open));
        let foot = seen.foot[0].end().y;
        let under = seen.shots.iter().chain([&seen.words, &seen.facts]);
        assert!(under.clone().all(|r| r.origin.y > foot && r.size.x <= SLIM));
        // More of what can be done with it takes a second line there.
        let many = sheet(&SheetPlan {
            beside: Point::new(928., 696.),
            shots: vec![1.5; 5],
            foot: vec![90.; 6],
            ..plan()
        });
        let last = many.foot[5];
        assert!(last.origin.y > many.foot[0].origin.y && last.end().x <= SLIM);
        assert!(many.shots.iter().all(|r| r.origin.y > last.end().y));
        for sheet in [&open, &seen, &many] {
            let rects = all(sheet).into_iter().map(|(_, r)| r);
            for rect in rects.chain([sheet.words, sheet.facts]) {
                assert!(!rect.overlaps(sheet.beside));
            }
        }
    }

    #[test]
    fn a_band_is_as_wide_as_the_sheet_and_cuts_nothing() {
        let ratios = [0.67, 1.5, 1.78, 0.7, 1.33, 1., 1.5, 0.7];
        let band = super::band(&ratios, WIDE, 1);
        assert!((3..=8).contains(&band.len()));
        assert!((band.last().unwrap().end().x - WIDE).abs() < 1.);
        for (r, ratio) in band.iter().zip(ratios) {
            assert!((r.size.x / r.size.y - ratio).abs() < 0.01);
            assert!((LOW..=HIGH).contains(&r.size.y));
        }
        // Four still reach the end. Fewer do not become walls.
        for (count, fills) in [(4, true), (3, false), (2, false)] {
            let band = super::band(&vec![1.; count], WIDE, 1);
            let end = band.last().unwrap().end().x;
            assert_eq!((end - WIDE).abs() < 1., fills, "{count} end at {end}");
            assert!(band.iter().all(|r| r.size.x <= r.size.y * FEW));
            assert!(band.iter().all(|r| r.size.y <= HIGH));
        }
        let wall = super::band(&[1.4; 24], WIDE, 12);
        assert_eq!(wall.len(), 24);
    }

    #[test]
    fn a_column_goes_around_what_lies_in_it() {
        let line = |open| Line {
            height: if open { 500. } else { 40. },
            open,
            follows: false,
        };
        let lines = [line(false), line(false), line(true), line(false)];
        let free = stack(&lines, WIDE, &[]);
        assert_eq!(free, [0., 46., 118., 650.]);
        let card = Rect::new(300., 300., 200., 100.);
        let around = stack(&lines, WIDE, &[card]);
        assert_eq!(around[..2], free[..2]);
        assert_eq!(around[2], 432.);
    }

    #[test]
    fn arrows_follow_the_eye() {
        let place = sheet(&plan());
        let all = all(&place);
        let go = |from, way| next(&all, from, way);
        assert_eq!(go(Spot::Page(0), Way::Down), Spot::Page(1));
        assert_eq!(go(Spot::Page(4), Way::Down), Spot::Foot(0));
        assert_eq!(go(Spot::Foot(0), Way::Right), Spot::Foot(1));
        assert_eq!(go(Spot::Page(0), Way::Right), Spot::Side(0, 0));
        assert_eq!(go(Spot::Side(0, 2), Way::Down), Spot::Side(1, 0));
        assert_eq!(go(Spot::Side(0, 0), Way::Left), Spot::Page(0));
        assert_eq!(go(Spot::Page(0), Way::Up), Spot::Page(0));
    }
}
