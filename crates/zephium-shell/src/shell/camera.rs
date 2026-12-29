//! Where the view rests. Cards are framed inside the free area: the canvas
//! minus the field at the bottom and the window's own controls, so nothing
//! that matters ever sits under them.

use zephium_canvas::model::{Camera, Point, Rect};

/// The canvas in window pixels, and the part of it nothing covers.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub view: Rect,
    pub free: Rect,
}

/// The camera that shows `world` as large as fits in the free area, within the zoom range.
pub fn fit(world: Rect, area: Area, min: f32, max: f32) -> Camera {
    let z = (area.free.size.x / world.size.x.max(1.))
        .min(area.free.size.y / world.size.y.max(1.))
        .clamp(min, max);
    let offset = (area.view.center() - area.free.center()).scaled(1. / z);
    Camera::new(world.center() + offset, z)
}

/// Whether `world` lies wholly inside the free area.
pub fn shows(camera: Camera, world: Rect, area: Area) -> bool {
    let r = camera.project(world, area.view);
    let f = area.free;
    r.origin.x >= f.origin.x - 1.
        && r.origin.y >= f.origin.y - 1.
        && r.end().x <= f.end().x + 1.
        && r.end().y <= f.end().y + 1.
}

/// The smallest move of `camera` that brings `world` into the free area.
/// Keeps the zoom when it fits; otherwise steps back just enough.
pub fn reveal(camera: Camera, world: Rect, area: Area) -> Camera {
    let z = camera.zoom();
    let f = area.free;
    if world.size.x * z > f.size.x || world.size.y * z > f.size.y {
        return fit(world, area, 0.05, z);
    }
    let r = camera.project(world, area.view);
    let shift = |lo: f32, hi: f32, a: f32, b: f32| {
        if lo < a {
            a - lo
        } else if hi > b {
            b - hi
        } else {
            0.
        }
    };
    let dx = shift(r.origin.x, r.end().x, f.origin.x, f.end().x);
    let dy = shift(r.origin.y, r.end().y, f.origin.y, f.end().y);
    Camera::new(camera.center - Point::new(dx, dy).scaled(1. / z), z)
}

/// Where to look instead when nothing of `all` is in sight: at the nearest of
/// them, at a size that can be read.
pub fn found(camera: Camera, all: &[Rect], area: Area) -> Option<Camera> {
    let apart = |world: &Rect| {
        let (r, f) = (camera.project(*world, area.view), area.free);
        let gap = |lo: f32, hi: f32, a: f32, b: f32| (a - hi).max(lo - b).max(0.);
        let dx = gap(r.origin.x, r.end().x, f.origin.x, f.end().x);
        dx.hypot(gap(r.origin.y, r.end().y, f.origin.y, f.end().y))
    };
    let near = all.iter().min_by(|a, b| apart(a).total_cmp(&apart(b)))?;
    let away = apart(near) > 0.;
    away.then(|| fit(near.expand(Point::new(40., 40.)), area, 0.4, 1.))
}

/// Where to land after leaving `card`: the view from before when it still
/// shows the card and its neighbours, else the nearest view that does.
pub fn landing(before: Camera, card: Rect, near: Rect, area: Area) -> Camera {
    let z = before.zoom();
    if (0.3..=1.6).contains(&z) && shows(before, near, area) {
        return before;
    }
    let base = Camera::new(before.center, z.clamp(0.45, 1.));
    let room = area.free.size;
    if near.size.x * base.zoom() <= room.x && near.size.y * base.zoom() <= room.y {
        return reveal(base, near, area);
    }
    let fitted = fit(near, area, 0.45, base.zoom());
    if shows(fitted, card, area) && fitted.zoom() >= 0.45 + f32::EPSILON {
        return fitted;
    }
    reveal(base, card.expand(Point::new(32., 32.)), area)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Area {
        Area {
            view: Rect::new(232., 0., 1048., 820.),
            free: Rect::new(260., 20., 992., 716.),
        }
    }

    #[test]
    fn an_empty_view_finds_what_is_nearest_and_any_other_stays() {
        let near = Rect::new(4000., 0., 400., 300.);
        let all = [Rect::new(-9000., 0., 400., 300.), near];
        let empty = Camera::new(Point::new(1000., 0.), 1.);
        let to = found(empty, &all, area());
        assert!(to.is_some_and(|to| shows(to, near, area())));
        let part = Camera::new(Point::new(3700., 0.), 1.);
        assert!(found(part, &all, area()).is_none());
        assert!(found(empty, &[], area()).is_none());
    }

    #[test]
    fn coming_back_shows_the_card_clear_of_the_field() {
        let card = Rect::new(2000., 1400., 480., 394.);
        let near = card.expand(Point::new(300., 100.));
        // The view from before pointed somewhere else entirely.
        let before = Camera::new(Point::new(0., 0.), 1.);
        let c = landing(before, card, near, area());
        assert!(shows(c, card, area()));
        // A view that already shows it is kept as the person left it.
        let kept = landing(c, card, card, area());
        assert_eq!(kept.center, c.center);
    }
}
