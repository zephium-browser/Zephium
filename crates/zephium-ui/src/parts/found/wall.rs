//! What stands over a wall of pictures or videos, and what is told of the one
//! that is looked at large.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::{ground, width};
use super::{fit, high, lines, say, site_mark, Scale, Shelf};
use crate::material::focus_ring;
use crate::sign::{Glyph, Sign};
use crate::tokens::{text, ActiveLook};

/// One of the walls there are. The other one is a press away.
#[derive(Clone, IntoElement)]
pub struct WallName {
    pub name: SharedString,
    pub on: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl WallName {
    pub const HEIGHT: f32 = 32.;
    const IN: f32 = 10.;

    pub fn width(&self, cx: &App) -> f32 {
        (width(&self.name, text::named(), cx) + 2. * Self::IN).ceil() + 1.
    }
}

impl RenderOnce for WallName {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.on || self.shelf.over || self.shelf.focused;
        let ink = match near {
            true => look.ink.primary,
            false => look.ink.tertiary,
        };
        let shelf = Shelf {
            open: false,
            over: self.shelf.over && !self.on,
            ..self.shelf
        };
        ground(shelf, &look, s)
            .flex()
            .items_center()
            .px(s.at(Self::IN))
            .child(say(self.name, text::named(), 1, ink, s))
    }
}

/// A round button that only shows its sign.
#[derive(Clone, IntoElement)]
pub struct WallButton {
    pub sign: Sign,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl WallButton {
    pub const SIDE: f32 = 32.;
}

impl RenderOnce for WallButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.shelf.over || self.shelf.focused;
        let ink = match near {
            true => look.ink.primary,
            false => look.ink.secondary,
        };
        let round = s.at(Self::SIDE / 2.);
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(round)
            .when(self.shelf.over, |el| el.bg(look.fill.quiet))
            .child(Glyph::new(self.sign).size(s.at(16.)).color(ink))
            .when(self.shelf.focused, |el| el.child(focus_ring(round, &look)))
    }
}

/// What the picture is called, and whose it is.
#[derive(Clone, IntoElement)]
pub struct WallTold {
    pub title: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// How many lines its name may have.
    pub most: usize,
    pub scale: Scale,
}

impl WallTold {
    /// With its name in one line.
    pub const HEIGHT: f32 = 48.;
    const MARK: f32 = 16.;
    const APART: f32 = 6.;

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let title = fit(&self.title, text::named(), wide, self.most, cx);
        let title = high(
            text::named(),
            lines(&title, text::named(), wide, self.most, cx),
        );
        title + Self::APART + high(text::small(), 1)
    }
}

impl RenderOnce for WallTold {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let is_known = !self.site.is_empty();
        let whose = div()
            .flex()
            .items_center()
            .gap(s.at(7.))
            .child(site_mark(self.icon, Self::MARK, &look, s))
            .child(say(self.site, text::small(), 1, look.ink.secondary, s));
        div()
            .size_full()
            .flex()
            .flex_col()
            .map(|el| match self.most {
                1 => el.justify_center(),
                _ => el,
            })
            .gap(s.at(Self::APART))
            .child(say(
                self.title,
                text::named(),
                self.most,
                look.ink.primary,
                s,
            ))
            .when(is_known, |el| el.child(whose))
    }
}
