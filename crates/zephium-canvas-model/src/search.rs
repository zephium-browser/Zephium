//! Where everything on a search's map stands. The subject is at the origin;
//! what there is to see about it grows to its right in columns, and what was
//! searched before lies in a row over it.
//!
//! Pure: sizes come in, places go out. An arm's place depends only on those
//! before it in its own column, so adding one never moves another.

use super::{Point, Rect};

pub const SUBJECT: f32 = 368.;
pub const QUESTION: f32 = 232.;
pub const COLUMN: f32 = 340.;
/// The room a cable has beside a column.
pub const GUTTER: f32 = 60.;
/// How far a cable stands off what it leads to.
const OFF: f32 = 10.;
/// Over the first arm, for the cables that pass it.
const RAIL: f32 = 22.;
/// Between two arms in a column, and between a heading and what it heads.
const APART: f32 = 34.;
const UNDER: f32 = 12.;
pub const HEAD: f32 = 20.;
pub const MORE: f32 = 26.;
pub const CELL_GAP: f32 = 12.;
/// Between the pictures of a mosaic.
pub const SEAM: f32 = 6.;
/// A card that stands for an earlier search.
pub const PAST: Point = Point::new(196., 52.);
const PAST_GAP: f32 = 24.;
/// Between the row of earlier searches and the cables under it.
const PAST_OVER: f32 = 14.;
/// How high the row of earlier searches reaches over the subject.
pub const PAST_REACH: f32 = RAIL + PAST_OVER + PAST.y;

/// What an arm holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// One under the other, each with its own height.
    Rows(Vec<f32>),
    /// Pictures in their own proportions, width over height, each row as near
    /// to `wish` high as it can be.
    Mosaic { ratios: Vec<f32>, wish: f32 },
    /// Equal places side by side.
    Tiles {
        across: usize,
        height: f32,
        count: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    /// In the second column instead of the first.
    pub far: bool,
    /// Over both columns.
    pub wide: bool,
    /// Fold a media group into the subject links when no row fits.
    pub media: bool,
    pub body: Body,
    /// There is more than is shown.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArmPlace {
    pub head: Rect,
    pub cells: Vec<Rect>,
    pub more: Option<Rect>,
    /// From the subject to the heading.
    pub cable: Vec<Point>,
}

impl ArmPlace {
    pub fn bounds(&self) -> Rect {
        self.cells
            .iter()
            .chain(&self.more)
            .fold(self.head, |all, r| all.union(*r))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchMap {
    pub subject: Rect,
    /// What its results are chosen by, under it.
    pub needs: Option<Rect>,
    /// The subject's own parts, under it.
    pub parts: Vec<Rect>,
    /// The line that holds them together.
    pub stem: Option<(Point, Point)>,
    pub arms: Vec<ArmPlace>,
    /// Earlier searches, the latest first, with the cable to what came after.
    pub past: Vec<(Rect, Vec<Point>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchPlan {
    /// The height of the subject's card.
    pub subject: f32,
    /// Only a question, with nothing beneath it. Share its spare width.
    pub compact: bool,
    /// Independent branches can flank the official home.
    pub centered: bool,
    /// Local links come before account links, on separate rows.
    pub local: usize,
    /// The height of what its results are chosen by, or nothing.
    pub needs: f32,
    /// How many parts it has, and the height of one.
    pub parts: usize,
    pub part: f32,
    pub arms: Vec<Arm>,
    /// One column only, for a narrow window.
    pub narrow: bool,
    /// Last unobscured coordinate on a folded map.
    pub bottom: Option<f32>,
    /// Keep a fixed allowance until both media groups have arrived.
    pub arriving: bool,
    /// How many earlier searches stand as cards.
    pub past: usize,
    /// How many more are listed over those.
    pub listed: usize,
}

/// Rows of pictures that all fill `width`, as near as they can to `wish`
/// high, in order. Returns each picture's place from the top left.
pub fn mosaic(ratios: &[f32], width: f32, wish: f32) -> Vec<Rect> {
    let ratios: Vec<f32> = ratios
        .iter()
        .map(|r| if r.is_finite() { r.clamp(0.6, 2.4) } else { 1. })
        .collect();
    let height = |row: &[f32]| {
        let seams = SEAM * row.len().saturating_sub(1) as f32;
        (width - seams) / row.iter().sum::<f32>()
    };
    // The cheapest way to break the first n into rows.
    let mut best = vec![(0f32, 0usize)];
    for end in 1..=ratios.len() {
        let choice = (end.saturating_sub(5)..end)
            .map(|start| {
                let h = height(&ratios[start..end]);
                let off = (h / wish).ln();
                (best[start].0 + off * off, start)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        best.push(choice.unwrap_or_default());
    }
    let mut breaks = Vec::new();
    let mut at = ratios.len();
    while at > 0 {
        breaks.push((best[at].1, at));
        at = best[at].1;
    }
    let mut out = Vec::with_capacity(ratios.len());
    let mut y = 0.;
    for (start, end) in breaks.into_iter().rev() {
        let row = &ratios[start..end];
        // Limit the height without giving the last picture all the excess width.
        let fit = height(row);
        let h = fit.min(wish * if ratios.len() > 1 { 2. } else { 1.7 });
        let mut x = 0.;
        for (i, ratio) in row.iter().enumerate() {
            let w = if i + 1 == row.len() {
                width - x
            } else {
                fit * ratio
            };
            out.push(Rect::new(x, y, w, h));
            x += w + SEAM;
        }
        y += h + SEAM;
    }
    out
}

fn cells(body: &Body, width: f32) -> Vec<Rect> {
    match body {
        Body::Rows(heights) => {
            let mut y = 0.;
            heights
                .iter()
                .map(|h| {
                    let r = Rect::new(0., y, width, *h);
                    y += h + CELL_GAP;
                    r
                })
                .collect()
        }
        Body::Mosaic { ratios, wish } => mosaic(ratios, width, *wish),
        Body::Tiles {
            across,
            height,
            count,
        } => {
            let across = (*across).max(1);
            let gap = CELL_GAP;
            let w = (width - gap * (across - 1) as f32) / across as f32;
            (0..*count)
                .map(|i| {
                    let (column, row) = ((i % across) as f32, (i / across) as f32);
                    Rect::new(column * (w + gap), row * (height + gap), w, *height)
                })
                .collect()
        }
    }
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

/// How much of a column an arm takes, with the room after it.
pub fn arm_height(arm: &Arm) -> f32 {
    let cells = cells(&arm.body, COLUMN);
    let mut end = cells.iter().map(|r| r.end().y).fold(0., f32::max);
    if arm.more {
        end += MORE + if cells.is_empty() { 0. } else { CELL_GAP };
    }
    HEAD + UNDER + end + APART
}

pub fn column_width(compact: bool, narrow: bool) -> f32 {
    let spare = if compact { SUBJECT - QUESTION } else { 0. };
    COLUMN + spare / if narrow { 1. } else { 2. }
}

pub fn search_map(plan: &SearchPlan) -> SearchMap {
    let width = if plan.compact { QUESTION } else { SUBJECT };
    let column = column_width(plan.compact, plan.narrow);
    let flanked = plan.centered && !plan.narrow && !plan.arms.iter().any(|a| a.wide);
    let offset = if flanked { column + GUTTER } else { 0. };
    let subject = Rect::new(offset, 0., width, plan.subject);
    let indent = 26.;
    let needs =
        (plan.needs > 0.).then(|| Rect::new(offset, subject.end().y + CELL_GAP, width, plan.needs));
    let above = needs.unwrap_or(subject).end().y;
    let top = above + UNDER;
    let across = if plan.parts > 3 { 2 } else { 1 };
    let wide = (width - indent) / across as f32;
    let parts: Vec<Rect> = (0..plan.parts)
        .map(|i| {
            let account = plan.local > 0 && i >= plan.local;
            let index = if account { i + plan.local % across } else { i };
            let (x, y) = ((index % across) as f32, (index / across) as f32);
            let gap = if across > 1 { CELL_GAP } else { 0. };
            Rect::new(
                offset + indent + x * wide,
                top + y * plan.part + if account { UNDER } else { 0. },
                wide - gap,
                plan.part,
            )
        })
        .collect();
    let stem = parts.last().map(|last| {
        let x = offset + indent / 2.;
        (Point::new(x, above), Point::new(x, last.center().y))
    });
    // A compact gallery can also use the space beneath the subject.
    let mut below = parts.last().map_or(above, |r| r.end().y) + APART;
    let first = subject.end().x + GUTTER;
    let second = first + column + GUTTER;
    // Where every cable leaves the subject: level with the first heading.
    let level = HEAD / 2.;
    let rail = -RAIL;
    let mut ends = [0f32; 2];
    // Cables to the second column pass over what is in their way: the first
    // arms, or the last one that takes both columns.
    let mut pass = rail;
    let mut arms = Vec::with_capacity(plan.arms.len());
    for (index, arm) in plan.arms.iter().enumerate() {
        let wide = arm.wide && !plan.narrow;
        let gallery = !plan.compact
            && !arm.wide
            && matches!(arm.body, Body::Mosaic { .. } | Body::Tiles { .. })
            && arm.media;
        let far = arm.far && !plan.narrow && !wide;
        let under = gallery && below <= ends[usize::from(far)];
        let y = if under {
            below
        } else if wide {
            ends[0].max(ends[1])
        } else {
            ends[usize::from(far)]
        };
        let x = if under {
            subject.end().x - COLUMN
        } else if far && flanked {
            0.
        } else if far {
            second
        } else {
            first
        };
        let width = if wide { column * 2. + GUTTER } else { column };
        let from = Point::new(x, y + HEAD + UNDER);
        let mut cells: Vec<Rect> = cells(&arm.body, width)
            .into_iter()
            .map(|r| r.translated(from))
            .collect();
        let mut more = arm.more;
        if let Some(bottom) = plan.bottom {
            // Reserve a single line for each following collapsed group.
            let following = if plan.arriving {
                2
            } else {
                plan.arms[index + 1..]
                    .iter()
                    .filter(|next| !under && (plan.narrow || next.far == far || next.wide))
                    .count()
            };
            let limit = bottom - following as f32 * (CELL_GAP + MORE);
            let room = if more { CELL_GAP + MORE } else { 0. };
            if cells.last().is_some_and(|r| r.end().y + room > limit) {
                more = true;
                // All cells in a mosaic row share the same lower edge.
                cells.retain(|r| r.end().y + CELL_GAP + MORE <= limit);
            }
        }
        // A folded group is a continuation of the column, without a
        // second heading or a cable of its own.
        if cells.is_empty() && more {
            // A whole group can fit as a single link, even when its first
            // picture is too tall. Keep the same More target for keyboard use.
            let link_y = below - APART + CELL_GAP;
            if arm.media && plan.bottom.is_some_and(|end| link_y + MORE <= end) {
                let line = Rect::new(
                    offset + indent,
                    link_y,
                    width.min(subject.size.x - indent),
                    MORE,
                );
                let stem_x = offset + indent / 2.;
                let cable = vec![
                    Point::new(stem_x, above),
                    Point::new(stem_x, line.center().y),
                    Point::new(line.origin.x - OFF, line.center().y),
                ];
                below = line.end().y + APART;
                arms.push(ArmPlace {
                    head: line,
                    cells,
                    more: Some(line),
                    cable,
                });
                continue;
            }
            let at = if y > 0. { y - APART + CELL_GAP } else { y };
            let line = Rect::new(x, at, width, MORE);
            arms.push(ArmPlace {
                head: line,
                cells,
                more: Some(line),
                cable: Vec::new(),
            });
            let next = line.end().y + APART;
            if under {
                below = next;
            } else if wide {
                ends = [next; 2];
            } else {
                ends[usize::from(far)] = next;
            }
            continue;
        }
        let mut end = cells.iter().map(|r| r.end().y).fold(from.y, f32::max);
        let more = more.then(|| {
            let gap = if cells.is_empty() { 0. } else { CELL_GAP };
            let r = Rect::new(x, end + gap, width, MORE);
            end = r.end().y;
            r
        });
        let at = y + level;
        let trunk = subject.end().x + GUTTER / 2.;
        let mut cable = vec![Point::new(subject.end().x, level)];
        if under {
            let stem_x = offset + indent / 2.;
            cable = vec![Point::new(stem_x, above), Point::new(stem_x, at)];
        } else if far && flanked {
            let elbow = offset - GUTTER / 2.;
            cable = vec![Point::new(offset, level)];
            if at != level {
                cable.extend([Point::new(elbow, level), Point::new(elbow, at)]);
            }
        } else if far {
            let over = second - GUTTER / 2.;
            cable.extend([
                Point::new(trunk, level),
                Point::new(trunk, pass),
                Point::new(over, pass),
                Point::new(over, at),
            ]);
        } else if at != level {
            cable.extend([Point::new(trunk, level), Point::new(trunk, at)]);
        }
        cable.push(Point::new(
            if flanked && far && !under {
                x + width + OFF
            } else {
                x - OFF
            },
            at,
        ));
        arms.push(ArmPlace {
            head: Rect::new(x, y, width, HEAD),
            cells,
            more,
            cable,
        });
        if under {
            below = end + APART;
        } else {
            ends[usize::from(far)] = end + APART;
        }
        if wide {
            ends = [end + APART; 2];
            pass = end + OFF;
        }
    }
    // Newest first along the row, each tied to the one that came after it.
    let row = -(RAIL + PAST_OVER + PAST.y);
    let step = PAST.x + PAST_GAP;
    let down = offset + indent / 2. + CELL_GAP;
    let mut past: Vec<(Rect, Vec<Point>)> = (0..plan.past)
        .map(|i| {
            let r = Rect::new(i as f32 * step, row, PAST.x, PAST.y);
            let cable = if i == 0 {
                let start = indent / 2. + CELL_GAP;
                vec![
                    Point::new(start, r.end().y),
                    Point::new(start, rail),
                    Point::new(down, rail),
                    Point::new(down, 0.),
                ]
            } else {
                let y = r.center().y;
                vec![
                    Point::new(r.origin.x, y),
                    Point::new(r.origin.x - PAST_GAP, y),
                ]
            };
            (r, cable)
        })
        .collect();
    let across = plan.past.max(1);
    past.extend((0..plan.listed).map(|i| {
        let up = (i / across + 1) as f32 * (PAST.y + CELL_GAP);
        let r = Rect::new((i % across) as f32 * step, row - up, PAST.x, PAST.y);
        (r, Vec::new())
    }));
    SearchMap {
        subject,
        needs,
        parts,
        stem,
        arms,
        past,
    }
}

impl SearchMap {
    /// Extend one column in place. Neighbours covered by the extra rows
    /// lose their hit targets until the column is folded again.
    pub fn expand(&mut self, index: usize, body: &Body) {
        let Some(arm) = self.arms.get_mut(index) else {
            return;
        };
        let width = arm.head.size.x;
        let from = arm.head.origin + Point::new(0., HEAD + UNDER);
        arm.cells = cells(body, width)
            .into_iter()
            .map(|r| r.translated(from))
            .collect();
        arm.more = Some(Rect::new(arm.head.origin.x, arm.head.origin.y, width, MORE));
        let area = arm.bounds();
        for (i, other) in self.arms.iter_mut().enumerate() {
            if i != index && area.overlaps(other.bounds()) {
                other.cells.clear();
                other.more = None;
                other.cable.clear();
                other.head = Rect::default();
            }
        }
    }

    /// Everything but the earlier searches.
    pub fn bounds(&self) -> Rect {
        let top = Rect::new(0., -RAIL, SUBJECT, RAIL);
        self.parts
            .iter()
            .copied()
            .chain(self.needs)
            .chain(self.arms.iter().map(ArmPlace::bounds))
            .fold(self.subject.union(top), Rect::union)
    }

    pub fn rect(&self, spot: Spot) -> Option<Rect> {
        match spot {
            Spot::Subject => Some(self.subject),
            Spot::Part(i) => self.parts.get(i).copied(),
            Spot::Cell(arm, i) => self.arms.get(arm)?.cells.get(i).copied(),
            Spot::More(arm) => self.arms.get(arm)?.more,
            Spot::Past(i) => self.past.get(i).map(|(r, _)| *r),
        }
    }

    fn spots(&self) -> impl Iterator<Item = (Spot, Rect)> + '_ {
        let arms = self.arms.iter().enumerate().flat_map(|(a, arm)| {
            let cells = arm.cells.iter().enumerate();
            cells
                .map(move |(i, r)| (Spot::Cell(a, i), *r))
                .chain(arm.more.map(|r| (Spot::More(a), r)))
        });
        let parts = self.parts.iter().enumerate();
        let past = self.past.iter().enumerate();
        std::iter::once((Spot::Subject, self.subject))
            .chain(parts.map(|(i, r)| (Spot::Part(i), *r)))
            .chain(past.map(|(i, (r, _))| (Spot::Past(i), *r)))
            .chain(arms)
    }

    /// What an arrow key leads to: the nearest thing that way, along the
    /// cables. Nothing that way stays where it is.
    pub fn next(&self, from: Spot, way: Way) -> Spot {
        let Some(at) = self.rect(from) else {
            return Spot::Subject;
        };
        let (a, b) = (at.center(), at);
        // Sideways from the subject goes to the start of what is there.
        let level = match (from, way) {
            (Spot::Subject, Way::Right | Way::Left) => HEAD,
            (_, Way::Right | Way::Left) if at.size.y > 120. => at.origin.y + HEAD,
            _ => a.y,
        };
        let reach = |r: Rect| {
            let (gap, aside) = match way {
                Way::Right => (
                    r.origin.x - b.end().x,
                    level.clamp(r.origin.y, r.end().y) - level,
                ),
                Way::Left => (
                    b.origin.x - r.end().x,
                    level.clamp(r.origin.y, r.end().y) - level,
                ),
                Way::Down => (
                    r.origin.y - b.end().y,
                    a.x.clamp(r.origin.x, r.end().x) - a.x,
                ),
                Way::Up => (
                    b.origin.y - r.end().y,
                    a.x.clamp(r.origin.x, r.end().x) - a.x,
                ),
            };
            // Up and down stay in their column.
            let strays = matches!(way, Way::Up | Way::Down) && aside.abs() > GUTTER / 2.;
            (gap > -1. && !strays).then(|| gap + aside.abs() * 2.)
        };
        self.spots()
            .filter(|(spot, _)| *spot != from)
            .filter_map(|(spot, r)| Some((spot, reach(r)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(from, |(spot, _)| spot)
    }
}

/// One thing on the map that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Subject,
    Part(usize),
    Cell(usize, usize),
    More(usize),
    Past(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// Reserve the media column even before it arrives. Additional pages
/// descend from the clicked row, never above the map.
pub fn beside(map: Rect, row: Rect, taken: &[Rect]) -> Rect {
    let edge = map
        .end()
        .x
        .max(map.origin.x + SUBJECT + 2. * (COLUMN + GUTTER));
    let mut page = Rect::new(edge + GUTTER, row.origin.y.max(map.origin.y), 760., 540.);
    let mut obstacles: Vec<_> = taken
        .iter()
        .filter(|r| r.end().x + CELL_GAP > page.origin.x && r.origin.x - CELL_GAP < page.end().x)
        .collect();
    obstacles.sort_unstable_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    for r in obstacles {
        if page.end().y + CELL_GAP <= r.origin.y {
            break;
        }
        page.origin.y = page.origin.y.max(r.end().y + CELL_GAP);
    }
    page
}
