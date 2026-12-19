#![forbid(unsafe_code)]
//! World geometry, in logical pixels at unit zoom. IDs preserve all 128 bits of the stored identity.

mod layout;
pub mod search;
mod spatial;
pub use layout::*;
pub use spatial::*;

pub type Id = u128;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn scaled(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }

    pub fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self).scaled(t)
    }
}

impl std::ops::Add for Point {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Point,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            origin: Point::new(x, y),
            size: Point::new(width, height),
        }
    }
    pub fn between(a: Point, b: Point) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        )
    }
    pub fn center(self) -> Point {
        self.origin + self.size.scaled(0.5)
    }
    pub fn end(self) -> Point {
        self.origin + self.size
    }
    pub fn translated(self, delta: Point) -> Self {
        Self {
            origin: self.origin + delta,
            ..self
        }
    }
    pub fn expand(self, margin: Point) -> Self {
        Self {
            origin: self.origin - margin,
            size: self.size + margin.scaled(2.),
        }
    }
    pub fn overlaps(self, b: Self) -> bool {
        self.origin.x < b.end().x
            && self.end().x > b.origin.x
            && self.origin.y < b.end().y
            && self.end().y > b.origin.y
    }
    pub fn valid(self) -> bool {
        let end = self.end();
        self.size.x >= 1.
            && self.size.y >= 1.
            && self.origin.x >= -8e6
            && self.origin.y >= -8e6
            && end.x <= 8e6
            && end.y <= 8e6
    }
    pub fn union(self, b: Self) -> Self {
        let origin = Point::new(self.origin.x.min(b.origin.x), self.origin.y.min(b.origin.y));
        let end = Point::new(self.end().x.max(b.end().x), self.end().y.max(b.end().y));
        Self {
            origin,
            size: end - origin,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: Point,
    zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new(Point::default(), 1.)
    }
}

impl Camera {
    pub fn new(center: Point, zoom: f32) -> Self {
        let center = if center.x.is_finite() && center.y.is_finite() {
            center
        } else {
            Point::default()
        };
        Self {
            center,
            zoom: if zoom.is_finite() {
                zoom.clamp(0.05, 8.)
            } else {
                1.
            },
        }
    }
    pub fn zoom(self) -> f32 {
        self.zoom
    }
    pub fn screen(self, p: Point, viewport: Rect) -> Point {
        viewport.center() + (p - self.center).scaled(self.zoom)
    }
    pub fn world(self, p: Point, viewport: Rect) -> Point {
        self.center + (p - viewport.center()).scaled(self.zoom.recip())
    }
    pub fn project(self, r: Rect, viewport: Rect) -> Rect {
        Rect {
            origin: self.screen(r.origin, viewport),
            size: r.size.scaled(self.zoom),
        }
    }
    pub fn visible(self, viewport: Rect) -> Rect {
        Rect {
            origin: self.world(viewport.origin, viewport),
            size: viewport.size.scaled(self.zoom.recip()),
        }
    }
    pub fn pan(&mut self, delta: Point) {
        let center = self.center - delta.scaled(self.zoom.recip());
        if center.x.is_finite() && center.y.is_finite() {
            self.center = center;
        }
    }
    pub fn zoom_at(&mut self, pointer: Point, viewport: Rect, factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let anchor = self.world(pointer, viewport);
        self.zoom = (self.zoom * factor).clamp(0.05, 8.);
        self.center = self.center + (anchor - self.world(pointer, viewport));
    }
    pub fn frame(card: Rect, viewport: Rect, margin: f32) -> Self {
        let room = viewport.size - Point::new(margin, margin).scaled(2.);
        Self::new(
            card.center(),
            (room.x / card.size.x).min(room.y / card.size.y),
        )
    }
    pub fn lerp(self, to: Self, t: f32) -> Self {
        if t >= 1. {
            return to;
        }
        Self::new(
            self.center.lerp(to.center, t),
            self.zoom * (to.zoom / self.zoom).powf(t),
        )
    }
}

#[cfg(test)]
mod tests;

/// The caller changes the key when the bytes change. Keys are scoped to this canvas.
#[derive(Clone)]
pub struct Image {
    pub key: u64,
    pub bytes: std::sync::Arc<[u8]>,
}
