//! Where the parts of a drawing stand and which way its lines go. Whoever
//! tells how something works says only what leads to what. What belongs
//! together stands in a lane of its own, and a line that goes back runs
//! between the lanes, never through a part.

pub type At = (f32, f32);

#[derive(Clone, Debug, Default)]
pub struct Box {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Box {
    pub fn has(&self, (x, y): At) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub points: Vec<At>,
    /// The middle of what is said on it, and how wide that may be.
    pub says: At,
    pub room: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Laid {
    pub parts: Vec<Box>,
    pub lines: Vec<Line>,
    /// Around what belongs together, each with the group it is of.
    pub groups: Vec<(usize, Box)>,
    pub wide: f32,
    pub high: f32,
}

pub struct Given<'a> {
    /// How high each part is.
    pub high: &'a [f32],
    /// From, to, and how wide what it says is.
    pub ways: &'a [(usize, usize, f32)],
    /// The group each part is in.
    pub group: &'a [Option<usize>],
    pub wide: f32,
}

const PART: (f32, f32) = (132., 184.);
const WAY: (f32, f32) = (52., 168.);
/// As much of a line is seen on either side of what is said on it.
const CLEAR: f32 = 12.;
/// Between two parts over each other.
const NEAR: f32 = 22.;
/// One line of several beside each other, and the room around them.
const TRACK: f32 = 24.;
const AROUND: f32 = 16.;
/// Around a group, and over it for its name.
const IN: f32 = 14.;
const NAME: f32 = 26.;

/// The lines that go back to something that comes before.
fn backs(count: usize, ways: &[(usize, usize, f32)]) -> Vec<bool> {
    let mut back = vec![false; ways.len()];
    let mut state = vec![0u8; count];
    // Without a call for each part, for what is told can be long.
    for root in 0..count {
        if state[root] != 0 {
            continue;
        }
        let mut stack = vec![(root, 0)];
        state[root] = 1;
        while let Some((at, next)) = stack.pop() {
            let Some(i) = (next..ways.len()).find(|i| ways[*i].0 == at) else {
                state[at] = 2;
                continue;
            };
            stack.push((at, i + 1));
            let to = ways[i].1;
            match state[to] {
                0 => {
                    state[to] = 1;
                    stack.push((to, 0));
                }
                1 => back[i] = true,
                _ => {}
            }
        }
    }
    back
}

/// The step each comes at: after everything that leads to it.
fn ranks(count: usize, ways: &[(usize, usize, f32)], back: &[bool]) -> Vec<usize> {
    let mut rank = vec![0; count];
    for _ in 0..count {
        let mut moved = false;
        for (i, (a, b, _)) in ways.iter().enumerate() {
            if !back[i] && rank[*b] <= rank[*a] {
                rank[*b] = rank[*a] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    rank
}

pub fn lay(given: &Given) -> Laid {
    let count = given.high.len();
    let ways: Vec<_> = given.ways.to_vec();
    if count == 0 {
        return Laid::default();
    }
    let back = backs(count, &ways);
    let mut rank = ranks(count, &ways, &back);
    // What is longer than the width goes on in a row below, from the left.
    let fits = (given.wide - 2. * IN + WAY.0) / (PART.0 + WAY.0);
    let fits = (fits.floor() as usize).max(2);
    let all = rank.iter().max().map_or(1, |r| r + 1);
    // Rows alike in length: seven are four and three, and not six and one.
    let long = all.div_ceil(all.div_ceil(fits));
    let row: Vec<usize> = rank.iter().map(|r| r / long).collect();
    rank.iter_mut().for_each(|r| *r %= long);
    let steps = all.min(long);

    // In each row a lane for each group and one for those in none, in the
    // order they come.
    let mut lanes: Vec<(usize, Option<usize>)> = vec![];
    let of: Vec<_> = row
        .iter()
        .copied()
        .zip(given.group.iter().copied())
        .collect();
    for lane in &of {
        if !lanes.contains(lane) {
            lanes.push(*lane);
        }
    }
    lanes.sort_by_key(|(row, _)| *row);
    let lane = of.iter().map(|l| lanes.iter().position(|is| is == l));
    let lane: Vec<usize> = lane.map(Option::unwrap_or_default).collect();

    // How wide a part and the way between two steps are.
    let mut said = vec![0f32; steps.max(2) - 1];
    for (i, (a, b, wide)) in ways.iter().enumerate() {
        // What is too long for any way is not said on it.
        let wide = Some(*wide + 30.).filter(|wide| *wide <= WAY.1);
        if !back[i] && row[*a] == row[*b] && rank[*b] == rank[*a] + 1 {
            said[rank[*a]] = said[rank[*a]].max(wide.unwrap_or_default());
        }
    }
    let inner = given.wide - 2. * IN;
    let gaps = said.iter().take(steps - 1).map(|s| s.clamp(WAY.0, WAY.1));
    let gaps: Vec<f32> = gaps.collect();
    // The parts come first where there is not room for all that is said.
    let least = WAY.0 * gaps.len() as f32;
    let more = gaps.iter().sum::<f32>() - least;
    let most = (inner - PART.0 * steps as f32 - least).max(0.);
    let part_of = if more > most { most / more } else { 1. };
    let gap = |gap: &f32| WAY.0 + (gap - WAY.0) * part_of;
    let gaps: Vec<f32> = gaps.iter().map(gap).collect();
    let part = ((inner - gaps.iter().sum::<f32>()) / steps as f32)
        .clamp(PART.0, PART.1)
        .floor();
    let mut x = vec![IN; steps];
    for i in 1..steps {
        x[i] = x[i - 1] + part + gaps[i - 1];
    }
    let wide = x[steps - 1] + part + IN;

    // What stands over each other in one lane, those that hang together near
    // each other.
    let mut cells: Vec<Vec<Vec<usize>>> = vec![vec![vec![]; steps]; lanes.len()];
    for i in 0..count {
        cells[lane[i]][rank[i]].push(i);
    }
    let mut order: Vec<f32> = vec![0.; count];
    for _ in 0..3 {
        for step in 0..steps {
            for row in &mut cells {
                let near = |i: usize| {
                    let other = ways.iter().filter_map(|(a, b, _)| match i {
                        _ if *b == i => Some(*a),
                        _ if *a == i => Some(*b),
                        _ => None,
                    });
                    let all: Vec<f32> = other.map(|o| order[o] + lane[o] as f32 * 10.).collect();
                    all.iter().sum::<f32>() / all.len().max(1) as f32
                };
                row[step].sort_by(|a, b| near(*a).total_cmp(&near(*b)));
                for (n, i) in row[step].iter().enumerate() {
                    order[*i] = n as f32;
                }
            }
        }
    }

    // Lines that do not go straight to the next step run in a channel: over
    // the first lane, between two, or under the last.
    let is_near = |i: usize| {
        let (a, b) = (ways[i].0, ways[i].1);
        !back[i] && row[a] == row[b] && rank[b] == rank[a] + 1
    };
    let mut tracks: Vec<Vec<(usize, usize)>> = vec![vec![]; lanes.len() + 1];
    let mut runs: Vec<Option<(usize, usize)>> = vec![None; ways.len()];
    let mut far: Vec<usize> = (0..ways.len()).filter(|i| !is_near(*i)).collect();
    let span = |i: usize| rank[ways[i].0].abs_diff(rank[ways[i].1]);
    far.sort_by_key(|i| span(*i));
    for i in far {
        let (a, b) = (lane[ways[i].0], lane[ways[i].1]);
        let channel = match a.cmp(&b) {
            std::cmp::Ordering::Equal if a == 0 && lanes.len() > 1 => 0,
            std::cmp::Ordering::Equal => a + 1,
            _ => a.min(b) + 1,
        };
        let (from, to) = (rank[ways[i].0], rank[ways[i].1]);
        let (from, to) = (from.min(to), from.max(to));
        let free = tracks[channel].iter().position(|(_, end)| *end < from);
        let track = free.unwrap_or(tracks[channel].len());
        match free {
            Some(t) => tracks[channel][t] = (from, to),
            None => tracks[channel].push((from, to)),
        }
        runs[i] = Some((channel, track));
    }
    let channel = |c: usize| match tracks[c].len() {
        0 if c == 0 || c == lanes.len() => 0.,
        0 => AROUND * 1.5,
        n => n as f32 * TRACK + AROUND,
    };

    let (right, left, over, under) = (0u8, 1u8, 2u8, 3u8);
    let mut ends = vec![(right, left); ways.len()];
    for (i, (a, b, _)) in ways.iter().enumerate() {
        if let Some((c, _)) = runs[i] {
            let side = |n: usize| if lane[n] >= c { over } else { under };
            ends[i] = (side(*a), side(*b));
        }
    }
    // Of those over each other, the one whose line goes down stands lowest.
    let leans = |n: usize| {
        let of = ways.iter().zip(&ends).flat_map(|((a, b, _), (from, to))| {
            [(*a == n).then_some(*from), (*b == n).then_some(*to)]
        });
        of.flatten()
            .map(|side| i8::from(side == under) - i8::from(side == over))
            .sum::<i8>()
            .signum()
    };
    for row in &mut cells {
        row.iter_mut()
            .for_each(|cell| cell.sort_by_key(|n| leans(*n)));
    }
    // One that still has another in its way leaves at its side.
    for (i, (a, b, _)) in ways.iter().enumerate() {
        let free = |n: usize, side: u8| {
            let cell = &cells[lane[n]][rank[n]];
            match side {
                2 => cell.first() == Some(&n),
                3 => cell.last() == Some(&n),
                _ => true,
            }
        };
        if !free(*a, ends[i].0) {
            ends[i].0 = right;
        }
        if !free(*b, ends[i].1) {
            ends[i].1 = left;
        }
    }

    let mut parts = vec![Box::default(); count];
    let mut groups: Vec<(usize, Box)> = vec![];
    let mut tops = vec![0.; lanes.len() + 1];
    let mut y = 0.;
    for (l, row) in cells.iter().enumerate() {
        tops[l] = y;
        y += channel(l);
        let is_group = lanes[l].1.is_some();
        let (above, below) = if is_group { (NAME, IN) } else { (0., 0.) };
        let stack = |cell: &Vec<usize>| {
            let high: f32 = cell.iter().map(|i| given.high[*i]).sum();
            high + NEAR * cell.len().saturating_sub(1) as f32
        };
        let high = row.iter().map(stack).fold(0., f32::max);
        for (step, cell) in row.iter().enumerate() {
            let mut at = y + above + (high - stack(cell)) / 2.;
            for i in cell {
                let h = given.high[*i];
                parts[*i] = Box {
                    x: x[step],
                    y: at,
                    w: part,
                    h,
                };
                at += h + NEAR;
            }
        }
        if let Some(g) = lanes[l].1 {
            let of: Vec<_> = row
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.is_empty())
                .map(|(s, _)| s)
                .collect();
            if let (Some(first), Some(last)) = (of.first(), of.last()) {
                let around = Box {
                    x: x[*first] - IN,
                    y,
                    w: x[*last] + part - x[*first] + 2. * IN,
                    h: above + high + below,
                };
                groups.push((g, around));
            }
        }
        y += above + high + below;
    }
    let last = lanes.len();
    tops[last] = y;
    let high = y + channel(last);

    // Several lines at one side of a part leave it apart from each other.
    let mut sides: std::collections::HashMap<(usize, u8), Vec<usize>> = Default::default();
    for (i, (a, b, _)) in ways.iter().enumerate() {
        sides.entry((*a, ends[i].0)).or_default().push(i * 2);
        sides.entry((*b, ends[i].1)).or_default().push(i * 2 + 1);
    }
    for ((_, side), list) in &mut sides {
        // The one that goes furthest up leaves furthest up.
        let other = |e: usize| {
            if e.is_multiple_of(2) {
                ways[e / 2].1
            } else {
                ways[e / 2].0
            }
        };
        let key = |e: usize| match *side <= left {
            true => parts[other(e)].y,
            false => parts[other(e)].x,
        };
        list.sort_by(|a, b| key(*a).total_cmp(&key(*b)));
    }
    let port = |n: usize, side: u8, end: usize| -> At {
        let list = &sides[&(n, side)];
        let at = list.iter().position(|e| *e == end).unwrap_or(0) as f32 + 1.;
        let of = list.len() as f32 + 1.;
        let b = &parts[n];
        match side {
            0 => (b.x + b.w, b.y + b.h * at / of),
            1 => (b.x, b.y + b.h * at / of),
            2 => (b.x + b.w * at / of, b.y),
            _ => (b.x + b.w * at / of, b.y + b.h),
        }
    };
    let mut turns = vec![0usize; steps];
    let lines = ways.iter().enumerate().map(|(i, (a, b, wide))| {
        let from = port(*a, ends[i].0, i * 2);
        let to = port(*b, ends[i].1, i * 2 + 1);
        match runs[i] {
            Some((c, track)) => {
                const ASIDE: f32 = 10.;
                let y = tops[c] + AROUND / 2. + (track as f32 + 0.5) * TRACK;
                let mut points = vec![from];
                let (mut out, mut home) = (from.0, to.0);
                if ends[i].0 == right {
                    out += ASIDE;
                    points.push((out, from.1));
                }
                if ends[i].1 == left {
                    home -= ASIDE;
                }
                points.extend([(out, y), (home, y)]);
                if ends[i].1 == left {
                    points.push((home, to.1));
                }
                points.push(to);
                Line {
                    points,
                    says: ((out + home) / 2., y),
                    room: (out - home).abs() - 2. * CLEAR,
                }
            }
            None if (from.1 - to.1).abs() < 1. => Line {
                points: vec![from, to],
                says: ((from.0 + to.0) / 2., from.1),
                room: to.0 - from.0 - 2. * CLEAR,
            },
            None => {
                // Each turns at a place of its own, near where it leaves.
                let n = turns[rank[*a]];
                turns[rank[*a]] += 1;
                let gap = to.0 - from.0;
                let turn = from.0 + (12. + 9. * n as f32).min(gap / 2.);
                let room = to.0 - turn;
                let says = (turn + room / 2.)
                    .max(turn + wide / 2. + 4.)
                    .min(to.0 - wide / 2. - 6.);
                Line {
                    points: vec![from, (turn, from.1), (turn, to.1), to],
                    says: (says, to.1),
                    room: room - CLEAR,
                }
            }
        }
    });
    let lines = lines.collect();
    Laid {
        parts,
        lines,
        groups,
        wide,
        high,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crosses(line: &Line, b: &Box) -> bool {
        line.points.windows(2).any(|two| {
            let (ax, bx) = (two[0].0.min(two[1].0), two[0].0.max(two[1].0));
            let (ay, by) = (two[0].1.min(two[1].1), two[0].1.max(two[1].1));
            bx > b.x + 1. && ax < b.x + b.w - 1. && by > b.y + 1. && ay < b.y + b.h - 1.
        })
    }

    #[test]
    fn a_loop_through_two_lanes_leaves_every_part_free() {
        // Someone asks, it is set up, goes out, is checked, done, and round again.
        let ways = [
            (0, 1, 40.),
            (1, 2, 60.),
            (2, 3, 50.),
            (3, 4, 70.),
            (4, 1, 60.),
            (3, 5, 40.),
        ];
        let group = [None, Some(0), None, Some(0), None, None];
        let high = [48.; 6];
        let laid = lay(&Given {
            high: &high,
            ways: &ways,
            group: &group,
            wide: 1100.,
        });
        assert!(laid.wide <= 1100.);
        for (i, line) in laid.lines.iter().enumerate() {
            for (n, part) in laid.parts.iter().enumerate() {
                let own = ways[i].0 == n || ways[i].1 == n;
                assert!(
                    own || !crosses(line, part),
                    "{i} runs through {n}: {line:?} {part:?}"
                );
            }
        }
        let group = laid.groups[0].1.clone();
        for n in [0, 2, 4, 5] {
            let p = &laid.parts[n];
            let apart = p.y + p.h <= group.y
                || p.y >= group.y + group.h
                || p.x + p.w <= group.x
                || p.x >= group.x + group.w;
            assert!(apart, "{n} stands in a group it is not of");
        }
    }

    #[test]
    fn those_over_each_other_leave_beside_each_other() {
        // Three come of one, and each of them leads back to the start.
        let ways = [
            (0, 1, 0.),
            (1, 2, 0.),
            (1, 3, 0.),
            (1, 4, 0.),
            (2, 0, 0.),
            (3, 0, 0.),
            (4, 0, 0.),
        ];
        let laid = lay(&Given {
            high: &[48.; 5],
            ways: &ways,
            group: &[None; 5],
            wide: 900.,
        });
        for (i, line) in laid.lines.iter().enumerate() {
            for (n, part) in laid.parts.iter().enumerate() {
                let own = ways[i].0 == n || ways[i].1 == n;
                assert!(own || !crosses(line, part), "{i} through {n}");
            }
        }
    }

    #[test]
    fn a_long_way_goes_on_below_and_stays_within_its_width() {
        let ways: Vec<_> = (0..6).map(|n| (n, n + 1, 240.)).collect();
        let laid = lay(&Given {
            high: &[64.; 7],
            ways: &ways,
            group: &[None, None, Some(0), Some(0), Some(0), None, None],
            wide: 1040.,
        });
        assert!(laid.wide <= 1040., "{}", laid.wide);
        assert!(laid.parts[4].y > laid.parts[3].y && laid.parts[4].x < laid.parts[3].x);
        // The group goes on there too, so it stands in both rows.
        assert_eq!(laid.groups.len(), 2);
        for (i, line) in laid.lines.iter().enumerate() {
            for (n, part) in laid.parts.iter().enumerate() {
                let own = ways[i].0 == n || ways[i].1 == n;
                assert!(own || !crosses(line, part), "{i} through {n}");
            }
        }
    }

    #[test]
    fn whatever_is_told_ends() {
        let none = lay(&Given {
            high: &[],
            ways: &[],
            group: &[],
            wide: 500.,
        });
        assert_eq!(none.high, 0.);
        let round = [(0, 1, 0.), (1, 0, 0.), (0, 0, 0.)];
        let laid = lay(&Given {
            high: &[40., 40.],
            ways: &round,
            group: &[None, None],
            wide: 300.,
        });
        assert_eq!(laid.parts.len(), 2);
        assert!(laid.high.is_finite());
    }
}
