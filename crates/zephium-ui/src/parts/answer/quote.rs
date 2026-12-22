//! Words a page says itself.

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::{Scale, Trace};
use crate::tokens::{space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Quote {
    pub words: SharedString,
    pub trace: Trace,
    pub scale: Scale,
}

impl RenderOnce for Quote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .pl(s.of(space::s16()))
            .border_l(s.of(space::s2()))
            .border_color(look.ink.faint)
            .child(self.trace.words(
                format!("“{}”", self.words),
                text::reading(),
                10,
                look.ink.primary,
                s,
            ))
    }
}
