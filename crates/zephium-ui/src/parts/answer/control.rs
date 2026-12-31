//! What the person can change about an answer: a value on a line, or one of
//! a few choices. The result changes as it is moved.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, size as area, App, Bounds, Div, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{words, Scale};
use crate::material::{Edge, Lit as _, Outline, Reach, Relief};
use crate::parts::slide::{paint_slab, Piece};
use crate::parts::{Changed, Typed as _, Warm};
use crate::tokens::{line, size, space, text, ActiveLook, Depth, Look};

#[derive(Clone)]
pub enum Setting {
    /// How far along the line it is, the value as it is read, and how far
    /// one step goes.
    Along {
        at: f32,
        shown: SharedString,
        ends: (SharedString, SharedString),
        step: f32,
    },
    Choice {
        names: Vec<SharedString>,
        chosen: usize,
    },
}

#[derive(IntoElement)]
pub struct Dial {
    pub id: u16,
    pub name: SharedString,
    pub setting: Setting,
    /// How far along the line it was set, or the place of the choice.
    pub change: Changed<f32>,
    pub scale: Scale,
}

impl RenderOnce for Dial {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let name = words(self.name.clone(), text::label(), 1, look.ink.secondary, s);
        let column = div().flex().flex_col().gap(s.of(space::s6()));
        match self.setting {
            Setting::Along {
                at,
                shown,
                ends,
                step,
            } => column
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(s.of(space::s12()))
                        .child(name)
                        .child(
                            words(shown.clone(), text::title(), 1, look.ink.primary, s)
                                .flex_none()
                                .figures(),
                        ),
                )
                .child(along(
                    (self.id, self.name, shown),
                    at.clamp(0., 1.),
                    step,
                    self.change,
                    s,
                    (window, cx),
                ))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(words(ends.0, text::caption(), 1, look.ink.tertiary, s).figures())
                        .child(words(ends.1, text::caption(), 1, look.ink.tertiary, s).figures()),
                ),
            Setting::Choice { names, chosen } => {
                column
                    .child(name)
                    .child(choice(self.id, names, chosen, self.change, &look, s))
            }
        }
    }
}

fn along(
    (id, name, shown): (u16, SharedString, SharedString),
    at: f32,
    step: f32,
    change: Changed<f32>,
    s: Scale,
    (window, cx): (&mut Window, &mut App),
) -> impl IntoElement {
    let look = cx.look();
    let slab = area(s.of(size::slider_slab_w()), s.of(size::slider_slab_h()));
    let channel = s.of(size::channel());
    let corner = slab.height / 2.;
    let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let seen = place.clone();
    let pick = move |x: Pixels| {
        let b = seen.get();
        let run = f32::from(b.size.width - slab.width).max(1.);
        (f32::from(x - b.left() - slab.width / 2.) / run).clamp(0., 1.)
    };
    let focus = window
        .use_keyed_state(("dial", id as usize), cx, |_, cx| {
            cx.focus_handle().tab_stop(true)
        })
        .read(cx)
        .clone();
    // Once held, it follows the hand wherever that goes.
    let held = window.use_keyed_state(("dial-held", id as usize), cx, |_, _| false);
    let (hold, follow) = (held.clone(), held.read(cx).to_owned());
    let ring = focus.is_focused(window) && window.last_input_was_keyboard();
    let (press, drag, keys) = (change.clone(), change.clone(), change);
    let picked = pick.clone();
    div()
        .id(("along", id as usize))
        .role(Role::Slider)
        .aria_label(format!("{name}: {shown}"))
        .aria_numeric_value(at as f64)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(1.)
        .track_focus(&focus)
        .h(s.of(size::control_s()))
        .cursor_pointer()
        .child(
            canvas(
                move |bounds, _, _| place.set(bounds),
                move |bounds, _, window, _| {
                    if follow {
                        let (picked, drag, held) = (picked.clone(), drag.clone(), held.clone());
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                            if !phase.bubble() {
                                return;
                            }
                            if e.dragging() {
                                drag(picked(e.position.x), window, cx)
                            } else {
                                held.update(cx, |held, _| *held = false)
                            }
                        });
                    }
                    let y = bounds.center().y;
                    let groove = Bounds::new(
                        point(bounds.left(), y - channel / 2.),
                        area(bounds.size.width, channel),
                    );
                    window.paint_quad(fill(groove, look.fill.groove).corner_radii(channel / 2.));
                    let x = bounds.left() + (bounds.size.width - slab.width) * at;
                    let amount =
                        Bounds::new(groove.origin, area(x - bounds.left() + corner, channel));
                    window.paint_quad(fill(amount, look.ink.primary).corner_radii(channel / 2.));
                    let piece = Bounds::new(point(x, y - slab.height / 2.), slab);
                    paint_slab(
                        &Piece {
                            shade: bounds,
                            bounds: piece,
                            corner,
                            warm: Warm {
                                down: false,
                                heat: 0.,
                            },
                            tones: [look.fill.slab_off; 2],
                            lean: 0.,
                            part: 1.,
                        },
                        &look,
                        window,
                    );
                    if ring {
                        let out = line::focus() + line::focus_gap();
                        let around = Bounds::new(
                            piece.origin - point(out, out),
                            area(slab.width + out * 2., slab.height + out * 2.),
                        );
                        Outline::rounded(around, corner + out)
                            .paint(&Edge::closed(look.focus, line::focus()), window);
                    }
                },
            )
            .size_full(),
        )
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            hold.update(cx, |held, _| *held = true);
            press(pick(e.position.x), window, cx)
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let to = match e.keystroke.key.as_str() {
                "left" | "down" => at - step,
                "right" | "up" => at + step,
                "home" => 0.,
                "end" => 1.,
                _ => return,
            };
            cx.stop_propagation();
            keys(to.clamp(0., 1.), window, cx);
        })
}

fn choice(
    id: u16,
    names: Vec<SharedString>,
    chosen: usize,
    change: Changed<f32>,
    look: &Look,
    s: Scale,
) -> Div {
    let inset = s.of(size::track_inset());
    let h = s.of(size::control_m());
    let corner = h / 2.;
    let focus = look.focus;
    div().flex().child(
        div()
            .flex()
            .p(inset)
            .rounded(corner)
            .bg(look.fill.quiet)
            .children(names.into_iter().enumerate().map(|(i, name)| {
                let here = i == chosen;
                let (press, keys) = (change.clone(), change.clone());
                div()
                    .id(("choice", (id as usize) << 8 | i))
                    .role(Role::RadioButton)
                    .aria_label(name.clone())
                    .aria_selected(here)
                    .tab_index(0)
                    .relative()
                    .flex()
                    .items_center()
                    .h(h - inset * 2.)
                    .px(s.of(size::segment_pad().1))
                    .rounded(corner - inset)
                    .cursor_pointer()
                    .focus_visible(move |el| el.bg(focus.opacity(0.25)))
                    .when(here, |el| {
                        el.bg(look.fill.slab)
                            .shadow(look.shadow(Depth::Slab))
                            .lit(corner - inset, look.edge(Relief::Raised, Reach::Control))
                    })
                    .child(words(
                        name,
                        text::label(),
                        1,
                        if here {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        },
                        s,
                    ))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        press(i as f32, window, cx)
                    })
                    .on_key_down(move |e: &KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            keys(i as f32, window, cx);
                        }
                    })
            })),
    )
}
