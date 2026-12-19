//! A note card you can write in.

use gpui::{
    div, px, Context, EventEmitter, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Styled, Window,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use zephium_ui::look::ActiveLook;

pub struct NoteView {
    pub state: gpui::Entity<TextareaState>,
    _sub: gpui::Subscription,
}

/// The note's text changed.
pub struct Edited(pub String);

impl EventEmitter<Edited> for NoteView {}

impl NoteView {
    pub fn new(text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = text.to_owned();
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Write something")
                .default_value(text)
        });
        let sub = cx.subscribe(&state, |this: &mut Self, state, event, cx| {
            if let InputEvent::Change = event {
                let text = state.read(cx).value().to_string();
                cx.emit(Edited(text));
                let _ = this;
            }
        });
        Self { state, _sub: sub }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let end = s.value().len();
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
        let p = cx.look().palette;
        let editing = self.state.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("note")
            .size_full()
            .px(px(16.))
            .py(px(14.))
            .text_color(p.text.primary)
            .line_height(gpui::relative(1.45))
            .when(editing, |el| {
                el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .child(Textarea::new(&self.state).appearance(false).h_full())
    }
}

use gpui::prelude::FluentBuilder as _;
use gpui::AppContext as _;
use gpui::Focusable as _;
