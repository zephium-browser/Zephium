//! Rows that each reach from one value to another, on one scale for all of
//! them, so that they can be told apart at a glance.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, relative, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::ground;
use super::{say, Scale, Shelf};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{text, ActiveLook};

#[derive(Clone, IntoElement)]
pub struct Span {
    pub name: SharedString,
    pub sign: Option<Sign>,
    /// How likely something falls, in a word.
    pub falls: SharedString,
    pub from: (f32, SharedString),
    pub to: (f32, SharedString),
    /// What all of the rows lie between.
    pub all: (f32, f32),
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Span {
    pub const HEIGHT: f32 = 30.;
    const NAME: f32 = 84.;
    const SIGN: f32 = 16.;
    const FALLS: f32 = 34.;
    const VALUE: f32 = 32.;
    const THICK: f32 = 4.;
}

impl RenderOnce for Span {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (low, high) = self.all;
        let far = (high - low).max(f32::EPSILON);
        let part = |value: f32| ((value - low) / far).clamp(0., 1.);
        let (from, to) = (part(self.from.0), part(self.to.0));
        // The least of them is still a dot.
        let least = 0.04;
        let long = (to - from).max(least);
        let from = from.min(1. - long);
        let value = |words: SharedString, ink| {
            div()
                .flex_none()
                .w(s.at(Self::VALUE))
                .flex()
                .justify_end()
                .child(say(words, text::label(), 1, ink, s).figures())
        };
        ground(self.shelf, &look, s)
            .flex()
            .items_center()
            .px(s.at(super::sheet::PAD))
            .child(
                say(self.name, text::body(), 1, look.ink.primary, s)
                    .flex_none()
                    .w(s.at(Self::NAME)),
            )
            .child(
                div()
                    .flex_none()
                    .size(s.at(Self::SIGN))
                    .when_some(self.sign, |el, sign| {
                        let size = s.at(Self::SIGN);
                        el.child(Glyph::new(sign).size(size).color(look.ink.secondary))
                    }),
            )
            .child(
                say(self.falls, text::small(), 1, look.water.text, s)
                    .figures()
                    .flex_none()
                    .ml(s.at(6.))
                    .w(s.at(Self::FALLS)),
            )
            .child(value(self.from.1, look.ink.tertiary))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .mx(s.at(10.))
                    .h(s.at(Self::THICK))
                    .rounded_full()
                    .bg(look.fill.groove)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(from))
                            .w(relative(long))
                            .rounded_full()
                            .bg(look.ink.secondary),
                    ),
            )
            .child(value(self.to.1, look.ink.primary).w(s.at(Self::VALUE - 4.)))
    }
}
