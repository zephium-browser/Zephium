use super::*;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, ParentElement,
    Pixels, StatefulInteractiveElement as _, Styled,
};
use zephium_ui::{
    parts::{place, Typed as _},
    tokens::{size, space, text, ActiveLook as _},
};

impl Shell {
    /// The notes, beside the page or in the middle of the window.
    pub(in crate::shell::places) fn render_books(
        &mut self,
        width: Pixels,
        side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        if self.places.books.watching.is_none() {
            self.watch_notes(w, cx)
        }
        if !self.places.books.loaded && self.places.books.listing.is_none() {
            let b = &self.places.books;
            if b.opening.is_none()
                && b.note.saving.is_none()
                && let Some(d) = b.note.doc.as_ref().filter(|d| !d.dirty)
            {
                let id = d.summary.id.clone();
                let list = b.menu;
                self.read_note(Call::Get { id }, w, cx);
                self.places.books.menu = list;
            }
            self.list_notes(false, w, cx);
        }
        if self.places.books.folder.is_none() {
            let query = self.line(
                At::Notes,
                "Find a note, or start one",
                Self::note_enter,
                w,
                cx,
            );
            if self.places.books.search != query.read(cx).value().as_ref() {
                self.places.books.search = query.read(cx).value().to_string();
                self.list_notes(false, w, cx);
            }
        }
        self.look_around(cx);
        self.read_faces(cx);
        // Whole, the note is in the middle, and the card can hold the list.
        let whole = self.places.open == Some(Panel::Notes);
        let apart = self.lists_in_card(Panel::Notes);
        // Before there is a note there is nothing to stand beside a list.
        let folded = side || place::narrow(width) || self.has_no_notes();
        let room = if side {
            width - space::s8() * 2.
        } else {
            place::content_width(width)
        };
        if !side {
            self.first_note(w, cx);
        }
        let only_list = side && whole;
        if !only_list {
            self.places.books.narrow = folded && !apart;
        }
        let list = only_list || !apart && (!folded || self.places.books.lists());
        let mut folder = self.folder_line(w, cx).filter(|_| list || !apart);
        // The list has the keyboard where both are to be seen apart.
        let at = if apart && !side {
            At::Middle
        } else {
            At::Notes
        };
        let keyboard = self.places.hands.at_mut(at).focus(cx);
        let lists = list;
        let list = list.then(|| self.note_list(side, folded, w, cx));
        // Where the list is not on screen, the name is asked over the note.
        let over = folder.take_if(|_| list.is_none());
        let note = (!only_list && (!folded || list.is_none())).then(|| {
            let away = if side { space::s8() } else { space::s16() };
            // Beside the words where there is room beside them.
            let beside = (room - super::note_width()) / 2. - space::s32();
            let roomy = !folded && beside >= size::menu_wide() * 0.75;
            let contents = roomy.then(|| self.note_contents(cx)).flatten();
            let contents = contents.map(|el| {
                div()
                    .absolute()
                    .right_0()
                    .top(space::s16())
                    .bottom(space::s16())
                    .w(beside.min(size::menu_wide()))
                    .child(el)
            });
            let body = match self.note_lines(away, cx) {
                Some(lines) => div().flex_1().min_h_0().child(lines).into_any_element(),
                None if self.has_no_notes() => self.blank_page(away, cx),
                None => self.empty_note(cx),
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(space::s4())
                .child(self.note_head(side, folded && !apart, cx))
                .children(over)
                .children(self.note_trouble(cx))
                .when(side, |el| el.gap(space::s12()))
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .child(body)
                        .children(contents),
                )
        });
        // Trouble with the list itself has no note to stand over.
        let trouble = note.is_none().then(|| self.note_trouble(cx)).flatten();
        let content = div()
            .flex()
            .h_full()
            .w_full()
            .min_w_0()
            .max_w(room)
            .gap(space::s32())
            .children(list.map(|el| {
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .flex_none()
                    .when(folded, |el| el.w_full())
                    .when(!folded, |el| el.w(self.tools.width()))
                    .children(folder)
                    .children(trouble)
                    .child(div().flex_1().min_h_0().child(el))
            }))
            .children(note);
        div()
            .flex()
            .justify_center()
            .size_full()
            .px(if side {
                space::s8()
            } else {
                place::inset(width)
            })
            .step(text::body())
            .text_color(look.ink.primary)
            .child(content)
            .id("notes")
            .role(gpui::Role::Region)
            .aria_label("Notes")
            .key_context("Place")
            .track_focus(&keyboard)
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                if keyboard.is_focused(w) && s.note_key(e, lists, folded && !only_list, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let link = s
                    .places
                    .books
                    .note
                    .doc
                    .as_mut()
                    .and_then(|d| d.linking.take());
                match k.key.as_str() {
                    "f" if k.modifiers.secondary(cx) => {
                        let b = &mut s.places.books;
                        b.menu = true;
                        b.end_folder(&mut s.places.hands.notes.line);
                        s.line(
                            At::Notes,
                            "Find a note, or start one",
                            Self::note_enter,
                            w,
                            cx,
                        );
                        s.focus_line(At::Notes, w, cx)
                    }
                    "f10" if k.modifiers.shift => {
                        if let Some(id) = s.places.books.current_note() {
                            let at = w.mouse_position();
                            s.open_menu(crate::shell::menu::Subject::Note(id), at, w, cx);
                        }
                    }
                    _ => {
                        if let Some(d) = &mut s.places.books.note.doc {
                            d.linking = link
                        }
                        return;
                    }
                }
                w.prevent_default();
                cx.stop_propagation();
                cx.notify()
            }))
            .into_any_element()
    }

    /// In the middle a note is always open where there is one.
    fn first_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &self.places.books;
        let free = b.loaded
            && b.note.doc.is_none()
            && b.opening.is_none()
            && b.note.error.is_none()
            && !b.trash
            && b.mentions.is_none();
        let first = b.items.iter().find(|n| n.editable && free);
        if let Some(id) = first.map(|n| n.id.clone()) {
            let list = b.menu;
            self.read_note(Call::Get { id }, w, cx);
            self.places.books.menu = list;
        }
    }

    fn note_key(
        &mut self,
        e: &gpui::KeyDownEvent,
        list: bool,
        folded: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return false;
        }
        match k.key.as_str() {
            "up" if list => self.note_move(-1, cx),
            "down" if list => self.note_move(1, cx),
            "n" => self.start_note("", w, cx),
            "/" if list => self.focus_line(At::Notes, w, cx),
            "enter" => {
                let cursor = self.places.hands.notes.cursor.filter(|_| list);
                let open = self.places.books.current_note();
                if let Some(id) = cursor.filter(|id| folded || Some(*id) != open) {
                    self.read_note(Call::Get { id: id.to_string() }, w, cx);
                } else if let Some(d) = &self.places.books.note.doc {
                    self.paragraph(d.row, usize::MAX, w, cx);
                }
            }
            _ => return false,
        }
        true
    }
}
