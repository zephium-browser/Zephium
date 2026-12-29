//! What stands in the conversation with one's agent and is pressed: a piece
//! of work that leads to where it lies, and words one could say next.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, linear_color_stop, linear_gradient, AnyElement, App, ElementId, InteractiveElement as _,
    IntoElement, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};

use super::{Handler, Held, Touch, Typed as _};
use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::tokens::{radius, space, text, ActiveLook};

/// A piece of work as it lies elsewhere: a small picture of it, what it is
/// called and where it came from.
#[derive(IntoElement)]
pub struct Piece {
    id: ElementId,
    picture: AnyElement,
    name: SharedString,
    line: SharedString,
    press: Option<Handler>,
}

/// So much of it is seen, from its beginning.
const HIGH: f32 = 148.;

impl Piece {
    /// `picture` is the work itself, drawn as wide as this will be.
    pub fn new(
        id: impl Into<ElementId>,
        picture: impl IntoElement,
        name: impl Into<SharedString>,
        line: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            picture: picture.into_any_element(),
            name: name.into(),
            line: line.into(),
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Piece {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::card();
        let ground = look.tone.well;
        // It is cut somewhere, and goes softly.
        let ends = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(space::s32())
            .bg(linear_gradient(
                180.,
                linear_color_stop(ground.opacity(0.), 0.),
                linear_color_stop(ground, 1.),
            ));
        let plate = div()
            .p(space::s12())
            .max_h(gpui::px(HIGH))
            .overflow_hidden()
            .rounded(corner)
            .bg(ground)
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(self.picture)
            .child(ends);
        let line = div()
            .flex()
            .gap(space::s8())
            .px(space::s4())
            .step(text::small())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .text_color(warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary))
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(look.ink.tertiary)
                    .child(self.line.clone()),
            );
        // What is in the picture is only looked at: the whole of it is one
        // thing to press.
        let over = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("{}. {}", self.name, self.line))
            .absolute()
            .inset_0()
            .occlude()
            .rounded(corner)
            .cursor_pointer()
            .bg(warm.tone(
                gpui::transparent_black(),
                look.fill.quiet.opacity(0.5),
                look.fill.quiet_pressed,
            ))
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(space::s6())
            .pb(space::s4())
            .child(plate)
            .child(line)
            .child(touch.wire(over, self.press))
    }
}

/// Words somebody could say and has not said: in the shape and at the side
/// their own words will have.
#[derive(IntoElement)]
pub struct Unsaid {
    id: ElementId,
    words: SharedString,
    press: Option<Handler>,
}

impl Unsaid {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            words: words.into(),
            press: None,
        }
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Unsaid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let corner = radius::card();
        let words = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.words.clone())
            .cursor_pointer()
            .max_w_full()
            .px(space::s12())
            .py(space::s8())
            .step(text::reading())
            .text_color(warm.tone(look.ink.secondary, look.ink.primary, look.ink.primary))
            // Only its edge is there until it is said.
            .bg(warm.tone(
                gpui::transparent_black(),
                look.fill.quiet,
                look.fill.quiet_pressed,
            ))
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(self.words)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(corner, &look))
            });
        div()
            .flex()
            .justify_end()
            .child(touch.wire(words, self.press))
    }
}
