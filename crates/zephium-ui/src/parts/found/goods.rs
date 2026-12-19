//! What can be bought, and where.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::entry::{row, tick, Shelf};
use super::{high, say, Pane, Scale, Source, Still};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook, Depth};

/// Something for sale.
#[derive(IntoElement)]
pub struct Product {
    /// Some of those beside it have a picture, so all are as high as that.
    pub pictured: bool,
    pub title: SharedString,
    pub price: SharedString,
    /// It costs more than may be spent.
    pub over: bool,
    pub source: Source,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Product {
    const PICTURE: f32 = 148.;
    const PAD: f32 = 12.;
    /// Where none of those beside it has a picture, nothing keeps room for one.
    /// `brief` names fit on one line.
    pub fn height(pictured: bool, brief: bool) -> f32 {
        let picture = if pictured {
            f32::from(space::s4()) + Self::PICTURE
        } else {
            0.
        };
        picture
            + Self::PAD * 2.
            + high(text::title(), 1)
            + 2.
            + high(text::small(), if brief && !pictured { 1 } else { 2 })
            + 6.
            + high(text::small(), 1)
    }
}

impl RenderOnce for Product {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let gain = if self.shelf.over {
            look.edge.hover_gain
        } else {
            1.
        };
        let bare = self.picture.is_none();
        let priced = !self.price.is_empty();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(look.tone.raised)
            .rounded(corner)
            .shadow(look.shadow(Depth::Card))
            .when(!bare, |el| {
                el.child(
                    div()
                        .flex_none()
                        .h(s.at(Self::PICTURE))
                        .m(s.of(space::s4()))
                        .mb_0()
                        .child(Pane {
                            still: self.picture,
                            corner: radius::inner(radius::card(), space::s4()),
                            scale: s,
                        }),
                )
            })
            .when(bare && self.pictured, |el| {
                // Its name stands where the others show what they look like.
                el.child(
                    div()
                        .flex_none()
                        .h(s.at(Self::PICTURE))
                        .m(s.of(space::s4()))
                        .mb_0()
                        .p(s.at(Self::PAD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .rounded(s.of(radius::inner(radius::card(), space::s4())))
                        .bg(look.fill.quiet)
                        .child(say(
                            self.title.clone(),
                            text::label(),
                            3,
                            look.ink.secondary,
                            s,
                        )),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(s.at(Self::PAD))
                    .flex()
                    .flex_col()
                    .when(bare && !self.pictured, |el| el.justify_end())
                    .gap(s.of(space::s2()))
                    .when(priced, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(s.of(space::s6()))
                                .child(
                                    say(self.price, text::title(), 1, look.ink.primary, s)
                                        .figures()
                                        .flex_none(),
                                )
                                .when(self.over, |el| {
                                    el.child(say("over", text::small(), 1, look.ink.tertiary, s))
                                }),
                        )
                    })
                    .child(say(
                        self.title,
                        text::small(),
                        if priced { 2 } else { 3 },
                        look.ink.secondary,
                        s,
                    ))
                    .when(!bare || self.pictured, |el| el.child(div().flex_1()))
                    .child(self.source.draw(&look, s)),
            )
            .lit(corner, look.edge(Relief::Raised, Reach::Panel).gain(gain))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
            .when(self.shelf.marked, |el| el.child(tick(&look, s)))
    }
}

/// One shop that has it.
#[derive(IntoElement)]
pub struct Offer {
    pub shop: SharedString,
    pub title: SharedString,
    pub price: SharedString,
    /// It costs more than may be spent.
    pub over: bool,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Offer {
    pub const HEIGHT: f32 = 44.;
}

impl RenderOnce for Offer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let side = s.at(Self::HEIGHT);
        let marked = self.shelf.marked;
        row(self.shelf, &look, s).child(
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .when(!self.picture.is_none(), |el| {
                    el.child(div().flex_none().size(side).child(Pane {
                        still: self.picture,
                        corner: radius::badge(),
                        scale: s,
                    }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(say(self.shop, text::label(), 1, look.ink.primary, s))
                        .child(say(self.title, text::small(), 1, look.ink.tertiary, s)),
                )
                // Beside the price, never over it.
                .when(marked, |el| {
                    el.child(tick(&look, s).relative().top_0().right_0().flex_none())
                })
                .when(!self.price.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .items_end()
                            .child(say(self.price, text::label(), 1, look.ink.primary, s).figures())
                            .when(self.over, |el| {
                                el.child(say("over", text::small(), 1, look.ink.tertiary, s))
                            }),
                    )
                }),
        )
    }
}
