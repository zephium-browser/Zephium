//! Movement. Springs are solved exactly, so they look the same at any frame
//! rate, keep their velocity when turned around and stop when they arrive.

use std::time::{Duration, Instant};

use gpui::{px, Pixels};

use crate::tokens::{light, motion};

/// A critically damped spring: quick to leave, never past its target.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    response: Duration,
    last: Option<Instant>,
}

impl Spring {
    pub fn at(value: f32, response: Duration) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
            response,
            last: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Points a second.
    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Heads for `target` from where it is drawn. With reduced motion it is
    /// there at once.
    pub fn aim(&mut self, target: f32, response: Duration, reduce: bool) {
        self.target = target;
        self.response = response;
        if reduce {
            self.value = target;
            self.velocity = 0.;
        }
    }

    pub fn moving(&self) -> bool {
        self.value != self.target || self.velocity != 0.
    }

    /// Moves on to `now` and says whether another frame is needed.
    pub fn step(&mut self, now: Instant) -> bool {
        let dt = self
            .last
            .map_or(0., |last| now.duration_since(last).as_secs_f32());
        if !self.moving() {
            self.last = None;
            return false;
        }
        self.last = Some(now);
        let omega = std::f32::consts::TAU / self.response.as_secs_f32();
        let away = self.value - self.target;
        let push = self.velocity + omega * away;
        let fade = (-omega * dt).exp();
        self.value = self.target + (away + push * dt) * fade;
        self.velocity = (self.velocity - omega * push * dt) * fade;
        // A tenth of a point can't be seen.
        if (self.value - self.target).abs() < 0.05 && self.velocity.abs() < 1. {
            self.value = self.target;
            self.velocity = 0.;
            self.last = None;
        }
        self.moving()
    }
}

/// A piece that slides in a groove. Its leading side runs ahead and the other
/// follows, so it stretches as it goes and settles to its size; the light on
/// its edge leans with the speed.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    left: Spring,
    right: Spring,
}

impl Slab {
    pub fn at(left: Pixels, width: Pixels) -> Self {
        let left = f32::from(left);
        Self {
            left: Spring::at(left, motion::LEAD),
            right: Spring::at(left + f32::from(width), motion::LEAD),
        }
    }

    pub fn aim(&mut self, left: Pixels, width: Pixels, reduce: bool) {
        let (l, r) = (f32::from(left), f32::from(left + width));
        if l == self.left.target() && r == self.right.target() {
            return;
        }
        let forward = l + r > self.left.value() + self.right.value();
        let (first, second) = if forward {
            (motion::TRAIL, motion::LEAD)
        } else {
            (motion::LEAD, motion::TRAIL)
        };
        self.left.aim(l, first, reduce);
        self.right.aim(r, second, reduce);
    }

    pub fn step(&mut self, now: Instant) -> bool {
        let left = self.left.step(now);
        self.right.step(now) || left
    }

    pub fn left(&self) -> Pixels {
        px(self.left.value())
    }

    pub fn width(&self) -> Pixels {
        px((self.right.value() - self.left.value()).max(0.))
    }

    /// How far the light on the edge has turned.
    pub fn lean(&self) -> f32 {
        let speed = (self.left.velocity() + self.right.velocity()) / 2.;
        (speed * light::LEAN_PER_SPEED).clamp(-light::LEAN_MAX, light::LEAN_MAX)
    }
}

/// How much of a part has arrived when the whole is at `progress`, for parts
/// that come one after another.
pub fn arrival(progress: f32, from: f32) -> f32 {
    let t = ((progress - from) / (1. - from).max(f32::EPSILON)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Where the light stands around something that works.
pub fn turning(seconds: f32) -> f32 {
    light::REST + seconds / light::TURN * std::f32::consts::TAU
}
