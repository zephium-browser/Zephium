//! How something is done, whole: its steps in rows of pictures or in one list
//! of words, with the film of it and what to have ready first.

use super::{line, Breadth, SheetPlace, APART, FOOT, JUMP, NEXT, PAD};
use crate::{Point, Rect};

/// Between two pictures, and between two rows of them.
const BETWEEN: f32 = 16.;
/// A picture of a step says nothing in a narrower one.
const CELL: f32 = 140.;
/// The lowest one stands in a window with little room.
const LOW: f32 = 84.;
/// Between a picture and its words, and between two steps in words.
pub const UNDER: f32 = 8.;
const ROWS: f32 = 14.;
/// How high a film is for its width.
const FILM: f32 = 9. / 16.;
/// Lines of words longer than this are lost on the way back.
const MEASURE: f32 = 760.;

/// How the steps with pictures stand.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cells {
    pub across: usize,
    pub wide: f32,
    /// How many of them the film takes. None where there is none here.
    pub film: usize,
}

impl Cells {
    /// `count` steps in a place this wide, with the film before them or not.
    pub fn of(wide: f32, count: usize, film: bool) -> Self {
        let most = (((wide + BETWEEN) / (CELL + BETWEEN)) as usize).max(2);
        let film = match film {
            true if most >= 5 => 2,
            true => 1,
            false => 0,
        };
        let all = count + film;
        // Two full rows say more at a glance than one and a rest.
        let across = if all <= most { all } else { all.div_ceil(2) };
        let across = across.clamp(2, most);
        let each = (wide - BETWEEN * (across as f32 - 1.)) / across as f32;
        Self {
            across,
            wide: each.floor(),
            film,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepsPlan {
    pub breadth: Breadth,
    /// How high its name is, with what it is.
    pub name: f32,
    /// The widths of the ways to do it, where there are several.
    pub ways: Vec<f32>,
    /// There is a film of it.
    pub film: bool,
    /// How high what to have ready is, in the place `aside` gives it.
    pub needs: f32,
    /// How high the picture of a step is for its width. None where words tell
    /// all of it.
    pub shown: Option<f32>,
    /// How high the words of each step are.
    pub steps: Vec<f32>,
    pub foot: Vec<f32>,
    /// The height all of it should have, where it can.
    pub room: f32,
}

impl StepsPlan {
    /// What to have ready stands beside the steps where both have room, and
    /// else over them. So wide are the steps, and so wide is that.
    pub fn parts(breadth: Breadth, needs: bool, shown: bool, film: bool) -> (f32, f32) {
        let has_side = needs || film && !shown;
        match has_side && !breadth.is_one() {
            true => (breadth.whole - breadth.side - NEXT, breadth.side),
            false if shown => (breadth.whole, breadth.whole),
            false => (breadth.whole.min(MEASURE), breadth.whole),
        }
    }

    /// Whether the film stands before the steps, as one of their pictures.
    pub fn leads(&self) -> bool {
        self.film && self.shown.is_some() && (self.needs == 0. || self.breadth.is_one())
    }
}

/// `pages` are the steps, `shots` holds the film, `facts` is what to have
/// ready, and `jumps` are the ways.
pub fn steps(plan: &StepsPlan) -> SheetPlace {
    let width = plan.breadth.whole;
    let shown = plan.shown.is_some();
    let (main, side) = StepsPlan::parts(plan.breadth, plan.needs > 0., shown, plan.film);
    let mut place = SheetPlace {
        name: Rect::new(0., 0., width, plan.name),
        ..SheetPlace::default()
    };
    let mut y = plan.name;
    if !plan.ways.is_empty() {
        y += 14.;
        place.jumps = line(&plan.ways, 0., y, width, 8., JUMP);
        y = place.jumps.last().map_or(y, |r| r.end().y);
    }
    y += 20.;
    // The film and what to have ready, in their own column or before it all.
    let is_apart = side < width;
    let x = if is_apart { main + NEXT } else { 0. };
    let mut under = y;
    if plan.film && !plan.leads() {
        let wide = side.min(320.);
        let film = Rect::new(x, under, wide, (wide * FILM).floor());
        under = film.end().y + BETWEEN;
        place.shots = vec![film];
    }
    if plan.needs > 0. {
        place.facts = Rect::new(x, under, side, plan.needs);
        under = place.facts.end().y + APART;
    }
    if !is_apart {
        y = under;
    }
    let foot = if plan.foot.is_empty() { 0. } else { PAD + FOOT };
    match plan.shown {
        Some(shape) => {
            let cells = Cells::of(main, plan.steps.len(), plan.leads());
            y = pictured(plan, cells, shape, y, plan.room - foot, &mut place);
        }
        None => {
            for high in &plan.steps {
                place.pages.push(Rect::new(-PAD, y, main + 2. * PAD, *high));
                y += high + ROWS;
            }
            y -= ROWS;
        }
    }
    if is_apart {
        y = y.max(under - if plan.needs > 0. { APART } else { BETWEEN });
    }
    if !plan.foot.is_empty() {
        place.foot = line(&plan.foot, -PAD, y + PAD, width, 4., FOOT);
        y = place.foot.last().map_or(y, |r| r.end().y);
    }
    place.size = Point::new(width, y);
    place
}

/// The steps in rows of pictures, each as high as leaves room for all of them.
fn pictured(
    plan: &StepsPlan,
    cells: Cells,
    shape: f32,
    top: f32,
    room: f32,
    place: &mut SheetPlace,
) -> f32 {
    let (across, wide) = (cells.across, cells.wide);
    let mut rows: Vec<&[f32]> = Vec::new();
    let mut left = &plan.steps[..];
    let mut first = across.saturating_sub(cells.film).max(1);
    while !left.is_empty() {
        let (row, rest) = left.split_at(first.min(left.len()));
        rows.push(row);
        (left, first) = (rest, across);
    }
    let told = |row: &&[f32]| row.iter().copied().fold(0., f32::max) + UNDER;
    let words: f32 = rows.iter().map(told).sum();
    let gaps = BETWEEN * rows.len().saturating_sub(1) as f32;
    let free = (room - top - words - gaps) / rows.len().max(1) as f32;
    let own = (wide * shape).floor();
    let high = free.floor().clamp(LOW.min(own), own);
    let at = |i: usize| (wide + BETWEEN) * i as f32;
    if cells.film > 0 {
        let two = wide * cells.film as f32 + BETWEEN * (cells.film as f32 - 1.);
        let tall = high + rows.first().map_or(0., told) - UNDER;
        place.shots = vec![Rect::new(0., top, two, tall.min((two * FILM).floor()))];
    }
    let mut y = top;
    for (n, row) in rows.iter().enumerate() {
        let from = if n == 0 { cells.film } else { 0 };
        let tall = high + told(row);
        let cells = (0..row.len()).map(|i| Rect::new(at(from + i), y, wide, tall));
        place.pages.extend(cells);
        y += tall + BETWEEN;
    }
    y - BETWEEN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(room: f32, count: usize) -> StepsPlan {
        StepsPlan {
            breadth: Breadth::of(room),
            name: 48.,
            steps: vec![54.; count],
            foot: vec![120., 130.],
            room: 640.,
            ..StepsPlan::default()
        }
    }

    fn apart(place: &SheetPlace) {
        let all = place.pages.iter().chain(&place.shots).chain(&place.foot);
        let all: Vec<Rect> = all.chain(Some(&place.facts)).copied().collect();
        let all: Vec<Rect> = all.into_iter().filter(|r| r.size.y > 0.).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(!all[i + 1..].iter().any(|b| a.overlaps(*b)), "{all:?}");
            assert!(a.end().x <= place.size.x + PAD + 0.1, "{a:?}");
            assert!(a.end().y <= place.size.y + 0.1, "{a:?}");
        }
    }

    #[test]
    fn steps_with_pictures_stand_in_full_rows_and_leave_nothing_out_of_sight() {
        for room in [460., 700., 820., 1100.] {
            for count in 3..15 {
                for film in [false, true] {
                    let plan = StepsPlan {
                        film,
                        shown: Some(0.9),
                        ..plan(room, count)
                    };
                    let place = steps(&plan);
                    assert_eq!(place.pages.len(), count);
                    assert_eq!(place.shots.len(), usize::from(film));
                    apart(&place);
                    if count <= 8 && room > 800. {
                        assert!(place.size.y <= 640.1, "{room} {count} {:?}", place.size);
                    }
                }
            }
        }
    }

    #[test]
    fn what_to_have_ready_stands_beside_the_steps_or_over_them() {
        let of = |room| {
            steps(&StepsPlan {
                needs: 180.,
                film: true,
                ..plan(room, 6)
            })
        };
        let (wide, narrow) = (of(1000.), of(500.));
        assert!(wide.facts.origin.x > wide.pages[0].end().x);
        assert_eq!(wide.shots[0].origin.x, wide.facts.origin.x);
        assert!(narrow.facts.end().y < narrow.pages[0].origin.y);
        assert!(narrow.shots[0].end().y < narrow.facts.origin.y);
        apart(&wide);
        apart(&narrow);
    }

    #[test]
    fn a_list_of_words_takes_the_width_and_its_ways_stand_over_it() {
        let place = steps(&StepsPlan {
            ways: vec![200., 180., 220.],
            ..plan(500., 5)
        });
        assert_eq!(place.jumps.len(), 3);
        assert!(place.jumps[2].origin.y > place.jumps[0].origin.y);
        assert!(place.pages[0].origin.y > place.jumps[2].end().y);
        apart(&place);
        assert!(steps(&StepsPlan::default()).pages.is_empty());
    }
}
