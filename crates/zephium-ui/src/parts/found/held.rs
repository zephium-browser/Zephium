//! Things held against each other, one row for each thing that is known of
//! them. Only where more is better a bar says how much of it there is, as
//! a bar is read as a judgement.

use gpui::{div, App, Div, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::{fit, high, lines, say, Scale};
use crate::parts::answer::rule;
use crate::tokens::{line, text, ActiveLook, Look, Step};

/// The room over the words of a row, and under them.
const ROOM: f32 = 11.;
/// Between an amount and how long it is.
const NEAR: f32 = 7.;
const BAR: f32 = 4.;
/// What an amount takes under its words once it is drawn.
pub const DRAWN: f32 = NEAR + BAR;

/// What a row says of one of them, over how long that is where it is an amount.
pub fn cell(said: impl IntoElement, share: Option<f32>, look: &Look, s: Scale) -> Div {
    let long = share.map(|share| length(share, look, s).mt(s.at(NEAR)));
    div().py(s.at(ROOM)).child(said).children(long)
}

/// The same under a name that belongs to this value alone.
pub fn below(said: impl IntoElement, share: Option<f32>, look: &Look, s: Scale) -> Div {
    let long = share.map(|share| length(share, look, s).mt(s.at(NEAR)));
    div().child(said).children(long)
}

/// How long an amount is, of all the room there is.
fn length(share: f32, look: &Look, s: Scale) -> Div {
    div()
        .h(s.at(BAR))
        .w_full()
        .rounded_full()
        .bg(look.fill.quiet)
        .child(
            div()
                .h_full()
                .w(gpui::relative(share.clamp(0., 1.)))
                // The least of it is still seen.
                .min_w(s.at(BAR))
                .rounded_full()
                .bg(look.ink.secondary),
        )
}

/// What a row is about, over a line across both.
#[derive(Clone, IntoElement)]
pub struct HeldName {
    pub name: SharedString,
    /// How wide it may be.
    pub wide: f32,
    /// The values stand under it, not beside it.
    pub over: bool,
    pub scale: Scale,
}

impl HeldName {
    /// Where the values stand under it.
    pub fn height() -> f32 {
        ROOM + high(text::small(), 1)
    }

    /// The least a row is high whose name stands before the values.
    pub fn least(&self, cx: &App) -> f32 {
        let step = text::body();
        2. * ROOM + Self::level(step) + high(step, lines(&self.name, step, self.wide, 2, cx))
    }

    /// How far under the top of the values it is level with them.
    fn level(step: Step) -> f32 {
        f32::from(text::reading().line - step.line) / 2.
    }
}

impl RenderOnce for HeldName {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = if self.over {
            text::small()
        } else {
            text::body()
        };
        let level = Self::level(step);
        let name = fit(&self.name, step, self.wide, 2, cx);
        div()
            .size_full()
            .border_t(line::edge())
            .border_color(rule(&look))
            .pt(s.at(if self.over { ROOM } else { ROOM + level }))
            .child(say(name, step, 2, look.ink.tertiary, s).max_w(s.at(self.wide)))
    }
}
