use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, relative, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, Styled, Toggled, Window,
};

use crate::button::{focus_handle, presses, ValueHandler};
use crate::icon::{Icon, IconName};
use crate::look::{radius, size, space, text, ActiveLook, Elevation};
use crate::style::TextStyled;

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
        let (w, h, knob) = (px(30.), px(18.), px(14.));
        let track = if self.on { p.accent } else { p.line_strong };
        let on = self.on;
        let ring = look.focus_ring();
        let focus = (!self.disabled).then(|| focus_handle(&self.id, window, cx));
        let mut el = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(space::S4)
            .text_step(text::UI)
            .text_color(p.ink)
            .when(self.show_label, |el| el.child(self.label.clone()))
            .child(
                div()
                    .flex_none()
                    .w(w)
                    .h(h)
                    .rounded(radius::FULL)
                    .bg(track)
                    .when(self.focused, |el| el.shadow(ring.clone()))
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .left(if on { w - knob - px(2.) } else { px(2.) })
                            .size(knob)
                            .rounded(radius::FULL)
                            .bg(gpui::white())
                            .shadow(look.depth(Elevation::Rest)),
                    ),
            );
        if self.disabled {
            el = el.opacity(0.42).aria_disabled(true);
        } else if let Some(handler) = self.on_change {
            let key = handler.clone();
            el = el
                .cursor_pointer()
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
                .focus_visible(move |s| s.opacity(1.).shadow(ring))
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
    width: gpui::Pixels,
    focused: bool,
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
            on_change: None,
        }
    }
    pub fn width(mut self, width: gpui::Pixels) -> Self {
        self.width = width;
        self
    }
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
    /// Receives the new value, from a click or drag on the track.
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let knob = px(16.);
        let width = self.width;
        let left = (width - knob) * self.value;
        let mut knob_depth = look.depth(Elevation::Lifted);
        if self.focused {
            knob_depth.extend(look.focus_ring());
        }
        let handler = self.on_change.clone();
        let track = Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let track_read = track.clone();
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
            .cursor_pointer()
            .when_some(handler, |el, handler| {
                el.on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
                    let left = track_read.get().origin.x;
                    let value = f32::from(event.position.x - left) / f32::from(width);
                    handler(value.clamp(0., 1.), window, cx);
                })
            })
            .child({
                gpui::canvas(move |bounds, _, _| track.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full()
            })
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left_0()
                    .w(width)
                    .h(px(4.))
                    .rounded(radius::FULL)
                    .bg(p.line_strong),
            )
            .child(
                div()
                    .absolute()
                    .top(px(8.))
                    .left_0()
                    .w(left + knob / 2.)
                    .h(px(4.))
                    .rounded(radius::FULL)
                    .bg(p.solid),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(left)
                    .size(knob)
                    .rounded(radius::FULL)
                    .bg(if look.is_dark() { p.ink } else { p.surface })
                    .border_1()
                    .border_color(p.line)
                    .shadow(knob_depth),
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

/// A choice between a few options; the chosen one is lifted out of a well.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    label: SharedString,
    segments: Vec<Segment>,
    selected: usize,
    compact: bool,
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
            on_change: None,
        }
    }
    pub fn compact(mut self) -> Self {
        self.compact = true;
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
            size::CONTROL_SM
        } else {
            size::CONTROL
        };
        let outer = if self.compact {
            radius::SM + px(1.)
        } else {
            radius::MD
        };
        let count = self.segments.len();
        let selected = self.selected;
        let focus = focus_handle(&self.id, window, cx);
        let keys = self.on_change.clone();
        let ring = look.focus_ring();
        div()
            .id(self.id.clone())
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .track_focus(&focus)
            .focus_visible(move |s| s.shadow(ring))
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
            .flex()
            .flex_none()
            .h(h)
            .p(px(2.))
            .gap(px(2.))
            .rounded(outer)
            .bg(if look.is_dark() {
                p.sunken
            } else {
                p.press.opacity(0.75)
            })
            .children(self.segments.into_iter().enumerate().map(|(i, seg)| {
                let chosen = i == selected;
                let handler = self.on_change.clone();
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
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(space::S2)
                    .px(if self.compact { space::S4 } else { space::S5 })
                    .rounded(radius::inner(outer, px(2.)))
                    .text_step(if self.compact { text::SMALL } else { text::UI })
                    .medium()
                    .text_color(if chosen { p.ink } else { p.ink_soft })
                    .when(chosen, |el| {
                        el.bg(if look.is_dark() { p.raised } else { p.surface })
                            .shadow(look.depth(Elevation::Rest))
                    })
                    .when(!chosen, |el| {
                        el.cursor_pointer().hover(|s| s.text_color(p.ink))
                    })
                    .when_some(seg.icon, |el, icon| {
                        el.child(Icon::new(icon).size(size::ICON_SM).color(if chosen {
                            p.ink
                        } else {
                            p.ink_faint
                        }))
                    })
                    .child(seg.label)
                    .when_some(handler, |el, handler| {
                        el.on_click(move |_, window, cx| handler(i, window, cx))
                    })
            }))
    }
}

/// A determinate bar, or an indeterminate one when `value` is `None`.
#[derive(IntoElement)]
pub struct Progress {
    label: SharedString,
    value: Option<f32>,
    alive: bool,
    width: Option<gpui::Pixels>,
}

impl Progress {
    pub fn new(label: impl Into<SharedString>, value: Option<f32>) -> Self {
        Self {
            label: label.into(),
            value,
            alive: false,
            width: None,
        }
    }
    /// Uses the agent's living gradient instead of plain ink.
    pub fn alive(mut self) -> Self {
        self.alive = true;
        self
    }
    pub fn width(mut self, width: gpui::Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.look().palette;
        let fill = if self.alive {
            gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(p.accent, 0.),
                gpui::linear_color_stop(p.alive, 1.),
            )
        } else {
            p.solid.opacity(0.85).into()
        };
        let (start, span) = match self.value {
            Some(v) => (0., v.clamp(0., 1.)),
            None => (0.3, 0.32),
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
            .rounded(radius::FULL)
            .bg(p.line)
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start))
                    .w(relative(span))
                    .rounded(radius::FULL)
                    .bg(fill),
            )
    }
}

/// A check box with its label.
#[derive(IntoElement)]
pub struct Check {
    id: ElementId,
    label: SharedString,
    checked: bool,
    on_change: Option<ValueHandler<bool>>,
}

impl Check {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            on_change: None,
        }
    }
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let p = look.palette;
        let checked = self.checked;
        let focus = focus_handle(&self.id, window, cx);
        let ring = look.focus_ring();
        let key = self.on_change.clone();
        div()
            .id(self.id)
            .role(Role::CheckBox)
            .aria_label(self.label.clone())
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .track_focus(&focus)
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
            .gap(space::S4)
            .text_step(text::UI)
            .text_color(p.ink)
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .size(px(16.))
                    .rounded(radius::XS + px(1.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|el| {
                        if checked {
                            el.bg(p.accent)
                        } else {
                            el.border_1()
                                .border_color(p.line_strong)
                                .bg(if look.is_dark() { p.sunken } else { p.surface })
                        }
                    })
                    .when(focus.is_focused(window), |el| el.shadow(ring))
                    .when(checked, |el| {
                        el.child(Icon::new(IconName::Tick).size(px(12.)).color(gpui::white()))
                    }),
            )
            .child(self.label)
            .when_some(self.on_change, |el, handler| {
                el.on_click(move |_, window, cx| handler(!checked, window, cx))
            })
    }
}
