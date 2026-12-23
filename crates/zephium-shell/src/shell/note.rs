//! A note card you can write in.

use gpui::{
    div, AppContext as _, Context, EventEmitter, Focusable as _, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Window,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::Size;
use zephium_ui::tokens::{space, text, ActiveLook as _};

pub(super) fn note_step(source: &str) -> zephium_ui::tokens::Step {
    if source.starts_with("# ") {
        text::heading()
    } else if source.starts_with("## ") {
        zephium_ui::tokens::Step {
            weight: text::heading().weight,
            ..text::lead()
        }
    } else if source.starts_with("### ") {
        text::title()
    } else {
        text::reading()
    }
}

pub struct NoteView {
    pub state: gpui::Entity<TextareaState>,
    /// It lies where all of it is to be read, and not only how it begins.
    pub whole: bool,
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
        Self {
            state,
            whole: false,
            _sub: sub,
        }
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
        use zephium_ui::parts::inline::RopeExt as _;
        let words = self.state.read(cx).text();
        // A column wraps at paragraph boundaries. Keep only the first column
        // inside the card so a partial last line never pokes through the inset.
        use zephium_ui::parts::Typed as _;
        let mut preview = div()
            .size_full()
            .flex()
            .flex_wrap()
            .flex_col()
            .overflow_hidden()
            .gap(space::s4() * near);
        if words.len() == 0 {
            return note.text_color(look.ink.tertiary).child("Empty note");
        }
        let (rows, most) = if self.whole { (256, 64) } else { (16, 4) };
        for i in 0..words.lines_len().min(rows) {
            let line = words.slice_line(i);
            let line = line.chars().take(128 * most).collect::<String>();
            let step = note_step(&line);
            let mut row = div()
                .w_full()
                .lines(if i == 0 && line.starts_with("# ") {
                    2
                } else {
                    most
                })
                .flex_none()
                .text_size(step.size * near)
                .line_height(step.line * near)
                .font_weight(FontWeight(step.weight));
            if line.is_empty() {
                preview = preview.child(row.h(space::s4() * near));
                continue;
            }
            if line == "---" {
                preview = preview.child(row.h(zephium_ui::tokens::line::edge()).bg(look.ink.faint));
                continue;
            }
            if line.starts_with("![") {
                preview = preview.child(row.text_color(look.ink.secondary).child("Picture"));
                continue;
            }
            let mut plain = String::new();
            let mut spans = vec![];
            if line.starts_with("> ") {
                row = row
                    .pl(space::s12() * near)
                    .border_l_2()
                    .border_color(look.ink.faint)
                    .text_color(look.ink.secondary)
            }
            let source = if let Some(body) = line.strip_prefix("- [x] ") {
                plain.push_str("✓  ");
                body
            } else if let Some(body) = line.strip_prefix("- [ ] ") {
                plain.push_str("□  ");
                body
            } else if let Some(body) = line.strip_prefix("- ") {
                plain.push_str("•  ");
                body
            } else {
                &line
            };
            for run in zephium_host::product::paragraph(source) {
                let start = plain.len();
                plain.push_str(&run.text);
                if plain.len() > start {
                    spans.push((
                        start..plain.len(),
                        gpui::HighlightStyle {
                            font_weight: run.bold.then_some(FontWeight::BOLD),
                            font_style: run.italic.then_some(gpui::FontStyle::Italic),
                            background_color: run.code.then_some(look.fill.quiet),
                            underline: run.link.is_some().then_some(gpui::UnderlineStyle {
                                thickness: zephium_ui::tokens::line::edge(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    ))
                }
            }
            preview = preview.child(row.child(gpui::StyledText::new(plain).with_highlights(spans)))
        }
        note.child(preview)
    }
}
