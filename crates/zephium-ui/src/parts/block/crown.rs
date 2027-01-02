//! What came of it, said once and large over all the rest: one sentence
//! about their case, and why in a line or two. While the work goes on, what
//! is being done stands in the same place, quieter.

use super::*;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, IntoElement)]
pub struct Crown {
    pub says: SharedString,
    pub why: SharedString,
    /// What nobody found of it, as we say it ourselves.
    pub open: SharedString,
    /// It is only what is being done just now.
    pub works: bool,
    pub wide: f32,
    pub scale: Scale,
}

/// Longer lines than this are hard to follow, whatever stands below.
const MEASURE: f32 = 920.;
const UNDER: f32 = 12.;
/// From the words to what is still open.
const APART: f32 = 14.;

impl Crown {
    fn room(&self) -> f32 {
        self.wide.min(MEASURE)
    }

    /// The room that is kept for the words while they are still to come, so
    /// that nothing below moves when they do.
    pub fn height() -> f32 {
        high(text::display(), 2) + UNDER + high(text::lead(), 2)
    }

    /// As high as what it says, once that is all.
    pub fn own(&self, cx: &App) -> f32 {
        let (step, used) = self.size(cx);
        let why = lines(
            &self.why,
            text::lead(),
            self.room(),
            self.under(step, used),
            cx,
        );
        let why = if why > 0 {
            UNDER + high(text::lead(), why)
        } else {
            0.
        };
        let all = high(step, used) + why;
        if self.open.is_empty() {
            return all.min(Self::height());
        }
        let open = lines(&self.open, text::reading(), self.room(), 2, cx);
        all + APART + high(text::reading(), open)
    }

    /// Lines that are left under the sentence.
    fn under(&self, step: Step, used: usize) -> usize {
        let left = Self::height() - high(step, used) - UNDER;
        let left = (left / high(text::lead(), 1)) as usize;
        // Every word of it is there to read while something is open.
        match self.open.is_empty() {
            true => left,
            false => left.max(3),
        }
    }

    /// As large as the whole of it fits, for a sentence without its end says
    /// nothing, and on how many lines.
    fn size(&self, cx: &App) -> (Step, usize) {
        let mut large = text::large();
        large.weight = text::display().weight;
        let seen = fit(&self.says, text::display(), self.room(), 2, cx);
        let whole = seen.split_whitespace().eq(self.says.split_whitespace());
        let most = match whole {
            true => (text::display(), 2),
            false => (large, 3),
        };
        let used = lines(&self.says, most.0, self.room(), most.1, cx);
        (most.0, used.max(1))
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
        let (step, used) = self.size(cx);
        let under = self.under(step, used);
        let says = fit(&self.says, step, room, used, cx);
        let why = fit_told(&self.why, text::lead(), room, under, cx);
        let wide = even(&says, step, room, cx);
        let beside = even(&why, text::lead(), room, cx);
        let open = fit(&self.open, text::reading(), room, 2, cx);
        div()
            .w(s.at(room))
            .flex()
            .flex_col()
            .child(say(says, step, used, ink, s).w(s.at(wide)))
            .when(!why.is_empty(), |el| {
                let why = say(why, text::lead(), under, look.ink.secondary, s);
                el.child(why.mt(s.at(UNDER)).w(s.at(beside)))
            })
            .when(!open.is_empty(), |el| {
                let open = say(open, text::reading(), 2, look.ink.tertiary, s);
                el.child(open.mt(s.at(APART)).w(s.at(room)))
            })
    }
}
