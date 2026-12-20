//! Borderless editing that keeps the surrounding line's height and inset.
use gpui::{Entity, FontWeight, IntoElement, Styled};
use gpui_component::input::{Input, Textarea};
pub use gpui_component::input::{InputEvent, InputState, TextareaState};

use crate::tokens::{space, text};

pub fn line(
    state: &Entity<InputState>,
    name: &'static str,
    weight: FontWeight,
) -> impl IntoElement {
    Input::new(state)
        .appearance(false)
        .px_0()
        .py_0()
        .h(text::reading().line)
        .text_size(text::reading().size)
        .font_weight(weight)
        .aria_label(name)
}

pub fn note(state: &Entity<TextareaState>, name: &'static str, rows: usize) -> impl IntoElement {
    Textarea::new(state)
        .appearance(false)
        .bordered(false)
        .px_0()
        .text_size(text::body().size)
        .py_0()
        .h(text::reading().line * rows as f32 + space::s16())
        .aria_label(name)
}

/// A single line until the text wraps. The state owns the row limits.
pub fn composer(state: &Entity<TextareaState>, name: &'static str) -> impl IntoElement {
    Textarea::new(state)
        .appearance(false)
        .bordered(false)
        .px_0()
        .py_0()
        .text_size(text::reading().size)
        .aria_label(name)
}
