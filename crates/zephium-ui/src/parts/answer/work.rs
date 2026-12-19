//! The way to an answer: where it stands, what was looked for, and the one
//! line all of that folds into.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::{words, Scale};
use crate::parts::{Handler, RunMark, RunState, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook};

/// Where a run stands, with what the person can do about it.
#[derive(IntoElement)]
pub struct State {
    pub state: RunState,
    /// What it does now, or what happened.
    pub now: SharedString,
    /// What was kept, when it did not finish.
    pub kept: SharedString,
    pub acts: Vec<AnyElement>,
    pub scale: Scale,
}

impl RenderOnce for State {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let live = matches!(self.state, RunState::Working(_) | RunState::Starting);
        let ink = if live {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .min_h(s.of(size::control_m()))
            .child(RunMark::new(self.state).size(s.at(14.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(words(self.now, text::body(), 2, ink, s))
                    .when(!self.kept.is_empty(), |el| {
                        el.child(words(self.kept, text::small(), 2, look.ink.tertiary, s))
                    }),
            )
            .children(self.acts)
    }
}

/// What was looked for, with how much of it was read.
#[derive(IntoElement)]
pub struct WorkLine {
    pub name: SharedString,
    pub end: SharedString,
    pub scale: Scale,
}

impl RenderOnce for WorkLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .child(
                Glyph::new(Sign::Search)
                    .size(s.of(size::icon_s()))
                    .color(look.ink.tertiary),
            )
            .child(words(self.name, text::body(), 1, look.ink.secondary, s).flex_1())
            .child(
                words(self.end, text::small(), 1, look.ink.tertiary, s)
                    .flex_none()
                    .figures(),
            )
    }
}

/// The line the way there folds into. It opens again in its own place.
#[derive(IntoElement)]
pub struct Folded {
    /// How far it is open, from 0 to 1.
    pub open: f32,
    /// Such as the marks of the pages it rests on.
    pub end: AnyElement,
    pub turn: Handler,
    pub scale: Scale,
}

impl RenderOnce for Folded {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (turn, key) = (self.turn.clone(), self.turn);
        let ring = look.focus;
        let line = div()
            .id("how-i-got-this")
            .group("how")
            .role(Role::Button)
            .aria_label("How I got this")
            .aria_expanded(self.open > 0.5)
            .tab_index(0)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .gap(s.of(space::s4()))
            .h(s.of(size::control_s()))
            .rounded(s.of(radius::mark()))
            .focus_visible(move |el| el.border_1().border_color(ring))
            .child(words(
                "How I got this",
                text::small(),
                1,
                look.ink.secondary,
                s,
            ))
            .child(
                Glyph::new(Sign::Next)
                    .size(s.of(size::key_sign()))
                    .turned(self.open * std::f32::consts::FRAC_PI_2)
                    .color(look.ink.tertiary),
            )
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                turn(window, cx)
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    key(window, cx);
                }
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(s.of(space::s12()))
            .child(line)
            .child(self.end)
    }
}
