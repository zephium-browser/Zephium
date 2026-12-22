//! Where what a search found stands: its name over one list of pages, with
//! what else there is beside them. Searches lie under each other in one
//! column, the oldest first, and all but one are folded to a line.
//! Coordinates begin at the column's top left corner.

use crate::{Point, Rect};

/// How wide a search is, so each lies exactly under the last.
pub const WIDE: f32 = 1108.;
/// The pages, in one column with one edge for the eye to follow.
pub const LIST: f32 = 680.;
/// What stands beside them.
pub const SIDE: f32 = 364.;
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
    /// The width of each picture over its height.
    pub shots: Vec<f32>,
    /// Pictures are what was searched for, so they fill the sheet.
    pub wall: bool,
    /// The widths of the ways into it.
    pub jumps: Vec<f32>,
    /// They belong to the first page.
    pub own: bool,
    pub pages: Vec<f32>,
    /// The widths of what stands under the pages.
    pub foot: Vec<f32>,
    pub side: Vec<Group>,
    /// The size of an open page beside the list. What else stands there goes
    /// under it, so the list does not move.
    pub beside: Point,
    pub narrow: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPlace {
    pub name: Rect,
    pub facts: Rect,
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

pub fn sheet(plan: &SheetPlan) -> SheetPlace {
    let width = if plan.narrow { LIST } else { WIDE };
    let mut place = SheetPlace {
        name: Rect::new(0., 0., width, plan.name),
        ..SheetPlace::default()
    };
    let mut y = plan.name;
    if plan.facts > 0. {
        y += 14.;
        place.facts = Rect::new(0., y, width, plan.facts);
        y += plan.facts;
    }
    if !plan.own && !plan.jumps.is_empty() {
        y += 16.;
        place.jumps = line(&plan.jumps, 0., y, width, 8., JUMP);
        y = place.jumps.last().map_or(y, |r| r.end().y);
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
        // Its name lines up with the first page's own words.
        let head = Rect::new(x, right + PAD, wide, HEAD);
        right = head.end().y + 6.;
        let rows: Vec<Rect> = group
            .rows
            .iter()
            .map(|high| {
                let rect = row(x, right, wide, *high);
                right += high;
                rect
            })
            .collect();
        place.side.push((head, rows));
        right += APART - PAD;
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
