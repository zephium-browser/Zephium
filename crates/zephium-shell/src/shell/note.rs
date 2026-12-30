//! A note card you can write in.

use gpui::{
    div, AppContext as _, Context, EventEmitter, Focusable as _, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Window,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::Size;
use std::cell::RefCell;
use std::rc::Weak;
use zephium_ui::tokens::{space, text, ActiveLook as _};

mod leaf;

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

/// Nothing is said in it, not even in its heading.
pub(super) fn is_blank(text: &str) -> bool {
    text.trim_start_matches('#').trim().is_empty()
}

/// The room at its sides, as a part of its width.
pub(super) const MARGIN: f32 = 0.055;

pub struct NoteView {
    pub state: gpui::Entity<TextareaState>,
    /// Its heading, in a note that begins with one.
    head: Option<gpui::Entity<InputState>>,
    /// Something was written since it was last drawn.
    typed: bool,
    /// Its words had room before that.
    fits: bool,
    /// It lies where all of it is to be read, and not only how it begins.
    pub whole: bool,
    /// The pictures in its words, which stand there by their number.
    kept: Vec<leaf::Kept>,
    /// The names and pictures of what lies around it.
    board: Weak<RefCell<super::Board>>,
    _subs: Vec<gpui::Subscription>,
}

/// The note's text changed.
pub struct Edited(pub gpui_base::input::Rope);

impl EventEmitter<Edited> for NoteView {}

/// What was written needs a card this high, as large as it is drawn.
pub struct Grown(pub gpui::Pixels);

impl EventEmitter<Grown> for NoteView {}

impl NoteView {
    pub fn new(
        text: gpui::SharedString,
        board: Weak<RefCell<super::Board>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut kept = Vec::new();
        let text = leaf::fold(&text, &mut kept).map_or(text, Into::into);
        let (head, body) = match text.strip_prefix("# ") {
            Some(text) => {
                let (head, body) = text.split_once('\n').unwrap_or((text, ""));
                let body = body.strip_prefix('\n').unwrap_or(body);
                (Some(head.to_owned()), body.to_owned().into())
            }
            None => (None, text),
        };
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                // Under a heading the cursor says it.
                .placeholder(if head.is_none() {
                    "Write something"
                } else {
                    ""
                })
                .default_value(body)
        });
        let mut subs = vec![
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, event, window, cx| match event {
                    InputEvent::Change => {
                        this.typed = true;
                        cx.emit(Edited(this.text(cx)));
                    }
                    InputEvent::PressEnter { shift: false, .. } => this.next_line(window, cx),
                    _ => {}
                },
            ),
            cx.on_release(|this, cx| this.let_go(cx)),
        ];
        let head =
            head.map(|head| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Title")
                        .default_value(head)
                });
                subs.push(cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut Self, _, event, window, cx| match event {
                        InputEvent::Change => cx.emit(Edited(this.text(cx))),
                        InputEvent::PressEnter { .. } => this.write_body(window, cx),
                        _ => {}
                    },
                ));
                input
            });
        Self {
            state,
            head,
            typed: false,
            fits: false,
            whole: false,
            kept,
            board,
            _subs: subs,
        }
    }

    /// What is kept of it. A heading without words is none, unless there is
    /// nothing else yet.
    pub fn text(&self, cx: &gpui::App) -> gpui_base::input::Rope {
        let text = self.short(cx);
        if self.kept.is_empty() {
            return text;
        }
        leaf::unfold(text.to_string(), &self.kept).into()
    }

    /// The same with its pictures by their number.
    fn short(&self, cx: &gpui::App) -> gpui_base::input::Rope {
        let body = self.state.read(cx).text();
        let Some(head) = &self.head else {
            return body.clone();
        };
        let head = head.read(cx).value();
        if head.trim().is_empty() && body.len() > 0 {
            return body.clone();
        }
        if body.len() == 0 {
            return format!("# {head}").into();
        }
        format!(
            "# {head}

{body}"
        )
        .into()
    }

    pub fn is_empty(&self, cx: &gpui::App) -> bool {
        let text = self.text(cx);
        text.len() < 64 && is_blank(&text.to_string())
    }

    /// Whether the keyboard is in it.
    pub fn is_written(&self, window: &Window, cx: &gpui::App) -> bool {
        let on_head = self.head.as_ref();
        on_head.is_some_and(|h| h.read(cx).focus_handle(cx).is_focused(window))
            || self.state.read(cx).focus_handle(cx).is_focused(window)
    }

    /// A line is always free under the words, so the card is taller before
    /// they would have to scroll. One that was too small for them already is
    /// as small as somebody wanted it.
    fn measure(&mut self, whole: gpui::Pixels, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let Some(line) = state.line_height() else {
            return;
        };
        let room = state.input_bounds().size.height;
        let rows = state.display_map().display_row_count() as f32;
        if !std::mem::take(&mut self.typed) {
            self.fits = line * rows <= room;
        } else if self.fits && line * (rows + 1.) > room {
            cx.emit(Grown(whole - room + line * (rows + 1.)));
        }
    }

    /// A list goes on with the next line, and is over after an empty one.
    fn next_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let at = state.selected_range().start;
            let text = state.text().to_string();
            let Some(above) = text.get(..at).and_then(|t| t.strip_suffix('\n')) else {
                return;
            };
            let start = above.rfind('\n').map_or(0, |i| i + 1);
            match leaf::goes_on(&above[start..]) {
                Some(mark) if mark.is_empty() => {
                    state.set_selected_range(start..at, cx);
                    state.replace("", window, cx);
                }
                Some(mark) => state.insert(mark, window, cx),
                None => {}
            }
        });
    }

    /// Ticks one of its lines, without writing in it.
    pub(super) fn tick(
        &mut self,
        row: usize,
        done: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zephium_ui::parts::inline::RopeExt as _;
        let text = self.state.read(cx).text().clone();
        let line = text.slice_line(row).to_string();
        let lead = zephium_host::product::words::lead(&line);
        let Some(at) = lead.mark.find('[') else {
            return;
        };
        let at = text.line_start_offset(row) + at + 1;
        let mut text = text.to_string();
        text.replace_range(at..at + 1, if done { "x" } else { " " });
        self.state
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.emit(Edited(self.text(cx)));
        cx.notify();
    }

    fn write_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            s.set_selected_range(0..0, cx);
            s.focus(window, cx);
        });
    }

    /// The keys that lead from the heading to the words and back.
    fn step_over(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(head) = self.head.clone() else {
            return false;
        };
        if head.read(cx).focus_handle(cx).is_focused(window) {
            if key == "down" {
                self.write_body(window, cx);
            }
            return key == "down";
        }
        let at = self.state.read(cx).selected_range();
        let leaves = matches!(key, "backspace" | "up" | "left") && at == (0..0);
        if leaves {
            head.update(cx, |head, cx| {
                let end = head.value().len();
                head.set_selected_range(end..end, cx);
                head.focus(window, cx);
            });
        }
        leaves
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What is not written yet begins with its heading.
        if let Some(head) = &self.head
            && head.read(cx).value().is_empty()
            && self.state.read(cx).text().len() == 0
        {
            return head.update(cx, |head, cx| head.focus(window, cx));
        }
        self.state.update(cx, |s, cx| {
            let end = s.text().len();
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
    }

    /// Puts words into it below the heading.
    #[cfg(test)]
    pub fn write_words(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write_body(window, cx);
        self.state
            .update(cx, |s, cx| s.insert(words.to_owned(), window, cx));
    }

    #[cfg(test)]
    pub fn write(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        use super::typing::Lands;
        match self.writing(window, cx) {
            Lands::Line(line) => line.update(cx, |s, cx| s.insert(text, window, cx)),
            Lands::Lines(body) => body.update(cx, |s, cx| s.insert(text, window, cx)),
        }
    }

    /// Where what is typed while the note was only selected goes on.
    pub(super) fn writing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> super::typing::Lands {
        use super::typing::Lands;
        self.focus(window, cx);
        let head = self.head.clone();
        match head.filter(|h| h.read(cx).focus_handle(cx).is_focused(window)) {
            Some(head) => Lands::Line(head),
            None => Lands::Lines(self.state.clone()),
        }
    }
}

impl Render for NoteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let editing = self.is_written(window, cx);
        // The canvas gives the size of its text, which says how near it is.
        let body = text::body();
        let near = window.text_style().font_size.to_pixels(window.rem_size()) / body.size;
        let note = div()
            .id("note")
            .size_full()
            // A wide sheet has wider margins.
            .px(gpui::relative(MARGIN))
            .pt(gpui::relative(MARGIN))
            .pb(space::s16() * near)
            .line_height(body.line * near)
            .text_color(look.ink.primary);
        if editing {
            let head = self.head.as_ref().map(|head| {
                let step = text::heading();
                div().flex_none().pb(space::s8() * near).child(
                    Input::new(head)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(step.line * near)
                        .text_size(step.size * near)
                        .line_height(step.line * near)
                        .font_weight(FontWeight(step.weight))
                        .aria_label("Title"),
                )
            });
            let step = text::reading();
            let this = cx.weak_entity();
            let measure = gpui::canvas(
                |_, _, _| (),
                move |at, _, _, cx| {
                    let _ = this.update(cx, |this, cx| this.measure(at.size.height, cx));
                },
            );
            return note
                .relative()
                .flex()
                .flex_col()
                .text_size(step.size * near)
                .line_height(step.line * near)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                    if !e.keystroke.modifiers.modified()
                        && this.step_over(&e.keystroke.key, window, cx)
                    {
                        cx.stop_propagation();
                        window.prevent_default();
                    }
                }))
                .children(head)
                // Its words stay where they were: the editor has room of its own.
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .mx(-Size::Medium.input_px())
                        .my(-Size::Medium.input_py())
                        .child(
                            Textarea::new(&self.state)
                                .appearance(false)
                                .text_size(step.size * near)
                                .line_height(step.line * near)
                                .h_full(),
                        ),
                )
                .child(measure.absolute().top_0().left_0().size_full());
        }
        if self.is_empty(cx) {
            return note.text_color(look.ink.tertiary).child("Empty note");
        }
        let leaf = self.leaf(zephium_ui::tokens::Near(near), cx);
        note.child(leaf)
    }
}
