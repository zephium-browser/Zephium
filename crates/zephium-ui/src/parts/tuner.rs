//! How thorough somebody is to be: a row of fine strokes that rise around the
//! needle, from quick at the left to thorough at the right.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size as area, App, Bounds, DispatchPhase, ElementId, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::{Changed, Held, Touch};
use crate::material::focus_ring;
use crate::movement::{takes_pointer, Spring};
use crate::tokens::{motion, radius, size, space, ActiveLook, Look};

/// From one stroke to the next, and how wide each is.
const APART: f32 = 6.;
const WIDE: f32 = 1.5;
/// How high they stand far from the needle, at a stop, and at the needle.
const LOW: f32 = 7.;
const STOP: f32 = 12.;
const HIGH: f32 = 26.;
const NEEDLE: f32 = 34.;
/// How far to each side they rise with it.
const REACH: f32 = 21.;
/// A needle that goes fast lifts them a little more.
const PER_SPEED: f32 = 0.006;

/// The needle on its way, in points along the row.
struct Going(Option<Spring>);

#[derive(IntoElement)]
pub struct Tuner {
    id: ElementId,
    name: SharedString,
    at: usize,
    stops: usize,
    change: Option<Changed<usize>>,
}

impl Tuner {
    /// `name` says where it stands, for whoever hears it.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        at: usize,
        stops: usize,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            at,
            stops: stops.max(2),
            change: None,
        }
    }
    pub fn on_change(mut self, change: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
    pub fn height() -> Pixels {
        px(NEEDLE) + space::s4()
    }
}

/// Where the first and the last stop lie in a row this wide.
fn way(wide: f32) -> (f32, f32) {
    let edge = NEEDLE / 4.;
    (edge, (wide - edge * 2.).max(1.))
}

fn paint(
    bounds: Bounds<Pixels>,
    (needle, speed, stops): (f32, f32, usize),
    look: &Look,
    window: &mut Window,
) {
    let wide = f32::from(bounds.size.width);
    let (edge, run) = way(wide);
    let middle = bounds.center().y;
    let mut stroke = |x: f32, high: f32, thick: f32, ink: Hsla| {
        let at = point(bounds.left() + px(x - thick / 2.), middle - px(high / 2.));
        let stroke = Bounds::new(at, area(px(thick), px(high)));
        window.paint_quad(fill(stroke, ink).corner_radii(px(thick / 2.)));
    };
    let between = run / (stops - 1) as f32;
    // As many between two stops as fit, so that every stop has a stroke.
    let parts = (between / APART).round().max(1.);
    let step = between / parts;
    let many = (parts as usize) * (stops - 1);
    let lift = 1. + (speed.abs() * PER_SPEED).min(0.5);
    for n in 0..=many {
        let x = edge + step * n as f32;
        let away = (x - needle) / REACH;
        let near = (-away * away).exp();
        let low = match n % parts as usize {
            0 => STOP,
            _ => LOW,
        };
        let high = (low + (HIGH - LOW) * near * lift).min(NEEDLE);
        let ink = match x <= needle {
            true => look.ink.primary.opacity(0.42 + 0.5 * near),
            false => look.ink.primary.opacity(0.16 + 0.3 * near),
        };
        if (x - needle).abs() > APART * 0.7 {
            stroke(x, high, WIDE, ink);
        }
    }
    stroke(needle, NEEDLE, WIDE * 2., look.ink.primary);
}

impl RenderOnce for Tuner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let focus = touch.shows_focus(window);
        let (at, stops) = (self.at.min(self.stops - 1), self.stops);
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let seen = place.clone();
        let going = window.use_keyed_state((self.id.clone(), "needle"), cx, |_, _| Going(None));
        let grab =
            window.use_keyed_state((self.id.clone(), "drag"), cx, |_, _| None::<Bounds<Pixels>>);
        if !takes_pointer(window) && grab.read(cx).is_some() {
            grab.update(cx, |value, _| *value = None);
        }
        let pick = move |b: Bounds<Pixels>, x: Pixels| {
            let (edge, run) = way(b.size.width.into());
            let part = (f32::from(x - b.left()) - edge) / run;
            (part.clamp(0., 1.) * (stops - 1) as f32).round() as usize
        };
        let change = self.change;
        let (drag, tracking) = (change.clone(), grab.clone());
        let now = cx.background_executor().now();
        let row = canvas(
            move |bounds, _, _| place.set(bounds),
            move |bounds, _, window, cx| {
                if let Some(drag) = drag
                    && tracking.read(cx).is_some()
                {
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        if e.pressed_button != Some(MouseButton::Left) {
                            tracking.update(cx, |v, _| *v = None);
                        } else if let Some(track) = *tracking.read(cx) {
                            let to = pick(track, e.position.x);
                            if to != at {
                                drag(to, window, cx);
                            }
                        }
                    });
                }
                let (edge, run) = way(bounds.size.width.into());
                let to = edge + run * at as f32 / (stops - 1) as f32;
                let (needle, speed, moving) = going.update(cx, |going, _| {
                    let spring = going
                        .0
                        .get_or_insert_with(|| Spring::at(to, motion::lead()));
                    if spring.target() != to {
                        spring.aim(to, motion::trail(), look.reduce_motion);
                    }
                    let moving = spring.step(now);
                    (spring.value(), spring.velocity(), moving)
                });
                if moving {
                    window.request_animation_frame();
                }
                paint(bounds, (needle, speed, stops), &look, window);
            },
        );
        let el = div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.name)
            .aria_numeric_value(at as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value((stops - 1) as f64)
            .relative()
            .w_full()
            .flex_none()
            .h(Self::height())
            .cursor_pointer()
            .child(row.size_full())
            .when(focus, |el| el.child(focus_ring(radius::row(), &look)));
        let el = touch.wire(el, None);
        let Some(change) = change else {
            return el;
        };
        let keys = change.clone();
        let release = {
            let grab = grab.clone();
            move |_: &gpui::MouseUpEvent, _: &mut Window, cx: &mut App| {
                grab.update(cx, |value, _| *value = None);
            }
        };
        el.on_mouse_up(MouseButton::Left, release.clone())
            .on_mouse_up_out(MouseButton::Left, release)
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                grab.update(cx, |value, cx| {
                    *value = Some(seen.get());
                    cx.notify();
                });
                window.refresh();
                let to = pick(seen.get(), e.position.x);
                if to != at {
                    change(to, window, cx);
                }
            })
            .on_key_down(move |e, window, cx| {
                let to = match e.keystroke.key.as_str() {
                    "left" | "down" => at.saturating_sub(1),
                    "right" | "up" => (at + 1).min(stops - 1),
                    _ => return,
                };
                cx.stop_propagation();
                if to != at {
                    keys(to, window, cx);
                }
            })
    }
}

/// The same in the size of a sign, to stand before its name.
#[derive(IntoElement)]
pub struct Depth(pub f32);

impl RenderOnce for Depth {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const STROKES: usize = 5;
        let ink = cx.look().ink.primary;
        let part = self.0.clamp(0., 1.);
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let step = f32::from(bounds.size.width) / STROKES as f32;
                let needle = part * (STROKES - 1) as f32;
                for n in 0..STROKES {
                    let away = (n as f32 - needle) / 1.1;
                    let near = (-away * away).exp();
                    let high = f32::from(bounds.size.height) * (0.3 + 0.6 * near);
                    let ink = match n as f32 <= needle + 0.5 {
                        true => ink.opacity(0.5 + 0.4 * near),
                        false => ink.opacity(0.26),
                    };
                    let x = bounds.left() + px(step * (n as f32 + 0.5) - WIDE / 2.);
                    let at = point(x, bounds.center().y - px(high / 2.));
                    let stroke = Bounds::new(at, area(px(WIDE), px(high)));
                    window.paint_quad(fill(stroke, ink).corner_radii(px(WIDE / 2.)));
                }
            },
        )
        .flex_none()
        .size(size::icon_s())
    }
}
