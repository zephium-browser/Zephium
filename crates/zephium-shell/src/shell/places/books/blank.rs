//! Notes before there is one: papers to write on at the edge.

use gpui::{div, AnyElement, Context, IntoElement, ParentElement, Pixels, SharedString, Styled};
use zephium_ui::{
    parts::{Sheet, Sheets, Typed as _},
    sign::{Glyph, Sign},
    tokens::{size, space, text, ActiveLook as _},
};

use super::super::{act, words::say_whole_day};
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

    pub(super) fn blank_papers(&self, room: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let today = SharedString::from(say_whole_day(self.today()));
        let body = |n: usize, sign, name: SharedString| {
            let body = div()
                .flex()
                .items_center()
                .gap(space::s8())
                .step(text::body())
                .text_color(look.ink.secondary)
                .child(
                    Glyph::new(sign)
                        .size(size::icon_m())
                        .color(look.ink.secondary),
                )
                .child(name);
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let body = crate::shell::check::locate(body, self.places.papers[n].clone());
            #[cfg(not(all(debug_assertions, feature = "check-app")))]
            let _ = n;
            body
        };
        let looks = space::s16() + text::body().line * 5.;
        Sheets::new(
            "A clean sheet",
            room,
            vec![
                Sheet::new(
                    "blank-write",
                    "Write a note",
                    looks + space::s32(),
                    body(0, Sign::Note, "Write a note".into()),
                    act(cx, |s, w, cx| s.start_note("", w, cx)),
                ),
                Sheet::new(
                    "blank-paste",
                    "Paste",
                    looks - space::s12(),
                    body(1, Sign::Copy, "Paste".into()),
                    act(cx, |s, w, cx| s.paste_note(w, cx)),
                ),
                Sheet::new(
                    "blank-day",
                    today.clone(),
                    looks + space::s12(),
                    body(2, Sign::Calendar, today.clone()),
                    act(cx, move |s, w, cx| s.start_note(&today, w, cx)),
                ),
            ],
        )
        .over()
        .into_any_element()
    }

    /// What is on the clipboard becomes a note. It is read only now.
    fn paste_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let words = cx.read_from_clipboard().and_then(|item| item.text());
        match words.filter(|words| !words.trim().is_empty()) {
            Some(words) => self.read_note(command(words), w, cx),
            None => self.notice("There are no words on the clipboard", cx),
        }
    }
}

#[cfg(test)]
#[test]
fn what_is_on_the_clipboard_becomes_a_note() -> anyhow::Result<()> {
    crate::shell::bench::run(|b| {
        b.update(|s, w, cx| {
            s.show_panel(Some(Panel::Notes), cx);
            s.places.books.loaded = true;
            assert!(s.has_no_notes());
            let words = "Paper sizes\nCut four sheets".to_owned();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
            s.paste_note(w, cx);
        })?;
        b.settle(
            |s| s.places.books.note.error.is_none(),
            |s| {
                let note = s.places.books.note.doc.as_ref();
                note.is_some_and(|d| {
                    !d.summary.id.is_empty() && d.body == "Paper sizes\nCut four sheets"
                })
            },
        )
    })
}
