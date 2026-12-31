//! The few names worth writing on a view: waters, towns, quarters and parks,
//! and the largest streets, each where it is long and straight enough to carry
//! its name.

use std::collections::BTreeMap;

use crate::{
    frame::{At, Frame},
    mvt::{Feature, Layer, Shape, Tile},
    paint::within,
    Name, NameKind,
};

const MOST: usize = 10;
const MOST_STREETS: usize = 4;
const MOST_PARKS: usize = 3;
const MOST_QUARTERS: usize = 4;
/// No name stands closer to another than this, in points.
const APART: f32 = 70.0;
/// Nor closer to the sides and to the top and bottom.
const SIDE: f32 = 32.0;
const TOP: f32 = 14.0;
/// What a letter takes of a street's length, and the room at its ends.
const LETTER: f32 = 6.5;
const ENDS: f32 = 12.0;
/// How far a street may bend away from a straight line under its name.
const BEND: f32 = 3.5;
/// Nothing is written over a street's name closer than this.
const BESIDE: f32 = 24.0;
/// The most points of one street that are looked at.
const MAX_LINE: usize = 400;
/// A park is named where it takes this many square points.
const PARK_ROOM: f32 = 1500.0;

type Point = (f32, f32);

struct Candidate {
    /// Lower is more important: its sort, then its rank, then how far it is
    /// from the middle of the view.
    weight: (u8, i64, i32),
    name: Name,
    /// Half the length of a street's name, along its angle; else nothing.
    half: f32,
}

struct View<'a> {
    frame: &'a Frame,
    tiles: &'a [(At, Tile)],
}

impl View<'_> {
    fn point(&self, at: At, point: Point) -> Point {
        let across = f64::from(1u32 << at.z);
        self.frame.point(
            (at.column as f64 + f64::from(point.0)) / across,
            (at.y as f64 + f64::from(point.1)) / across,
        )
    }

    fn inside(&self, at: Point) -> bool {
        (SIDE..=self.frame.wide() - SIDE).contains(&at.0)
            && (TOP..=self.frame.high() - TOP).contains(&at.1)
    }

    fn candidate(
        &self,
        sort: u8,
        rank: i64,
        text: &str,
        at: Point,
        kind: NameKind,
    ) -> Option<Candidate> {
        // A sea between two languages is named in both; one is enough.
        let text = text.split(" / ").next().unwrap_or_default();
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let text = text.trim();
        if text.is_empty() || !self.inside(at) {
            return None;
        }
        let off = (at.0 - self.frame.wide() / 2.0).hypot(at.1 - self.frame.high() / 2.0);
        Some(Candidate {
            weight: (sort, rank, off as i32),
            name: Name {
                text: text.to_owned(),
                at,
                kind,
                angle: 0.0,
            },
            half: 0.0,
        })
    }
}

/// What hangs over a tile's edge is the next tile's to name.
fn own(point: &&Point) -> bool {
    (0.0..1.0).contains(&point.0) && (0.0..1.0).contains(&point.1)
}

pub(crate) fn pick(frame: &Frame, tiles: &[(At, Tile)]) -> Vec<Name> {
    let view = View { frame, tiles };
    let mut points = places(&view);
    points.extend(waters(&view));
    points.extend(parks(&view));
    let order = |a: &Candidate, b: &Candidate| {
        a.weight
            .cmp(&b.weight)
            .then_with(|| a.name.text.cmp(&b.name.text))
    };
    points.sort_by(order);
    let mut streets = streets(&view);
    streets.sort_by(order);

    // Room is kept for the streets; what they do not take goes back.
    let mut chosen: Vec<Candidate> = Vec::new();
    let kept = if streets.is_empty() {
        MOST
    } else {
        MOST - MOST_STREETS
    };
    let mut later = Vec::new();
    for candidate in points {
        if chosen.len() < kept {
            add(&mut chosen, candidate);
        } else {
            later.push(candidate);
        }
    }
    let mut named = 0;
    for street in streets {
        if named < MOST_STREETS && chosen.len() < MOST && add(&mut chosen, street) {
            named += 1;
        }
    }
    for candidate in later {
        if chosen.len() < MOST {
            add(&mut chosen, candidate);
        }
    }
    chosen.into_iter().map(|c| c.name).collect()
}

/// Takes the candidate if it stands clear of everything already taken.
fn add(chosen: &mut Vec<Candidate>, candidate: Candidate) -> bool {
    let kind = candidate.name.kind;
    let most = match kind {
        NameKind::Park => MOST_PARKS,
        NameKind::Quarter => MOST_QUARTERS,
        _ => MOST,
    };
    if chosen.iter().filter(|c| c.name.kind == kind).count() >= most {
        return false;
    }
    let clear = chosen.iter().all(|other| {
        let (a, b) = (other.name.at, candidate.name.at);
        other.name.text != candidate.name.text
            && (a.0 - b.0).hypot(a.1 - b.1) >= APART
            && beside(other, b) >= BESIDE
            && beside(&candidate, a) >= BESIDE
    });
    if clear {
        chosen.push(candidate);
    }
    clear
}

/// How far a point is from the line a name is written on.
fn beside(of: &Candidate, point: Point) -> f32 {
    let (sin, cos) = of.name.angle.to_radians().sin_cos();
    let off = (point.0 - of.name.at.0, point.1 - of.name.at.1);
    let along = (off.0 * cos + off.1 * sin).clamp(-of.half, of.half);
    (off.0 - along * cos).hypot(off.1 - along * sin)
}

fn places(view: &View<'_>) -> Vec<Candidate> {
    let zoom = view.frame.zoom();
    let mut found = Vec::new();
    for (at, tile) in view.tiles {
        for place in tile.of(Layer::Place) {
            let (sort, kind) = match place.class.as_str() {
                "city" => (2, NameKind::Town),
                "town" if zoom >= 8.0 => (3, NameKind::Town),
                "village" if zoom >= 11.0 => (6, NameKind::Town),
                "suburb" if zoom >= 11.0 => (4, NameKind::Quarter),
                "quarter" if zoom >= 13.0 => (4, NameKind::Quarter),
                "neighbourhood" if zoom >= 13.0 => (5, NameKind::Quarter),
                _ => continue,
            };
            for point in place.parts.iter().flatten().filter(own) {
                let point = view.point(*at, *point);
                found.extend(view.candidate(sort, place.rank, &place.name, point, kind));
            }
        }
    }
    found
}

fn waters(view: &View<'_>) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (at, tile) in view.tiles {
        for water in tile.of(Layer::WaterName) {
            let large = matches!(water.class.as_str(), "ocean" | "sea" | "bay" | "strait");
            // A lake large enough to have its name along a line.
            let lake = water.class == "lake" && water.shape == Shape::Line;
            if large || lake {
                for part in &water.parts {
                    if let Some(point) = part.get(part.len() / 2).filter(own) {
                        let point = view.point(*at, *point);
                        let name = &water.name;
                        found.extend(view.candidate(1, water.rank, name, point, NameKind::Water));
                    }
                }
            }
        }
        if view.frame.zoom() >= 9.0 {
            for river in tile.of(Layer::Waterway) {
                if river.class == "river" {
                    for point in river.parts.iter().flatten().filter(own) {
                        let point = view.point(*at, *point);
                        let name = &river.name;
                        found.extend(view.candidate(1, 0, name, point, NameKind::Water));
                    }
                }
            }
        }
    }
    found
}

/// National parks from far off, and in a town the parks large enough on the
/// picture to be worth a name.
fn parks(view: &View<'_>) -> Vec<Candidate> {
    let zoom = view.frame.zoom();
    let mut found = Vec::new();
    if (8.0..13.0).contains(&zoom) {
        for (at, tile) in view.tiles {
            for park in tile.of(Layer::Park) {
                let national = matches!(park.class.as_str(), "national_park" | "nature_reserve");
                if park.shape == Shape::Point && national {
                    for point in park.parts.iter().flatten().filter(own) {
                        let point = view.point(*at, *point);
                        let name = &park.name;
                        found.extend(view.candidate(4, park.rank, name, point, NameKind::Park));
                    }
                }
            }
        }
    }
    if zoom < 14.0 {
        return found;
    }
    // The painted greens, to know how large the park at a point is.
    let mut greens: Vec<Vec<Point>> = Vec::new();
    for (at, tile) in view.tiles {
        for green in tile.of(Layer::Landcover) {
            if green.shape == Shape::Polygon && matches!(green.class.as_str(), "grass" | "wood") {
                for ring in &green.parts {
                    greens.push(ring.iter().map(|&p| view.point(*at, p)).collect());
                }
            }
        }
    }
    for (at, tile) in view.tiles {
        for park in tile.of(Layer::Poi) {
            for point in park.parts.iter().flatten().filter(own) {
                let point = view.point(*at, *point);
                if !view.inside(point) {
                    continue;
                }
                let room = greens
                    .iter()
                    .filter(|ring| holds(ring, point))
                    .map(|ring| area(ring))
                    .fold(0.0f32, f32::max);
                if room >= PARK_ROOM {
                    let rank = -(room as i64);
                    found.extend(view.candidate(4, rank, &park.name, point, NameKind::Park));
                }
            }
        }
    }
    found
}

fn holds(ring: &[Point], point: Point) -> bool {
    let mut inside = false;
    let mut last = ring.last().copied().unwrap_or_default();
    for &next in ring {
        if (next.1 > point.1) != (last.1 > point.1) {
            let across = (last.0 - next.0) * (point.1 - next.1) / (last.1 - next.1) + next.0;
            inside ^= point.0 < across;
        }
        last = next;
    }
    inside
}

/// Of an outer ring; a hole, wound the other way, has none.
fn area(ring: &[Point]) -> f32 {
    let mut twice = 0.0;
    let mut last = ring.last().copied().unwrap_or_default();
    for &next in ring {
        twice += last.0 * next.1 - next.0 * last.1;
        last = next;
    }
    (twice / 2.0).max(0.0)
}

/// Lower is larger; None for what is not named.
fn size(street: &Feature, zoom: f32) -> Option<u8> {
    Some(match street.class.as_str() {
        "motorway" | "trunk" | "primary" => 0,
        "secondary" => 1,
        "tertiary" => 2,
        "minor" if zoom >= 15.0 => 3,
        "path" if zoom >= 15.0 && street.subclass == "pedestrian" => 3,
        _ => return None,
    })
}

fn streets(view: &View<'_>) -> Vec<Candidate> {
    let zoom = view.frame.zoom();
    if zoom < 13.0 {
        return Vec::new();
    }
    // The pieces of each street, over all tiles.
    let mut pieces: BTreeMap<&str, (u8, Vec<Vec<Point>>)> = BTreeMap::new();
    for (at, tile) in view.tiles {
        for street in tile.of(Layer::TransportationName) {
            let Some(size) = size(street, zoom) else {
                continue;
            };
            if street.name.is_empty() || street.shape != Shape::Line {
                continue;
            }
            let (best, lines) = pieces.entry(&street.name).or_insert((size, Vec::new()));
            *best = (*best).min(size);
            for line in &street.parts {
                for pair in line.windows(2) {
                    if let Some((from, to)) = within(pair[0], pair[1]) {
                        lines.push(vec![view.point(*at, from), view.point(*at, to)]);
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    for (name, (size, lines)) in pieces {
        let need = name.chars().count() as f32 * LETTER + ENDS;
        let straightest = joined(lines)
            .into_iter()
            .flat_map(|line| visible(view, &line))
            .filter_map(|line| straight(&line))
            .max_by(|a, b| length(a.0, a.1).total_cmp(&length(b.0, b.1)));
        let Some((from, to)) = straightest else {
            continue;
        };
        let room = length(from, to);
        if room < need {
            continue;
        }
        let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        let mut angle = (to.1 - from.1).atan2(to.0 - from.0).to_degrees();
        // Text reads from left to right.
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle <= -90.0 {
            angle += 180.0;
        }
        let rank = -(room as i64);
        if let Some(mut street) = view.candidate(size, rank, name, middle, NameKind::Street) {
            street.name.angle = angle;
            street.half = need / 2.0;
            found.push(street);
        }
    }
    found
}

fn length(from: Point, to: Point) -> f32 {
    (to.0 - from.0).hypot(to.1 - from.1)
}

/// Pieces that meet end to end, going on the same way, made into one line.
pub(crate) fn joined(mut pieces: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let way = |from: Point, to: Point| {
        let long = length(from, to).max(f32::EPSILON);
        ((to.0 - from.0) / long, (to.1 - from.1) / long)
    };
    pieces.truncate(MAX_LINE * 4);
    let mut lines = Vec::new();
    while let Some(mut line) = pieces.pop() {
        for _ in 0..2 {
            while line.len() < MAX_LINE {
                let [.., before, end] = line[..] else {
                    break;
                };
                let on = way(before, end);
                let next = pieces.iter().enumerate().find_map(|(at, piece)| {
                    let (first, last) = (*piece.first()?, *piece.last()?);
                    let (near, far) = if length(end, first) < 1.0 {
                        (first, last)
                    } else if length(end, last) < 1.0 {
                        (last, first)
                    } else {
                        return None;
                    };
                    let to = way(near, far);
                    (on.0 * to.0 + on.1 * to.1 > 0.8).then_some((at, far))
                });
                let Some((at, far)) = next else {
                    break;
                };
                pieces.swap_remove(at);
                line.push(far);
            }
            // Then the other way from the other end.
            line.reverse();
        }
        lines.push(line);
    }
    lines
}

/// The stretches of a line on which a name would be well inside the view.
fn visible(view: &View<'_>, line: &[Point]) -> Vec<Vec<Point>> {
    let (wide, high) = (
        view.frame.wide() - 2.0 * SIDE,
        view.frame.high() - 2.0 * TOP,
    );
    if wide <= 0.0 || high <= 0.0 {
        return Vec::new();
    }
    let unit = |p: Point| ((p.0 - SIDE) / wide, (p.1 - TOP) / high);
    let back = |p: Point| (p.0 * wide + SIDE, p.1 * high + TOP);
    let mut stretches: Vec<Vec<Point>> = Vec::new();
    let mut last = None;
    for pair in line.windows(2) {
        let Some((from, to)) = within(unit(pair[0]), unit(pair[1])) else {
            continue;
        };
        match stretches.last_mut() {
            Some(stretch) if last == Some(from) => stretch.push(back(to)),
            _ => stretches.push(vec![back(from), back(to)]),
        }
        last = Some(to);
    }
    stretches
}

/// The longest chord of the line that the line itself hardly leaves.
pub(crate) fn straight(line: &[Point]) -> Option<(Point, Point)> {
    let mut best: Option<(Point, Point)> = None;
    for (start, &from) in line.iter().enumerate() {
        for end in start + 1..line.len() {
            let to = line[end];
            let long = length(from, to).max(f32::EPSILON);
            let holds = line[start + 1..end].iter().all(|p| {
                let across = (p.0 - from.0) * (to.1 - from.1) - (p.1 - from.1) * (to.0 - from.0);
                (across / long).abs() <= BEND
            });
            if !holds {
                break;
            }
            if best.is_none_or(|(a, b)| long > length(a, b)) {
                best = Some((from, to));
            }
        }
    }
    best
}
