//! Two things held against each other, one row for each thing that is known
//! of both. Only where more is better a bar says how much of it there is, as
//! a bar is read as a judgement.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, App, Div, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::sheet::{ground, Shelf, PAD};
use super::{fit, high, lines, say, site_mark, Scale, Whose};
use crate::parts::answer::rule;
use crate::parts::Typed as _;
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

/// What is known of one of the two.
#[derive(Clone, IntoElement)]
pub struct Held {
    pub value: SharedString,
    /// It is a figure, which is read first.
    pub amount: bool,
    /// How much of the best there can be. Nothing where more is not better.
    pub share: Option<f32>,
    /// The other one is the same.
    pub same: bool,
    /// The page that says so, where there is one.
    pub whose: Option<Whose>,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Held {
    const LINES: usize = 3;
    const SIGN: f32 = 14.;
    const APART: f32 = 8.;

    fn step(&self) -> Step {
        match self.amount {
            true => text::heading(),
            false => text::reading(),
        }
    }

    fn room(&self) -> f32 {
        let mark = self.whose.as_ref().map_or(0., |_| Self::SIGN + Self::APART);
        self.wide - mark
    }

    pub fn height(&self, cx: &App) -> f32 {
        let words = lines(&self.value, self.step(), self.room(), Self::LINES, cx);
        let bar = self.share.map_or(0., |_| NEAR + BAR);
        2. * ROOM + high(self.step(), words) + bar
    }
}

impl RenderOnce for Held {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = self.step();
        let value = fit(&self.value, step, self.room(), Self::LINES, cx);
        let near = self.shelf.over || self.shelf.open || self.shelf.focused;
        let ink = match self.same {
            true => look.ink.tertiary,
            false => look.ink.primary,
        };
        let mark = self.whose.map(|whose| {
            let above = f32::from(step.line) / 2. - Self::SIGN / 2.;
            let mark = site_mark(whose.icon, &whose.name, Self::SIGN, &look, s);
            div().flex_none().mt(s.at(above)).child(mark)
        });
        let behind = div()
            .absolute()
            .left(s.at(-PAD))
            .right(s.at(-PAD))
            .top(s.at(2.))
            .bottom(s.at(2.));
        div()
            .size_full()
            .relative()
            .when(near, |el| {
                el.child(behind.child(ground(self.shelf, &look, s)))
            })
            .child(cell(
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(Self::APART))
                    .child(say(value, step, Self::LINES, ink, s).figures())
                    .children(mark),
                self.share,
                &look,
                s,
            ))
    }
}
