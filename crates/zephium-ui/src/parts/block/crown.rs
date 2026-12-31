//! What came of it, said once and large over all the rest: one sentence
//! about their case, and why in a line or two. While the work goes on, what
//! is being done stands in the same place, quieter.

use super::*;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, IntoElement)]
pub struct Crown {
    pub says: SharedString,
    pub why: SharedString,
    /// It is only what is being done just now.
    pub works: bool,
    pub wide: f32,
    pub scale: Scale,
}

/// Longer lines than this are hard to follow, whatever stands below.
const MEASURE: f32 = 920.;
const MOST: usize = 2;
const UNDER: f32 = 12.;

impl Crown {
    fn room(&self) -> f32 {
        self.wide.min(MEASURE)
    }

    /// Always the same, for nothing below may move when the words come.
    pub fn height() -> f32 {
        high(text::display(), MOST) + UNDER + high(text::lead(), 1)
    }
}

impl RenderOnce for Crown {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, room) = (self.scale, self.room());
        let ink = if self.works {
            look.ink.tertiary
        } else {
            look.ink.primary
        };
        let says = fit(&self.says, text::display(), room, MOST, cx);
        let why = fit(&self.why, text::lead(), room, 1, cx);
        div()
            .w(s.at(room))
            .h(s.at(Self::height()))
            .flex()
            .flex_col()
            .child(say(says, text::display(), MOST, ink, s))
            .when(!why.is_empty(), |el| {
                let why = say(why, text::lead(), 1, look.ink.secondary, s);
                el.child(why.mt(s.at(UNDER)))
            })
    }
}
