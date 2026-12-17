//! Springs for things that move, fades for things that appear. Both can be
//! retargeted at any moment and both stop asking for frames once at rest.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    last: Option<Instant>,
}

impl Spring {
    /// Responsive and nearly critically damped: settles in about a third of a second.
    pub fn new(value: f32) -> Self {
        Self::with(value, 420., 38.)
    }

    pub fn with(value: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
            stiffness,
            damping,
            last: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Moves toward `target`, keeping the current velocity. With reduced
    /// motion it is there at once.
    pub fn set(&mut self, target: f32, reduce: bool) {
        if reduce {
            self.jump(target);
            return;
        }
        if target != self.target || self.moving() {
            self.target = target;
            self.last.get_or_insert_with(Instant::now);
        }
    }

    pub fn jump(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.;
        self.last = None;
    }

    pub fn moving(&self) -> bool {
        self.last.is_some()
    }

    /// Advances to now. Returns whether it is still moving.
    pub fn step(&mut self) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        let now = Instant::now();
        let mut left = now.duration_since(last).as_secs_f32().min(1. / 20.);
        self.last = Some(now);
        while left > 0. {
            let dt = left.min(1. / 240.);
            left -= dt;
            let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += force * dt;
            self.value += self.velocity * dt;
        }
        let span = 1f32.max((self.target).abs());
        if (self.value - self.target).abs() < 0.0005 * span && self.velocity.abs() < 0.005 * span {
            self.jump(self.target);
            return false;
        }
        true
    }
}

/// A short fade from 0 to 1 that starts when asked.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fade {
    start: Option<Instant>,
    duration: Duration,
}

impl Fade {
    pub fn start(duration: Duration) -> Self {
        Self {
            start: Some(Instant::now()),
            duration,
        }
    }

    pub fn done() -> Self {
        Self::default()
    }

    /// Progress from 0 to 1, eased out, and whether it still runs.
    pub fn progress(&self) -> (f32, bool) {
        let Some(start) = self.start else {
            return (1., false);
        };
        if self.duration.is_zero() {
            return (1., false);
        }
        let t = (start.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.);
        (1. - (1. - t).powi(3), t < 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_settles_and_reduced_motion_jumps() {
        let mut s = Spring::new(0.);
        s.set(1., false);
        let start = Instant::now();
        while s.step() {
            std::thread::sleep(Duration::from_millis(4));
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        assert_eq!(s.value(), 1.);
        s.set(0., true);
        assert_eq!(s.value(), 0.);
        assert!(!s.moving());
    }
}
