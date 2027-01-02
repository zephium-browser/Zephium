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

/// The smallest move of `camera` after which `world` is seen whole. It steps
/// back for that as far as to `least`, and what has no room even then is seen
/// from where it begins.
pub fn whole(camera: Camera, world: Rect, area: Area, least: f32) -> Camera {
    const AIR: f32 = 24.;
    if shows(camera, world, area) {
        return camera;
    }
    let (free, now) = (area.free, camera.zoom());
    let wide = (free.size.x - 2. * AIR) / world.size.x;
    let fits = wide.min((free.size.y - 2. * AIR) / world.size.y);
    let zoom = if fits >= least { now.min(fits) } else { now };
    let camera = Camera::new(camera.center, zoom);
    let at = camera.project(world, area.view);
    let off = |at: f32, long: f32, from: f32, room: f32| match at {
        at if at < from + AIR || long > room - 2. * AIR => at - from - AIR,
        at => (at + long - (from + room - AIR)).max(0.),
    };
    let by = Point::new(
        off(at.origin.x, at.size.x, free.origin.x, free.size.x),
        off(at.origin.y, at.size.y, free.origin.y, free.size.y),
    );
    Camera::new(camera.center + by.scaled(1. / zoom), zoom)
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

/// Whether enough of `world` is in the free area to know it by.
pub fn sees(camera: Camera, world: Rect, area: Area) -> bool {
    const ENOUGH: f32 = 24.;
    let (r, f) = (camera.project(world, area.view), area.free);
    let part = |lo: f32, hi: f32, a: f32, b: f32| hi.min(b) - lo.max(a) >= ENOUGH.min(hi - lo);
    part(r.origin.x, r.end().x, f.origin.x, f.end().x)
        && part(r.origin.y, r.end().y, f.origin.y, f.end().y)
}

/// Whether so much of `world` is in the free area that it can be read there:
/// more than half of it, or a good part of the area is full of it.
pub fn reads(camera: Camera, world: Rect, area: Area) -> bool {
    const HALF: f32 = 0.5;
    const PART: f32 = 0.3;
    let (r, f) = (camera.project(world, area.view), area.free);
    let over = |lo: f32, hi: f32, a: f32, b: f32| (hi.min(b) - lo.max(a)).max(0.);
    let seen = over(r.origin.x, r.end().x, f.origin.x, f.end().x)
        * over(r.origin.y, r.end().y, f.origin.y, f.end().y);
    seen > HALF * r.size.x * r.size.y || seen > PART * f.size.x * f.size.y
}

/// Whether `world` is seen from its left edge to its right one, and any of its
/// height.
pub fn sees_across(camera: Camera, world: Rect, area: Area) -> bool {
    let (r, v) = (camera.project(world, area.view), area.view);
    r.origin.x >= v.origin.x - 1.
        && r.end().x <= v.end().x + 1.
        && r.origin.y < v.end().y
        && r.end().y > v.origin.y
}

/// The view that has all of these between its sides, moved as little as that
/// takes. Where they are too wide for it, it steps back, but not so far that
/// they could no longer be read.
pub fn make_room(camera: Camera, seen: &[Rect], area: Area) -> Camera {
    const LEAST: f32 = 0.6;
    let Some(left) = seen.iter().map(|r| r.origin.x).reduce(f32::min) else {
        return camera;
    };
    let right = seen.iter().map(|r| r.end().x).fold(left, f32::max);
    let (free, z) = (area.free, camera.zoom());
    let room = free.size.x / (right - left).max(1.);
    let to = room.clamp((z * LEAST).min(z), z);
    let at = |x: f32| area.view.center().x + (x - camera.center.x) * to;
    let by = (at(right) - free.end().x).max(0.);
    if by == 0. && to == z {
        return camera;
    }
    let by = by.min((at(left) - free.origin.x).max(0.)) - (free.origin.x - at(left)).max(0.);
    Camera::new(camera.center + Point::new(by / to, 0.), to)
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
    fn what_was_in_sight_stays_so_beside_the_agent() {
        // The right third is taken.
        let less = Area {
            view: Rect::new(232., 0., 648., 820.),
            free: Rect::new(260., 20., 592., 716.),
        };
        let seen = |camera: Camera, card: Rect| {
            let r = camera.project(card, less.view);
            r.origin.x >= less.free.origin.x - 1. && r.end().x <= less.free.end().x + 1.
        };
        let now = Camera::new(Point::new(0., 0.), 1.);
        let card = Rect::new(100., -100., 480., 394.);
        let to = make_room(now, &[card], less);
        assert!(seen(to, card) && to.zoom() == 1. && to.center.y == 0.);
        // Two that have no room beside each other are seen from further off.
        let two = [card, Rect::new(-340., -100., 400., 394.)];
        let to = make_room(now, &two, less);
        assert!(two.iter().all(|card| seen(to, *card)));
        // Where there is room, nothing moves.
        let here = Rect::new(-200., 0., 300., 200.);
        assert_eq!(make_room(now, &[here], less).center, now.center);
        assert_eq!(make_room(now, &[], less).center, now.center);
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
