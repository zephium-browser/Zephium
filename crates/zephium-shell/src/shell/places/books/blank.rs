//! Notes before there is one: a blank page to write on.

use gpui::{
    div, AnyElement, Context, Entity, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::InputState;
use zephium_ui::{
    parts::{
        adding::{Adding, Field},
        inline,
        offer::Offer,
        Button, ButtonKind, ButtonSize, Typed as _,
    },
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
                            .flex()
                            .flex_col()
                            .gap(space::s6())
                            .mx(-space::s8())
                            .pt(space::s16())
                            .max_w(size::ask())
                            // A press on one of them is not one on the page.
                            .occlude()
                            .children(self.beginnings(cx)),
                    ),
            )
            .on_click(cx.listener(|s, _, w, cx| s.start_note("", w, cx)))
            .into_any_element()
    }

    /// The page in front, where a note can be about it.
    fn page_noted(&self) -> Option<(p::CardId, String)> {
        let card = self.front_page()?;
        let url = self.card_url(card).filter(|url| p::valid_url(url))?;
        let safe = !url.contains(['<', '>']) && !url.contains(char::is_whitespace);
        safe.then_some((card, url))
    }

    fn begin_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.start_note("", w, cx);
        self.set_block("- [ ] ", w, cx);
    }

    /// What its line says: there is nothing to find before the first one.
    pub(super) fn note_asks(&self) -> &'static str {
        match self.nothing_written() {
            true => "Start a note",
            false => "Find a note, or start one",
        }
    }

    /// Where a note is looked for or begun, in the piece a task is added in.
    pub(super) fn note_card(
        &self,
        line: &Entity<InputState>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let words = line.read(cx);
        let writes = gpui::Focusable::focus_handle(words, cx).is_focused(window);
        let empty = words.value().is_empty();
        let hears = self.hears();
        let into = line.clone();
        let end = if hears || empty {
            let name = if hears { "Stop dictating" } else { "Dictate" };
            Button::icon("dictate-note", Sign::Speak, name)
                .on(hears)
                .on_press(act(cx, move |s, w, cx| {
                    into.update(cx, |line, cx| line.focus(w, cx));
                    s.toggle_voice(w, cx);
                }))
        } else {
            Button::icon("clear-note", Sign::Close, "Clear").on_press(act(cx, |s, w, cx| {
                s.clear_line(At::Notes, w, cx);
                s.focus_line(At::Notes, w, cx);
            }))
        };
        let mut fields = vec![
            Field::new("note-blank", Sign::Note, "Start with a blank page", "Page")
                .on_press(act(cx, |s, w, cx| s.start_note("", w, cx)))
                .into_any_element(),
            Field::new("note-list", Sign::Task, "Start with a list to tick", "List")
                .on_press(act(cx, |s, w, cx| s.begin_list(w, cx)))
                .into_any_element(),
        ];
        if let Some((card, url)) = self.page_noted() {
            let (title, _, _) = self.page_words(card);
            fields.push(
                Field::new("note-page", Sign::Page, "Start about this page", title)
                    .lead(Some(
                        self.mark_of(card, size::icon_s(), cx).into_any_element(),
                    ))
                    .gives()
                    .on_press(act(cx, move |s, w, cx| {
                        s.read_note(command(format!("<{url}>\n")), w, cx)
                    }))
                    .into_any_element(),
            );
        }
        let words = inline::words(line, self.note_asks(), text::about());
        Adding::new("note-card", words)
            .writes(writes)
            .fields(fields)
            .end(end.kind(ButtonKind::Bare).size(ButtonSize::Small))
            .on_focus(act(cx, |s, w, cx| s.focus_line(At::Notes, w, cx)))
            .into_any_element()
    }

    /// Notes that could stand here, by example.
    pub(super) fn beginnings(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let sign = |sign| {
            Glyph::new(sign)
                .size(size::icon_m())
                .color(look.ink.secondary)
        };
        let begin = |id: &'static str, name: &'static str, about: &'static str, mark, words| {
            Offer::new(id, name, about, "")
                .lead(sign(mark))
                .on_press(act(cx, move |s, w, cx| {
                    s.read_note(command(String::from(words)), w, cx)
                }))
                .into_any_element()
        };
        vec![
            begin(
                "begin-list",
                "Shopping",
                "A list to tick off",
                Sign::Task,
                "# Shopping\n- [ ] ",
            ),
            begin(
                "begin-talk",
                "What we talked about",
                "Type @ for a person, a page or a task",
                Sign::Person,
                "# What we talked about\n",
            ),
        ]
    }
}
