//! The notes as they are drawn here: the list with the chosen note beside it,
//! or one note with all the room to write in.

use gpui::{
    div, uniform_list, AnyElement, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _,
};
use zephium_find::What;
use zephium_ui::parts::field::under::{corner, pad};
use zephium_ui::parts::launcher::{foot, Deed as Do, Kept};
use zephium_ui::parts::Typed as _;
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::copied::when;
use super::draw::keys;
use super::{At, Launcher};
use crate::shell::places::books::Draws as _;

impl Launcher {
    /// All of them, one with all the room, or why there is none.
    pub(super) fn notes_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.know_pages(cx);
        if self.notes.is_wide() {
            let trouble = self.note_trouble(cx);
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .step(text::body())
                .text_color(cx.look().ink.primary)
                .children(trouble)
                .child(self.leaf(cx))
                .into_any_element();
        }
        if let Some(none) = self.none_fits(cx) {
            return self.nothing(none, cx);
        }
        let list = uniform_list(
            "launcher-notes",
            self.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| this.note_row(i, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.notes.list)
        .size_full()
        .pb(pad());
        let list = div().h_full().px(pad()).child(list);
        self.beside_note(list, cx)
    }

    /// The note itself. A press below its last line goes on writing.
    fn leaf(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let list = self.notes.note.list();
        let last = list.as_ref().map_or(0, |list| list.item_count());
        div()
            .flex_1()
            .min_h_0()
            .children(self.note_lines(space::s24(), cx))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, press: &gpui::MouseDownEvent, window, cx| {
                    let end = list.as_ref().and_then(|list| {
                        let last = list.bounds_for_item(last.checked_sub(1)?)?;
                        Some(last.bottom())
                    });
                    if end.is_some_and(|end| press.position.y >= end) {
                        // The press itself would take the keys away again.
                        window.prevent_default();
                        this.write_on(window, cx);
                    }
                }),
            )
            .into_any_element()
    }

    /// What can be done with one of them, and the note stays where it was.
    pub(super) fn note_with(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let with = self.with.as_ref().filter(|_| self.notes.is_open())?;
        if !matches!(with.of.what, What::Note(_)) {
            return None;
        }
        self.know_pages(cx);
        let list = self.list(cx);
        Some(self.beside_note(list, cx))
    }

    fn beside_note(&mut self, list: impl IntoElement, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let new = match self.chosen().map(|found| &found.what) {
            Some(What::NewNote(words)) => Some(words.clone()),
            _ => None,
        };
        let inside = match new {
            // How it begins, before there is any of it.
            Some(words) => div()
                .px(space::s24())
                .step(text::heading())
                .text_color(look.ink.tertiary)
                .child(words)
                .into_any_element(),
            None => self.leaf(cx),
        };
        let trouble = self.note_trouble(cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(size::launcher_list())
                    .h_full()
                    .overflow_hidden()
                    .child(list),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pr(pad())
                    .pb(pad())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .size_full()
                            .rounded(corner())
                            .overflow_hidden()
                            .pt(space::s8())
                            .bg(look.fill.quiet)
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .children(trouble)
                            .child(div().flex().flex_col().flex_1().min_h_0().child(inside)),
                    ),
            )
            .into_any_element()
    }

    /// One of the list. A press reads it, two write in it.
    fn note_row(&mut self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let found = self.rows.get(i)?.clone();
        let (name, end) = match &found.what {
            What::Note(id) => (found.name.clone(), self.notes.when(*id).map(when)),
            What::NewNote(words) => (format!("New note “{words}”"), None),
            _ => return None,
        };
        let end = end.map(|end| {
            div()
                .step(text::small())
                .figures()
                .text_color(look.ink.tertiary)
                .child(end)
                .into_any_element()
        });
        let sign = match found.what {
            What::NewNote(_) => Sign::Add,
            _ => Sign::Note,
        };
        let press = cx.weak_entity();
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        Some(
            div()
                .w_full()
                .child(Kept {
                    id: ("note", i).into(),
                    name: name.into(),
                    mark: Glyph::new(sign)
                        .size(size::icon_m())
                        .color(look.ink.secondary)
                        .into_any_element(),
                    end,
                    chosen: self.at == At::Row(i),
                    over: false,
                })
                .id(("note-row", i))
                .on_mouse_down(gpui::MouseButton::Right, move |_, w, cx| more(w, cx))
                .on_click(move |click, window, cx| {
                    let twice = click.click_count() > 1;
                    let _ = press.update(cx, |this, cx| {
                        this.at = At::Row(i);
                        if twice || matches!(found.what, What::NewNote(_)) {
                            this.pick(found.clone(), window, cx);
                        } else {
                            this.read_beside(cx);
                        }
                        cx.notify();
                    });
                })
                .into_any_element(),
        )
    }

    /// What can be done with the notes, and with the one that is open.
    pub(super) fn note_deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let new = Do {
            id: "do-new-note",
            name: "New note".into(),
            sign: Sign::Add,
            keys: keys("⌘N", "Ctrl N"),
            press: self.press(cx, |this, window, cx| {
                let words = if this.notes.is_wide() {
                    String::new()
                } else {
                    this.typed.trim().to_owned()
                };
                this.begin_note(&words, window, cx);
            }),
        };
        let large = Do {
            id: "do-large",
            name: "Open large".into(),
            sign: Sign::Open,
            keys: keys("⌘O", "Ctrl O"),
            press: self.press(cx, |this, window, cx| {
                if this.notes.is_wide() {
                    this.open_large(window, cx);
                } else {
                    this.open_there(window, cx);
                }
            }),
        };
        if self.notes.is_wide() {
            let back = Do {
                id: "do-back",
                name: if self.notes.is_found() {
                    "All notes"
                } else {
                    "Back"
                }
                .into(),
                sign: Sign::Back,
                keys: "Esc".into(),
                press: self.press(cx, |this, window, cx| this.leave_note(window, cx)),
            };
            let all = Do {
                id: "do-all-notes",
                name: "All notes".into(),
                sign: Sign::Note,
                keys: keys("⌘F", "Ctrl F"),
                press: self.press(cx, |this, window, cx| this.find_another(window, cx)),
            };
            let all = (!self.notes.is_found()).then(|| all.into_any_element());
            let left = [back, large].map(IntoElement::into_any_element);
            let left = left.into_iter().chain(all).collect::<Vec<_>>();
            // Nobody has to think of keeping it.
            let kept = div().px(space::s8()).child("Kept as you write");
            let right = self.told(cx).unwrap_or_else(|| kept.into_any_element());
            return foot(left, Some(right), cx);
        }
        let mut left = vec![new.into_any_element()];
        let chosen = self.chosen().map(|found| found.what.clone());
        if matches!(chosen, Some(What::Note(_))) {
            left.push(large.into_any_element());
        }
        let right = self.told(cx).or_else(|| {
            let chosen = chosen?;
            let write = Do {
                id: "do-write",
                name: if matches!(chosen, What::NewNote(_)) {
                    "Begin it"
                } else {
                    "Write"
                }
                .into(),
                sign: Sign::Note,
                keys: "↩".into(),
                press: self.press(cx, |this, window, cx| {
                    if let Some(found) = this.chosen().cloned() {
                        this.pick(found, window, cx);
                    }
                }),
            };
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s2())
                    .children(self.more_deed(cx))
                    .child(write)
                    .into_any_element(),
            )
        });
        foot(left, right, cx)
    }
}
