//! Where the parts of a form stand. A thing is on the left, or a question with
//! the page that answers it, and what there is of it goes out to the right over
//! one trunk.

use crate::{Point, Rect};

/// How wide it grows in a large window. Farther apart its parts would say
/// nothing of each other.
const WIDE: f32 = 1440.;
/// A narrower one has everything smaller and closer.
const TIGHT: f32 = 900.;
/// And a still narrower one has one column.
const ONE: f32 = 600.;
/// From the end of a trunk to the name it leads to.
const MEET: f32 = 10.;
/// The line of a branch's name, and from there to what it holds.
pub const NAME: f32 = 18.;
pub const UNDER: f32 = 8.;
/// Between two branches: what is tried, and what is left when it is close.
const APART: [f32; 2] = [40., 24.];

/// The columns of one form.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub wide: f32,
    /// How wide the thing is.
    pub left: f32,
    /// Where the branches begin, how wide they are, and half of that.
    pub x: f32,
    pub right: f32,
    pub half: f32,
    pub gap: f32,
    pub tight: bool,
    /// There is no room for two columns.
    pub one: bool,
    /// It stands beside something that was opened from it.
    pub slim: bool,
    /// What is on the left is read from above, and what goes out from it begins
    /// as high.
    pub level: bool,
}

/// How wide the thing is at most beside what was opened from it, and in a
/// narrow window.
const SLIM: [f32; 2] = [440., 380.];

impl Frame {
    /// The same beside a page: the thing keeps its place and its width, as far
    /// as the page leaves it that, and has all the rest under it.
    pub fn slim(self) -> Self {
        let left = self.left.min(SLIM[usize::from(self.tight)]);
        Self {
            wide: left,
            left,
            x: 0.,
            right: left,
            half: ((left - self.gap) / 2.).floor(),
            one: true,
            slim: true,
            ..self
        }
    }

    /// For a room this wide. A thing with a picture that says it all has more
    /// of it.
    pub fn of(room: f32, seen: bool) -> Self {
        let wide = room.min(WIDE).floor();
        let tight = wide < TIGHT;
        let gap = if tight { 14. } else { 20. };
        if wide < ONE {
            return Self {
                wide,
                left: wide,
                x: 0.,
                right: wide,
                half: ((wide - gap) / 2.).floor(),
                gap,
                tight,
                one: true,
                slim: false,
                level: false,
            };
        }
        let (share, lane) = match (seen, tight) {
            (false, false) => (0.42, 76.),
            (false, true) => (0.42, 48.),
            (true, false) => (0.54, 72.),
            (true, true) => (0.52, 52.),
        };
        let left = (wide * share).round();
        let x = left + lane;
        let right = wide - x;
        Self {
            wide,
            left,
            x,
            right,
            half: ((right - gap) / 2.).floor(),
            gap,
            tight,
            one: false,
            slim: false,
            level: false,
        }
    }

    /// The same for something that is read on the left.
    pub fn read(self) -> Self {
        let lane = self.x - self.left;
        let more = match self.one {
            true => 0.,
            false => (self.wide * 0.05).round(),
        };
        let right = self.right - more;
        Self {
            left: self.left + more,
            x: if self.one {
                0.
            } else {
                self.left + more + lane
            },
            right,
            half: ((right - self.gap) / 2.).floor(),
            level: true,
            ..self
        }
    }

    /// Where the trunk stands between the two.
    fn trunk(&self) -> f32 {
        self.x - (self.x - self.left) * 0.52
    }

    /// The places beside each other in one row of the branches.
    pub fn cells(&self, row: Rect, across: usize) -> Vec<Rect> {
        let n = across.max(1) as f32;
        let wide = ((row.size.x - self.gap * (n - 1.)) / n).floor();
        let at = |i: usize| {
            let x = row.origin.x + (wide + self.gap) * i as f32;
            Rect::new(x, row.origin.y, wide, row.size.y)
        };
        (0..across.max(1)).map(at).collect()
    }
}

/// What goes out: its rows, and how many of them it is not worth less.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limb {
    pub rows: Vec<f32>,
    /// Between two of them.
    pub gap: f32,
    pub least: usize,
    /// It goes without a name.
    pub bare: bool,
}

impl Limb {
    fn name(&self) -> f32 {
        if self.bare {
            0.
        } else {
            NAME + UNDER
        }
    }
    fn high(&self, rows: usize) -> f32 {
        let rows = &self.rows[..rows.min(self.rows.len())];
        let gaps = self.gap * rows.len().saturating_sub(1) as f32;
        self.name() + rows.iter().sum::<f32>() + gaps
    }
}

/// How many rows of each stand in `high`. The first ones come first, each with
/// as little as says something, and then all of them grow in turn. What has no
/// room at all is left out.
pub fn share(high: f32, limbs: &[Limb], apart: f32) -> Vec<usize> {
    let mut out = vec![0; limbs.len()];
    let total = |out: &[usize]| {
        let shown = limbs.iter().zip(out).filter(|(_, n)| **n > 0);
        let all: Vec<f32> = shown.map(|(limb, n)| limb.high(*n)).collect();
        all.iter().sum::<f32>() + apart * all.len().saturating_sub(1) as f32
    };
    for i in 0..limbs.len() {
        let least = limbs[i].least.clamp(1, limbs[i].rows.len().max(1));
        if limbs[i].rows.is_empty() {
            continue;
        }
        out[i] = least;
        // Two say where the rest is, whatever room there is.
        let shown = out.iter().filter(|n| **n > 0).count();
        if shown > 2 && total(&out) > high {
            out[i] = 0;
        }
    }
    loop {
        let mut grew = false;
        for i in 0..limbs.len() {
            if out[i] == 0 || out[i] >= limbs[i].rows.len() {
                continue;
            }
            out[i] += 1;
            if total(&out) > high {
                out[i] -= 1;
            } else {
                grew = true;
            }
        }
        if !grew {
            return out;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormPlan {
    pub frame: Frame,
    /// The room it has from its top.
    pub high: f32,
    /// The parts of the thing from above, each with the air over it.
    pub blocks: Vec<(f32, f32)>,
    /// Where the lines leave it: out of which part, how far from the left,
    /// and how far down in that part.
    pub leaves: (usize, f32, f32),
    pub limbs: Vec<Limb>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimbPlace {
    pub name: Rect,
    pub rows: Vec<Rect>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormPlace {
    pub blocks: Vec<Rect>,
    /// One for each limb. One with no room has no rows.
    pub limbs: Vec<LimbPlace>,
    pub cables: Vec<Vec<Point>>,
    pub size: Point,
    /// The room over it in which a short one is seen first.
    pub over: f32,
}

/// From one point to several over one trunk.
pub fn fan(from: Point, trunk: f32, to: &[Point]) -> Vec<Vec<Point>> {
    let line = |to: &Point| {
        if (to.y - from.y).abs() < 1. {
            return vec![from, Point::new(to.x, from.y)];
        }
        vec![
            from,
            Point::new(trunk, from.y),
            Point::new(trunk, to.y),
            *to,
        ]
    };
    to.iter().map(line).collect()
}

pub fn form(plan: &FormPlan) -> FormPlace {
    let frame = plan.frame;
    let thing: f32 = plan.blocks.iter().map(|(air, high)| air + high).sum();
    // The first of the lines goes straight out from the first line of words.
    let down = match frame.level && !frame.one {
        true => (plan.leaves.2 - NAME / 2.).max(0.),
        false => 0.,
    };
    let left = if frame.one {
        (plan.high - thing - APART[0]).max(0.)
    } else {
        plan.high - down
    };
    // Rather close than one less of them.
    let shares = APART.map(|apart| (share(left, &plan.limbs, apart), apart));
    let count = |rows: &[usize]| rows.iter().filter(|n| **n > 0).count();
    let [wide, close] = &shares;
    let (rows, apart) = if count(&close.0) > count(&wide.0) {
        close
    } else {
        wide
    };
    let shown = plan.limbs.iter().zip(rows).filter(|(_, n)| **n > 0);
    let highs: Vec<f32> = shown.map(|(limb, n)| limb.high(*n)).collect();
    let limbs: f32 = highs.iter().sum::<f32>() + apart * highs.len().saturating_sub(1) as f32;
    let whole = match frame.one {
        true => thing + limbs + APART[0],
        false => thing.max(limbs + down),
    };
    let middle = |high: f32| match frame.one || frame.level {
        true => 0.,
        false => (whole - high) / 2.,
    };
    let mut y = middle(thing);
    let blocks: Vec<Rect> = plan
        .blocks
        .iter()
        .map(|(air, high)| {
            let at = Rect::new(0., y + air, frame.left, *high);
            y += air + high;
            at
        })
        .collect();
    let mut y = match frame.one {
        true => y + APART[0],
        false => middle(limbs) + down,
    };
    let mut meets = Vec::new();
    let places = plan.limbs.iter().zip(rows).map(|(limb, n)| {
        if *n == 0 {
            return LimbPlace::default();
        }
        let name = Rect::new(frame.x, y, frame.right, NAME);
        meets.push(Point::new(frame.x - MEET, y + NAME / 2.));
        y += NAME + UNDER;
        let rows = limb.rows[..*n].iter().map(|high| {
            let at = Rect::new(frame.x, y, frame.right, *high);
            y += high + limb.gap;
            at
        });
        let rows = rows.collect();
        y += apart - limb.gap;
        LimbPlace { name, rows }
    });
    let places: Vec<_> = places.collect();
    let (block, x, down) = plan.leaves;
    let from = blocks.get(block);
    let from = from.map(|at| Point::new(at.origin.x + x, at.origin.y + down));
    let cables = match from.filter(|_| !frame.one) {
        Some(from) => fan(from, frame.trunk().max(from.x), &meets),
        None => Vec::new(),
    };
    FormPlace {
        blocks,
        limbs: places,
        cables,
        size: Point::new(frame.wide, whole),
        over: ((plan.high - whole) * 0.44).max(0.),
    }
}

/// The same in one column beside a page that begins at `top` and is `high`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnPlan {
    pub wide: f32,
    pub top: f32,
    pub high: f32,
    pub blocks: Vec<(f32, f32)>,
    pub limbs: Vec<Limb>,
}

/// The parts of the thing, what goes out from it, and where all of it ends.
pub fn column(plan: &ColumnPlan) -> (Vec<Rect>, Vec<LimbPlace>, f32) {
    const AIR: f32 = 28.;
    let mut y = plan.top;
    let mut blocks = Vec::with_capacity(plan.blocks.len());
    for (air, high) in &plan.blocks {
        blocks.push(Rect::new(0., y + air, plan.wide, *high));
        y += air + high;
    }
    let room = plan.top + plan.high - y - AIR;
    let mut rows = share(room, &plan.limbs, AIR);
    let taken = |rows: &[usize]| {
        let shown = plan.limbs.iter().zip(rows).filter(|(_, n)| **n > 0);
        shown.map(|(limb, n)| limb.high(*n) + AIR).sum::<f32>() - AIR
    };
    // Here everything ends with the page.
    while taken(&rows) > room
        && let Some(last) = rows.iter_mut().rfind(|n| **n > 0)
    {
        *last = 0;
    }
    let mut end = y;
    y += AIR;
    let places = plan.limbs.iter().zip(rows).map(|(limb, n)| {
        if n == 0 {
            return LimbPlace::default();
        }
        let name = Rect::new(0., y, plan.wide, NAME);
        y += limb.name();
        let rows = limb.rows[..n].iter().map(|high| {
            let at = Rect::new(0., y, plan.wide, *high);
            y += high + limb.gap;
            at
        });
        let rows: Vec<Rect> = rows.collect();
        end = rows.last().map_or(end, |row| row.end().y);
        y = end + AIR;
        LimbPlace { name, rows }
    });
    let places = places.collect();
    (blocks, places, end)
}

/// Pictures in rows as wide as `wide`, each row as high as fits its pictures,
/// near `high`. Pictures that would make one more row stay out.
pub fn wall(shapes: &[f32], wide: f32, high: f32, gap: f32) -> Vec<Vec<f32>> {
    let mut out = Vec::new();
    let mut rest: Vec<f32> = shapes.iter().map(|s| s.clamp(0.5, 2.4)).collect();
    while !rest.is_empty() {
        let fits = |n: usize| {
            let all: f32 = rest[..n].iter().sum();
            (wide - gap * (n as f32 - 1.)) / all
        };
        let off = |n: &usize| (fits(*n).ln() - high.ln()).abs();
        let n = (1..=rest.len()).min_by(|a, b| off(a).total_cmp(&off(b)));
        let n = n.unwrap_or(1);
        // The last ones do not fill a row at that height.
        if fits(n) > high * 1.45 && !out.is_empty() {
            break;
        }
        out.push(rest.drain(..n).collect());
    }
    out
}

/// How high such a row is, and where its pictures stand in it.
pub fn wall_row(shapes: &[f32], wide: f32, most: f32, gap: f32) -> (f32, Vec<(f32, f32)>) {
    let all: f32 = shapes.iter().sum();
    let room = wide - gap * shapes.len().saturating_sub(1) as f32;
    // A few tall ones end where they do, rather than lie in wider places.
    let high = (room / all.max(0.01)).min(most);
    let mut x = 0.;
    let places = shapes.iter().map(|shape| {
        let own = high * shape;
        let at = (x, own);
        x += own + gap;
        at
    });
    (high.floor(), places.collect())
}

/// The words of a still under it.
pub const CLIP_WORDS: f32 = 24.;

#[cfg(test)]
mod tests {
    use super::*;

    fn limb(rows: usize, high: f32, least: usize) -> Limb {
        Limb {
            rows: vec![high; rows],
            gap: 12.,
            least,
            bare: false,
        }
    }

    #[test]
    fn what_matters_most_has_room_first_and_nothing_is_cut() {
        let limbs = [
            limb(1, 200., 1),
            limb(4, 40., 2),
            limb(3, 60., 1),
            limb(2, 110., 1),
        ];
        for high in [300., 500., 735., 1100., 2000.] {
            let rows = share(high, &limbs, 40.);
            let shown = rows.iter().filter(|n| **n > 0).count();
            assert!(rows[0] > 0 && rows[1] > 0, "{high}: {rows:?}");
            let all: f32 = limbs
                .iter()
                .zip(&rows)
                .filter(|(_, n)| **n > 0)
                .map(|(l, n)| l.high(*n))
                .sum();
            let all = all + 40. * (shown - 1) as f32;
            assert!(all <= high || shown == 2, "{high}: {all}");
        }
        assert_eq!(share(2000., &limbs, 40.), [1, 4, 3, 2]);
    }

    #[test]
    fn everything_keeps_its_own_place() {
        for room in [560., 804., 1107., 1600.] {
            for seen in [false, true] {
                let frame = Frame::of(room, seen);
                let plan = FormPlan {
                    frame,
                    high: 735.,
                    blocks: vec![(0., 200.), (26., 62.), (16., 84.), (24., 40.)],
                    leaves: (1, 240., 31.),
                    limbs: vec![limb(1, 190., 1), limb(3, 44., 2), limb(4, 34., 2)],
                };
                let place = form(&plan);
                let mut all = place.blocks.clone();
                for limb in &place.limbs {
                    all.extend(limb.rows.iter().chain([&limb.name]));
                }
                for (i, a) in all.iter().enumerate() {
                    assert!(a.end().x <= frame.wide + 0.5 && a.end().y <= place.size.y + 0.5);
                    assert!(all[i + 1..].iter().all(|b| !a.overlaps(*b)), "{room} {a:?}");
                }
            }
        }
    }

    #[test]
    fn beside_a_page_all_of_it_ends_with_the_page() {
        for room in [900., 1107., 1600.] {
            let wide = Frame::of(room, true);
            let frame = wide.slim();
            assert!(frame.left <= wide.left && frame.right == frame.left);
            for high in [560., 900., 1031.] {
                let (blocks, limbs, end) = column(&ColumnPlan {
                    wide: frame.left,
                    top: 90.,
                    high,
                    blocks: vec![(0., 250.), (26., 62.), (16., 104.), (24., 40.)],
                    limbs: vec![limb(1, 72., 1), limb(3, 44., 1), limb(4, 34., 1)],
                });
                assert_eq!(blocks[0].origin.y, 90.);
                assert!(end <= 90. + high, "{end}");
                let mut all = blocks;
                for limb in limbs.iter().filter(|limb| !limb.rows.is_empty()) {
                    all.extend(limb.rows.iter().chain([&limb.name]));
                }
                for (i, a) in all.iter().enumerate() {
                    assert!(all[i + 1..].iter().all(|b| !a.overlaps(*b)), "{room} {a:?}");
                }
            }
        }
    }

    #[test]
    fn a_question_and_what_goes_out_from_it_begin_together() {
        for room in [804., 1107., 1600.] {
            let frame = Frame::of(room, false).read();
            assert!(frame.left > Frame::of(room, false).left);
            let place = form(&FormPlan {
                frame,
                high: 735.,
                blocks: vec![(0., 94.), (26., 610.)],
                leaves: (0, 240., 31.),
                limbs: vec![limb(4, 44., 2), limb(1, 120., 1)],
            });
            let name = place.limbs[0].name;
            assert!((name.center().y - place.blocks[0].origin.y - 31.).abs() < 1.);
            // The first line goes straight out.
            assert_eq!(place.cables[0].len(), 2);
        }
    }

    #[test]
    fn pictures_fill_their_rows_in_their_own_shape() {
        let shapes = [1.5, 1.5, 0.7, 1.8, 1., 1.5, 1.3];
        for row in wall(&shapes, 515., 130., 12.) {
            let (high, places) = wall_row(&row, 515., 190., 12.);
            assert!((80. ..=190.).contains(&high), "{high}");
            let (x, wide) = places[places.len() - 1];
            assert!((x + wide - 515.).abs() < 1.);
        }
    }
}
