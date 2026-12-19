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
use crate::parts::{RunMark, RunState, Turning};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, space, text, ActiveLook};

/// What happens with the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageFace {
    /// It is there, and nothing is done with it.
    #[default]
    Plain,
    Reading,
    Read,
    /// It could not be read.
    Closed,
    /// The person has to do something on it.
    Waits,
}

/// Type on a page seen from far off.
fn small_print(size: f32, line: f32, weight: f32) -> crate::tokens::Step {
    crate::tokens::Step {
        size: gpui::px(size),
        line: gpui::px(line),
        weight,
    }
}

#[derive(IntoElement)]
pub struct PageTile {
    pub title: SharedString,
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub picture: Still,
    /// How it begins, shown small where it has no picture.
    pub words: SharedString,
    /// What was found there, in one line.
    pub found: SharedString,
    pub face: PageFace,
    /// Something else on the canvas points at it.
    pub lit: bool,
    /// Where the light of its ring stands, for a still picture.
    pub turning: Turning,
    pub scale: Scale,
}

impl PageTile {
    /// How high its picture is.
    pub const PICTURE: f32 = 86.;
}

impl RenderOnce for PageTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::row());
        let quiet = matches!(self.face, PageFace::Plain | PageFace::Closed) && !self.lit;
        let name = if quiet {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        let bare = self.picture.is_none();
        let state = match self.face {
            PageFace::Plain | PageFace::Read => None,
            PageFace::Reading => Some((RunState::Working(self.turning), "Reading")),
            PageFace::Closed => Some((RunState::Stopped, "Couldn’t read")),
            PageFace::Waits => Some((RunState::Waiting, "Needs you")),
        };
        let shown = div()
            .relative()
            .flex_none()
            .h(s.at(Self::PICTURE))
            .w_full()
            .rounded(corner)
            .map(|el| {
                if bare && !self.words.is_empty() {
                    // A page of words is seen as one, from far off.
                    let fade = look.tone.raised;
                    el.bg(fade)
                        .overflow_hidden()
                        .child(
                            div()
                                .px(s.at(12.))
                                .pt(s.at(10.))
                                .flex()
                                .flex_col()
                                .gap(s.at(5.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(s.at(5.))
                                        .child(site_mark(
                                            self.icon.clone(),
                                            &self.site,
                                            11.,
                                            &look,
                                            s,
                                        ))
                                        .child(words(
                                            self.title.clone(),
                                            small_print(8., 10., 600.),
                                            1,
                                            look.ink.primary,
                                            s,
                                        )),
                                )
                                .child(words(
                                    self.words.clone(),
                                    small_print(6.5, 9.5, 400.),
                                    8,
                                    look.ink.secondary,
                                    s,
                                )),
                        )
                        .child(crate::material::edge_layer(corner, pane_edge(&look)))
                } else if bare {
                    // One that says nothing shows whose it is.
                    el.bg(look.fill.quiet)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(site_mark(self.icon.clone(), &self.site, 28., &look, s))
                        .child(crate::material::edge_layer(corner, pane_edge(&look)))
                } else {
                    el.child(Pane {
                        still: self.picture,
                        corner: radius::row(),
                        scale: s,
                    })
                }
            })
            .when(self.lit, |el| {
                el.child(crate::material::edge_layer(
                    corner,
                    crate::material::Edge::closed(look.ink.primary, crate::tokens::line::focus()),
                ))
            })
            .children(state.map(|(state, says)| {
                div()
                    .absolute()
                    .left(s.of(space::s6()))
                    .bottom(s.of(space::s6()))
                    .flex()
                    .items_center()
                    .gap(s.at(5.))
                    .h(s.at(20.))
                    .pl(s.at(5.))
                    .pr(s.at(8.))
                    .rounded(s.at(10.))
                    .bg(look.tone.overlay)
                    .shadow(look.shadow(crate::tokens::Depth::Control))
                    .child(RunMark::new(state).size(s.at(11.)))
                    .child(words(says, text::caption(), 1, look.ink.primary, s))
            }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(s.of(space::s6()))
            .child(shown)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(s.of(space::s2()))
                    .child(words(
                        self.title,
                        crate::tokens::Step {
                            weight: text::label().weight,
                            ..text::small()
                        },
                        2,
                        name,
                        s,
                    ))
                    .when(!self.found.is_empty(), |el| {
                        el.child(words(self.found, text::small(), 1, look.ink.secondary, s))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s.at(5.))
                            .when(!bare, |el| {
                                el.child(site_mark(self.icon, &self.site, 12., &look, s))
                            })
                            .child(words(self.site, text::small(), 1, look.ink.tertiary, s))
                            .when(self.face == PageFace::Read, |el| {
                                el.child(
                                    Glyph::new(Sign::Tick)
                                        .size(s.at(11.))
                                        .color(look.ink.tertiary),
                                )
                            }),
                    ),
            )
    }
}
