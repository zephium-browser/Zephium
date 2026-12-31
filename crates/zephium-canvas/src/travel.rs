//! The view can follow a timed transition. When carrying a card it uses a
//! critically damped spring, solved exactly: the same at any frame rate, and
//! turned round at any moment without a stop or a jump.

use std::time::{Duration, Instant};

use crate::model::{Camera, Point, Rect};

/// How far into the way its first frame is, so a press answers at once.
const FIRST: Duration = Duration::from_millis(8);
/// What is left of the way, in points, when it is called there.
const NEAR: f32 = 1.5;
/// Points a second it may still do then.
const SLOW: f32 = 60.;

/// Where the view is and how far its card is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub camera: Camera,
    /// 0 on the canvas, 1 as large as the view.
    pub open: f32,
}

/// The nearness moves by its logarithm, so it grows as fast as it shrinks.
type Parts = [f32; 4];

impl Place {
    fn parts(self) -> Parts {
        let Camera { center, .. } = self.camera;
        [center.x, center.y, self.camera.zoom().ln(), self.open]
    }
    fn of([x, y, zoom, open]: Parts) -> Self {
        Self {
            camera: Camera::new(Point::new(x, y), zoom.exp()),
            open: open.clamp(0., 1.),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Travel {
    to: Place,
    speed: Parts,
    last: Option<Instant>,
    timed: Option<(Place, Instant, Duration)>,
}

impl Travel {
    /// Heads for `to`, with the speed of the way it was on before.
    pub fn new(to: Place, before: Option<Self>) -> Self {
        Self {
            to,
            speed: before.map_or(Parts::default(), |before| before.speed),
            last: before.and_then(|before| before.last),
            timed: None,
        }
    }

    pub fn timed(from: Place, to: Place, duration: Duration) -> Self {
        Self {
            timed: Some((from, crate::clock::now(), duration)),
            ..Self::new(to, None)
        }
    }

    pub fn to(&self) -> Place {
        self.to
    }

    pub fn heading(&mut self) -> &mut Place {
        &mut self.to
    }

    /// Everything there is stands this much further.
    pub fn go_along(&mut self, by: Point) {
        let on = |place: &mut Place| {
            let zoom = place.camera.zoom();
            place.camera = Camera::new(place.camera.center + by, zoom);
        };
        on(&mut self.to);
        if let Some((from, ..)) = &mut self.timed {
            on(from);
        }
    }

    /// Moves on from `at` to `now`. Says where it is and whether it is there.
    pub fn step(
        &mut self,
        at: Place,
        now: Instant,
        response: Duration,
        view: Rect,
    ) -> (Place, bool) {
        if response.is_zero() {
            return (self.to, true);
        }
        if let Some((from, start, duration)) = self.timed {
            let passed = now.duration_since(start);
            if passed >= duration {
                return (self.to, true);
            }
            let t = 1. - (1. - passed.as_secs_f32() / duration.as_secs_f32()).powi(3);
            let (a, b) = (from.parts(), self.to.parts());
            return (
                Place::of(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)),
                false,
            );
        }
        let passed = self.last.map_or(FIRST, |last| now.duration_since(last));
        self.last = Some(now);
        let passed = passed.as_secs_f32();
        let omega = std::f32::consts::TAU / response.as_secs_f32();
        let fade = (-omega * passed).exp();
        let (from, to) = (at.parts(), self.to.parts());
        let mut next = to;
        for (i, part) in next.iter_mut().enumerate() {
            let away = from[i] - to[i];
            let push = self.speed[i] + omega * away;
            *part = to[i] + (away + push * passed) * fade;
            self.speed[i] = (self.speed[i] - omega * push * passed) * fade;
        }
        // What each part is worth on the screen.
        let (zoom, side) = (self.to.camera.zoom(), view.size.x.max(view.size.y));
        let worth = [zoom, zoom, side, side];
        let there = (0..next.len()).all(|i| {
            (next[i] - to[i]).abs() * worth[i] < NEAR && self.speed[i].abs() * worth[i] < SLOW
        });
        if there {
            (self.to, true)
        } else {
            (Place::of(next), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESPONSE: Duration = Duration::from_millis(200);
    const FRAME: Duration = Duration::from_micros(8333);

    fn view() -> Rect {
        Rect::new(0., 0., 1200., 800.)
    }
    fn home() -> Place {
        Place {
            camera: Camera::new(Point::new(120., -40.), 0.6),
            open: 0.,
        }
    }
    fn page() -> Place {
        Place {
            camera: Camera::new(Point::new(900., 700.), 2.4),
            open: 1.,
        }
    }

    /// Runs to the end and says how many frames it took.
    fn run(travel: &mut Travel, at: &mut Place, now: &mut Instant) -> usize {
        for frame in 1..200 {
            *now += FRAME;
            let there;
            (*at, there) = travel.step(*at, *now, RESPONSE, view());
            if there {
                return frame;
            }
        }
        panic!("it never arrives");
    }

    #[test]
    fn it_arrives_soon_and_exactly() {
        let (mut at, mut now) = (home(), Instant::now());
        let mut travel = Travel::new(page(), None);
        let frames = run(&mut travel, &mut at, &mut now);
        assert_eq!(at, page());
        assert!(frames < 40, "{frames} frames");
    }

    #[test]
    fn turned_round_it_never_jumps_and_comes_back_to_the_very_place() {
        for turn in [1, 5, 12, 24] {
            let (mut at, mut now) = (home(), Instant::now());
            let mut travel = Travel::new(page(), None);
            let mut steps = vec![at.open];
            for _ in 0..turn {
                now += FRAME;
                at = travel.step(at, now, RESPONSE, view()).0;
                steps.push(at.open);
            }
            let mut back = Travel::new(home(), Some(travel));
            loop {
                now += FRAME;
                let there;
                (at, there) = back.step(at, now, RESPONSE, view());
                steps.push(at.open);
                if there {
                    break;
                }
            }
            assert_eq!(at, home());
            // The speed itself changes little from one frame to the next.
            let speeds: Vec<_> = steps.windows(2).map(|two| two[1] - two[0]).collect();
            let sharpest = speeds
                .windows(2)
                .skip(1)
                .map(|two| (two[1] - two[0]).abs())
                .fold(0., f32::max);
            assert!(sharpest < 0.07, "turned after {turn}: {sharpest}");
        }
    }

    #[test]
    fn a_missed_frame_changes_nothing_about_where_it_is() {
        let now = Instant::now();
        let walk = |steps: &[u32]| {
            let (mut at, mut travel, mut now) = (home(), Travel::new(page(), None), now);
            at = travel.step(at, now, RESPONSE, view()).0;
            for step in steps {
                now += FRAME * *step;
                at = travel.step(at, now, RESPONSE, view()).0;
            }
            at.open
        };
        assert!((walk(&[1; 8]) - walk(&[2, 1, 5])).abs() < 1e-4);
    }

    #[test]
    fn with_less_movement_it_is_there_at_once() {
        let mut travel = Travel::new(page(), None);
        let (at, there) = travel.step(home(), Instant::now(), Duration::ZERO, view());
        assert!(there && at == page());
    }
}
