//! Rows and, at their right, the one that is chosen where there is something of
//! it to see. The rows never move for it: only the foot of the piece follows.

use gpui::{
    div, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    RenderOnce, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    Window,
};

use super::{Face, Row};
use crate::parts::Typed;
use crate::tokens::{size, space, text, ActiveLook};

/// The thing itself, and what isn't seen on it.
#[derive(IntoElement)]
pub struct Beside {
    pub face: Face,
    pub about: SharedString,
}

impl Beside {
    /// The line under it, where there is something to say.
    fn foot(&self) -> Pixels {
        if self.about.is_empty() {
            Pixels::ZERO
        } else {
            space::s8() + text::body().line
        }
    }

    /// What is read is as tall as its words, as far as the piece holds them.
    fn face_height(&self, cx: &App) -> Pixels {
        let most = size::launcher_piece() - size::launcher_in() * 2. - self.foot();
        let own = self.face.height(cx);
        own.unwrap_or(size::launcher_face().1).min(most)
    }
}

impl RenderOnce for Beside {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let high = self.face_height(cx);
        let face = div().flex_none().w_full().h(high).child(self.face);
        div()
            .debug_selector(|| "launcher-beside".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(size::launcher_face().0)
            .gap(space::s8())
            .child(face)
            .children((!self.about.is_empty()).then(|| {
                div()
                    .h(text::body().line)
                    .px(size::launcher_in())
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .one_line()
                    .child(self.about)
            }))
    }
}

/// How high the piece is with so many rows. Where there are more than it holds,
/// half of one shows that they go on.
pub fn page_height(rows: usize, beside: Option<&Beside>, cx: &App) -> Pixels {
    let inset = size::launcher_in();
    let most = size::launcher_piece();
    let rows = inset * 2. + Row::height() * rows as f32;
    let beside = beside.map(|beside| inset * 2. + beside.face_height(cx) + beside.foot());
    rows.max(beside.unwrap_or_default()).min(most)
}

/// Rows from the first to the last, as far as the piece holds them.
pub fn rows(id: impl Into<ElementId>, rows: Vec<Row>, scroll: &ScrollHandle) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .size_full()
        .p(size::launcher_in())
        .overflow_y_scroll()
        .track_scroll(scroll)
        .children(rows)
}

/// A list, which has the room around its rows itself. It stays so high while
/// the piece still is higher.
pub fn page(list: impl IntoElement, high: Pixels, beside: Option<Beside>) -> Div {
    let inset = size::launcher_in();
    div()
        .flex()
        .w_full()
        .h(high)
        .child(div().flex_1().min_w_0().h_full().child(list))
        .children(beside.map(|beside| div().flex().flex_none().py(inset).pr(inset).child(beside)))
}

/// A quiet word where nothing can stand, as high as one row.
pub fn nothing(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .h(page_height(1, None, cx))
        .pl(size::launcher_words())
        .pr(size::launcher_edge())
        .step(text::about())
        .text_color(cx.look().ink.secondary)
        .child(div().min_w_0().one_line().child(words.into()))
}
