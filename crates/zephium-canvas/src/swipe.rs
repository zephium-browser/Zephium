//! Fingers drawn to the side past the end of what the canvas holds turn to
//! what follows there. The canvas gives a little, and the view comes back
//! unless they went far enough.

use super::*;
use gpui::{ScrollDelta, ScrollEvent, TouchPhase};

/// What the canvas holds, and whether something follows past its sides: the
/// day before at the left, the day after at the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub all: Rect,
    pub before: bool,
    pub after: bool,
}

/// How far inside the view an end of what is held can be drawn, on the screen.
const MARGIN: f32 = 48.;
/// How far fingers go before it is told which way they go.
const TOLD: f32 = 12.;
/// How much further sideways than up or down a swipe has then gone.
const SIDEWAYS: f32 = 1.5;
/// The furthest the canvas follows past an end, however far it is pulled.
const GIVE: f32 = 160.;
/// How far it is pulled to turn.
const TURNS: f32 = 140.;
/// What coasts after the fingers never rests this long.
const COASTS: Duration = Duration::from_secs(1);

/// Fingers that may be swiping, and then what coasts on after them.
#[derive(Clone, Copy, Default)]
pub(super) struct Swipe {
    /// They have moved, and not only come to rest on the pad.
    begun: bool,
    /// Where the view stood when they began to, from side to side.
    from: f32,
    /// Where it would stand now if it had no ends.
    hand: f32,
    /// How far they have gone.
    gone: Point,
    sideways: bool,
    turning: f32,
    /// They have lifted: when the last of what coasts came.
    lifted: Option<Instant>,
    turned: bool,
}

/// How far the canvas follows a pull of `by` past its end.
fn give(by: f32) -> f32 {
    (GIVE * (1. - (-by.abs() / GIVE).exp())).copysign(by)
}

/// The pull that has it `by` past its end.
fn pull(by: f32) -> f32 {
    (-GIVE * (1. - by.abs().min(GIVE - 1.) / GIVE).ln()).copysign(by)
}

impl Canvas {
    pub fn set_reach(&mut self, reach: Option<Reach>, cx: &mut Context<Self>) {
        if self.reach != reach {
            self.reach = reach;
            cx.notify();
        }
    }

    /// Whatever a swipe drew past an end goes back there.
    pub fn end_swipe(&mut self, cx: &mut Context<Self>) {
        let Some(swipe) = self.swipe else {
            return;
        };
        let (left, right) = self.ends(swipe.from);
        let at = self.camera.center;
        let end = Point::new(at.x.clamp(left, right), at.y);
        if end != at {
            self.animate(Camera::new(end, self.camera.zoom()), 0., cx);
        }
    }

    /// How far a swipe has drawn the canvas past its end: -1 is a turn to the
    /// day before, 1 to the day after.
    pub fn turning(&self) -> f32 {
        self.swipe.map_or(0., |swipe| swipe.turning)
    }

    /// The furthest the view goes to each side in a swipe begun at `from`.
    fn ends(&self, from: f32) -> (f32, f32) {
        let (mut left, mut right) = (f32::NEG_INFINITY, f32::INFINITY);
        let Some(reach) = self.reach else {
            return (left, right);
        };
        let zoom = self.camera.zoom();
        let wide = reach.all.size.x * zoom >= self.viewport.size.x;
        let inside = (self.viewport.size.x / 2. - MARGIN) / zoom;
        // A view already further out stays allowed where it is.
        if reach.before {
            left = if wide {
                from.min(reach.all.origin.x + inside)
            } else {
                from
            };
        }
        if reach.after {
            right = if wide {
                from.max(reach.all.end().x - inside)
            } else {
                from
            };
        }
        (left, right)
    }

    /// Takes a scroll that belongs to a swipe, and says whether it did.
    pub(super) fn swiped(&mut self, delta: Point, e: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        // A wheel goes by notches and is no hand on the canvas.
        if !matches!(e.delta, ScrollDelta::Pixels(_)) {
            self.swipe = None;
            return false;
        }
        if e.touch_phase == TouchPhase::Started {
            self.swipe = self.reach.map(|_| Swipe::default());
        }
        let Some(mut swipe) = self.swipe else {
            return false;
        };
        if let Some(last) = swipe.lifted {
            if clock::since(last) > COASTS {
                self.swipe = None;
                return false;
            }
            self.coast(swipe, delta, cx);
            return true;
        }
        // Fingers that only rest stop nothing, such as a way back.
        if delta != Point::default() && !self.draw_along(&mut swipe, delta, cx) {
            self.swipe = None;
            return false;
        }
        self.swipe = Some(swipe);
        if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.lift_off(swipe, cx);
        }
        true
    }

    /// Moves the view with the fingers; not if they turn out to go up or down.
    fn draw_along(&mut self, swipe: &mut Swipe, delta: Point, cx: &mut Context<Self>) -> bool {
        let zoom = self.camera.zoom();
        if !std::mem::replace(&mut swipe.begun, true) {
            // Caught on a short way somewhere, it is measured from its end.
            let (at, to) = (self.camera.center.x, self.heading().center.x);
            swipe.from = if (to - at).abs() * zoom < GIVE {
                to
            } else {
                at
            };
            let (left, right) = self.ends(swipe.from);
            let end = at.clamp(left, right);
            swipe.hand = end + pull((at - end) * zoom) / zoom;
        }
        swipe.gone = swipe.gone + delta;
        swipe.hand -= delta.x / zoom;
        let gone = swipe.gone;
        if !swipe.sideways && gone.x.hypot(gone.y) >= TOLD {
            if gone.x.abs() < SIDEWAYS * gone.y.abs() {
                return false;
            }
            swipe.sideways = true;
        }
        let mut camera = self.camera;
        camera.pan(delta);
        if swipe.sideways {
            let (left, right) = self.ends(swipe.from);
            let end = swipe.hand.clamp(left, right);
            let pulled = (swipe.hand - end) * zoom;
            camera.center.x = end + give(pulled) / zoom;
            swipe.turning = (pulled / TURNS).clamp(-1., 1.);
        }
        self.move_camera(camera, cx);
        true
    }

    fn lift_off(&mut self, mut swipe: Swipe, cx: &mut Context<Self>) {
        // Nothing moved, so there is nothing to end.
        if !swipe.begun {
            self.swipe = None;
            return;
        }
        self.finish_after_input(false, cx);
        if !swipe.sideways {
            self.swipe = None;
            return;
        }
        let turning = std::mem::take(&mut swipe.turning);
        swipe.lifted = Some(clock::now());
        swipe.turned = turning.abs() >= 1.;
        self.swipe = Some(swipe);
        if swipe.turned {
            cx.emit(Intent::Turn {
                before: turning < 0.,
            });
            return;
        }
        self.end_swipe(cx);
    }

    /// What the system sends on once the fingers have lifted moves nothing
    /// after a turn or on the way back, and never goes further past an end.
    fn coast(&mut self, mut swipe: Swipe, delta: Point, cx: &mut Context<Self>) {
        swipe.lifted = Some(clock::now());
        self.swipe = Some(swipe);
        if swipe.turned || self.travel.is_some() {
            // It is still the same gesture, which no page may take.
            self.finish_after_input(false, cx);
            return;
        }
        let (left, right) = self.ends(swipe.from);
        let at = self.camera.center.x;
        let mut camera = self.camera;
        camera.pan(delta);
        camera.center.x = camera.center.x.clamp(left.min(at), right.max(at));
        self.move_camera(camera, cx);
    }
}
