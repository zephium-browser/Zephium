use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Background, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::{held, Held, KeyHint, Pointer, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{Edge, Lit, Reach, Relief};
use crate::tokens::{line, radius, size, space, text, ActiveLook, DISABLED};

/// One line to type in. The kit edits the text; this draws what holds it.
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
    name: SharedString,
    sign: Option<Sign>,
    round: bool,
    keys: Option<SharedString>,
    error: Option<SharedString>,
    width: Pixels,
    held: Held,
}

held!(TextField);

impl TextField {
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>, width: Pixels) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
            sign: None,
            round: false,
            keys: None,
            error: None,
            width,
            held: Held::default(),
        }
    }
    /// What is wrong and how to put it right, in words.
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into());
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let id = gpui::ElementId::from(("text-field", self.state.entity_id()));
        let touch = Touch::new(&id, self.held, window, cx);
        // A text field shows the keyboard however it was reached.
        let typing = !self.held.disabled
            && (self.held.focused || self.state.focus_handle(cx).is_focused(window));
        let h = size::CONTROL_M + space::S2;
        let corner = if self.round { h / 2. } else { radius::GROOVE };
        let level = look.edge(Relief::Level, Reach::Control);
        let (tone, edge): (Background, _) = if let Some(_error) = &self.error {
            (
                look.status.bad.wash.into(),
                Edge::closed(look.status.bad.solid, line::EDGE),
            )
        } else if typing {
            (
                look.fill.paper.into(),
                Edge::closed(look.accent.solid, line::EDGE * 1.5),
            )
        } else if touch.pointer(cx) == Pointer::Away {
            (gpui::transparent_black().into(), level)
        } else {
            (look.fill.rest.into(), level.gain(look.edge.hover_gain))
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::S6)
            .w(self.width)
            .child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(space::S8)
                    .h(h)
                    .px(if self.round {
                        space::S12
                    } else {
                        space::S8 + space::S2
                    })
                    .bg(tone)
                    .lit(corner, edge)
                    .when(self.held.disabled, |el| el.opacity(DISABLED))
                    .when_some(self.sign, |el, sign| {
                        el.child(Glyph::new(sign).size(size::ICON_M).color(if typing {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        }))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.state)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(text::BODY.line)
                                .text_size(text::BODY.size)
                                .disabled(self.held.disabled)
                                .aria_label(self.name),
                        ),
                    )
                    .when_some(self.keys.filter(|_| !typing), |el, keys| {
                        el.child(KeyHint(keys))
                    })
                    .on_hover(|_, _, _| ()),
            )
            .when_some(self.error, |el, error| {
                el.child(
                    div()
                        .flex()
                        .gap(space::S6)
                        .step(text::SMALL)
                        .text_color(look.status.bad.text)
                        .child(
                            Glyph::new(Sign::Wrong)
                                .size(size::ICON_S)
                                .color(look.status.bad.text),
                        )
                        .child(error),
                )
            })
    }
}

/// A text field that looks for something: round, because it acts.
pub struct SearchField;

impl SearchField {
    pub fn field(
        state: &Entity<InputState>,
        name: impl Into<SharedString>,
        keys: impl Into<SharedString>,
        width: Pixels,
    ) -> TextField {
        TextField {
            sign: Some(Sign::Search),
            round: true,
            keys: Some(keys.into()),
            ..TextField::new(state, name, width)
        }
    }
}
