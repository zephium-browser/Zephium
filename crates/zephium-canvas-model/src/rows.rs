//! Where everything on a canvas stands. One subject is one row, and the next
//! subject stands under it. What leads deeper into a subject stands further
//! to the right in its row.
//!
//! A thing says how large it wants to be and never where. Only the order is
//! kept, and what a person put somewhere by hand. Every other place follows
//! from these, so the same canvas always comes out the same, on every window
//! and for everybody who works on it.

use crate::{Id, Point, Rect};
use std::collections::BTreeMap;

/// Between two things of a row. The line that leads from one to the other
/// has room here.
pub const BESIDE: f32 = 40.;
/// Between two that lie under each other in a row.
pub const UNDER: f32 = 24.;
/// Between two rows, with room for the name of the lower one.
pub const APART: f32 = 80.;
/// Nothing is larger than this, whatever it wants.
const MOST: f32 = 24_000.;

/// From how far the canvas is looked at. The places stay the same at every
/// distance, so nothing moves while one zooms. What is said changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Distance {
    /// Near enough to read.
    #[default]
    Whole,
    /// Too far for its words, near enough to know it again.
    Smaller,
    /// One picture for all of the subject, its name, and what came of it.
    Cover,
}

impl Distance {
    const READS: f32 = 0.5;
    const KNOWN: f32 = 0.2;
    /// How much further one goes before it turns back, so that it does not
    /// change to and fro at the edge.
    const HOLDS: f32 = 1.12;

    pub fn at(zoom: f32, before: Self) -> Self {
        let edge = |edge: f32, near: bool| if near { edge / Self::HOLDS } else { edge };
        if zoom >= edge(Self::READS, before == Self::Whole) {
            Self::Whole
        } else if zoom >= edge(Self::KNOWN, before != Self::Cover) {
            Self::Smaller
        } else {
            Self::Cover
        }
    }
}

/// How large a thing wants to be, in the units of the canvas at its natural
/// size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wants {
    pub wide: f32,
    pub high: f32,
}

impl Wants {
    pub const fn new(wide: f32, high: f32) -> Self {
        Self { wide, high }
    }

    fn size(self) -> Point {
        let kept = |v: f32| if v.is_finite() { v.clamp(1., MOST) } else { 1. };
        Point::new(kept(self.wide), kept(self.high))
    }
}

/// One thing of a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thing {
    pub id: Id,
    pub wants: Wants,
    /// Where a person put it, from the corner of its row.
    pub put: Option<Point>,
}

/// One subject.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: Id,
    /// Where a person put it. Without that it stands under the one before it.
    pub put: Option<Point>,
    /// It rests, and its cover of this size stands for all of it.
    pub cover: Option<Wants>,
    /// In the order they came.
    pub things: Vec<Thing>,
}

/// Where a row came to stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stood {
    pub id: Id,
    /// What a person put into it is measured from here.
    pub corner: Point,
    /// All of it. Something put to the left or over it reaches past the
    /// corner.
    pub rect: Rect,
    pub rests: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    /// From the top to the bottom, those that were put somewhere last.
    pub rows: Vec<Stood>,
    /// The things of a row that rests are not here.
    pub things: BTreeMap<Id, Rect>,
}

impl Laid {
    pub fn all(&self) -> Option<Rect> {
        self.rows.iter().map(|r| r.rect).reduce(Rect::union)
    }

    pub fn row(&self, id: Id) -> Option<&Stood> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// The row a point lies in, or the nearest over or under it within
    /// `reach`.
    pub fn row_at(&self, at: Point, reach: f32) -> Option<&Stood> {
        let off = |r: &Rect| (r.origin.y - at.y).max(at.y - r.end().y).max(0.);
        let near = self.rows.iter().filter(|r| off(&r.rect) <= reach);
        near.min_by(|a, b| off(&a.rect).total_cmp(&off(&b.rect)))
    }
}

/// Lays the rows of a canvas, given in their order.
///
/// Something added to the end of a row moves nothing that stands before it,
/// nothing over it, and nothing under it as long as it is no higher than its
/// row.
pub fn lay(rows: &[Row]) -> Laid {
    let mut out = Laid::default();
    let mut put = Vec::new();
    for row in rows {
        if let (Some(at), (things, Some(all))) = (row.put, within(row, &[])) {
            put.push(stand(row, at, &things, all, &mut out.things));
        }
    }
    let mut y = 0.;
    let mut loose = rows.iter().filter(|row| row.put.is_none()).peekable();
    while let Some(row) = loose.next() {
        // What begins a row goes down past what a person put in its way, and
        // all the others go around it: they come later than what lies there.
        let (things, all) = loop {
            let here = Point::new(0., y);
            let near: Vec<_> = put
                .iter()
                .map(|p| p.rect.translated(Point::default() - here))
                .collect();
            let laid = within(row, &near);
            let first = laid.0.iter().zip(&row.things);
            let first = first.filter(|(_, thing)| thing.put.is_none());
            let first = first.map(|((_, rect), _)| *rect).next();
            let first = first.or(laid.1.filter(|_| row.cover.is_some()));
            let past = near.iter().filter(|p| {
                first.is_some_and(|first| p.expand(Point::new(UNDER, UNDER)).overlaps(first))
            });
            match past.map(|p| p.end().y + APART).reduce(f32::max) {
                Some(end) => y += end,
                None => break laid,
            }
        };
        let Some(all) = all else { continue };
        let high = all.end().y.max(1.);
        out.rows
            .push(stand(row, Point::new(0., y), &things, all, &mut out.things));
        // Those at rest one under the other are read as a list.
        let next_rests = loose.peek().is_some_and(|next| next.cover.is_some());
        y += high
            + match row.cover.is_some() && next_rests {
                true => UNDER,
                false => APART,
            };
    }
    out.rows.extend(put);
    out
}

/// How far something that is let go at `at` moves to lie clear of `others`: the
/// smallest step there is, and none where it lies clear already. Several that
/// were carried together stay as they are to each other.
pub fn gives_way(at: &[Rect], others: &[Rect]) -> Point {
    /// More than this at once has no single place to give way to.
    const MOST: usize = 24;
    let Some(all) = at.iter().copied().reduce(Rect::union) else {
        return Point::default();
    };
    let clear = |by: Point| {
        let mut moved = at.iter().map(|r| r.translated(by));
        !moved.any(|r| {
            let around = r.expand(Point::new(UNDER, UNDER));
            others.iter().any(|other| other.overlaps(around))
        })
    };
    if clear(Point::default()) {
        return Point::default();
    }
    let parts = match at.len() {
        0..=MOST => at,
        _ => std::slice::from_ref(&all),
    };
    // It comes to lie along one side of something, or of two.
    let (mut along, mut down) = (vec![0.], vec![0.]);
    for r in parts {
        for other in others {
            along.push(other.origin.x - UNDER - r.end().x);
            along.push(other.end().x + UNDER - r.origin.x);
            down.push(other.origin.y - UNDER - r.end().y);
            down.push(other.end().y + UNDER - r.origin.y);
        }
    }
    let near = |steps: &mut Vec<f32>| {
        steps.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        steps.dedup();
    };
    near(&mut along);
    near(&mut down);
    let far = |by: Point| by.x * by.x + by.y * by.y;
    let mut best: Option<Point> = None;
    for x in along {
        if best.is_some_and(|best| x * x >= far(best)) {
            break;
        }
        for y in &down {
            let by = Point::new(x, *y);
            if best.is_some_and(|best| far(by) >= far(best)) {
                break;
            }
            if clear(by) {
                best = Some(by);
                break;
            }
        }
    }
    best.unwrap_or_default()
}

fn stand(
    row: &Row,
    corner: Point,
    things: &[(Id, Rect)],
    all: Rect,
    out: &mut BTreeMap<Id, Rect>,
) -> Stood {
    out.extend(things.iter().map(|(id, r)| (*id, r.translated(corner))));
    Stood {
        id: row.id,
        corner,
        rect: all.translated(corner),
        rests: row.cover.is_some(),
    }
}

/// The things of one row from its corner, and all the room they take. None
/// for a row with nothing in it. What comes after the first goes around `near`,
/// which lies there already.
fn within(row: &Row, near: &[Rect]) -> (Vec<(Id, Rect)>, Option<Rect>) {
    let at = |at: Point, wants: Wants| Rect {
        origin: at,
        size: wants.size(),
    };
    if row.things.is_empty() {
        return (Vec::new(), None);
    }
    if let Some(cover) = row.cover {
        return (Vec::new(), Some(at(Point::default(), cover)));
    }
    let put: Vec<Rect> = (row.things.iter())
        .filter_map(|t| Some(at(t.put?, t.wants)))
        .collect();
    let in_way = |r: Rect, is_first: bool| {
        let around = r.expand(Point::new(UNDER, UNDER));
        let near = near.iter().filter(|_| !is_first);
        put.iter().chain(near).find(|p| p.overlaps(around)).copied()
    };
    let mut is_first = true;
    // The column that something small may still go under in.
    let mut column: Option<Rect> = None;
    let (mut x, mut high) = (0_f32, 0_f32);
    let mut things = Vec::with_capacity(row.things.len());
    for thing in &row.things {
        if let Some(own) = thing.put {
            things.push((thing.id, at(own, thing.wants)));
            continue;
        }
        let size = thing.wants.size();
        let under = column
            .filter(|c| size.x <= c.size.x && size.x * 1.5 >= c.size.x)
            .map(|c| at(Point::new(c.origin.x, c.end().y + UNDER), thing.wants))
            // Only what came before it counts, so that it stays there when
            // something higher comes.
            .filter(|r| r.end().y <= high && in_way(*r, false).is_none());
        let rect = under.unwrap_or_else(|| {
            let mut rect = at(Point::new(x, 0.), thing.wants);
            while let Some(p) = in_way(rect, is_first) {
                rect.origin.x = p.end().x + BESIDE;
            }
            rect
        });
        is_first = false;
        column = Some(match (under, column) {
            (Some(_), Some(c)) => c.union(rect),
            _ => rect,
        });
        x = x.max(rect.end().x + BESIDE);
        high = high.max(rect.end().y);
        things.push((thing.id, rect));
    }
    let all = things.iter().map(|(_, r)| *r).reduce(Rect::union);
    (things, all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Wants = Wants::new(1040., 760.);
    const NOTE: Wants = Wants::new(320., 180.);

    fn row(id: Id, wants: &[Wants]) -> Row {
        let things = wants.iter().zip(1..);
        Row {
            id,
            things: things
                .map(|(wants, n)| Thing {
                    id: id * 100 + n,
                    wants: *wants,
                    put: None,
                })
                .collect(),
            ..Row::default()
        }
    }

    fn apart(laid: &Laid) {
        let all: Vec<_> = laid.things.iter().collect();
        for (i, (a, r)) in all.iter().enumerate() {
            for (b, other) in &all[i + 1..] {
                assert!(!r.overlaps(**other), "{a} lies over {b}");
            }
        }
    }

    #[test]
    fn the_next_subject_is_under_and_deeper_is_right() {
        let laid = lay(&[
            row(1, &[Wants::new(1028., 640.), PAGE, PAGE]),
            row(2, &[PAGE]),
        ]);
        let at = |id: Id| laid.things[&id];
        assert_eq!(at(101).origin, Point::default());
        assert_eq!(at(102).origin, Point::new(1068., 0.));
        assert_eq!(at(103).size, at(102).size);
        assert_eq!(at(103).origin.y, 0.);
        assert_eq!(at(201).origin, Point::new(0., 760. + APART));
        apart(&laid);
    }

    #[test]
    fn what_is_added_moves_nothing_that_is_there() {
        let mut rows = vec![row(1, &[PAGE, NOTE]), row(2, &[PAGE]), row(3, &[NOTE])];
        let kinds = [NOTE, PAGE, Wants::new(300., 420.), Wants::new(340., 240.)];
        for n in 0..24 {
            let before = lay(&rows);
            let at = n % 2;
            let id = rows[at].id * 100 + 50 + n as Id;
            rows[at].things.push(Thing {
                id,
                wants: kinds[n % kinds.len()],
                put: None,
            });
            let after = lay(&rows);
            for (id, rect) in &before.things {
                assert_eq!(after.things[id], *rect, "{id} moved for {n}");
            }
            apart(&after);
        }
        // A higher one moves only what is under its row.
        let before = lay(&rows);
        rows[1].things.push(Thing {
            id: 299,
            wants: Wants::new(1028., 1200.),
            put: None,
        });
        let after = lay(&rows);
        for (id, rect) in before.things.iter().filter(|(id, _)| **id < 300) {
            assert_eq!(after.things[id], *rect);
        }
        assert_eq!(after.things[&301].origin.y, 760. + APART + 1200. + APART);
    }

    #[test]
    fn small_things_lie_under_each_other_only_where_there_is_room() {
        let laid = lay(&[row(1, &[PAGE, NOTE, NOTE, NOTE, NOTE])]);
        let at = |id: Id| laid.things[&id].origin;
        assert_eq!(at(102), Point::new(1080., 0.));
        assert_eq!(at(103), Point::new(1080., 204.));
        assert_eq!(at(104), Point::new(1080., 408.));
        assert_eq!(at(105), Point::new(1440., 0.));
    }

    #[test]
    fn what_a_person_put_somewhere_stays_there() {
        let mut rows = vec![row(1, &[PAGE, PAGE]), row(2, &[PAGE])];
        rows[0].things[1].put = Some(Point::new(1500., 100.));
        let own = Rect::new(1500., 100., 1040., 760.);
        for n in 0..6 {
            rows[0].things.push(Thing {
                id: 150 + n,
                wants: NOTE,
                put: None,
            });
            let laid = lay(&rows);
            assert_eq!(laid.things[&102], own);
            apart(&laid);
        }
        // Rows go past one that was put where they begin.
        let mut put = row(9, &[NOTE]);
        put.put = Some(Point::new(200., 900.));
        rows.push(put);
        let laid = lay(&rows);
        assert_eq!(laid.things[&901].origin, Point::new(200., 900.));
        assert_eq!(laid.things[&201].origin.y, 900. + 180. + APART);
        apart(&laid);
    }

    #[test]
    fn what_lies_free_moves_no_row_but_where_one_begins() {
        // In the hollow beside what is high, a little under a row, and where
        // the next one of it would come.
        let mut rows = vec![row(1, &[PAGE, NOTE]), row(2, &[PAGE])];
        let stood = lay(&rows);
        for (n, at) in [(7, (1080., 300.)), (8, (1500., 200.)), (9, (20., 800.))] {
            let mut put = row(n, &[NOTE]);
            put.put = Some(Point::new(at.0, at.1));
            rows.push(put);
        }
        let laid = lay(&rows);
        for id in [101, 102] {
            assert_eq!(laid.things[&id], stood.things[&id]);
        }
        assert_eq!(laid.things[&201].origin.y, 800. + 180. + APART);
        // What comes later goes around it.
        rows[0].things.push(Thing {
            id: 103,
            wants: PAGE,
            put: None,
        });
        let after = lay(&rows);
        assert_eq!(
            after.things[&103].origin,
            Point::new(1500. + 320. + BESIDE, 0.)
        );
        for id in [101, 102, 701, 801, 901] {
            assert_eq!(after.things[&id], laid.things[&id]);
        }
        apart(&after);
    }

    #[test]
    fn what_is_let_go_on_something_gives_way_by_the_smallest_step() {
        let page = Rect::new(0., 0., 1040., 760.);
        let small = |x: f32, y: f32| Rect::new(x, y, 320., 240.);
        let gives = |r: Rect| gives_way(&[r], &[page]);
        // A little under it, over it, beside it, and where nothing is.
        assert_eq!(gives(small(300., 752.)), Point::new(0., 8. + UNDER));
        assert_eq!(gives(small(300., -230.)), Point::new(0., -10. - UNDER));
        assert_eq!(gives(small(1000., 300.)), Point::new(40. + UNDER, 0.));
        assert_eq!(gives(small(300., 760. + UNDER)), Point::default());
        // Never onto another one, however close that is.
        let others = [page, Rect::new(300., 784., 320., 240.)];
        let by = gives_way(&[small(310., 740.)], &others);
        let lies = small(310., 740.).translated(by);
        assert!(others.iter().all(|other| !other.overlaps(lies)));
        assert!(by.x.abs() <= 340. + UNDER, "{by:?}");
        // Two that were carried together stay so.
        let by = gives_way(&[small(0., 740.), small(360., 700.)], &[page]);
        assert_eq!(by, Point::new(0., 60. + UNDER));
        assert_eq!(gives_way(&[], &[page]), Point::default());
    }

    #[test]
    fn a_row_that_rests_is_its_cover_in_the_same_order() {
        let mut rows = vec![row(1, &[PAGE]), row(2, &[PAGE, PAGE]), row(3, &[NOTE])];
        rows[1].cover = Some(Wants::new(640., 220.));
        let laid = lay(&rows);
        let order: Vec<_> = laid.rows.iter().map(|r| r.id).collect();
        assert_eq!(order, [1, 2, 3]);
        assert!(!laid.things.contains_key(&201));
        let cover = laid.row(2).expect("its row");
        assert!(cover.rests);
        assert_eq!(cover.rect, Rect::new(0., 760. + APART, 640., 220.));
        assert_eq!(laid.row_at(Point::new(5000., 900.), 0.), Some(cover));
        assert_eq!(laid.row_at(Point::new(0., 5000.), 20.), None);
        // Two of them are read as a list, and what is open has its room.
        rows[0].cover = rows[1].cover;
        let laid = lay(&rows);
        let y = |id| laid.row(id).map(|row| row.rect.origin.y);
        assert_eq!(y(2), Some(220. + UNDER));
        assert_eq!(y(3), Some(440. + UNDER + APART));
    }

    #[test]
    fn what_makes_no_sense_still_lies_somewhere() {
        let odd = Wants::new(f32::NAN, f32::INFINITY);
        let laid = lay(&[row(1, &[odd, PAGE]), Row::default(), row(2, &[NOTE])]);
        assert!(laid.things.values().all(|r| r.valid()));
        assert_eq!(laid.rows.len(), 2);
        assert_eq!(lay(&[]), Laid::default());
    }

    #[test]
    fn a_distance_holds_a_little_past_its_edge() {
        use Distance::*;
        assert_eq!(Distance::at(1., Cover), Whole);
        assert_eq!(Distance::at(0.47, Whole), Whole);
        assert_eq!(Distance::at(0.47, Smaller), Smaller);
        assert_eq!(Distance::at(0.19, Smaller), Smaller);
        assert_eq!(Distance::at(0.19, Cover), Cover);
        assert_eq!(Distance::at(0.05, Whole), Cover);
    }
}
