//! Where what a search found stands: its name over one list of pages, with
//! what else there is beside them. Searches lie under each other in one
//! column, the oldest first, and all but one are folded to a line.
//! Coordinates begin at the column's top left corner.

use crate::{Point, Rect};

/// How wide a search is, so each lies exactly under the last. It stands whole
/// and at its natural size on a canvas between two sides.
pub const WIDE: f32 = 1028.;
/// The pages, in one column with one edge for the eye to follow.
pub const LIST: f32 = 664.;
/// What stands beside them, or under the cards in columns.
pub const SIDE: f32 = 320.;
/// The most cards in a row, and the most a card is wide.
pub const ACROSS: usize = 5;
const CARD: f32 = 334.;
/// How far the ground of a row reaches past its words.
pub const PAD: f32 = 12.;
/// The mark of a site, and the words after it.
pub const MARK: f32 = 36.;

/// A picture's height in the band, and the least and most it may be.
const BAND: f32 = 190.;
const LOW: f32 = 150.;
const HIGH: f32 = 236.;
const NEAR: f32 = 12.;
const APART: f32 = 28.;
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
const AROUND: f32 = 32.;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    /// The heights of its rows.
    pub rows: Vec<f32>,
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
    /// Pictures are what was searched for, so they fill the sheet.
    pub wall: bool,
    /// The widths of the ways into it.
    pub jumps: Vec<f32>,
    /// They belong to the first page.
    pub own: bool,
    pub pages: Vec<f32>,
    /// The pages are cards in rows, for the thing itself is what is looked
    /// at. What else there is stands in columns under them.
    pub cards: Option<Cards>,
    /// How wide the name is, and each figure at the end of its line.
    pub named: f32,
    pub marks: Vec<f32>,
    /// The widths of what stands under the pages.
    pub foot: Vec<f32>,
    pub side: Vec<Group>,
    /// The size of an open page beside the list. What else stands there goes
    /// under it, so the list does not move.
    pub beside: Point,
    pub narrow: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cards {
    /// How many there are before more are asked for, which says how wide
    /// each is.
    pub first: usize,
    /// How wide the way to its own page is, which is the first of the pages.
    pub own: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPlace {
    pub name: Rect,
    pub marks: Vec<Rect>,
    pub facts: Rect,
    pub words: Rect,
    pub shots: Vec<Rect>,
    pub jumps: Vec<Rect>,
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

/// Lays pictures in rows as wide as the sheet, each as high as fits it, so
/// none is cut. At most `most` rows, and only the last may end early.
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
        let height = high(n).clamp(LOW, HIGH);
        let mut x = 0.;
        for ratio in rest.drain(..n) {
            let wide = (ratio * height).min(width - x);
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

/// How many cards stand in a row, and how wide each is, when there are
/// `first` of them.
pub fn cards(first: usize, narrow: bool) -> (usize, f32) {
    let (width, most) = if narrow { (LIST, 3) } else { (WIDE, ACROSS) };
    let across = first.clamp(1, most);
    let wide = (width - NEAR * (across as f32 - 1.)) / across as f32;
    (across, wide.min(CARD))
}

/// Figures stand at the end of the name's line, or under it where that has no
/// room for them.
fn marks(plan: &SheetPlan, width: f32) -> (Vec<Rect>, f32) {
    let all = plan.marks.iter().sum::<f32>() + FIGURES * (plan.marks.len() as f32 - 1.);
    if plan.marks.is_empty() {
        (Vec::new(), 0.)
    } else if plan.named + 2. * FIGURES + all <= width {
        let y = 4.;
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
    let own = usize::from(of.own > 0.);
    let (across, wide) = cards(of.first, plan.narrow);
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
        y += 8.;
        place.foot = line(&plan.foot, -PAD, y, width, 4., FOOT);
        y += FOOT;
    }
    let columns = if plan.narrow { 2 } else { 3 };
    let gap = (width - SIDE * columns as f32) / (columns as f32 - 1.);
    let mut ends = vec![y + APART - PAD; columns];
    if let [group] = &plan.side[..] {
        // One alone uses the width.
        let head = Rect::new(0., ends[0] + PAD, SIDE, HEAD);
        let mut y = head.end().y + 6.;
        let mut rows = Vec::new();
        for line in group.rows.chunks(columns) {
            let high = line.iter().copied().fold(0., f32::max);
            let x = |i| (SIDE + gap) * i as f32;
            rows.extend(line.iter().enumerate().map(|(i, h)| row(x(i), y, SIDE, *h)));
            y += high;
        }
        place.side.push((head, rows));
        place.size = Point::new(width, y);
        return;
    }
    for group in &plan.side {
        // Where there is the most room, the first of them if it is the same.
        let (column, top) = ends
            .iter()
            .copied()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or_default();
        let x = (SIDE + gap) * column as f32;
        let end = stand(group, x, top, SIDE, place);
        ends[column] = end + APART - PAD;
        y = y.max(end);
    }
    place.size = Point::new(width, y);
}

/// A name over its rows. Returns where they end.
fn stand(group: &Group, x: f32, top: f32, wide: f32, place: &mut SheetPlace) -> f32 {
    // Its name lines up with the first page's own words.
    let head = Rect::new(x, top + PAD, wide, HEAD);
    let mut y = head.end().y + 6.;
    let rows = group.rows.iter().map(|high| {
        let rect = row(x, y, wide, *high);
        y += high;
        rect
    });
    let rows = rows.collect();
    place.side.push((head, rows));
    y
}

pub fn sheet(plan: &SheetPlan) -> SheetPlace {
    let width = if plan.narrow { LIST } else { WIDE };
    let mut place = SheetPlace {
        name: Rect::new(0., 0., width, plan.name),
        ..SheetPlace::default()
    };
    let (figures, more) = marks(plan, width);
    place.marks = figures;
    let mut y = plan.name + more;
    if plan.facts > 0. && plan.words == 0. {
        y += 14.;
        place.facts = Rect::new(0., y, width, plan.facts);
        y += plan.facts;
    }
    let lead = plan.cards.map_or(0., |cards| cards.own);
    if (plan.cards.is_some() || !plan.own) && (lead > 0. || !plan.jumps.is_empty()) {
        y += 16.;
        let own = (lead > 0.).then_some(lead);
        let all: Vec<f32> = own.into_iter().chain(plan.jumps.iter().copied()).collect();
        let mut ways = line(&all, 0., y, width, 8., JUMP);
        y = ways.last().map_or(y, |r| r.end().y);
        if own.is_some() {
            place.pages.push(ways.remove(0));
        }
        place.jumps = ways;
    }
    if !plan.shots.is_empty() {
        y += if plan.name > 0. { 20. } else { 0. };
        let rows = if plan.wall { 12 } else { 1 };
        place.shots = band(&plan.shots, width, rows)
            .into_iter()
            .map(|r| r.translated(Point::new(0., y)))
            .collect();
        y = place.shots.last().map_or(y, |r| r.end().y);
    }
    if plan.words > 0. {
        y += 20.;
        place.words = Rect::new(0., y, LIST, plan.words);
        let end = y + plan.words;
        let (x, top, wide) = if plan.narrow {
            (0., end + 14., LIST)
        } else {
            (WIDE - SIDE, y, SIDE)
        };
        y = end;
        if plan.facts > 0. {
            place.facts = Rect::new(x, top, wide, plan.facts);
            y = y.max(top + plan.facts);
        }
    }
    if let Some(cards) = plan.cards {
        spread(plan, cards, y, &mut place);
        return place;
    }
    let mut left = y + if plan.pages.is_empty() {
        0.
    } else {
        APART - PAD
    };
    let top = left;
    let open = plan.beside.y > 0.;
    let list = if open { SLIM } else { LIST };
    for (i, height) in plan.pages.iter().enumerate() {
        place.pages.push(row(0., left, list, *height));
        left += height;
        if i == 0 && plan.own && !plan.jumps.is_empty() {
            place.jumps = line(&plan.jumps, MARK, left + 2., LIST, 8., JUMP);
            left = place.jumps.last().map_or(left, |r| r.end().y) + PAD;
            let fits = |r: &Rect| r.end().x <= list;
            let fit = place.jumps.iter().take_while(|r| fits(r)).count();
            place.jumps.truncate(fit);
        }
    }
    if !plan.foot.is_empty() {
        left += 8.;
        let x = if plan.pages.is_empty() { 0. } else { MARK } - PAD;
        place.foot = line(&plan.foot, x, left, LIST, 4., FOOT);
        left += FOOT;
    }
    if open {
        let at = Point::new(SLIM + BESIDE, top);
        place.beside = Rect::new(at.x, at.y, plan.beside.x, plan.beside.y);
    }
    let under = plan.narrow || open;
    let mut right = if under { left + APART } else { top };
    let (x, wide) = if under {
        (0., list)
    } else {
        (WIDE - SIDE, SIDE)
    };
    for group in &plan.side {
        right = stand(group, x, right, wide, &mut place) + APART - PAD;
    }
    place.size = Point::new(
        width,
        if plan.side.is_empty() {
            left
        } else {
            left.max(right)
        }
        .max(place.beside.end().y),
    );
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
    /// A row of a group beside the pages.
    Side(usize, usize),
    Foot(usize),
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

    fn plan() -> SheetPlan {
        SheetPlan {
            name: 44.,
            pages: vec![110., 74., 60., 60., 74.],
            foot: vec![80., 90.],
            side: vec![Group { rows: vec![60.; 3] }, Group { rows: vec![34.; 4] }],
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
        out.extend(each(&place.foot, Spot::Foot));
        for (g, (_, rows)) in place.side.iter().enumerate() {
            out.extend(rows.iter().enumerate().map(|(i, r)| (Spot::Side(g, i), *r)));
        }
        out
    }

    #[test]
    fn nothing_covers_anything_else() {
        for (narrow, own, shots) in [(false, true, 0), (true, true, 0), (false, false, 12)] {
            let place = sheet(&SheetPlan {
                narrow,
                own,
                jumps: vec![90.; 6],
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
    fn a_thing_stands_over_its_pages_in_a_row() {
        for (narrow, first) in [(false, 5), (false, 3), (true, 5), (true, 1)] {
            let of = |pages: usize| {
                sheet(&SheetPlan {
                    narrow,
                    own: true,
                    jumps: vec![90.; 6],
                    shots: vec![0.7, 1.5, 1.5, 1.8],
                    named: 200.,
                    marks: vec![80.; 3],
                    cards: Some(Cards { first, own: 110. }),
                    pages: [vec![0.], (0..pages).map(|i| 64. + i as f32).collect()].concat(),
                    side: vec![Group { rows: vec![40.; 3] }, Group { rows: vec![40.] }],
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
            let (across, wide) = cards(first, narrow);
            assert!(few.pages[1..].iter().all(|r| r.size.x == wide));
            let kept = 1 + first - first % across;
            assert_eq!(few.pages[..kept], many.pages[..kept]);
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
        for (_, rect) in all(&open) {
            assert!(!rect.overlaps(open.beside));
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
