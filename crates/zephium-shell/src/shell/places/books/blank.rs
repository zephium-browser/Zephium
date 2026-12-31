//! Notes before there is one: a blank page to write on.

use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled,
};
use zephium_ui::{
    parts::{beside, Typed as _},
    sign::{Glyph, Sign},
    tokens::{size, space, text, ActiveLook as _},
};

use super::super::act;
use super::note::command;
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
        let look = cx.look();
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
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .step(text::reading())
                            .text_color(look.ink.secondary)
                            .child("Write a note"),
                    )
                    .child(
                        div()
                            .mx(-space::s8())
                            .pt(space::s16())
                            .children(self.beginnings(cx)),
                    ),
            )
            .on_click(cx.listener(|s, _, w, cx| s.start_note("", w, cx)))
            .into_any_element()
    }

    /// Other ways to begin than with a first word.
    fn beginnings(&self, cx: &Context<Self>) -> Vec<beside::Row> {
        let look = cx.look();
        let sign = |sign| {
            Glyph::new(sign)
                .size(size::icon_s())
                .color(look.ink.tertiary)
        };
        let page = self.front_page().and_then(|card| {
            let url = self.card_url(card).filter(|url| p::valid_url(url))?;
            let safe = !url.contains(['<', '>']) && !url.contains(char::is_whitespace);
            safe.then_some((card, url))
        });
        let mut rows = Vec::new();
        if let Some((card, url)) = page {
            let (title, _, _) = self.page_words(card);
            rows.push(
                beside::Row::new("begin-page", "About this page")
                    .lead(self.mark_of(card, size::icon_s(), cx))
                    .under(title)
                    .on_press(act(cx, move |s, w, cx| {
                        cx.stop_propagation();
                        s.read_note(command(format!("<{url}>\n")), w, cx)
                    })),
            );
        }
        rows.push(
            beside::Row::new("begin-list", "A list to tick")
                .lead(sign(Sign::Task))
                .on_press(act(cx, |s, w, cx| {
                    cx.stop_propagation();
                    s.start_note("", w, cx);
                    s.set_block("- [ ] ", w, cx);
                })),
        );
        rows.push(
            beside::Row::new("begin-speaking", "Say it")
                .lead(sign(Sign::Speak))
                .on_press(act(cx, |s, w, cx| {
                    cx.stop_propagation();
                    s.start_note("", w, cx);
                    s.toggle_voice(w, cx);
                })),
        );
        rows
    }
}
