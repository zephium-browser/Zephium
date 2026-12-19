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

use super::{held, Changed, Handler, Held, Pointer, Touch, Warm};
use crate::material::{focus_ring, mix, Edge, Outline, Reach, Relief};
use crate::movement::Slab;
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
}

pub(super) fn paint_slab(piece: &Piece, look: &Look, window: &mut Window) {
    let Piece {
        shade,
        bounds,
        corner,
        warm,
        tones: [away, over],
        lean,
    } = *piece;
    let corners = gpui::Corners::all(corner);
    paint_shadow(shade, bounds, corners, look, window);
    let tone = warm.tone(away, over, over);
    window.paint_quad(fill(bounds, tone).corner_radii(corner));
    let edge = look.edge(Relief::Raised, Reach::Control);
    let lit = edge.gain(look.edge.hover_gain);
    Outline::rounded(bounds, corner).paint(&warm.edge(edge, lit, lit).turned(lean), window);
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

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let slab = window.use_keyed_state((self.id.clone(), "slab"), cx, |_, _| None);
        let on = self.on;
        let press = self
            .change
            .map(|change| -> Handler { Rc::new(move |window, cx| change(!on, window, cx)) });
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
                                // Pushed, the slab stretches into its way.
                                let squeeze = if pointer == Pointer::Down {
                                    size::switch_stretch()
                                } else {
                                    px(0.)
                                };
                                let left = if on { inset + run - squeeze } else { inset };
                                let at = slide(&slab, left, width + squeeze, window, cx);
                                let part = f32::from(at.left() - inset) / f32::from(run);
                                let part = part.clamp(0., 1.);
                                window
                                    .paint_quad(fill(bounds, look.fill.groove).corner_radii(round));
                                // The ink runs to the far side of the slab and
                                // shares its corners.
                                let ink = (part * motion::ink_comes()).min(1.);
                                let filled = Bounds::new(
                                    bounds.origin,
                                    area(at.left() + at.width() + inset, bounds.size.height),
                                );
                                window.paint_quad(
                                    fill(filled, look.ink.primary.opacity(ink)).corner_radii(round),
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
                                let edge =
                                    look.edge(Relief::Raised, Reach::Control).gain(1. - part);
                                Outline::rounded(piece, end).paint(&edge.turned(at.lean()), window);
                            },
                        )
                        .size_full(),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(round, &look))
                    }),
            );
        touch.wire(el, press)
    }
}

/// How far an arrow key moves a slider.
const STEP: f32 = 0.05;

/// A value between 0 and 1 on a line.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    name: SharedString,
    value: f32,
    width: Pixels,
    scale: f32,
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
            held: Held::default(),
            change: None,
        }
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
        let (value, width) = (self.value, self.width);
        let grown = self.scale;
        let slab = area(size::slider_slab_w(), size::slider_slab_h()).map(|s| s * grown);
        let channel_h = size::channel() * grown;
        let corner = slab.height / 2.;
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let seen = place.clone();
        let pick = move |x: Pixels| {
            let b = seen.get();
            let run = f32::from(b.size.width - slab.width).max(1.);
            (f32::from(x - b.left() - slab.width / 2.) / run).clamp(0., 1.)
        };
        let change = self.change.filter(|_| !self.held.disabled);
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
                    move |bounds, _, window, _| {
                        let y = bounds.center().y;
                        let channel = Bounds::new(
                            point(bounds.left(), y - channel_h / 2.),
                            area(bounds.size.width, channel_h),
                        );
                        let round = channel_h / 2.;
                        window.paint_quad(fill(channel, look.fill.groove).corner_radii(round));
                        let x = bounds.left() + (bounds.size.width - slab.width) * value;
                        let amount = Bounds::new(
                            channel.origin,
                            area(x - bounds.left() + corner, channel_h),
                        );
                        window.paint_quad(fill(amount, look.ink.primary).corner_radii(round));
                        let piece = Bounds::new(point(x, y - slab.height / 2.), slab);
                        paint_slab(
                            &Piece {
                                shade: bounds,
                                bounds: piece,
                                corner,
                                warm,
                                tones: [look.fill.slab_off; 2],
                                lean: 0.,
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
        let (drag, keys) = (change.clone(), change.clone());
        let pick_drag = pick.clone();
        el.on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            change(pick(e.position.x), window, cx)
        })
        .on_mouse_move(move |e: &MouseMoveEvent, window, cx| {
            if e.dragging() {
                drag(pick_drag(e.position.x), window, cx)
            }
        })
        .on_key_down(move |e, window, cx| {
            let by = match e.keystroke.key.as_str() {
                "left" | "down" => -STEP,
                "right" | "up" => STEP,
                _ => return,
            };
            cx.stop_propagation();
            keys((value + by).clamp(0., 1.), window, cx);
        })
    }
}
