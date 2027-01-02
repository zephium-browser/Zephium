//! A full circle that is turned to say how long, and runs back as the time
//! goes. One turn is an hour; a longer time goes round again.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use gpui::{
    canvas, div, fill, point, size as area, AnyElement, App, Bounds, ElementId, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, PathBuilder, PathStyle, Pixels, Point, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StrokeOptions, Styled, Window,
};

use super::slide::{paint_slab, Piece};
use super::{Changed, Held, Touch};
use crate::material::{Edge, Outline};
use crate::tokens::{line, size, ActiveLook as _, Look};

const HOUR: f32 = 60.;
/// How much of its side the ring is thick.
const THICK: f32 = 0.055;
/// The same while it waits.
const THIN: f32 = 0.018;

fn at(center: Point<Pixels>, radius: Pixels, turn: f32) -> Point<Pixels> {
    let (sin, cos) = (turn * TAU).sin_cos();
    point(center.x + radius * sin, center.y - radius * cos)
}

/// The line from the top to `turn`, going with the clock.
fn arc(center: Point<Pixels>, radius: Pixels, thick: Pixels, turn: f32) -> PathBuilder {
    let mut path = PathBuilder::stroke(thick).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: f32::from(thick),
        line_cap: gpui::LineCap::Round,
        line_join: gpui::LineJoin::Round,
        ..Default::default()
    }));
    let radii = point(radius, radius);
    path.move_to(at(center, radius, 0.));
    // An arc is told apart from its other half only below a half turn.
    let parts = (turn / 0.4).ceil().max(1.) as usize;
    for part in 1..=parts {
        let to = at(center, radius, turn * part as f32 / parts as f32);
        path.arc_to(radii, gpui::px(0.), false, true, to);
    }
    path
}

/// How much of something is full, in the size of a sign.
#[derive(IntoElement)]
pub struct Share(pub f32);

impl RenderOnce for Share {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let part = self.0.clamp(0., 1.);
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let thick = line::focus();
                let ring = Ring::within(bounds, thick);
                for (part, ink) in [(1., look.track()), (part, look.ink.secondary)] {
                    // A whole turn has no end to go to.
                    let part = part.min(0.999);
                    if part > 0.
                        && let Ok(path) = arc(ring.center, ring.radius, thick, part).build()
                    {
                        window.paint_path(path, ink);
                    }
                }
            },
        )
        .flex_none()
        .size(size::key_sign())
    }
}

struct Ring {
    center: Point<Pixels>,
    radius: Pixels,
    thick: Pixels,
}

impl Ring {
    fn within(bounds: Bounds<Pixels>, thick: Pixels) -> Self {
        Self {
            center: bounds.center(),
            radius: (bounds.size.width - thick) / 2.,
            thick,
        }
    }
    fn paint_way(&self, ink: Hsla, window: &mut Window) {
        let out = self.radius + self.thick / 2.;
        let bounds = Bounds::centered_at(self.center, area(out * 2., out * 2.));
        Outline::rounded(bounds, out).paint(&Edge::closed(ink, self.thick), window);
    }
    fn paint_time(&self, minutes: f32, ink: Hsla, look: &Look, window: &mut Window) {
        let turns = minutes / HOUR;
        // The hours that are full lie under the one that is not.
        let rest = if turns > 1. {
            self.paint_way(look.ink.tertiary, window);
            turns - (turns.ceil() - 1.)
        } else {
            turns
        };
        if rest >= 0.999 {
            self.paint_way(ink, window);
        } else if rest > 0. {
            let path = arc(self.center, self.radius, self.thick, rest).build();
            if let Ok(path) = path {
                window.paint_path(path, ink);
            }
        }
    }
}

/// The same circle as large as a sign, to say how much is left.
#[derive(IntoElement)]
pub struct DialMark {
    minutes: f32,
    side: Pixels,
}

impl DialMark {
    pub fn new(minutes: f32) -> Self {
        Self {
            minutes,
            side: size::icon_l(),
        }
    }
    pub fn side(mut self, side: Pixels) -> Self {
        self.side = side;
        self
    }
}

impl RenderOnce for DialMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let minutes = self.minutes;
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let ring = Ring::within(bounds, line::mark() * 1.5);
                ring.paint_way(look.fill.groove, window);
                ring.paint_time(minutes, look.ink.primary, &look, window);
            },
        )
        .flex_none()
        .size(self.side)
    }
}

/// How long, to turn. Without `on_change` it only shows how much is left.
#[derive(IntoElement)]
pub struct Dial {
    id: ElementId,
    name: SharedString,
    minutes: f32,
    range: [f32; 2],
    side: Pixels,
    middle: Option<AnyElement>,
    /// How far it has come forward from its rest.
    forward: f32,
    change: Option<Changed<u16>>,
}

/// Where a turn has come to, in minutes that are not rounded yet.
#[derive(Clone, Copy)]
struct Turn {
    center: Point<Pixels>,
    last: f32,
    minutes: f32,
}

impl Dial {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, minutes: f32) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            minutes,
            range: [5., 180.],
            side: size::menu_choices(),
            middle: None,
            forward: 1.,
            change: None,
        }
    }
    pub fn range(mut self, least: u16, most: u16) -> Self {
        self.range = [least.into(), most.into()];
        self
    }
    pub fn side(mut self, side: Pixels) -> Self {
        self.side = side;
        self
    }
    /// What stands inside the circle.
    pub fn middle(mut self, middle: impl IntoElement) -> Self {
        self.middle = Some(middle.into_any_element());
        self
    }
    /// At nothing it lies thin and quiet, at one it is what matters.
    pub fn forward(mut self, part: f32) -> Self {
        self.forward = part.clamp(0., 1.);
        self
    }
    pub fn on_change(mut self, change: impl Fn(u16, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

/// How far round a point stands, from the top and with the clock.
fn turn_of(center: Point<Pixels>, p: Point<Pixels>) -> f32 {
    let (x, y) = (f32::from(p.x - center.x), f32::from(p.y - center.y));
    (x.atan2(-y) / TAU).rem_euclid(1.)
}

/// The shorter way from one place on the circle to another.
fn by(last: f32, now: f32) -> f32 {
    (now - last + 0.5).rem_euclid(1.) - 0.5
}

fn fives(minutes: f32, [least, most]: [f32; 2]) -> f32 {
    ((minutes / 5.).round() * 5.).clamp(least, most)
}

impl RenderOnce for Dial {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let focus = touch.shows_focus(window);
        let (side, range, minutes) = (self.side, self.range, self.minutes);
        let forward = self.forward;
        let thick = side * (THIN + (THICK - THIN) * forward);
        let ink = crate::material::mix(look.ink.secondary, look.ink.primary, forward);
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let seen = place.clone();
        let turned = window.use_keyed_state((self.id.clone(), "turn"), cx, |_, _| None::<Turn>);
        if !crate::movement::takes_pointer(window) && turned.read(cx).is_some() {
            turned.update(cx, |turn, _| *turn = None);
        }
        let tracking = turned.clone();
        let turns = self.change.clone();
        let sets = turns.is_some();
        let picture = canvas(
            move |bounds, _, _| place.set(bounds),
            move |bounds, _, window, cx| {
                if let Some(change) = turns
                    && tracking.read(cx).is_some()
                {
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != gpui::DispatchPhase::Capture {
                            return;
                        }
                        if e.pressed_button != Some(MouseButton::Left) {
                            tracking.update(cx, |v, _| *v = None);
                        } else if let Some(mut turn) = *tracking.read(cx) {
                            let now = turn_of(turn.center, e.position);
                            let next = turn.minutes + by(turn.last, now) * HOUR;
                            turn.minutes = next.clamp(range[0], range[1]);
                            turn.last = now;
                            tracking.update(cx, |v, _| *v = Some(turn));
                            change(fives(turn.minutes, range) as u16, window, cx);
                        }
                    });
                }
                // The line keeps its middle as it grows.
                let ring = Ring {
                    center: bounds.center(),
                    radius: side * (1. - THICK) / 2.,
                    thick,
                };
                ring.paint_way(look.fill.groove, window);
                // Every five minutes has its place, a quarter a longer one.
                for five in 0..12 {
                    let quarter = five % 3 == 0;
                    let dot = if quarter {
                        line::dot() * 2.
                    } else {
                        line::dot() * 1.5
                    };
                    let inside = ring.radius - side * THICK * 1.4;
                    let mark = at(ring.center, inside, five as f32 / 12.);
                    let ink = if quarter {
                        look.ink.tertiary
                    } else {
                        look.ink.faint
                    };
                    let mark = Bounds::centered_at(mark, area(dot, dot));
                    window.paint_quad(fill(mark, ink).corner_radii(dot / 2.));
                }
                ring.paint_time(minutes, ink, &look, window);
                if !sets {
                    return;
                }
                let knob = side * THICK * (1.3 + 0.6 * forward);
                let middle = at(ring.center, ring.radius, minutes / HOUR);
                let knob = Bounds::centered_at(middle, area(knob, knob));
                paint_slab(
                    &Piece {
                        shade: bounds.dilate(knob.size.width),
                        bounds: knob,
                        corner: knob.size.width / 2.,
                        warm,
                        tones: [look.fill.slab_off, look.fill.slab_off],
                        lean: minutes / HOUR * 2. * PI,
                        part: 1.,
                    },
                    &look,
                    window,
                );
                if focus {
                    let ring = knob.dilate(line::focus() + line::focus_gap());
                    Outline::rounded(ring, ring.size.width / 2.)
                        .paint(&Edge::closed(look.focus, line::focus()), window);
                }
            },
        )
        .absolute()
        .inset_0();
        let el = div()
            .id(self.id)
            .role(if sets { Role::Slider } else { Role::Image })
            .aria_label(self.name)
            .aria_numeric_value(f64::from(minutes))
            .aria_min_numeric_value(f64::from(range[0]))
            .aria_max_numeric_value(f64::from(range[1]))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .child(picture)
            .children(self.middle);
        let Some(change) = self.change else {
            return el;
        };
        let keys = change.clone();
        let release = {
            let turned = turned.clone();
            move |_: &gpui::MouseUpEvent, _: &mut Window, cx: &mut App| {
                turned.update(cx, |turn, _| *turn = None);
            }
        };
        touch
            .wire(el, None)
            .cursor_pointer()
            .on_mouse_up(MouseButton::Left, release.clone())
            .on_mouse_up_out(MouseButton::Left, release)
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                let center = seen.get().center();
                let now = turn_of(center, e.position);
                // A press on the ring goes there; the hour it is in stays.
                let here = (minutes / HOUR).rem_euclid(1.);
                let next = (minutes + by(here, now) * HOUR).clamp(range[0], range[1]);
                turned.update(cx, |turn, cx| {
                    *turn = Some(Turn {
                        center,
                        last: now,
                        minutes: next,
                    });
                    cx.notify();
                });
                window.refresh();
                change(fives(next, range) as u16, window, cx);
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                let by = match e.keystroke.key.as_str() {
                    "left" | "down" => -5.,
                    "right" | "up" => 5.,
                    _ => return,
                };
                cx.stop_propagation();
                keys(fives(minutes + by, range) as u16, window, cx);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_past_the_top_goes_on_into_the_next_hour() {
        assert!((by(0.95, 0.05) - 0.1).abs() < 0.001);
        assert!((by(0.05, 0.95) + 0.1).abs() < 0.001);
        assert_eq!(fives(57.6, [5., 180.]), 60.);
        assert_eq!(fives(1., [5., 180.]), 5.);
    }
}
