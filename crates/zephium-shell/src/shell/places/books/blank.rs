//! Notes before there is one: a blank page to write on.

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled,
};
use zephium_ui::{
    parts::Typed as _,
    tokens::{space, text, ActiveLook as _},
};

use super::*;

impl Shell {
    /// Nothing is kept, and nothing is open to write in.
    pub(super) fn has_no_notes(&self) -> bool {
        self.nothing_written() && self.places.books.note.doc.is_none()
    }

    /// Nothing is kept. A note one began and left blank is nothing yet.
    pub(super) fn nothing_written(&self) -> bool {
        let b = &self.places.books;
        let blank = |d: &Document| d.summary.id.is_empty() && d.body.len() == 0;
        b.loaded
            && b.items.is_empty()
            && b.search.is_empty()
            && !b.trash
            && b.mentions.is_none()
            && b.note.doc.as_ref().is_none_or(blank)
    }

    /// The page as it is before its first word. A press anywhere on it begins
    /// to write, and the words don't move for it.
    pub(super) fn blank_page(&self, away: Pixels, cx: &Context<Self>) -> AnyElement {
        div()
            .id("blank-page")
            .role(gpui::Role::Button)
            .aria_label("Write a note")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .px(away)
            .pt(space::s2())
            .cursor_text()
            .child(
                div()
                    .w_full()
                    .max_w(row::note_width())
                    .step(text::reading())
                    .text_color(cx.look().ink.secondary)
                    .child("Write a note"),
            )
            .on_click(cx.listener(|s, _, w, cx| s.start_note("", w, cx)))
            .into_any_element()
    }
}
