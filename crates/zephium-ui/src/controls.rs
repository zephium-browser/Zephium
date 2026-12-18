use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, relative, App, Bounds, ElementId, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Toggled, Window,
};

use crate::button::{focus_handle, presses, ValueHandler};
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::motion::{self, Spring};
use crate::style::{focus_ring, focus_visible, TextStyled};

/// An on/off switch.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    label: SharedString,
    on: bool,
    disabled: bool,
    focused: bool,
    show_label: bool,
    on_change: Option<ValueHandler<bool>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on,
            disabled: false,
            focused: false,
            show_label: true,
            on_change: None,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Keeps the label for assistive technology only.
    pub fn hide_label(mut self) -> Self {
        self.show_label = false;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let (w, h, inset) = (px(32.), px(18.), px(1.5));
        let knob = h - inset * 2.;
        let track = if self.on { p.accent } else { p.control.pressed };
        let on = self.on;
        let focus = (!self.disabled).then(|| focus_handle(&self.id, window, cx));
        let ring = self.focused || focus.as_ref().is_some_and(|f| focus_visible(f, window));
        let mut el = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(space::S8)
            .text_step(text::BODY)
            .text_color(p.text.primary)
            .when(self.show_label, |el| el.child(self.label.clone()))
            .child(
                div()
                    .flex_none()
                    .relative()
                    .w(w)
                    .h(h)
                    .rounded(radius::CAPSULE)
                    .bg(track)
                    .child(
                        div()
                            .absolute()
                            .top(inset)
                            .left(if on { w - knob - inset } else { inset })
                            .size(knob)
                            .rounded(radius::CAPSULE)
                            .bg(gpui::white())
                            .shadow(look.depth(Elevation::Control)),
                    )
                    .when(ring, |el| el.child(focus_ring(h / 2., &look))),
            );
        if self.disabled {
            el = el.opacity(0.4).aria_disabled(true);
        } else if let Some(handler) = self.on_change {
            let key = handler.clone();
            el = el
                .on_click(move |_, window, cx| handler(!on, window, cx))
                .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                    if presses(&e.keystroke.key) {
                        cx.stop_propagation();
                        key(!on, window, cx);
                    }
                });
        }
        if let Some(focus) = focus {
            el = el
                .track_focus(&focus)
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                });
        }
        el
    }
}

/// A continuous value between 0 and 1.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    label: SharedString,
    value: f32,
    width: Pixels,
    focused: bool,
    disabled: bool,
    on_change: Option<ValueHandler<f32>>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f32) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.clamp(0., 1.),
            width: px(200.),
            focused: false,
            disabled: false,
            on_change: None,
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Receives the new value, from a click or drag on the track.
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let knob = px(18.);
        let width = self.width;
        let left = (width - knob) * self.value;
        let focus = (!self.disabled).then(|| focus_handle(&self.id, window, cx));
        let ring = self.focused || focus.as_ref().is_some_and(|f| focus_visible(f, window));
        let handler = self.on_change.clone().filter(|_| !self.disabled);
        let track = Rc::new(Cell::new(Bounds::default()));
        let track_read = track.clone();
        let value = self.value;
        let keys = handler.clone();
        div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_numeric_value(self.value as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(1.)
            .w(width)
            .h(px(20.))
            .relative()
            .when(self.disabled, |el| el.aria_disabled(true))
            .when_some(focus, |el, focus| {
                el.track_focus(&focus)
                    .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                        let step = match e.keystroke.key.as_str() {
                            "left" | "down" => -0.05,
                            "right" | "up" => 0.05,
                            _ => return,
                        };
                        cx.stop_propagation();
                        if let Some(h) = keys.as_ref() {
                            h((value + step).clamp(0., 1.), window, cx);
                        }
                    })
            })
            .when_some(handler, |el, handler| {
                el.on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
                    window.prevent_default();
                    let bounds = track_read.get();
                    let value = f32::from(event.position.x - bounds.origin.x - knob / 2.)
                        / f32::from(width - knob);
                    handler(value.clamp(0., 1.), window, cx);
                })
            })
            .child(
                canvas(move |bounds, _, _| track.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left_0()
                    .w(width)
                    .h(px(4.))
                    .rounded(radius::CAPSULE)
                    .bg(p.control.pressed),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left_0()
                    .w(left + knob / 2.)
                    .h(px(4.))
                    .rounded(radius::CAPSULE)
                    .bg(if self.disabled {
                        p.accent.opacity(0.4)
                    } else {
                        p.accent
                    }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(left)
                    .size(knob)
                    .rounded(radius::CAPSULE)
                    .bg(gpui::white())
                    .shadow(look.depth(Elevation::Control))
                    .when(ring, |el| el.child(focus_ring(knob / 2., &look))),
            )
    }
}

/// One option of a segmented control.
#[derive(Clone)]
pub struct Segment {
    pub label: SharedString,
    pub icon: Option<IconName>,
}

impl Segment {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
        }
    }
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// Where the chosen segment's plate is drawn, kept across frames so it can
/// travel when the choice changes by pointer.
struct Plate {
    x: Spring,
    w: Spring,
    chosen: usize,
    boxes: Rc<Vec<Cell<Option<Bounds<Pixels>>>>>,
    origin: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// A choice between a few options; the chosen one stands on a plate.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    label: SharedString,
    segments: Vec<Segment>,
    selected: usize,
    compact: bool,
    focused: bool,
    on_change: Option<ValueHandler<usize>>,
}

impl Segmented {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        segments: Vec<Segment>,
        selected: usize,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            segments,
            selected,
            compact: false,
            focused: false,
            on_change: None,
        }
    }
    /// The small control size.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// Draws the keyboard focus ring whatever the keyboard says.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let h = if self.compact {
            size::CONTROL_SMALL
        } else {
            size::CONTROL
        };
        let outer = if self.compact {
            radius::CONTROL
        } else {
            radius::BUTTON
        };
        let inset = px(2.);
        let inner = radius::inset_radius(outer, inset);
        let count = self.segments.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let focus = focus_handle(&self.id, window, cx);
        let ring = self.focused || focus_visible(&focus, window);
        let keys = self.on_change.clone();
        let plate_fill = if look.is_dark() {
            gpui::white().opacity(0.2)
        } else {
            p.surface.content
        };

        // The plate moves only when the choice changed by pointer; from the
        // keyboard it is there at once.
        let state = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "plate".into()),
            cx,
            |_, _| Plate {
                x: Spring::with(0., motion::SELECT),
                w: Spring::with(0., motion::SELECT),
                chosen: selected,
                boxes: Rc::new((0..count).map(|_| Cell::new(None)).collect()),
                origin: Rc::new(Cell::new(None)),
            },
        );
        let now = cx.background_executor().now();
        let reduce = look.reduce_motion || window.last_input_was_keyboard();
        let (plate, moving, boxes, origin) = state.update(cx, |s, _| {
            if s.boxes.len() != count {
                s.boxes = Rc::new((0..count).map(|_| Cell::new(None)).collect());
            }
            let target = s
                .boxes
                .get(selected)
                .and_then(Cell::get)
                .zip(s.origin.get());
            if let Some((b, o)) = target {
                let x = f32::from(b.origin.x - o.origin.x);
                let w = f32::from(b.size.width);
                if s.chosen != selected || s.w.value() == 0. {
                    let jump = s.w.value() == 0. || reduce;
                    s.x.set(x, jump);
                    s.w.set(w, jump);
                    s.chosen = selected;
                } else if !s.x.moving() {
                    s.x.jump(x);
                    s.w.jump(w);
                }
            }
            let moving = s.x.step(now) | s.w.step(now);
            let plate = (s.w.value() > 0.).then(|| (s.x.value(), s.w.value()));
            (plate, moving, s.boxes.clone(), s.origin.clone())
        });
        if moving {
            window.request_animation_frame();
        }

        div()
            .id(self.id.clone())
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .track_focus(&focus)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                let next = match e.keystroke.key.as_str() {
                    "left" | "up" => selected.checked_sub(1),
                    "right" | "down" => (selected + 1 < count).then_some(selected + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let (Some(next), Some(h)) = (next, keys.as_ref()) {
                    h(next, window, cx);
                }
            })
            .relative()
            .flex()
            .flex_none()
            .h(h)
            .p(inset)
            .rounded(outer)
            .bg(p.control.fill)
            .child({
                let origin = origin.clone();
                canvas(move |b, _, _| origin.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
            })
            .when_some(plate, |el, (x, w)| {
                el.child(
                    div()
                        .absolute()
                        .top(inset)
                        .bottom(inset)
                        .left(px(x))
                        .w(px(w))
                        .rounded(inner)
                        .bg(plate_fill)
                        .shadow(look.depth(Elevation::Control)),
                )
            })
            .children(self.segments.into_iter().enumerate().map(|(i, seg)| {
                let chosen = i == selected;
                let handler = self.on_change.clone();
                let slot = boxes.clone();
                div()
                    .id(ElementId::NamedInteger("segment".into(), i as u64))
                    .role(Role::RadioButton)
                    .aria_label(seg.label.clone())
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .aria_toggled(if chosen {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(space::S4)
                    .px(if self.compact { space::S8 } else { px(10.) })
                    .rounded(inner)
                    .text_step(if self.compact {
                        text::SUBHEAD
                    } else {
                        text::BODY
                    })
                    .text_color(if chosen {
                        p.text.primary
                    } else {
                        p.text.secondary
                    })
                    .when(chosen && plate.is_none(), |el| {
                        el.bg(plate_fill).shadow(look.depth(Elevation::Control))
                    })
                    .when(!chosen, |el| {
                        el.hover(move |s| s.text_color(p.text.primary))
                    })
                    .child(
                        canvas(
                            move |b, _, _| {
                                if let Some(cell) = slot.get(i) {
                                    cell.set(Some(b));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .when_some(seg.icon, |el, icon| {
                        el.child(Icon::new(icon).size(size::ICON_SMALL).color(if chosen {
                            p.text.primary
                        } else {
                            p.text.secondary
                        }))
                    })
                    .child(seg.label)
                    .when_some(handler, |el, handler| {
                        el.on_click(move |_, window, cx| handler(i, window, cx))
                    })
            }))
            .when(ring, |el| el.child(focus_ring(outer, &look)))
    }
}

/// A determinate bar in the accent, or an indeterminate one when `value` is
/// `None`, moving on the loaders' shared clock.
#[derive(IntoElement)]
pub struct Progress {
    label: SharedString,
    value: Option<f32>,
    width: Option<Pixels>,
}

impl Progress {
    pub fn new(label: impl Into<SharedString>, value: Option<f32>) -> Self {
        Self {
            label: label.into(),
            value,
            width: None,
        }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let (start, span) = match self.value {
            Some(v) => (0., v.clamp(0., 1.)),
            None => {
                let span = 0.3;
                let t = motion::lease(window, cx).map_or(0.35, |t| (t / 1.4).fract());
                (-span + (1. + span) * t, span)
            }
        };
        div()
            .id(ElementId::Name(self.label.clone()))
            .role(Role::ProgressIndicator)
            .aria_label(self.label)
            .when_some(self.value, |el, v| el.aria_numeric_value(v as f64))
            .map(|el| match self.width {
                Some(w) => el.w(w),
                None => el.w_full(),
            })
            .h(px(4.))
            .rounded(radius::CAPSULE)
            .bg(p.control.fill)
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start))
                    .w(relative(span))
                    .rounded(radius::CAPSULE)
                    .bg(p.accent),
            )
    }
}

/// A check box with its label.
#[derive(IntoElement)]
pub struct Check {
    id: ElementId,
    label: SharedString,
    checked: bool,
    disabled: bool,
    focused: bool,
    on_change: Option<ValueHandler<bool>>,
}

impl Check {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            disabled: false,
            focused: false,
            on_change: None,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Check {
    /// Draws the keyboard focus ring whatever the keyboard says.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
}

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let checked = self.checked;
        let focus = focus_handle(&self.id, window, cx);
        let ring = !self.disabled && (self.focused || focus_visible(&focus, window));
        let key = self.on_change.clone().filter(|_| !self.disabled);
        let box_side = px(14.);
        let box_radius = px(4.);
        div()
            .id(self.id)
            .role(Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .when(!self.disabled, |el| el.track_focus(&focus))
            .when(self.disabled, |el| el.opacity(0.4).aria_disabled(true))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                if presses(&e.keystroke.key)
                    && let Some(h) = key.as_ref()
                {
                    cx.stop_propagation();
                    h(!checked, window, cx);
                }
            })
            .flex()
            .items_center()
            .gap(space::S6)
            .text_step(text::BODY)
            .text_color(p.text.primary)
            .child(
                div()
                    .flex_none()
                    .relative()
                    .size(box_side)
                    .rounded(box_radius)
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|el| {
                        if checked {
                            el.bg(p.accent)
                        } else {
                            el.border_1()
                                .border_color(p.control.border)
                                .bg(p.surface.content)
                        }
                    })
                    .when(checked, |el| {
                        el.child(
                            Icon::new(IconName::Tick)
                                .size(px(11.))
                                .color(p.text.on_accent),
                        )
                    })
                    .when(ring, |el| el.child(focus_ring(box_radius, &look))),
            )
            .child(self.label)
            .when_some(self.on_change.filter(|_| !self.disabled), |el, handler| {
                el.on_click(move |_, window, cx| handler(!checked, window, cx))
            })
    }
}
