//! A note card you can write in.

use gpui::{
    div, Context, EventEmitter, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, Styled, Window,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::Size;
use zephium_ui::tokens::{space, text, ActiveLook as _};

pub struct NoteView {
    pub state: gpui::Entity<TextareaState>,
    _sub: gpui::Subscription,
}

/// The note's text changed.
pub struct Edited(pub gpui_base::input::Rope);

impl EventEmitter<Edited> for NoteView {}

impl NoteView {
    pub fn new(text: gpui::SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Write something")
                .default_value(text)
        });
        let sub = cx.subscribe(&state, |this: &mut Self, state, event, cx| {
            if let InputEvent::Change = event {
                let text = state.read(cx).text().clone();
                cx.emit(Edited(text));
                let _ = this;
            }
        });
        Self { state, _sub: sub }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let end = s.text().len();
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
    }

    /// Continues the text with what was typed while the note was only selected.
    pub fn write(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.state.update(cx, |s, cx| s.insert(text, window, cx));
    }
}

impl Render for NoteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let editing = self.state.read(cx).focus_handle(cx).is_focused(window);
        // The canvas gives the size of its text, which says how near it is.
        let body = text::body();
        let near = window.text_style().font_size.to_pixels(window.rem_size()) / body.size;
        let note = div()
            .id("note")
            .size_full()
            .px(space::s16() * near)
            .pt((space::s12() + space::s2()) * near)
            .pb(space::s16() * near)
            .line_height(body.line * near)
            .text_color(look.ink.primary);
        if editing {
            return note
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Its words stay where they were: the editor has room of its own.
                .child(
                    div()
                        .h_full()
                        .mx(-Size::Medium.input_px())
                        .my(-Size::Medium.input_py())
                        .child(Textarea::new(&self.state).appearance(false).h_full()),
                );
        }
        let words = self.state.read(cx).value();
        let mut lines = words.lines().map(|line| {
            if line.starts_with("![") && line.contains("](data:image/") {
                "Picture"
            } else {
                line.strip_prefix("# ")
                    .or_else(|| line.strip_prefix("## "))
                    .unwrap_or(line)
            }
        });
        let title = lines
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(120)
            .collect::<String>();
        let (title, ink) = if title.is_empty() && words.trim().is_empty() {
            ("Empty note".to_owned(), look.ink.tertiary)
        } else {
            (title, look.ink.primary)
        };
        let head = text::title();
        note.flex()
            .flex_col()
            .gap(space::s6() * near)
            .child(
                div()
                    .flex_none()
                    .text_size(head.size * near)
                    .line_height(head.line * near)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .child(title),
            )
            .children(
                lines
                    .take(32)
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| {
                        div()
                            .flex_none()
                            .text_color(look.ink.secondary)
                            .child(line.chars().take(512).collect::<String>())
                    }),
            )
    }
}

use gpui::AppContext as _;
use gpui::Focusable as _;
