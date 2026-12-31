//! Things that slide: a piece of the panel moves in a groove and uncovers
//! what is under it. A switch is a slider with two stops.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, size as area, App, Bounds, ContentMask, ElementId, Entity, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window,
};

use super::{held, Changed, Held, Touch, Warm};
use crate::material::{focus_ring, mix, Edge, Outline, Reach, Relief};
use crate::movement::{takes_pointer, Slab};
use crate::tokens::{line, motion, opacity, size, ActiveLook, Depth, Look};

/// Moves the slab of the control `id` toward `left`, `width` and says where it
/// is now. Asks for another frame only while it moves.
pub(super) fn slide(
    slab: &Entity<Option<Slab>>,
    left: Pixels,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Slab {
    let now = cx.background_executor().now();
    let reduce = cx.look().reduce_motion;
    let (slab, moving) = slab.update(cx, |slot, _| {
        let slab = slot.get_or_insert_with(|| Slab::at(left, width));
        slab.aim(left, width, reduce);
        let moving = slab.step(now);
        (*slab, moving)
    });
    if moving {
        window.request_animation_frame();
    }
    slab
}

/// A raised piece in a groove.
pub(super) struct Piece {
    /// Where its shadow may fall.
    pub shade: Bounds<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub corner: Pixels,
    pub warm: Warm,
    /// Its colour, away from the pointer and under it.
    pub tones: [Hsla; 2],
    /// How far the light on its edge has turned.
    pub lean: f32,
    /// How much of it is there.
    pub part: f32,
}

pub(super) fn paint_slab(piece: &Piece, look: &Look, window: &mut Window) {
    let Piece {
        shade,
        bounds,
        corner,
        warm,
        tones: [away, over],
        lean,
        part,
    } = *piece;
    if part <= 0. {
        return;
    }
    let corners = gpui::Corners::all(corner);
    if part == 1. {
        paint_shadow(shade, bounds, corners, look, window);
    }
    let tone = warm.tone(away, over, over);
    let tone = tone.opacity(part);
    window.paint_quad(fill(bounds, tone).corner_radii(corner));
    let edge = look.edge(Relief::Raised, Reach::Control);
    let lit = edge.gain(look.edge.hover_gain);
    let edge = warm.edge(edge, lit, lit).turned(lean).gain(part);
    Outline::rounded(bounds, corner).paint(&edge, window);
}

/// The shadow of a slab, inside `shade`.
fn paint_shadow(
    shade: Bounds<Pixels>,
    slab: Bounds<Pixels>,
    corners: gpui::Corners<Pixels>,
    look: &Look,
    window: &mut Window,
) {
    window.with_content_mask(Some(ContentMask { bounds: shade }), |window| {
        window.paint_drop_shadows(slab, corners, &look.shadow(Depth::Slab));
    });
}

/// On or off. On, its groove is full of ink.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    name: SharedString,
    on: bool,
    held: Held,
    change: Option<Changed<bool>>,
}

held!(Switch);

impl Switch {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            on,
            held: Held::default(),
            change: None,
        }
    }
    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

#[derive(Default)]
struct Thumb {
    grab: Option<Pixels>,
    drag: Option<f32>,
    part: f32,
    start: Option<(std::time::Instant, f32, bool)>,
}

impl Thumb {
    fn position(&mut self, on: bool, reduce: bool, window: &mut Window, cx: &App) -> f32 {
        if let Some(part) = self.drag {
            self.start = None;
            self.part = part;
            return part;
        }
        let target = f32::from(on);
        if reduce || self.part == target {
            self.start = None;
            self.part = target;
            return target;
        }
        let now = cx.background_executor().now();
        if self.start.is_none_or(|(_, _, to)| to != on) {
            self.start = Some((now, self.part, on));
        }
        if let Some((start, from, _)) = self.start {
            let t =
                (now.duration_since(start).as_secs_f32() / motion::switch().as_secs_f32()).min(1.);
            self.part = target + (from - target) * (1. - t).powi(3);
            if t < 1. {
                window.request_animation_frame();
            } else {
                self.start = None;
            }
        }
        self.part
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let on = self.on;
        let thumb = window.use_keyed_state((self.id.clone(), "thumb"), cx, move |_, _| Thumb {
            part: f32::from(on),
            ..Default::default()
        });
        // A drag listens across the window and can otherwise commit on an
        // outside release after the panel has closed.
        if !takes_pointer(window) && thumb.read(cx).grab.is_some() {
            thumb.update(cx, |v, _| {
                v.grab = None;
                v.drag = None;
            });
        }
        let state = thumb.clone();
        let change = self.change.filter(|_| !self.held.disabled);
        let active = change.is_some();
        let inset = size::groove_inset();
        let width = size::switch_slab();
        let run = size::switch_w() - inset * 2. - width;
        let round = size::switch_h() / 2.;
        let el = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.name.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(size::switch_w())
                    .h(size::switch_h())
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                let part = state.update(cx, |v, cx| {
                                    v.position(on, look.reduce_motion, window, cx)
                                });
                                if active && state.read(cx).grab.is_some() {
                                    let state = state.clone();
                                    window.on_mouse_event(
                                        move |e: &MouseMoveEvent, phase, _, cx| {
                                            if phase != gpui::DispatchPhase::Capture {
                                                return;
                                            }
                                            state.update(cx, |v, cx| {
                                                let Some(start) = v.grab else { return };
                                                if e.pressed_button != Some(MouseButton::Left) {
                                                    v.grab = None;
                                                    v.drag = None;
                                                    cx.notify();
                                                    return;
                                                }
                                                let dx = e.position.x - start;
                                                if v.drag.is_some() || dx.abs() > inset {
                                                    v.drag = Some(
                                                        (f32::from(on) + dx / run).clamp(0., 1.),
                                                    );
                                                    cx.notify();
                                                }
                                            });
                                        },
                                    );
                                }
                                let squeeze = if warm.down {
                                    size::switch_stretch()
                                } else {
                                    px(0.)
                                };
                                let at = Slab::at(inset + (run - squeeze) * part, width + squeeze);
                                let groove =
                                    warm.tone(look.fill.groove, look.fill.hover, look.fill.pressed);
                                window.paint_quad(fill(bounds, groove).corner_radii(round));
                                Outline::rounded(bounds, round)
                                    .paint(&look.edge(Relief::Sunken, Reach::Control), window);
                                // The ink runs to the far side of the slab and
                                // shares its corners.
                                let ink = part;
                                let filled = Bounds::new(
                                    bounds.origin,
                                    area(at.left() + at.width() + inset, bounds.size.height),
                                );
                                window.paint_quad(
                                    fill(filled, look.accent.solid.opacity(ink))
                                        .corner_radii(round),
                                );
                                let piece = Bounds::new(
                                    bounds.origin + point(at.left(), inset),
                                    area(at.width(), bounds.size.height - inset * 2.),
                                );
                                let tone = mix(look.fill.slab_off, look.fill.slab_on, part);
                                let end = piece.size.height / 2.;
                                let ends = gpui::Corners::all(end);
                                paint_shadow(bounds, piece, ends, &look, window);
                                window.paint_quad(fill(piece, tone).corner_radii(end));
                                // A piece in the ink needs no light to stand out.
                                let edge = look
                                    .edge(Relief::Raised, Reach::Control)
                                    .gain(1. + warm.heat * 0.3);
                                Outline::rounded(piece, end).paint(&edge.turned(at.lean()), window);
                                // A ring that closes to a line on its way: off and
                                // on, for an eye that can't tell the inks apart.
                                let ground = if tone.l > 0.5 {
                                    gpui::black()
                                } else {
                                    gpui::white()
                                };
                                let side = size::switch_mark();
                                let thin = line::focus();
                                let mark = area(side + (thin - side) * part, side);
                                window.paint_quad(gpui::quad(
                                    Bounds::centered_at(piece.center(), mark),
                                    mark.width / 2.,
                                    gpui::transparent_black(),
                                    thin.min(mark.width / 2.),
                                    ground.opacity(0.4 + 0.45 * part),
                                    gpui::BorderStyle::Solid,
                                ));
                            },
                        )
                        .size_full(),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(round, &look))
                    }),
            );
        let el = touch.wire(el, None);
        let Some(change) = change else { return el };
        let release = |outside: bool| {
            let thumb = thumb.clone();
            let change = change.clone();
            move |_: &gpui::MouseUpEvent, w: &mut Window, cx: &mut App| {
                let next = thumb.update(cx, |v, cx| {
                    v.grab.take()?;
                    cx.notify();
                    v.drag
                        .take()
                        .map(|p| p >= 0.5)
                        .or_else(|| (!outside).then_some(!on))
                });
                if let Some(next) = next.filter(|n| *n != on) {
                    change(next, w, cx);
                }
            }
        };
        el.on_mouse_up(MouseButton::Left, release(false))
            .on_mouse_up_out(MouseButton::Left, release(true))
            .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                thumb.update(cx, |v, cx| {
                    v.grab = Some(e.position.x);
                    v.drag = None;
                    cx.notify();
                });
            })
            .on_click(move |e, w, cx| {
                // A pointer release has already resolved its drag above.
                if !matches!(e, gpui::ClickEvent::Mouse(_)) {
                    cx.stop_propagation();
                    change(!on, w, cx);
                }
            })
    }
}

/// How far an arrow key moves a slider.
const STEP: f32 = 0.05;

/// A value between 0 and 1 on a line.
/// A channel that goes from one colour to the next.
fn paint_way(channel: Bounds<Pixels>, colours: &[Hsla], window: &mut Window) {
    let (count, round) = (colours.len() - 1, channel.size.height / 2.);
    let at = |i: usize| channel.left() + (channel.size.width * (i as f32 / count as f32)).floor();
    for (i, pair) in colours.windows(2).enumerate() {
        let (left, right) = (at(i), at(i + 1));
        let part = Bounds::new(
            point(left, channel.top()),
            area(right - left, channel.size.height),
        );
        let round = |here: bool| if here { round } else { px(0.) };
        let (first, last) = (round(i == 0), round(i + 1 == count));
        let way = gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(pair[0], 0.),
            gpui::linear_color_stop(pair[1], 1.),
        );
        window.paint_quad(fill(part, way).corner_radii(gpui::Corners {
            top_left: first,
            bottom_left: first,
            top_right: last,
            bottom_right: last,
        }));
    }
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    name: SharedString,
    value: f32,
    width: Pixels,
    scale: f32,
    intervals: Option<usize>,
    /// The colours it goes through, where it picks one.
    through: Rc<[Hsla]>,
    held: Held,
    change: Option<Changed<f32>>,
}

held!(Slider);

impl Slider {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, value: f32) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            value: value.clamp(0., 1.),
            width: size::slider(),
            scale: 1.,
            intervals: None,
            through: Rc::from([]),
            held: Held::default(),
            change: None,
        }
    }
    /// It picks a colour: the way it slides shows them, from one to the next.
    pub fn through(mut self, colours: Vec<Hsla>) -> Self {
        self.through = colours.into();
        self
    }
    /// Snap the pointer and arrow keys to the same visible stops.
    pub fn stops(mut self, count: usize) -> Self {
        self.intervals = Some(count.clamp(2, 64) - 1);
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    /// Grows everything but its width, which is given as it is seen.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
    pub fn on_change(mut self, change: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(change));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let focus = touch.shows_focus(window);
        let intervals = self.intervals;
        let through = self.through;
        let snap = move |x: f32| intervals.map_or(x, |n| (x * n as f32).round() / n as f32);
        let step = intervals.map_or(STEP, |n| 1. / n as f32);
        let (value, width) = (snap(self.value), self.width);
        let grown = self.scale;
        let slab = area(size::slider_slab_w(), size::slider_slab_h()).map(|s| s * grown);
        let channel_h = size::channel() * grown;
        let corner = slab.height / 2.;
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let seen = place.clone();
        let grab = window.use_keyed_state((self.id.clone(), "slide-drag"), cx, |_, _| {
            None::<Bounds<Pixels>>
        });
        if !takes_pointer(window) && grab.read(cx).is_some() {
            grab.update(cx, |value, _| *value = None);
        }
        let pick = move |b: Bounds<Pixels>, x: Pixels| {
            let run = f32::from(b.size.width - slab.width).max(1.);
            snap((f32::from(x - b.left() - slab.width / 2.) / run).clamp(0., 1.))
        };
        let change = self.change.filter(|_| !self.held.disabled);
        // Keep the original track while changing spacing moves the layout.
        // A drag that began over a different control must never edit this one.
        let tracking = grab.clone();
        let drag = change.clone();
        let el = div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.name)
            .aria_numeric_value(value as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(1.)
            .relative()
            .flex_none()
            .w(width)
            .h(size::control_s() * grown)
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .child(
                canvas(
                    move |bounds, _, _| place.set(bounds),
                    move |bounds, _, window, cx| {
                        if let Some(drag) = drag
                            && tracking.read(cx).is_some()
                        {
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                                if phase != gpui::DispatchPhase::Capture {
                                    return;
                                }
                                if e.pressed_button != Some(MouseButton::Left) {
                                    tracking.update(cx, |v, _| *v = None);
                                } else if let Some(track) = *tracking.read(cx) {
                                    drag(pick(track, e.position.x), window, cx);
                                }
                            });
                        }
                        let y = bounds.center().y;
                        let channel = Bounds::new(
                            point(bounds.left(), y - channel_h / 2.),
                            area(bounds.size.width, channel_h),
                        );
                        let round = channel_h / 2.;
                        if through.len() > 1 {
                            paint_way(channel, &through, window);
                        } else {
                            window.paint_quad(fill(channel, look.fill.groove).corner_radii(round));
                        }
                        let x = bounds.left() + (bounds.size.width - slab.width) * value;
                        let amount = Bounds::new(
                            channel.origin,
                            area(x - bounds.left() + corner, channel_h),
                        );
                        if through.is_empty() {
                            let ink = look.ink.primary;
                            window.paint_quad(fill(amount, ink).corner_radii(round));
                        }
                        if let Some(n) = intervals.filter(|_| through.is_empty()) {
                            let dot = channel_h * 0.6;
                            for i in 0..=n {
                                let stop = i as f32 / n as f32;
                                let center = bounds.left()
                                    + slab.width / 2.
                                    + (bounds.size.width - slab.width) * stop;
                                let mark = Bounds::new(
                                    point(center - dot / 2., y - dot / 2.),
                                    area(dot, dot),
                                );
                                let ink = if stop < value {
                                    look.tone.well
                                } else {
                                    look.ink.secondary
                                };
                                window.paint_quad(fill(mark, ink).corner_radii(dot / 2.));
                            }
                        }
                        let piece = Bounds::new(point(x, y - slab.height / 2.), slab);
                        paint_slab(
                            &Piece {
                                shade: bounds,
                                bounds: piece,
                                corner,
                                warm,
                                tones: [look.fill.slab_off; 2],
                                lean: 0.,
                                part: 1.,
                            },
                            &look,
                            window,
                        );
                        if focus {
                            let out = line::focus() + line::focus_gap();
                            let ring = Bounds::new(
                                piece.origin - point(out, out),
                                area(slab.width + out * 2., slab.height + out * 2.),
                            );
                            Outline::rounded(ring, corner + out)
                                .paint(&Edge::closed(look.focus, line::focus()), window);
                        }
                    },
                )
                .size_full(),
            );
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
                change(pick(seen.get(), e.position.x), window, cx)
            })
            .on_key_down(move |e, window, cx| {
                let by = match e.keystroke.key.as_str() {
                    "left" | "down" => -step,
                    "right" | "up" => step,
                    _ => return,
                };
                cx.stop_propagation();
                keys((value + by).clamp(0., 1.), window, cx);
            })
    }
}
