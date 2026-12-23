//! Which one it is of several that were chosen, on the corner of what was.

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, Styled, Window};

use super::{say, Scale};
use crate::parts::Typed as _;
use crate::tokens::{text, ActiveLook};

#[derive(IntoElement)]
pub struct Order {
    /// Counted from one.
    pub number: usize,
    pub scale: Scale,
}

impl Order {
    /// How wide it is, with the ring that keeps it apart from a picture.
    pub const SIDE: f32 = 24.;
    const RING: f32 = 2.;
}

impl RenderOnce for Order {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let number = say(
            self.number.to_string(),
            text::label(),
            1,
            look.ink.on_ink,
            s,
        );
        div()
            .flex_none()
            .size(s.at(Self::SIDE))
            .p(s.at(Self::RING))
            .rounded_full()
            .bg(look.tone.well)
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .bg(look.main.top)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(number.figures()),
            )
    }
}
