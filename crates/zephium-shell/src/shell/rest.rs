//! What was asked last comes to rest over the bar at the foot of the canvas,
//! down to its last row, be it a search or an answer. The view looks again
//! once that has its last height, or the room for it has changed, until the
//! person takes the view themselves.

use std::time::Duration;

use gpui::Context;
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_ui::tokens::{motion, space};

use super::{camera, Place, Shell};

/// The least over the first line, where the last one takes all the room.
const NEAR: f32 = 12.;
/// So much smaller an answer may stand to be seen whole. Below it one that is
/// longer begins at its first line and at its full size.
pub(super) const LEAST: f32 = 0.88;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked {
    Search,
    Answer,
}

/// Where the view came to rest at it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rests {
    at: Asked,
    to: Camera,
    /// The view was the person's own already when they went there.
    touched: bool,
    /// The answer had something beside its first part by then.
    spread: bool,
}

/// How something stands in the view.
pub(super) struct Stand {
    pub whole: Rect,
    /// As much smaller it may become to have room in all its height.
    pub least: f32,
    /// Where it has no room, its last row is seen and not its first.
    pub ends: bool,
    /// The most that is seen to the right of it, up to the edge of the window,
    /// where more stands there that would be cut through.
    pub after: f32,
    /// The same to the left of it.
    pub before: f32,
    /// Where all of its height has no room, so much of it is enough, the most
    /// of it first: all but its foot, what it is about with what stands right
    /// under that, and what it is about alone. None of it is 0.
    pub enough: [f32; 3],
}

/// How near something is seen in its height, and how much of that is meant:
/// all of it, or what is `enough` of it. Where none of that can be had from
/// `least` on, it is as near as its width allows. From `clean` on nothing that
/// stands beside it is cut through, which is worth some of its height.
pub(super) fn near(
    free: Point,
    size: Point,
    enough: [f32; 3],
    least: f32,
    clean: f32,
) -> (f32, f32) {
    /// Smaller than this it is read with some effort, and the last of it is
    /// not worth that.
    const EASY: f32 = 0.8;
    let wide = (free.x / size.x).clamp(0.5, 1.);
    let easy = if enough[0] > 0. {
        least.max(EASY).min(wide * LEAST)
    } else {
        least
    };
    // A film or a picture is seen whole or only begins.
    let all = [
        (size.y, easy),
        (enough[0], least),
        (enough[1], least.min(EASY).min(wide)),
        (enough[2], least),
    ];
    let clear = all.map(|(high, least)| (high, least.max(clean)));
    let mut all = clear.into_iter().chain(all).filter_map(|(high, least)| {
        let near = free.y / (high + NEAR);
        (high > 0. && near >= least.min(wide)).then_some((near.min(wide), high))
    });
    all.next().unwrap_or((wide, size.y))
}

impl Stand {
    /// The view of it. `over` says how much is wanted over its first line for
    /// what is left of the height, seen from so near.
    pub fn view(&self, area: camera::Area, over: impl Fn(f32, f32) -> f32) -> Camera {
        let (free, size) = (area.free.size, self.whole.size);
        let wide = (free.x / size.x).clamp(0.5, 1.);
        let clean = area.view.size.x / (size.x + self.before + self.after);
        let (zoom, high) = near(free, size, self.enough, wide * self.least, clean);
        let room = free.scaled(1. / zoom);
        let left = room.y - high;
        let over = match left {
            left if left >= 0. => over(left, zoom).min(left),
            left if self.ends => left,
            _ => over(0., zoom),
        };
        let left = (room.x - size.x).max(0.);
        // What is free ends before the window does.
        let (edge, over_edge) = (area.free.origin.x - area.view.origin.x, area.view.end().x);
        let before = (self.before - edge / zoom).max(0.);
        let after = (self.after - (over_edge - area.free.end().x) / zoom).max(0.);
        let aside = (left / 2.).max(left - after).min(before);
        let free = Point::new(aside, over);
        let off = (area.view.center() - area.free.origin).scaled(1. / zoom);
        Camera::new(self.whole.origin - free + off, zoom)
    }
}

/// Whether both show the same.
pub(super) fn same(a: Camera, b: Camera) -> bool {
    let off = (a.center - b.center).scaled(a.zoom());
    off.x.abs() < 0.5 && off.y.abs() < 0.5 && (a.zoom() - b.zoom()).abs() < 0.001
}

impl Shell {
    /// The room what is asked has, over the bar as it is at rest. What stands
    /// there is laid out for it once, whatever grows out of the bar.
    pub(super) fn room(&self) -> Point {
        self.area().free.size
    }

    pub(super) fn stands(&self, at: Asked, cx: &gpui::App) -> Option<Camera> {
        match at {
            Asked::Search => {
                let air = f32::from(space::s24());
                let search = self.search.read(cx);
                let stand = Stand {
                    whole: search.first_view()?,
                    // Steps have no "more" that some of them could wait behind.
                    least: if search.has_steps() { LEAST } else { 1. },
                    ends: false,
                    after: f32::MAX,
                    before: f32::MAX,
                    enough: [0.; 3],
                };
                Some(stand.view(self.area(), |_, _| air))
            }
            Asked::Answer => self.view_of_answer(&self.answer_layer, cx),
        }
    }

    /// Goes to what was asked last, and stays there. `within` is how long that
    /// takes, where it is not the ordinary way.
    pub(super) fn come_to(&mut self, at: Asked, within: Option<Duration>, cx: &mut Context<Self>) {
        let Some(to) = self.stands(at, cx) else {
            return;
        };
        // One that is there at once goes along with a side that still moves.
        let there = match within {
            Some(Duration::ZERO) => self.before_sides(to),
            _ => to,
        };
        let touched = self.canvas.update(cx, |canvas, cx| {
            match within {
                Some(within) => canvas.frame_view(there, within, cx),
                None => canvas.glide(to, cx),
            }
            canvas.touched()
        });
        self.followed = None;
        self.rests = Some(Rests {
            at,
            to: self.canvas.read(cx).heading(),
            touched,
            spread: self.answer_layer.read(cx).is_spread(),
        });
        cx.notify();
    }

    /// Whether the view is where it came to rest, and nobody has moved it.
    pub(super) fn is_at_rest(&self, cx: &gpui::App) -> bool {
        let canvas = self.canvas.read(cx);
        self.rests.is_some_and(|rests| {
            rests.touched == canvas.touched() && same(rests.to, canvas.heading())
        })
    }

    /// Looks again whether all of it is seen, now that something changed.
    /// Nothing moves once the person has a hand in it.
    pub(super) fn rest_again(&mut self, at_once: bool, cx: &mut Context<Self>) {
        let Some(rests) = self.rests else { return };
        if self.place != Place::Canvas {
            return;
        }
        if !self.is_at_rest(cx) {
            self.rests = None;
            return;
        }
        let waits = match rests.at {
            Asked::Search => !at_once && self.search.read(cx).is_used(),
            // The place of one that still comes in is kept until its end.
            // It goes on to the right once, and the view with it.
            Asked::Answer => {
                let anew = !rests.spread && self.answer_layer.read(cx).is_spread();
                !anew && !self.is_answer_whole(cx)
            }
        };
        if waits {
            if rests.at == Asked::Answer && self.answer_layer.read(cx).busy() {
                self.looks_again = Some(cx.spawn(async move |shell, cx| {
                    cx.background_executor().timer(motion::open()).await;
                    let _ = shell.update(cx, |this, cx| this.rest_again(false, cx));
                }));
            }
            return;
        }
        if self
            .stands(rests.at, cx)
            .is_some_and(|to| !same(to, rests.to))
        {
            self.come_to(rests.at, at_once.then_some(Duration::ZERO), cx);
        }
    }

    /// The view is there. Words break a little differently at this nearness,
    /// and what was to be seen whole may have come out higher.
    pub(super) fn rest_arrived(&mut self, cx: &mut Context<Self>) {
        let Some(rests) = self.rests else { return };
        // Only ever further off, so that two heights cannot take turns.
        let further = |to: Camera| to.zoom() < rests.to.zoom() - 0.001;
        if self.stands(rests.at, cx).is_some_and(further) {
            self.rest_again(false, cx);
        }
    }

    /// The sides or the window move the view, and not the person: where it was
    /// at rest it still is.
    pub(super) fn stay_at_rest(
        &mut self,
        move_view: impl FnOnce(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let rested = self.is_at_rest(cx);
        move_view(self, cx);
        if rested && let Some(rests) = &mut self.rests {
            rests.to = self.canvas.read(cx).heading();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> camera::Area {
        camera::Area {
            view: Rect::new(0., 0., 900., 700.),
            free: Rect::new(32., 60., 836., 560.),
        }
    }

    fn seen(stand: &Stand, over: f32) -> (Rect, f32) {
        let camera = stand.view(area(), |_, _| over);
        (camera.project(stand.whole, area().view), camera.zoom())
    }

    fn stand(high: f32, least: f32, ends: bool) -> Stand {
        Stand {
            whole: Rect::new(4000., -900., 800., high),
            least,
            ends,
            after: f32::MAX,
            before: f32::MAX,
            enough: [0.; 3],
        }
    }

    #[test]
    fn the_last_row_rests_over_the_bar_where_there_is_room() {
        let free = area().free;
        for high in [100., 400., 530., 560.] {
            let (rect, zoom) = seen(&stand(high, 1., false), 24.);
            assert_eq!(zoom, 1.);
            assert!(rect.origin.y >= free.origin.y - 0.01, "{high}: {rect:?}");
            assert!(rect.end().y <= free.end().y + 0.01, "{high}: {rect:?}");
        }
        // It may become a little smaller for that.
        let (rect, zoom) = seen(&stand(600., LEAST, false), 24.);
        assert!((LEAST..1.).contains(&zoom));
        assert!(rect.end().y <= free.end().y + 0.01);
    }

    #[test]
    fn what_stands_right_under_the_main_part_is_whole_where_it_can_be() {
        let free = area().free;
        let seen = |next: f32| {
            let stand = Stand {
                enough: [1200., next, 420.],
                ..stand(1300., LEAST, false)
            };
            let camera = stand.view(area(), |_, _| 24.);
            (camera.project(stand.whole, area().view), camera.zoom())
        };
        let (rect, zoom) = seen(660.);
        assert!(zoom < 1. && rect.origin.y + 660. * zoom <= free.end().y + 0.01);
        // For one that is far too long nothing is made smaller.
        assert_eq!(seen(1000.).1, 1.);
    }

    #[test]
    fn its_foot_waits_where_the_rest_is_whole_for_that() {
        let free = area().free;
        let long = Stand {
            enough: [540., 0., 300.],
            ..stand(640., LEAST, false)
        };
        let (rect, zoom) = seen(&long, 24.);
        assert_eq!(zoom, 1.);
        assert!(rect.end().y - 100. <= free.end().y && rect.end().y > free.end().y);
        // With all of it in sight nothing waits.
        let (rect, zoom) = seen(
            &Stand {
                enough: [540., 0., 300.],
                ..stand(600., LEAST, false)
            },
            24.,
        );
        assert!(zoom < 1. && rect.end().y <= free.end().y + 0.01);
    }

    #[test]
    fn it_comes_nearer_before_something_beside_it_is_cut() {
        let free = area().free;
        let stand = |after| Stand {
            enough: [500., 0., 0.],
            before: 0.,
            after,
            ..stand(640., 0.5, false)
        };
        let all = seen(&stand(f32::MAX), 24.).1;
        let (rect, near) = seen(&stand(0.), 24.);
        assert!(near > all && rect.size.x <= free.size.x);
    }

    #[test]
    fn what_is_beside_it_is_not_cut_through() {
        let narrow = Stand {
            whole: Rect::new(4000., -900., 600., 400.),
            ..stand(400., 1., false)
        };
        let free = area().free;
        let middle = seen(&narrow, 24.).0.origin.x;
        assert_eq!(middle, free.origin.x + 118.);
        let before = Stand {
            before: 72.,
            ..narrow
        };
        assert_eq!(seen(&before, 24.).0.origin.x, area().view.origin.x + 72.);
        let after = Stand {
            before: f32::MAX,
            after: 72.,
            ..before
        };
        assert_eq!(seen(&after, 24.).0.end().x, area().view.end().x - 72.);
    }

    #[test]
    fn a_longer_one_begins_at_its_first_line_or_ends_with_its_last() {
        let free = area().free;
        let (rect, _) = seen(&stand(900., LEAST, false), 24.);
        assert_eq!(rect.origin.y.round(), free.origin.y + 24.);
        let (rect, _) = seen(&stand(900., LEAST, true), 24.);
        assert_eq!(rect.end().y.round(), free.end().y);
    }
}
