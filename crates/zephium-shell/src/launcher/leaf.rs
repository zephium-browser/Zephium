//! The notes as they are drawn here: all of them with the words of the chosen
//! one beside them, or one note with all the room to write in.

use gpui::{
    div, uniform_list, Context, InteractiveElement as _, IntoElement, ListState,
    ParentElement as _, Pixels, Styled as _,
};
use zephium_find::What;
use zephium_ui::parts::launcher::{buttons, Do, Row};
use zephium_ui::parts::{ButtonKind, Typed as _};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::copied::when;
use super::draw::{keys, Page};
use super::{At, Launcher};
use crate::shell::places::books::{note_width, Draws as _};

/// A new note has room for so many lines before it grows.
const LINES: f32 = 5.;

/// How high the lines are with the room below them, once they were drawn.
fn tall(list: &ListState) -> Option<Pixels> {
    let last = list.item_count().checked_sub(1)?;
    let seen = list.viewport_bounds();
    if seen.size.height <= Pixels::ZERO {
        return None;
    }
    // One that wasn't measured lies further down than there is room.
    let Some(last) = list.bounds_for_item(last) else {
        return Some(size::launcher_piece());
    };
    Some(last.bottom() - seen.top() - list.scroll_px_offset_for_scrollbar().y)
}

impl Launcher {
    /// All of them, one with all the room, or why there is none.
    pub(super) fn notes_page(&mut self, cx: &mut Context<Self>) -> Page {
        if self.notes.is_wide() {
            self.know_pages(cx);
            return self.leaf(cx);
        }
        if self.rows.is_empty() {
            return self.nothing(self.none_fits(cx).unwrap_or_default(), cx);
        }
        let chosen = self.chosen().cloned();
        let beside = self.beside(chosen, cx);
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
        .p(size::launcher_in());
        self.page(list, self.rows.len(), beside, cx)
    }

    /// Words with all the room, on the line where every word here begins.
    pub(super) fn sheet_of_words(&self, words: impl IntoElement) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .ml(size::launcher_words())
            .w(note_width())
            .child(words)
    }

    /// The note itself. A press below its last line goes on writing.
    fn leaf(&mut self, cx: &mut Context<Self>) -> Page {
        let look = cx.look();
        let list = self.notes.note.list();
        let last = list.as_ref().map_or(0, |list| list.item_count());
        let own = list.as_ref().and_then(tall);
        let (this, measured) = (cx.weak_entity(), list.clone());
        let words = div()
            .flex_1()
            .min_h_0()
            .children(self.note_lines(gpui::px(0.), cx))
            .on_children_prepainted(move |_, _, cx| {
                let now = measured.as_ref().and_then(tall);
                if now != own {
                    let this = this.clone();
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |_, cx| cx.notify());
                    });
                }
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, press: &gpui::MouseDownEvent, window, cx| {
                    let end = list.as_ref().and_then(|list| {
                        let last = list.bounds_for_item(last.checked_sub(1)?)?;
                        Some(last.bottom() + size::launcher_edge())
                    });
                    if end.is_some_and(|end| press.position.y >= end) {
                        // The press itself would take the keys away again.
                        window.prevent_default();
                        this.write_on(window, cx);
                    }
                }),
            );
        let done = Do {
            kind: ButtonKind::Main,
            ..self.deed_for("do-back", "Done", "Esc", cx, |this, window, cx| {
                this.leave_note(window, cx);
            })
        };
        let whole = self.deed_for(
            "do-large",
            "Open whole",
            keys("⌘O", "Ctrl O"),
            cx,
            |this, window, cx| this.open_large(window, cx),
        );
        let all = self.deed_for(
            "do-all-notes",
            "All notes",
            keys("⌘F", "Ctrl F"),
            cx,
            |this, window, cx| this.find_another(window, cx),
        );
        // Nobody has to think of keeping it. What went wrong takes this one
        // line, so that the words above it stay where they are.
        let below = match self.note_ways_out(cx) {
            Some((words, ways)) => div()
                .child(div().flex_1().min_w_0().line_clamp(2).child(words))
                .child(div().flex().flex_none().gap(space::s8()).children(ways)),
            None => div()
                .child(buttons(vec![done, whole, all], Vec::new(), self.held))
                .child(
                    div()
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child("Saved as you write"),
                ),
        };
        // As high as its lines are, and never too small to begin one.
        let around = size::launcher_edge() * 2. + space::s12() + size::control_l();
        let high = match own {
            Some(own) => own.max(text::reading().line * LINES) + around,
            None => self.foot.told().max(text::reading().line * LINES + around),
        };
        let high = high.min(size::launcher_piece());
        let page = div()
            .flex()
            .flex_col()
            .w_full()
            .h(high)
            .pb(size::launcher_edge())
            .gap(space::s12())
            .step(text::body())
            .text_color(look.ink.primary)
            .child(self.sheet_of_words(words))
            .child(
                below
                    .flex()
                    .flex_none()
                    .h(size::control_l())
                    .items_center()
                    .justify_between()
                    .gap(space::s16())
                    .pl(size::launcher_words())
                    .pr(size::launcher_edge()),
            );
        (page.into_any_element(), high)
    }

    /// One of the list. A press shows it, two write in it.
    fn note_row(&mut self, i: usize, cx: &mut Context<Self>) -> Option<Row> {
        let found = self.rows.get(i)?.clone();
        let (name, about, end) = match &found.what {
            What::Note(id) => (
                found.name.clone(),
                self.notes.begins(*id),
                self.notes.when(*id).map(when),
            ),
            What::NewNote(words) => (format!("New note “{words}”"), None, None),
            _ => return None,
        };
        let press = cx.weak_entity();
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        let mark = self.mark(&found, cx);
        let chosen = self.at == At::Row(i);
        let does = if chosen {
            self.deeds(&found, false, cx)
        } else {
            Vec::new()
        };
        Some(
            Row::new(("note", i), name)
                .about(about.filter(|_| !chosen).unwrap_or_default())
                .lead(mark)
                .end(end.map(IntoElement::into_any_element))
                .keys(self.nth(i + 1))
                .chosen(chosen)
                .does(does)
                .on_more(more)
                .on_press(move |click, window, cx| {
                    let twice = click.click_count() > 1;
                    let _ = press.update(cx, |this, cx| {
                        this.at = At::Row(i);
                        if twice || matches!(found.what, What::NewNote(_)) {
                            this.pick(found.clone(), window, cx);
                        }
                        cx.notify();
                    });
                }),
        )
    }
}
