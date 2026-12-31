use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, SharedString, Styled, Window,
};
use gpui_component::input::{Input, InputState, TextareaState};

use super::{held, Held, KeyHint, Touch, Typed};
use crate::material::{Edge, Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, opacity, radius, size, space, text, ActiveLook};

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
    quiet: bool,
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
            quiet: false,
            held: Held::default(),
        }
    }
    /// Has the keys without anybody having asked for them: it is ready, and
    /// does not call for attention.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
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
        let h = size::control_m() + space::s2();
        let corner = if self.round { h / 2. } else { radius::groove() };
        let level = look.edge(Relief::Level, Reach::Control);
        let (tone, edge) = if let Some(_error) = &self.error {
            (
                look.status.bad.wash,
                Edge::closed(look.status.bad.solid, line::edge()),
            )
        } else if typing && self.quiet {
            (look.fill.paper, level)
        } else if typing {
            (look.fill.paper, Edge::closed(look.focus, line::focus()))
        } else {
            let lit = level.gain(look.edge.hover_gain);
            let warm = touch.warm(window, cx);
            (gpui::transparent_black(), warm.edge(level, lit, lit))
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s6())
            .w(self.width)
            .child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .h(h)
                    .px(if self.round {
                        space::s12()
                    } else {
                        space::s8() + space::s2()
                    })
                    .bg(tone)
                    .lit(corner, edge)
                    .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
                    .when_some(self.sign, |el, sign| {
                        el.child(Glyph::new(sign).size(size::icon_m()).color(if typing {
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
                                .h(text::body().line)
                                .text_size(text::body().size)
                                .line_height(text::body().line)
                                .disabled(self.held.disabled)
                                .aria_label(self.name),
                        ),
                    )
                    .when_some(self.keys.filter(|_| !typing), |el, keys| {
                        el.child(KeyHint(keys))
                    })
                    .map(|el| touch.near(el)),
            )
            .when_some(self.error, |el, error| {
                el.child(
                    div()
                        .flex()
                        .gap(space::s6())
                        .step(text::small())
                        .text_color(look.status.bad.text)
                        .child(
                            Glyph::new(Sign::Wrong)
                                .size(size::icon_s())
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

/// Several lines to type in, held as [`TextField`] holds one. How many are
/// shown before they scroll is the state's own.
#[derive(IntoElement)]
pub struct TextBlock {
    state: Entity<TextareaState>,
    name: SharedString,
}

impl TextBlock {
    pub fn new(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
        }
    }
}

impl RenderOnce for TextBlock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let edge = match self.state.focus_handle(cx).is_focused(window) {
            true => Edge::closed(look.focus, line::focus()),
            false => look.edge(Relief::Level, Reach::Control),
        };
        div()
            .w_full()
            .px(space::s8() + space::s2())
            .py(space::s8())
            .lit(radius::groove(), edge)
            .child(super::inline::field(&self.state, self.name))
    }
}
