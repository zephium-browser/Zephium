//! The few names worth writing on a view, in the language of the place.

use crate::{
    frame::{At, Frame},
    mvt::{Layer, Shape, Tile},
    Name, NameKind,
};

const MOST: usize = 10;
/// No name stands closer to another than this, in points.
const APART: f32 = 70.0;
/// Nor closer to the sides and to the top and bottom.
const SIDE: f32 = 32.0;
const TOP: f32 = 14.0;

struct Candidate {
    /// Lower is more important: its sort, then its rank, then how far it is
    /// from the middle of the view.
    weight: (u8, i64, i32),
    name: Name,
}

pub(crate) fn pick(frame: &Frame, tiles: &[(At, Tile)]) -> Vec<Name> {
    let zoom = frame.zoom();
    let (wide, high) = (frame.wide(), frame.high());
    let mut found = Vec::new();
    let mut add = |sort: u8, rank: i64, text: &str, at: (f32, f32), kind: NameKind| {
        let inside = (SIDE..=wide - SIDE).contains(&at.0) && (TOP..=high - TOP).contains(&at.1);
        // A sea between two languages is named in both; one is enough.
        let text = text.split(" / ").next().unwrap_or_default().trim();
        if inside && !text.is_empty() {
            let off = (at.0 - wide / 2.0).hypot(at.1 - high / 2.0);
            found.push(Candidate {
                weight: (sort, rank, off as i32),
                name: Name {
                    text: text.chars().filter(|c| !c.is_control()).collect(),
                    at,
                    kind,
                },
            });
        }
    };
    for (at, tile) in tiles {
        let pixel = |point: (f32, f32)| {
            let across = f64::from(1u32 << at.z);
            frame.point(
                (at.column as f64 + f64::from(point.0)) / across,
                (at.y as f64 + f64::from(point.1)) / across,
            )
        };
        // What hangs over the tile's edge is the next tile's to name.
        let own = |p: &&(f32, f32)| (0.0..1.0).contains(&p.0) && (0.0..1.0).contains(&p.1);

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
                add(sort, place.rank, &place.name, pixel(*point), kind);
            }
        }
        for water in tile.of(Layer::WaterName) {
            let large = matches!(water.class.as_str(), "ocean" | "sea" | "bay" | "strait");
            // A lake large enough to have its name along a line.
            let lake = water.class == "lake" && water.shape == Shape::Line;
            if large || lake {
                for part in &water.parts {
                    if let Some(point) = part.get(part.len() / 2).filter(own) {
                        add(1, water.rank, &water.name, pixel(*point), NameKind::Water);
                    }
                }
            }
        }
        if zoom >= 9.0 {
            for river in tile.of(Layer::Waterway) {
                if river.class == "river" {
                    for point in river.parts.iter().flatten().filter(own) {
                        add(1, 0, &river.name, pixel(*point), NameKind::Water);
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| {
        a.weight
            .cmp(&b.weight)
            .then_with(|| a.name.text.cmp(&b.name.text))
    });
    let mut names: Vec<Name> = Vec::new();
    for Candidate { name, .. } in found {
        if names.len() == MOST {
            break;
        }
        let close = names.iter().any(|other| {
            other.text == name.text
                || (other.at.0 - name.at.0).hypot(other.at.1 - name.at.1) < APART
        });
        if !close {
            names.push(name);
        }
    }
    names
}
