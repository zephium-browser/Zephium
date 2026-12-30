//! The card is as wide as a person pulls it, for every tool the same. Pressed
//! twice the edge goes back to where it was at first.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, Bounds, Context, CursorStyle, DispatchPhase, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Role, StatefulInteractiveElement as _, Styled as _,
};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::contract::SettingChange;
use zephium_ui::movement::Spring;
use zephium_ui::tokens::{line, motion, size, ActiveLook as _};

use crate::model as m;
use crate::shell::Shell;

/// How far a key moves it.
const STEP: f32 = 16.;

fn within(wide: f32) -> f32 {
    let (least, most) = (size::card_least(), size::card_most());
    wide.clamp(f32::from(least), f32::from(most))
}

/// The width that was saved.
pub(super) fn saved(kept: &PreferenceValue) -> f32 {
    match kept {
        PreferenceValue::Number(wide) => within(*wide as f32),
        _ => f32::from(size::card()),
    }
}

pub(in crate::shell) struct Pull {
    pub(super) wide: Spring,
    /// How far from the edge the pointer took it.
    held: Option<Pixels>,
    /// Widths on their way to be saved. What comes back is not news.
    saving: usize,
}

impl Pull {
    pub(super) fn new(kept: &PreferenceValue) -> Self {
        Self {
            wide: Spring::at(saved(kept), motion::open()),
            held: None,
            saving: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.saving == 0
    }
}

impl super::Tools {
    /// How wide the card is now.
    pub(in crate::shell) fn width(&self) -> Pixels {
        px(self.pull.wide.value())
    }

    pub(in crate::shell) fn settled_width(&self) -> Pixels {
        px(self.pull.wide.target())
    }

    pub(in crate::shell) fn step_width(&mut self, now: std::time::Instant) -> bool {
        self.pull.wide.step(now)
    }
}

impl Shell {
    fn pull_to(&mut self, wide: f32, at_once: bool, cx: &mut Context<Self>) {
        let wide = within(wide.round());
        if wide == self.tools.pull.wide.target() {
            return;
        }
        let before = self.settled_well().size.width;
        let reduce = at_once || self.reduce();
        self.tools.pull.wide.aim(wide, motion::open(), reduce);
        if self.keeps_card() {
            self.bear_sides(before, cx);
        }
        self.moves(cx);
        cx.notify();
    }

    fn save_width(&mut self, cx: &mut Context<Self>) {
        let wide = self.tools.pull.wide.target() as u16;
        self.tools.pull.saving += 1;
        self.then(
            m::Ask::Set(SettingChange::Set(
                Preference::Width,
                PreferenceValue::Number(wide),
            )),
            |s, _, _, _| s.tools.pull.saving -= 1,
        );
        cx.notify();
    }

    /// Another window made it wider or narrower.
    pub(crate) fn read_width(&mut self, kept: &PreferenceValue, cx: &mut Context<Self>) {
        if self.tools.pull.held.is_none() && self.tools.pull.saving == 0 {
            self.pull_to(saved(kept), false, cx);
        }
    }

    /// The edge of the card, which lies on the rim beside it.
    pub(super) fn pull_edge(
        &self,
        card: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = self.tools.pull.held.is_some();
        let ink = if held {
            look.ink.tertiary
        } else {
            gpui::transparent_black()
        };
        let owner = cx.weak_entity();
        let follows = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if !held {
                    return;
                }
                let moved = owner.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    cx.stop_propagation();
                    let _ = moved.update(cx, |s, cx| {
                        let Some(off) = s.tools.pull.held else { return };
                        if e.pressed_button != Some(MouseButton::Left) {
                            return s.let_edge_go(cx);
                        }
                        s.pull_to(f32::from(e.position.x - off - size::tools()), true, cx);
                    });
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        let _ = owner.update(cx, |s, cx| s.let_edge_go(cx));
                    }
                });
            },
        );
        div()
            .id("side-edge")
            .role(Role::Splitter)
            .aria_label("Width of the sidebar")
            .group("side-edge")
            .absolute()
            .left(card.right())
            .top(card.top())
            .w(size::rim())
            .h(card.size.height)
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .w(line::coming())
                    .h(size::control_l())
                    .rounded(line::coming() / 2.)
                    .bg(ink)
                    .when(!held, |el| {
                        el.group_hover("side-edge", move |el| el.bg(look.ink.faint))
                    }),
            )
            .child(follows.absolute())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    if e.click_count > 1 {
                        s.tools.pull.held = None;
                        s.pull_to(f32::from(size::card()), false, cx);
                        return s.save_width(cx);
                    }
                    s.tools.pull.held = Some(e.position.x - card.right());
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                let by = match e.keystroke.key.as_str() {
                    "left" => -STEP,
                    "right" => STEP,
                    _ => return,
                };
                cx.stop_propagation();
                s.pull_to(s.tools.pull.wide.target() + by, true, cx);
                s.save_width(cx);
            }))
    }

    fn let_edge_go(&mut self, cx: &mut Context<Self>) {
        if self.tools.pull.held.take().is_some() {
            self.save_width(cx);
        }
    }
}
