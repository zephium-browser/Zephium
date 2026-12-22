//! Borderless editing that keeps the surrounding line's height and inset.
use gpui::{div, App, Context, Entity, FontWeight, IntoElement, ParentElement, Styled, Window};
pub use gpui_base::input::{Rope, RopeExt};
pub use gpui_component::input::{
    Enter, Indent, InputEvent, InputState, MoveDown, MoveUp, Paste, Redo, TextareaState, Undo,
};
use gpui_component::input::{Input, Textarea};
use gpui_component::{
    input::{InlineToken, InputContent},
    Size,
};

use crate::tokens::text;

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

/// The same in another size, without moving the words it takes the place of.
pub fn words(
    state: &Entity<InputState>,
    name: &'static str,
    step: crate::tokens::Step,
) -> impl IntoElement {
    Input::new(state)
        .appearance(false)
        .px_0()
        .py_0()
        .h(step.line)
        .text_size(step.size)
        .font_weight(FontWeight(step.weight))
        .aria_label(name)
}

/// Takes back the room a text area keeps around its words, so that they stand
/// where they stood before they were written in.
fn bare() -> gpui::Div {
    let size = Size::Medium;
    div().mx(-size.input_px()).my(-size.input_py())
}

pub fn note(
    state: &Entity<TextareaState>,
    name: &'static str,
    open: impl Fn(String, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    bare().child(
        Textarea::new(state)
            .token(|token, _, _| div().underline().child(token.token().label().clone()))
            .on_token_click(move |event, w, cx| open(event.token().label().to_string(), w, cx))
            .appearance(false)
            .bordered(false)
            .px_0()
            .text_size(text::body().size)
            .py_0()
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

/// Show a known page name without changing the saved address, selection or undo stack.
pub fn page_names(
    input: &mut TextareaState,
    resolve: impl Fn(&str) -> Option<gpui::SharedString>,
    cx: &mut Context<TextareaState>,
) {
    let raw = input.value();
    let mut content = InputContent::new(raw.clone());
    let mut end = 0;
    for (at, _) in raw.match_indices("<http").take(32) {
        if at < end {
            continue;
        }
        let Some((url, _)) = raw[at + 1..].split_once('>') else {
            break;
        };
        if let Some(title) = resolve(url) {
            end = at + url.len() + 2;
            let token = InlineToken::new(at.to_string(), raw[at..end].to_owned()).with_label(title);
            let Ok(next) = content.with_token(at..end, token) else {
                return;
            };
            content = next;
        }
    }
    let _ = input.set_tokens(content, cx);
}

/// The active paragraph in a longer document. Only plain text crosses the paste boundary.
pub fn quiet_prefix(state: &Entity<TextareaState>, len: usize, color: gpui::Hsla, cx: &mut App) {
    use gpui_component::input::TextDecoration;
    let current = state.read(cx).decorations();
    if len == 0 && current.is_empty() {
        return;
    }
    let marker = TextDecoration::new(
        0..len,
        gpui::HighlightStyle {
            color: Some(color),
            font_weight: Some(FontWeight::NORMAL),
            ..Default::default()
        },
    );
    if current != std::slice::from_ref(&marker) {
        state.update(cx, |input, cx| {
            input.set_decorations((len != 0).then_some(marker).into_iter().collect(), cx)
        });
    }
}

pub fn paragraph(
    state: &Entity<TextareaState>,
    step: crate::tokens::Step,
    paste: impl Fn(String, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    bare().child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .aria_label("Note paragraph")
            .font_weight(FontWeight(step.weight))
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
