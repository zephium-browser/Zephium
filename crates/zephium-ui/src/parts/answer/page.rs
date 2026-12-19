//! A page as a small page: what it looks like, what it is called, whose it
//! is, and what was found there.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::{site_mark, words, Scale};
use crate::parts::card::pane_edge;
use crate::parts::found::{Pane, Still};
use crate::tokens::{radius, space, text, ActiveLook};

/// What happens with the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageFace {
    /// It has been read, or is only there.
    #[default]
    Plain,
    /// It is read right now, and can't be seen yet.
    Reading,
    /// It could not be read.
    Closed,
}

#[derive(IntoElement)]
pub struct PageTile {
    pub title: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub picture: Still,
    /// What was found there, in one line.
    pub found: SharedString,
    pub face: PageFace,
    /// Something else on the canvas points at it.
    pub lit: bool,
    pub scale: Scale,
}

impl PageTile {
    /// How high its picture is, for how wide it is.
    pub const PICTURE: f32 = 0.6;
}

impl RenderOnce for PageTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::row());
        let name = match self.face {
            _ if self.lit => look.ink.primary,
            PageFace::Plain => look.ink.primary,
            PageFace::Reading => look.ink.secondary,
            PageFace::Closed => look.ink.tertiary,
        };
        let waits = !matches!(self.picture, Still::Ready { .. });
        // Whose it is stands where its picture will be.
        let picture = match self.face {
            PageFace::Closed => Still::Coming,
            _ if self.picture.is_none() => Still::Coming,
            _ => self.picture,
        };
        let shown = div()
            .relative()
            .flex_none()
            .w_full()
            .aspect_ratio(1. / Self::PICTURE)
            .child(Pane {
                still: picture,
                corner: radius::row(),
                scale: s,
            })
            .when(waits, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(site_mark(self.icon.clone(), &self.site, 26., &look, s)),
                )
                .child(crate::material::edge_layer(corner, pane_edge(&look)))
            })
            .when(self.lit, |el| {
                el.child(crate::material::edge_layer(
                    corner,
                    crate::material::Edge::closed(look.ink.primary, crate::tokens::line::focus()),
                ))
            });
        let step = crate::tokens::Step {
            weight: text::label().weight,
            ..text::small()
        };
        let site = match self.face {
            PageFace::Closed => format!("{}, couldn’t be read", self.site).into(),
            _ => self.site.clone(),
        };
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s8()))
            .child(shown)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s2()))
                    .child(words(self.title, step, 2, name, s))
                    .when(!self.found.is_empty(), |el| {
                        el.child(words(self.found, text::small(), 1, look.ink.secondary, s))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s.at(5.))
                            .child(site_mark(self.icon, &self.site, 12., &look, s))
                            .child(words(site, text::small(), 1, look.ink.tertiary, s)),
                    ),
            )
    }
}
