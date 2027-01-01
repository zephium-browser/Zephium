//! Borderless editing that keeps the surrounding line's height and inset.
use super::Typed as _;
use gpui::{
    div, App, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, Styled, Window,
};
pub use gpui_base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
pub use gpui_base::input::{Rope, RopeExt};
pub use gpui_component::input::{
    Backspace, Copy, Cut, Delete, Enter, IndentInline, InputEvent, InputState, MoveDown, MoveEnd,
    MoveHome, MoveLeft, MoveRight, MoveToEnd, MoveToNextWord, MoveToPreviousWord, MoveToStart,
    MoveUp, OutdentInline, Paste, Redo, SelectAll, SelectToEnd, SelectToStart, TextareaState, Undo,
};
use gpui_component::input::{Input, Textarea};
use gpui_component::Sizable as _;
use gpui_component::{
    input::{InlineToken, InputContent},
    Size,
};

use crate::tokens::text;

/// What an empty field says. The caret has its own room before it.
pub fn hint(words: impl std::fmt::Display) -> SharedString {
    format!("\u{2009}{words}").into()
}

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
        .line_height(text::reading().line)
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
        .line_height(step.line)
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
            .line_height(text::body().line)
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

/// Shows how the words of a field look, without a change to them.
pub fn formed(
    state: &Entity<TextareaState>,
    forms: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)>,
    cx: &mut App,
) {
    use gpui_component::input::TextDecoration;
    let forms: Vec<_> = forms
        .into_iter()
        .map(|(range, style)| TextDecoration::new(range, style))
        .collect();
    if state.read(cx).decorations() != forms {
        state.update(cx, |input, cx| input.set_decorations(forms, cx));
    }
}

/// The line one writes in, in a longer document.
pub fn paragraph(
    state: &Entity<TextareaState>,
    step: crate::tokens::Step,
    paste: impl Fn(&gpui::ClipboardItem, &mut Window, &mut App) + 'static,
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
                paste(item, w, cx);
                true
            }),
    )
}

/// Tab goes on from a field that is no document, as from one with a single
/// line, and writes nothing in it.
fn leaves(el: gpui::Div) -> gpui::Div {
    el.capture_action(|_: &IndentInline, window, cx| {
        cx.stop_propagation();
        window.focus_next(cx);
    })
    .capture_action(|_: &OutdentInline, window, cx| {
        cx.stop_propagation();
        window.focus_prev(cx);
    })
}

/// The words of a field that is one line until more is written.
pub fn field(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> impl IntoElement {
    leaves(div().w_full()).child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .px_0()
            .py_0()
            // The field it lies in keeps the room around it.
            .with_size(gpui_component::Size::XSmall)
            .text_size(text::body().size)
            .line_height(text::body().line)
            .aria_label(name),
    )
}

/// The same with no air of its own: its first letter stands where any other
/// text would, and it is as high as its lines.
pub fn lines(
    state: &Entity<TextareaState>,
    name: impl Into<SharedString>,
    step: crate::tokens::Step,
) -> impl IntoElement {
    let size = gpui_component::Size::XSmall;
    let aside = size.input_px();
    leaves(div().mx(-aside)).child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .px_0()
            .py_0()
            .with_size(size)
            .text_size(step.size)
            .line_height(step.line)
            .aria_label(name),
    )
}

/// Words that stand where a composer writes, while there is none.
pub fn rests(words: SharedString, ink: gpui::Hsla) -> impl IntoElement {
    let size = gpui_component::Size::Medium;
    div()
        .px(size.input_px())
        .one_line()
        .step(text::reading())
        .text_color(ink)
        .child(words)
}

/// A single line until the text wraps. The state owns the row limits.
pub fn composer(state: &Entity<TextareaState>, name: impl Into<SharedString>) -> impl IntoElement {
    leaves(div().w_full()).child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .px_0()
            .py_0()
            .text_size(text::reading().size)
            .line_height(text::reading().line)
            .aria_label(name),
    )
}

/// The same in another size.
pub fn written(
    state: &Entity<TextareaState>,
    name: impl Into<SharedString>,
    step: crate::tokens::Step,
) -> impl IntoElement {
    leaves(bare()).child(
        Textarea::new(state)
            .appearance(false)
            .bordered(false)
            .px_0()
            .py_0()
            .text_size(step.size)
            .line_height(step.line)
            .aria_label(name),
    )
}

/// The words of a field that were understood as something get a soft ground.
/// It lies over the field, which knows where they are.
pub fn understood(
    state: &Entity<TextareaState>,
    marks: Vec<std::ops::Range<usize>>,
) -> impl IntoElement {
    use crate::tokens::{radius, space, ActiveLook as _};
    let state = state.clone();
    gpui::canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let input = state.read(cx);
            let (raw, clip) = (input.value(), input.input_bounds());
            let ink = cx.look().fill.quiet_on;
            // Two that stand right beside each other are one ground.
            let mut joined: Vec<std::ops::Range<usize>> = Vec::new();
            for mark in &marks {
                match joined.last_mut() {
                    Some(last) if raw.get(last.end..mark.start) == Some(" ") => last.end = mark.end,
                    _ => joined.push(mark.clone()),
                }
            }
            for mark in &joined {
                // It can go on in the next line, and gets a ground in each.
                let mut plates: Vec<gpui::Bounds<gpui::Pixels>> = Vec::new();
                let mut from = mark.start;
                for word in raw.get(mark.clone()).unwrap_or_default().split(' ') {
                    let at = from..from + word.len();
                    from = at.end + 1;
                    let Some(b) = input.range_to_bounds(&at).filter(|_| !word.is_empty()) else {
                        continue;
                    };
                    match plates.last_mut().filter(|p| p.top() == b.top()) {
                        Some(plate) => *plate = plate.union(&b),
                        None => plates.push(b),
                    }
                }
                for plate in plates {
                    let grown = gpui::Edges {
                        left: space::s2(),
                        right: space::s2(),
                        ..Default::default()
                    };
                    let plate = plate.extend(grown);
                    if plate.top() >= clip.top() && plate.bottom() <= clip.bottom() + space::s2() {
                        window.paint_quad(gpui::fill(plate, ink).corner_radii(radius::mark()));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}
