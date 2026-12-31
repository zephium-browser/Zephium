//! Which part of the world is on how many points, in Web Mercator.

use std::f64::consts::PI;

const EQUATOR_METRES: f64 = 40_075_016.7;
/// The closest a view comes: its shorter side is never less than this.
const LEAST_METRES: f64 = 1200.0;
/// The farthest it goes, counted in tiles of 512 points: countries whole.
const WIDEST_ZOOM: f64 = 3.0;
const MAX_LAT: f64 = 85.0511;
const MAX_TILE_ZOOM: u8 = 14;
const MAX_TILES: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

/// One tile of the pyramid. `column` may lie outside the world where a view
/// crosses the date line; [`At::x`] is the one that is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct At {
    pub z: u8,
    pub column: i64,
    pub y: i64,
}

impl At {
    pub fn x(self) -> i64 {
        self.column.rem_euclid(1 << self.z)
    }
}

/// A view of the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The middle of the view, the whole world being one by one.
    x: f64,
    y: f64,
    /// How much of the world's width one point covers.
    per: f64,
    wide: f32,
    high: f32,
}

impl Frame {
    /// The closest view that has all of these places, each as latitude and
    /// longitude, with `edge` points to spare on every side.
    pub fn around(points: &[(f64, f64)], wide: f32, high: f32, edge: f32) -> Self {
        Self::with_edges(points, wide, high, [edge; 4])
    }

    /// The same with room kept on each side for what will lie over the map:
    /// points to spare at the top, right, bottom and left.
    pub fn with_edges(points: &[(f64, f64)], wide: f32, high: f32, edges: [f32; 4]) -> Self {
        let size = |v: f32| {
            if v.is_finite() {
                v.clamp(16.0, 4096.0)
            } else {
                16.0
            }
        };
        let (wide, high) = (size(wide), size(high));
        let [top, right, bottom, left] = edges.map(|edge| f64::from(edge.max(0.0)).min(8192.0));
        // At least a fifth of each side is left for the places; edges that ask
        // for more give way in their own proportion.
        let room = |side: f32, before: f64, after: f64| {
            let side = f64::from(side);
            let give = (side * 0.8 / (before + after)).min(1.0);
            let (before, after) = (before * give, after * give);
            (side - before - after, (before - after) / 2.0)
        };
        let (inner_wide, off_x) = room(wide, left, right);
        let (inner_high, off_y) = room(high, top, bottom);

        let mut first = None;
        let (mut west, mut east, mut north, mut south) = (0.0f64, 0.0f64, 1.0f64, 0.0f64);
        for &(lat, lon) in points {
            if !(lat.is_finite() && lon.is_finite()) {
                continue;
            }
            let (x, y) = project(lat, lon);
            let start = *first.get_or_insert(x);
            let mut off = x - start;
            off -= off.round();
            (west, east) = (west.min(off), east.max(off));
            (north, south) = (north.min(y), south.max(y));
        }
        let (x, y) = match first {
            Some(start) => (start + (west + east) / 2.0, (north + south) / 2.0),
            None => (0.5, 0.5),
        };
        let fits = if first.is_some() {
            ((east - west) / inner_wide).max((south - north) / inner_high)
        } else {
            1.0
        };
        let round_there = EQUATOR_METRES * latitude(y).to_radians().cos();
        let closest = LEAST_METRES / round_there / f64::from(wide.min(high));
        let farthest = 1.0 / (512.0 * WIDEST_ZOOM.exp2());
        let per = fits.min(farthest).max(closest);
        let half = (f64::from(high) * per / 2.0).min(0.5);
        Self {
            // The places stand in the middle of the room left to them.
            x: (x - off_x * per).rem_euclid(1.0),
            y: (y - off_y * per).clamp(half, 1.0 - half),
            per,
            wide,
            high,
        }
    }

    pub fn wide(&self) -> f32 {
        self.wide
    }

    pub fn high(&self) -> f32 {
        self.high
    }

    /// Where a latitude and longitude falls, in points from the top left.
    pub fn place(&self, at: (f64, f64)) -> (f32, f32) {
        let (x, y) = project(at.0, at.1);
        let mut off = x - self.x;
        off -= off.round();
        self.point(self.x + off, y)
    }

    pub fn bounds(&self) -> Bounds {
        let (wide, high) = (
            f64::from(self.wide) * self.per / 2.0,
            f64::from(self.high) * self.per / 2.0,
        );
        let longitude = |x: f64| x.rem_euclid(1.0) * 360.0 - 180.0;
        Bounds {
            south: latitude(self.y + high),
            west: longitude(self.x - wide),
            north: latitude(self.y - high),
            east: longitude(self.x + wide),
        }
    }

    /// Where a point of the world, not wrapped, falls in the view.
    pub(crate) fn point(&self, x: f64, y: f64) -> (f32, f32) {
        (
            ((x - self.x) / self.per + f64::from(self.wide) / 2.0) as f32,
            ((y - self.y) / self.per + f64::from(self.high) / 2.0) as f32,
        )
    }

    /// How much ground one point covers in the middle of the view.
    pub(crate) fn metres_per_point(&self) -> f32 {
        (self.per * EQUATOR_METRES * latitude(self.y).to_radians().cos()) as f32
    }

    /// The zoom as web maps count it, in tiles of 256 points.
    pub(crate) fn zoom(&self) -> f32 {
        (1.0 / (256.0 * self.per)).log2() as f32
    }

    /// The tiles that cover the view: nine at most.
    pub(crate) fn tiles(&self) -> Vec<At> {
        // In a town the finer tiles are taken sooner: only they know the
        // quarters' names.
        let level = (1.0 / (512.0 * self.per)).log2();
        let near = if level >= 12.0 {
            level.ceil()
        } else {
            level.round()
        };
        let mut z = near.clamp(0.0, f64::from(MAX_TILE_ZOOM)) as u8;
        loop {
            let across = f64::from(1u32 << z);
            let span = |middle: f64, side: f32| {
                let half = f64::from(side) * self.per / 2.0;
                let first = ((middle - half) * across).floor() as i64;
                let last = ((middle + half) * across).ceil() as i64 - 1;
                first..=last.max(first)
            };
            let columns = span(self.x, self.wide);
            let rows = span(self.y, self.high);
            let rows = (*rows.start()).max(0)..=(*rows.end()).min((1 << z) - 1);
            let count = columns.clone().count() * rows.clone().count();
            if count <= MAX_TILES || z == 0 {
                return columns
                    .flat_map(|column| rows.clone().map(move |y| At { z, column, y }))
                    .take(MAX_TILES)
                    .collect();
            }
            z -= 1;
        }
    }
}

fn project(lat: f64, lon: f64) -> (f64, f64) {
    let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    (
        (lon + 180.0).rem_euclid(360.0) / 360.0,
        (1.0 - lat.tan().asinh() / PI) / 2.0,
    )
}

fn latitude(y: f64) -> f64 {
    (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees()
}
