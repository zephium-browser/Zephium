//! Two answers held against each other: each in a column of its own, and what
//! is known of both in rows across them.

use super::{line, stills, stills_high, Breadth, FOOT, PAD};
use crate::{Point, Rect};

/// Between the names of the rows and the first column, and between the two.
const LABEL: f32 = 24.;
const BETWEEN: f32 = 32.;
const TIGHT: f32 = 16.;
/// How wide the names of the rows are where they stand before them.
const NAMES: f32 = 128.;
/// Between a name and its pictures, and between those and the rows.
const UNDER: f32 = 18.;
/// Pictures that take this much of their column are widened to fill it.
const NEARLY: f32 = 0.8;
const APART: f32 = 24.;
/// How high small pictures are, and what is between them.
const SMALL: f32 = 112.;
const CLOSE: f32 = 8.;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PairPlan {
    pub breadth: Breadth,
    /// How high what folds both away is.
    pub name: f32,
    /// How high the name of each is, with what it is.
    pub heads: [f32; 2],
    /// The width of each of their pictures over its height, and how many of
    /// them are sharp enough to stand alone.
    pub shots: [Vec<f32>; 2],
    pub large: [usize; 2],
    /// How many small ones, of what is sold, has one without any other.
    pub small: [usize; 2],
    /// Pictures are on their way. Their place is there.
    pub awaited: bool,
    /// How high the values of each row are, and its name.
    pub rows: Vec<f32>,
    pub names: Vec<f32>,
    /// A few lines on each.
    pub words: [f32; 2],
    /// The widths of what stands under it all.
    pub foot: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PairPlace {
    pub name: Rect,
    /// Each with its pictures, for it is pressed as one.
    pub sides: [Rect; 2],
    pub heads: [Rect; 2],
    pub shots: [Vec<Rect>; 2],
    /// Each row across both, the name in it, and both values.
    pub rows: Vec<(Rect, Rect, [Rect; 2])>,
    pub words: [Rect; 2],
    pub foot: Vec<Rect>,
    pub size: Point,
}

/// Where the two columns begin, and how wide each is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Halves {
    /// The names of the rows stand before them, or over them.
    pub before: bool,
    pub names: f32,
    pub at: [f32; 2],
    pub wide: f32,
}

/// Where each of several columns begins, for as many things as there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    /// The names of the rows stand before them, or over them.
    pub before: bool,
    pub names: f32,
    pub at: Vec<f32>,
    pub wide: f32,
    pub between: f32,
}

impl Columns {
    pub fn of(whole: f32, before: bool, things: usize) -> Self {
        let from = if before { NAMES + LABEL } else { 0. };
        // Three of them beside a page leave each other less air.
        let between = if before || things < 3 { BETWEEN } else { TIGHT };
        let n = things.max(1) as f32;
        let wide = ((whole - from - between * (n - 1.)) / n).floor();
        Self {
            before,
            names: if before { NAMES } else { whole },
            at: (0..things.max(1))
                .map(|i| from + i as f32 * (wide + between))
                .collect(),
            wide,
            between,
        }
    }
}

impl Breadth {
    pub fn halves(self) -> Halves {
        let columns = Columns::of(self.whole, !self.is_one(), 2);
        Halves {
            before: columns.before,
            names: columns.names,
            at: [columns.at[0], columns.at[1]],
            wide: columns.wide,
        }
    }
}

pub fn pair(plan: &PairPlan) -> PairPlace {
    let width = plan.breadth.whole;
    let Halves {
        before,
        names,
        at,
        wide,
    } = plan.breadth.halves();
    let column = |x: f32, y: f32, high: f32| Rect::new(x, y, wide, high);
    let mut place = PairPlace {
        name: Rect::new(0., 0., names, plan.name),
        ..PairPlace::default()
    };
    let top = if before { 0. } else { plan.name + PAD };
    let head = plan.heads[0].max(plan.heads[1]);
    place.heads = at.map(|x| column(x, top, head));
    let mut y = top + head;
    let has_large = plan.shots.iter().any(|shots| !shots.is_empty());
    let has_small = plan.small.iter().any(|small| *small > 0);
    if plan.awaited || has_large || has_small {
        y += UNDER;
        for (i, x) in at.into_iter().enumerate() {
            let all = stills(&plan.shots[i], plan.large[i], wide).into_iter();
            let mut shots: Vec<_> = all.collect();
            // A little short of the column's end looks like a mistake.
            let end = shots.iter().map(|r| r.end().x).fold(0., f32::max);
            if end > wide * NEARLY {
                for shot in &mut shots {
                    shot.origin.x *= wide / end;
                    shot.size.x *= wide / end;
                }
            }
            let fit = ((wide + CLOSE) / (SMALL + CLOSE)) as usize;
            let small = (0..plan.small[i].min(fit)).map(|n| n as f32 * (SMALL + CLOSE));
            shots.extend(small.map(|x| Rect::new(x, 0., SMALL, SMALL)));
            let here = Point::new(x, y);
            place.shots[i] = shots.into_iter().map(|r| r.translated(here)).collect();
        }
        y += match plan.awaited || has_large {
            true => stills_high(wide),
            false => SMALL,
        };
    }
    place.sides = at.map(|x| column(x, top, y - top));
    y += APART;
    for (high, name) in plan.rows.iter().zip(&plan.names) {
        let (names, from, whole) = match before {
            true => (Rect::new(0., y, names, *high), y, *high),
            false => (Rect::new(0., y, names, *name), y + name, name + high),
        };
        let values = at.map(|x| column(x, from, *high));
        place
            .rows
            .push((Rect::new(0., y, width, whole), names, values));
        y += whole;
    }
    let words = plan.words[0].max(plan.words[1]);
    if words > 0. {
        y += if plan.rows.is_empty() { 0. } else { UNDER };
        place.words = std::array::from_fn(|i| column(at[i], y, plan.words[i]));
        y += words;
    }
    if !plan.foot.is_empty() {
        y += 14.;
        place.foot = line(&plan.foot, at[0] - PAD, y, width, 4., FOOT);
        y = place.foot.last().map_or(y, |r| r.end().y);
    }
    place.size = Point::new(width, y);
    place
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sold_stands_small_over_the_rows() {
        let place = pair(&PairPlan {
            breadth: Breadth::of(1200.),
            heads: [64.; 2],
            small: [3, 1],
            rows: vec![44.],
            names: vec![24.],
            ..PairPlan::default()
        });
        assert_eq!([place.shots[0].len(), place.shots[1].len()], [3, 1]);
        let (row, ..) = place.rows[0];
        for (side, shots) in place.sides.iter().zip(&place.shots) {
            assert!(shots.iter().all(|r| side.overlaps(*r)));
            assert!(shots.windows(2).all(|two| !two[0].overlaps(two[1])));
            assert!(side.end().y < row.origin.y);
        }
    }

    #[test]
    fn both_stand_level_and_nothing_covers_anything_else() {
        for room in [1200., 900., 560., 420.] {
            let place = pair(&PairPlan {
                breadth: Breadth::of(room),
                name: 24.,
                heads: [64., 104.],
                shots: [vec![1.5, 0.7, 1.2], vec![0.7]],
                large: [3, 1],
                rows: vec![44., 66., 44.],
                names: vec![24.; 3],
                words: [96., 72.],
                foot: vec![120., 90.],
                ..PairPlan::default()
            });
            let mut all: Vec<Rect> = place.sides.to_vec();
            all.push(place.name);
            all.extend(place.rows.iter().flat_map(|(_, name, both)| {
                assert_eq!(both[0].origin.y, both[1].origin.y);
                [*name, both[0], both[1]]
            }));
            all.extend(place.words);
            all.extend(&place.foot);
            for (i, a) in all.iter().enumerate() {
                assert!(a.end().y <= place.size.y + 0.01, "{room}: {a:?} hangs out");
                assert!(a.end().x <= place.size.x + 0.01, "{room}: {a:?} hangs out");
                for b in &all[i + 1..] {
                    assert!(!a.overlaps(*b), "{room}: {a:?} covers {b:?}");
                }
            }
            for (side, shots) in place.sides.iter().zip(&place.shots) {
                assert!(shots.iter().all(|r| r.end().x <= side.end().x + 0.01));
            }
        }
    }
}
