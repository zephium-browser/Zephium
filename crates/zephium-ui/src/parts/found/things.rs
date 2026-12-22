//! The parts that say what something is: a film, a program, a place. Each
//! stands alone and says itself where it was read, so an answer of any kind
//! can be put together from them.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::{width, Shelf};
use super::{high, lifted, lines, say, site_mark, Pane, Scale, Still};
use crate::material::focus_ring;
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook};

/// Where something was read.
#[derive(Clone, Default)]
pub struct Whose {
    pub name: SharedString,
    pub icon: Option<Arc<RenderImage>>,
}

const MARK: f32 = 24.;
const AIR: f32 = 10.;

/// One figure that says how good, how much or how new, and who says so.
#[derive(Clone, IntoElement)]
pub struct Mark {
    pub value: SharedString,
    /// What the figure counts, or who gives it.
    pub note: SharedString,
    pub whose: Whose,
    pub scale: Scale,
}

impl Mark {
    pub const HEIGHT: f32 = 36.;

    fn lead(&self) -> f32 {
        if self.whose.icon.is_some() {
            MARK + AIR
        } else {
            0.
        }
    }

    pub fn width(&self, cx: &App) -> f32 {
        let value = width(&self.value, text::title(), cx);
        value.max(width(&self.note, text::small(), cx)) + self.lead() + 1.
    }
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(s.at(AIR))
            .when(self.whose.icon.is_some(), |el| {
                let mark = site_mark(self.whose.icon.clone(), &self.whose.name, MARK, &look, s);
                el.child(mark)
            })
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(say(self.value, text::title(), 1, look.ink.primary, s).figures())
                    .child(say(self.note, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

/// A page as a thing one can take: what it looks like or what it says, where
/// it is, and its title.
#[derive(Clone, IntoElement)]
pub struct PageCard {
    pub title: SharedString,
    pub whose: Whose,
    /// What it says of itself, where it has no picture.
    pub words: SharedString,
    pub price: SharedString,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl PageCard {
    const IN: f32 = 12.;
    const SIGN: f32 = 14.;
    /// Its picture's width over its height.
    const SHAPE: f32 = 16. / 9.;
    const WORDS: usize = 4;

    fn titled(&self) -> usize {
        // Where a picture speaks, one line of title is enough.
        if self.picture.is_none() {
            2
        } else {
            1
        }
    }

    /// In a row where it is this wide.
    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let inner = wide - 2. * Self::IN;
        let title = lines(&self.title, text::label(), inner, self.titled(), cx);
        let mut all = high(text::small(), 1) + 4. + high(text::label(), title);
        if !self.picture.is_none() {
            all += wide / Self::SHAPE;
        } else if !self.words.is_empty() {
            let said = lines(&self.words, text::body(), inner, Self::WORDS, cx);
            all += 8. + high(text::body(), said);
        }
        all + 2. * Self::IN
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let titled = self.titled();
        let corner = s.of(radius::card());
        let pictured = !self.picture.is_none();
        let ground = if self.shelf.open || self.shelf.over {
            look.tone.overlay
        } else {
            look.tone.raised
        };
        lifted(corner, &look)
            .relative()
            .rounded(corner)
            .overflow_hidden()
            .bg(ground)
            .flex()
            .flex_col()
            .when(pictured, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .aspect_ratio(Self::SHAPE)
                        .child(Pane {
                            still: self.picture,
                            corner: gpui::px(0.),
                            scale: s,
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(s.at(Self::IN))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s.of(space::s6()))
                            .child(site_mark(
                                self.whose.icon,
                                &self.whose.name,
                                Self::SIGN,
                                &look,
                                s,
                            ))
                            .child(
                                say(self.whose.name, text::small(), 1, look.ink.secondary, s)
                                    .flex_1(),
                            )
                            .when(!self.price.is_empty(), |el| {
                                let price = self.price;
                                el.child(
                                    say(price, text::label(), 1, look.ink.primary, s)
                                        .flex_none()
                                        .figures(),
                                )
                            }),
                    )
                    .child(say(self.title, text::label(), titled, look.ink.primary, s).mt(s.at(4.)))
                    .when(!pictured && !self.words.is_empty(), |el| {
                        let words = self.words;
                        el.child(
                            say(words, text::body(), Self::WORDS, look.ink.secondary, s)
                                .mt(s.at(8.)),
                        )
                    }),
            )
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// A way straight to something: the place itself, a part of it, or where else
/// it speaks.
#[derive(Clone, IntoElement)]
pub struct Way {
    pub name: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// The one most people want.
    pub main: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Way {
    pub const HEIGHT: f32 = 28.;
    const IN: f32 = 12.;
    const SIGN: f32 = 14.;

    pub fn width(&self, cx: &App) -> f32 {
        let lead = self.icon.as_ref().map_or(0., |_| Self::SIGN + 6.);
        width(&self.name, text::label(), cx) + lead + 2. * Self::IN + 1.
    }
}

impl RenderOnce for Way {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.at(Self::HEIGHT / 2.);
        let ink = if self.main {
            look.ink.on_ink
        } else {
            look.ink.primary
        };
        let ground = match (self.main, self.shelf.over) {
            (true, true) => look.ink.primary.opacity(0.88),
            (true, false) => look.ink.primary,
            (false, true) => look.fill.slip,
            (false, false) => look.fill.quiet,
        };
        div()
            .relative()
            .size_full()
            .rounded(corner)
            .bg(ground)
            .flex()
            .items_center()
            .justify_center()
            .gap(s.of(space::s6()))
            .children(
                self.icon
                    .map(|icon| gpui::img(icon).flex_none().size(s.at(Self::SIGN))),
            )
            .child(say(self.name, text::label(), 1, ink, s))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
