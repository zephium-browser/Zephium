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

use super::{held, Changed, Handler, Held, Pointer, Touch};
use crate::material::{focus_ring, Edge, Outline, Reach, Relief};
use crate::motion::Slab;
use crate::tokens::{line, radius, size, ActiveLook, Depth, Look, DISABLED};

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

/// The floor of a groove, its edge in shade where it faces the light.
pub(super) fn paint_groove(
    bounds: Bounds<Pixels>,
    corner: Pixels,
    floor: Hsla,
    look: &Look,
    window: &mut Window,
) {
    window.paint_quad(fill(bounds, floor).corner_radii(corner));
    window.paint_inset_shadows(
        bounds,
        gpui::Corners::all(corner),
        &look.shadow(Depth::Sunken),
    );
    Outline::rounded(bounds, corner).paint(&look.edge(Relief::Sunken, Reach::Control), window);
}

/// A raised piece in a groove.
pub(super) struct Piece {
    /// Its shadow stays inside this.
    pub groove: Bounds<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub corner: Pixels,
    pub pointer: Pointer,
    /// How far the light on its edge has turned.
    pub lean: f32,
    /// The ink of the line that says where it stands.
    pub index: Option<Hsla>,
}

pub(super) fn paint_slab(piece: &Piece, look: &Look, window: &mut Window) {
    let Piece {
        groove,
        bounds,
        corner,
        pointer,
        lean,
        index,
    } = *piece;
    let corners = gpui::Corners::all(corner);
    window.with_content_mask(Some(ContentMask { bounds: groove }), |window| {
        window.paint_drop_shadows(bounds, corners, &look.shadow(Depth::Control));
    });
    let tone = match pointer {
        Pointer::Away => look.fill.slab,
        Pointer::Over | Pointer::Down => look.fill.slab_hover,
    };
    window.paint_quad(fill(bounds, tone).corner_radii(corner));
    let gain = match pointer {
        Pointer::Away => 1.,
        Pointer::Over | Pointer::Down => look.edge.hover_gain,
    };
    Outline::rounded(bounds, corner).paint(
        &look
            .edge(Relief::Slab, Reach::Control)
            .gain(gain)
            .turned(lean),
        window,
    );
    if let Some(ink) = index {
        let mark = area(size::INDEX_W, size::INDEX_H);
        let origin = bounds.center() - point(mark.width / 2., mark.height / 2.);
        window.paint_quad(fill(Bounds::new(origin, mark), ink).corner_radii(size::INDEX_W / 2.));
    }
}

/// On or off. The accent follows the slab across the groove.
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
        let inset = size::GROOVE_INSET;
        let width = (size::SWITCH_W - inset * 2.) / 2.;
        let el = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.name.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(size::SWITCH_W)
                    .h(size::SWITCH_H)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                let left = if on { inset + width } else { inset };
                                // Pushed, the slab leans a little into its way.
                                let squeeze = if pointer == Pointer::Down {
                                    inset
                                } else {
                                    px(0.)
                                };
                                let left = if on { left - squeeze } else { left };
                                let at = slide(&slab, left, width + squeeze, window, cx);
                                let corner = radius::ROW;
                                paint_groove(bounds, corner, look.fill.groove, &look, window);
                                let shown = at.left() - inset;
                                if shown > px(0.5) {
                                    // The colour runs to the far side of the
                                    // slab and shares its corners.
                                    let lit = Bounds::new(
                                        bounds.origin,
                                        area(
                                            (at.left() + at.width() + inset).min(bounds.size.width),
                                            bounds.size.height,
                                        ),
                                    );
                                    let part = f32::from(shown) / f32::from(width);
                                    window.paint_quad(
                                        fill(lit, look.accent.solid.opacity(part.min(1.)))
                                            .corner_radii(corner),
                                    );
                                }
                                let piece = Bounds::new(
                                    bounds.origin + point(at.left(), inset),
                                    area(at.width(), bounds.size.height - inset * 2.),
                                );
                                let index = if on {
                                    look.ink.primary
                                } else {
                                    look.ink.tertiary
                                };
                                paint_slab(
                                    &Piece {
                                        groove: bounds,
                                        bounds: piece,
                                        corner: radius::inner(corner, inset),
                                        pointer,
                                        lean: at.lean(),
                                        index: Some(index),
                                    },
                                    &look,
                                    window,
                                );
                            },
                        )
                        .size_full(),
                    )
                    .when(touch.shows_focus(window), |el| {
                        el.child(focus_ring(radius::ROW, &look))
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
            width: px(200.),
            held: Held::default(),
            change: None,
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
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
        let pointer = touch.pointer(cx);
        let focus = touch.shows_focus(window);
        let (value, width) = (self.value, self.width);
        let slab = area(size::SLIDER_SLAB_W, size::SLIDER_SLAB_H);
        let corner = radius::inner(radius::ROW, size::GROOVE_INSET);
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
            .h(size::CONTROL_S)
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .child(
                canvas(
                    move |bounds, _, _| place.set(bounds),
                    move |bounds, _, window, _| {
                        let y = bounds.center().y;
                        let channel = Bounds::new(
                            point(bounds.left(), y - size::CHANNEL / 2.),
                            area(bounds.size.width, size::CHANNEL),
                        );
                        let round = size::CHANNEL / 2.;
                        paint_groove(channel, round, look.fill.groove, &look, window);
                        let x = bounds.left() + (bounds.size.width - slab.width) * value;
                        let amount = Bounds::new(
                            channel.origin,
                            area(x - bounds.left() + corner, size::CHANNEL),
                        );
                        window.paint_quad(fill(amount, look.ink.primary).corner_radii(round));
                        let piece = Bounds::new(point(x, y - slab.height / 2.), slab);
                        paint_slab(
                            &Piece {
                                groove: bounds,
                                bounds: piece,
                                corner,
                                pointer,
                                lean: 0.,
                                index: Some(look.ink.primary),
                            },
                            &look,
                            window,
                        );
                        if focus {
                            let out = line::FOCUS + line::EDGE;
                            let ring = Bounds::new(
                                piece.origin - point(out, out),
                                area(slab.width + out * 2., slab.height + out * 2.),
                            );
                            Outline::rounded(ring, corner + out)
                                .paint(&Edge::closed(look.accent.solid, line::FOCUS), window);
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
