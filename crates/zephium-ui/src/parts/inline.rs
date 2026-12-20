//! Borderless editing that keeps the surrounding line's height and inset.
use gpui::{div, App, Context, Entity, FontWeight, IntoElement, ParentElement, Styled, Window};
pub use gpui_base::input::{Rope, RopeExt};
use gpui_component::input::{Input, Textarea};
pub use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::{
    input::{InlineToken, InputContent},
    Size,
};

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

pub fn note(
    state: &Entity<TextareaState>,
    name: &'static str,
    rows: usize,
    open: impl Fn(String, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div().mx(-Size::Medium.input_px()).child(
        Textarea::new(state)
            .token(|token, _, _| div().underline().child(token.token().label().clone()))
            .on_token_click(move |event, w, cx| open(event.token().label().to_string(), w, cx))
            .appearance(false)
            .bordered(false)
            .px_0()
            .text_size(text::body().size)
            .py_0()
            .h(text::reading().line * rows as f32 + space::s16())
            .aria_label(name),
    )
}

pub fn links(
    input: &mut TextareaState,
    valid: impl Fn(&str) -> bool,
    cx: &mut Context<TextareaState>,
) {
    let raw = input.value();
    let mut content = InputContent::new(raw.clone());
    for link in raw
        .split_whitespace()
        .map(|s| s.trim_matches(['(', ')', '.', ',', '<', '>']))
        .filter(|s| (s.starts_with("https://") || s.starts_with("http://")) && valid(s))
        .take(32)
    {
        let at = link.as_ptr() as usize - raw.as_ptr() as usize;
        let Ok(next) = content.with_token(
            at..at + link.len(),
            InlineToken::new(at.to_string(), link.to_owned()),
        ) else {
            return;
        };
        content = next;
    }
    let _ = input.set_tokens(content, cx);
}

/// The active paragraph in a longer document. Only plain text crosses the paste boundary.
pub fn paragraph(
    state: &Entity<TextareaState>,
    step: crate::tokens::Step,
    paste: impl Fn(String, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div().mx(-Size::Medium.input_px()).child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .aria_label("Note paragraph")
            .text_size(step.size)
            .line_height(step.line)
            .on_paste(move |item, w, cx| {
                if let Some(value) = item.text() {
                    paste(value, w, cx)
                }
                true
            }),
    )
}
