//! Where the parts of a form stand. A thing is on the left, and what there is
//! of it goes out to the right over one trunk. A question is a line of words
//! with three pages under it.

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
    let left = if frame.one {
        (plan.high - thing - APART[0]).max(0.)
    } else {
        plan.high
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
        false => thing.max(limbs),
    };
    let top = ((plan.high - whole) * 0.44).max(0.);
    let middle = |high: f32| match frame.one {
        true => top,
        false => top + (whole - high) / 2.,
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
        false => middle(limbs),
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
        size: Point::new(frame.wide, (top + whole).max(plan.high.min(top + whole))),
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

/// What stands over the pages of a question, and what each page needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShelfPlan {
    pub frame: Frame,
    pub high: f32,
    /// Where the first line of the words ends, and the middle of it.
    pub title: Point,
    /// How high the words are with what stands under them.
    pub head: f32,
    pub clips: usize,
    /// The heights of the short rows beside them.
    pub rows: Vec<f32>,
    /// What each of the pages would need to say all it has.
    pub pages: Vec<f32>,
    /// And what is over that much is not shown.
    pub least: f32,
    /// What is sold hangs under them, below its name.
    pub goods: Option<Goods>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Goods {
    pub count: usize,
    /// How high one is over how wide, and what its words add.
    pub shape: (f32, f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShelfPlace {
    pub clips: Vec<Rect>,
    pub rows: Vec<Rect>,
    pub pages: Vec<Rect>,
    pub goods: Option<(Rect, Vec<Rect>)>,
    pub cables: Vec<Vec<Point>>,
    pub size: Point,
}

/// One that is sold is never narrower than this in a row of them.
const SOLD: f32 = 148.;
const NEARLY: f32 = 56.;
/// The words of a still under it.
pub const CLIP_WORDS: f32 = 24.;
/// What the words of a question leave of their column, for the line that goes
/// out from them.
pub const LEAD: f32 = 40.;

pub fn shelf(plan: &ShelfPlan) -> ShelfPlace {
    let Frame {
        wide, gap, tight, ..
    } = plan.frame;
    let mut out = ShelfPlace::default();
    let across = match plan.pages.len() {
        _ if plan.frame.one => 1,
        n => n.clamp(1, 3),
    };
    let column = ((wide - gap * 2.) / 3.).floor();
    let page = ((wide - gap * (across as f32 - 1.)) / across as f32).floor();
    let aside = !plan.frame.one && (plan.clips > 0 || !plan.rows.is_empty());
    let mut under = plan.head;
    // The stills and the rows share what is right of the words.
    let mut x = column + gap;
    if aside && plan.clips > 0 {
        let clips = plan.clips.min(2);
        let inner = if tight { 12. } else { 16. };
        let still = ((column - inner) / 2.).floor();
        let high = (still * 9. / 16.).round() + CLIP_WORDS;
        let at = |i: usize| Rect::new(x + (still + inner) * i as f32, 4., still, high);
        out.clips = (0..clips).map(at).collect();
        under = under.max(4. + high);
        x += if clips == 1 { still } else { column } + gap;
    }
    if aside && !plan.rows.is_empty() {
        let mut y = 0.;
        let most = under.max(if tight { 96. } else { 124. });
        for high in &plan.rows {
            if y + high > most + 4. && !out.rows.is_empty() {
                break;
            }
            out.rows.push(Rect::new(x, y, wide - x, *high));
            y += high;
        }
        under = under.max(y);
    }
    let top = under + if tight { 28. } else { 38. };
    // Each ends where it has said all of it, or where the window does.
    let room = (plan.high - top).max(plan.least);
    let mut y = top;
    for row in plan.pages.chunks(across) {
        let mut highs: Vec<f32> = row.iter().map(|high| high.min(room)).collect();
        let most = highs.iter().copied().fold(0., f32::max);
        for high in &mut highs {
            // Two that are nearly as long end together.
            *high = if most - *high < NEARLY { most } else { *high };
        }
        let at = |(i, high): (usize, &f32)| Rect::new((page + gap) * i as f32, y, page, *high);
        out.pages.extend(highs.iter().enumerate().map(at));
        y += most + gap;
    }
    y -= gap;
    if aside && across == 3 {
        let level = plan.title.y;
        let from = Point::new(plan.title.x.min(column - LEAD) + 14., level);
        let trunk = column + gap / 2.;
        let turn = top - if tight { 13. } else { 18. };
        let ends = out.pages.iter().skip(1).rev();
        out.cables = ends
            .map(|page| {
                let x = page.center().x;
                vec![
                    from,
                    Point::new(trunk, level),
                    Point::new(trunk, turn),
                    Point::new(x, turn),
                    Point::new(x, top - 3.),
                ]
            })
            .collect();
    }
    out.size = Point::new(wide, y.max(under));
    if let Some(goods) = plan.goods {
        let is_hung = !out.cables.is_empty();
        let x = if is_hung { column + gap + GOODS_IN } else { 0. };
        let y = out.size.y + if tight { 30. } else { 40. };
        let space = 12.;
        let own = wide - x;
        let across = ((own + space) / (SOLD + space)).floor().clamp(2., 6.);
        let one = ((own - space * (across - 1.)) / across).floor();
        let one = one.min(SOLD * 1.4);
        let high = (one * goods.shape.0 + goods.shape.1).round();
        let row = y + NAME + UNDER;
        let at = |i: usize| Rect::new(x + (one + space) * i as f32, row, one, high);
        let all = (0..goods.count.min(across as usize)).map(at).collect();
        out.goods = Some((Rect::new(x, y, own, NAME), all));
        out.size.y = row + high;
        if is_hung {
            let trunk = column + gap / 2.;
            let level = plan.title.y;
            let from = Point::new(plan.title.x.min(column - LEAD) + 14., level);
            let name = y + NAME / 2.;
            out.cables.push(vec![
                from,
                Point::new(trunk, level),
                Point::new(trunk, name),
                Point::new(x - 10., name),
            ]);
        }
    }
    out
}

/// How far what hangs under the pages stands from the line it hangs on.
const GOODS_IN: f32 = 16.;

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
    fn the_pages_of_a_question_end_with_the_window_or_with_their_words() {
        let plan = |pages: Vec<f32>| ShelfPlan {
            frame: Frame::of(1107., false),
            high: 735.,
            title: Point::new(380., 26.),
            head: 94.,
            clips: 2,
            rows: vec![32.; 6],
            pages,
            least: 260.,
            goods: None,
        };
        let long = shelf(&plan(vec![900., 700., 300.]));
        assert!((long.size.y - 735.).abs() < 1.);
        assert_eq!(long.cables.len(), 2);
        let short = shelf(&plan(vec![300., 280., 200.]));
        let highs: Vec<f32> = short.pages.iter().map(|page| page.size.y).collect();
        assert_eq!(highs, [300., 300., 200.]);
        let film = shelf(&ShelfPlan {
            clips: 1,
            ..plan(vec![300., 280., 200.])
        });
        assert!((film.rows[0].origin.x - film.clips[0].end().x) < 24.);
        let one = shelf(&plan(vec![300.]));
        assert_eq!(one.pages.len(), 1);
        assert!(one.cables.is_empty());
        // What is sold stands clear of the pages, on a line of its own.
        for room in [560., 804., 1107., 1600.] {
            let sold = shelf(&ShelfPlan {
                frame: Frame::of(room, false),
                goods: Some(Goods {
                    count: 4,
                    shape: (0.74, 46.),
                }),
                ..plan(vec![300., 280., 200.])
            });
            let (name, row) = sold.goods.unwrap();
            assert!(row.len() >= 2 && row.iter().all(|one| one.size.x >= 120.));
            assert!(row[row.len() - 1].end().x <= sold.size.x + 0.5);
            assert!(sold.pages.iter().all(|page| page.end().y < name.origin.y));
            assert!(sold.size.y >= row[0].end().y);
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
