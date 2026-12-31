//! Named motion from `docs/design.md`, on the executor's clock. Typing,
//! hover, keyboard selection and repeated actions are instant and use none
//! of this. Springs keep their velocity when retargeted and stop asking for
//! frames at rest; loaders share one 30 fps clock.

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{App, EntityId, Window};

/// The pressed fill arriving and leaving on a pointer target.
pub const PRESS_IN: Duration = Duration::from_millis(60);
pub const PRESS_OUT: Duration = Duration::from_millis(90);
/// Small text and count changes on a fixed baseline.
pub const FADE: Duration = Duration::from_millis(90);
/// Menus, popovers and help tags.
pub const MENU_IN: Duration = Duration::from_millis(140);
pub const MENU_OUT: Duration = Duration::from_millis(100);
/// A disclosure's height, reversible from where it is drawn.
pub const REVEAL: Duration = Duration::from_millis(140);
/// How long the pointer rests on a workspace before its quick look opens.
pub const PEEK_DELAY: Duration = Duration::from_millis(500);
/// What was found is seen for this long before all of a kind goes out of it.
pub const FOUND_STANDS: Duration = Duration::from_millis(600);
/// So long an open page takes to go to a line and to mark it.
pub const LINE_GOES: Duration = Duration::from_millis(900);
/// How long the place of a row of pictures stays empty until they tell their
/// shapes.
pub const SHAPES: Duration = Duration::from_millis(1500);

/// Stiffness and damping of a spring with unit mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tension {
    pub stiffness: f32,
    pub damping: f32,
}

impl Tension {
    /// A critically damped spring that answers in `response`.
    pub fn critical(response: Duration) -> Self {
        let omega = std::f32::consts::TAU / response.as_secs_f32();
        Self {
            stiffness: omega * omega,
            damping: 2. * omega,
        }
    }
}

/// A pointer-driven tab or segment indicator: 180 ms response, critical.
pub const SELECT: Tension = Tension {
    stiffness: 1218.5,
    damping: 69.81,
};
/// The field opening, panes and sheets moving: 220 ms response, critical.
pub const PANE: Tension = Tension {
    stiffness: 815.7,
    damping: 57.12,
};
/// A card settling after a drag, from its release velocity: 220 ms, critical.
pub const SETTLE: Tension = PANE;

/// How long a critically damped spring of this tension takes to come within
/// half a percent of its target from rest, for moves driven by time.
pub fn settle_time(tension: Tension) -> Duration {
    Duration::from_secs_f32(7.43 / (tension.damping / 2.))
}

/// Ease-out for a timed fade.
pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// A value that moves toward its target like a spring.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    tension: Tension,
    moving: bool,
    last: Option<Instant>,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        Self::with(value, PANE)
    }

    pub fn with(value: f32, tension: Tension) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
            tension,
            moving: false,
            last: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Moves toward `target` from where it is drawn, keeping its velocity.
    /// With reduced motion it is there at once.
    pub fn set(&mut self, target: f32, reduce: bool) {
        if reduce {
            self.jump(target);
            return;
        }
        if target != self.target || self.moving {
            self.target = target;
            self.moving = true;
        }
    }

    /// Starts from a released gesture's velocity, in units per second.
    pub fn fling(&mut self, target: f32, velocity: f32, reduce: bool) {
        self.set(target, reduce);
        if !reduce {
            self.velocity = velocity;
            self.moving = true;
        }
    }

    pub fn jump(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.;
        self.moving = false;
        self.last = None;
    }

    pub fn moving(&self) -> bool {
        self.moving
    }

    /// Advances to `now` on the executor's clock. Returns whether it still
    /// moves, so the caller asks for another frame only then.
    pub fn step(&mut self, now: Instant) -> bool {
        if !self.moving {
            self.last = None;
            return false;
        }
        // The first frame after a change moves by one frame's worth.
        let elapsed = self
            .last
            .map_or(1. / 120., |last| now.duration_since(last).as_secs_f32());
        let mut left = elapsed.min(1. / 20.);
        self.last = Some(now);
        let Tension { stiffness, damping } = self.tension;
        while left > 0. {
            let dt = left.min(1. / 240.);
            left -= dt;
            let force = -stiffness * (self.value - self.target) - damping * self.velocity;
            self.velocity += force * dt;
            self.value += self.velocity * dt;
        }
        let span = 1f32.max(self.target.abs());
        if (self.value - self.target).abs() < 0.0005 * span && self.velocity.abs() < 0.005 * span {
            self.jump(self.target);
            return false;
        }
        true
    }
}

/// A timed fade from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fade {
    start: Option<Instant>,
    duration: Duration,
}

impl Fade {
    pub fn start(now: Instant, duration: Duration) -> Self {
        Self {
            start: Some(now),
            duration,
        }
    }

    pub fn done() -> Self {
        Self::default()
    }

    /// Progress from 0 to 1, eased out, and whether it still runs.
    pub fn progress(&self, now: Instant) -> (f32, bool) {
        let Some(start) = self.start else {
            return (1., false);
        };
        if self.duration.is_zero() {
            return (1., false);
        }
        let t = (now.duration_since(start).as_secs_f32() / self.duration.as_secs_f32()).min(1.);
        (ease_out(t), t < 1.)
    }
}

/// The interval of the loaders' shared clock.
pub const LOADER_FRAME: Duration = Duration::from_millis(33);

#[derive(Default)]
struct Leases {
    epoch: Option<Instant>,
    /// Views already promised a redraw on the next tick.
    pending: HashSet<EntityId>,
}

thread_local! {
    // Kept outside the app's globals: a loader's tick must not count as a
    // change to anything a view reads.
    static LEASES: RefCell<Leases> = RefCell::default();
}

/// The loaders' shared clock (after Bezel's `Painter::lease`, MIT,
/// clearloop). Each loader calls this while it draws; the view drawing it is
/// drawn again a thirtieth of a second later, once however many loaders it
/// holds. Returns where loaders are in their cycle, in seconds, or `None`
/// when they hold still: motion is reduced or the window is in the
/// background.
pub fn lease(window: &mut Window, cx: &mut App) -> Option<f32> {
    if cx.reduce_motion() || !window.is_window_active() {
        return None;
    }
    let now = cx.background_executor().now();
    let view = window.current_view();
    let (epoch, fresh) = LEASES.with_borrow_mut(|leases| {
        let epoch = *leases.epoch.get_or_insert(now);
        (epoch, leases.pending.insert(view))
    });
    if fresh {
        window
            .spawn(cx, async move |cx| {
                cx.background_executor().timer(LOADER_FRAME).await;
                LEASES.with_borrow_mut(|leases| leases.pending.remove(&view));
                let _ = cx.update(|_, cx| cx.notify(view));
            })
            .detach();
    }
    let frames = (now.duration_since(epoch).as_secs_f32() / LOADER_FRAME.as_secs_f32()).floor();
    Some(frames * LOADER_FRAME.as_secs_f32())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_springs_match_their_response() {
        for (named, ms) in [(SELECT, 180), (PANE, 220)] {
            let t = Tension::critical(Duration::from_millis(ms));
            assert!((t.stiffness - named.stiffness).abs() < 0.5);
            assert!((t.damping - named.damping).abs() < 0.05);
        }
    }

    #[test]
    fn a_spring_settles_keeps_velocity_and_jumps_when_reduced() {
        let mut s = Spring::new(0.);
        let mut now = Instant::now();
        s.set(1., false);
        let mut frames = 0;
        while s.step(now) {
            now += Duration::from_millis(8);
            frames += 1;
            assert!(frames < 200);
        }
        assert_eq!(s.value(), 1.);
        assert!(!s.moving());
        // Retargeted mid-flight it turns around from where it is drawn.
        s.set(0., false);
        for _ in 0..6 {
            now += Duration::from_millis(8);
            s.step(now);
        }
        let mid = s.value();
        assert!(mid < 1. && mid > 0.);
        s.set(1., false);
        now += Duration::from_millis(8);
        s.step(now);
        assert!((s.value() - mid).abs() < 0.1);
        s.set(0., true);
        assert_eq!(s.value(), 0.);
        assert!(!s.moving());
    }
}
