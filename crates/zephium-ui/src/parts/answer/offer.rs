//! Things to choose from, each as a card of its own. What one looks for in
//! them stands large.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, App, Div, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage, RenderOnce,
    SharedString, Styled, StyledImage as _, Window,
};

use super::{lifted, site_mark, words, Hears, Prose, Run, Scale, Trace};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::found::{Pane, Still};
use crate::tokens::{radius, space, text, ActiveLook, Look, Step};

/// What is known of a thing, before the words about it.
#[derive(Clone, Default)]
pub struct Offered {
    pub name: SharedString,
    /// The one figure that says most, such as what it costs, and what else is
    /// said with it.
    pub figure: SharedString,
    pub note: SharedString,
    pub picture: Still,
    /// Whose word it is.
    pub site: SharedString,
    pub icon: Option<Arc<RenderImage>>,
}

/// Figures are read from further away than words.
pub fn figure() -> Step {
    Step {
        weight: text::title().weight,
        ..text::heading()
    }
}

/// Another one that could be taken, and when.
#[derive(IntoElement)]
pub struct Offer {
    pub id: SharedString,
    pub is: Offered,
    /// What is said of it, under a name where it is several things.
    pub told: Vec<(SharedString, Vec<Run>)>,
    pub over: bool,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

/// The room inside a card, and its picture.
const IN: f32 = 16.;
const PICTURE: (f32, f32) = (104., 78.);

impl RenderOnce for Offer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let is = self.is;
        let mut trace = self.trace;
        trace.marks = trace.marks.pressed();
        let corner = s.of(radius::card());
        let (pictured, sold) = (!is.picture.is_none(), !is.figure.is_empty());
        let head = div()
            .flex()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(trace.words(is.name, text::title(), 2, look.ink.primary, s))
                    .when(!is.figure.is_empty(), |el| {
                        el.child(trace.words(is.figure, figure(), 1, look.ink.primary, s))
                    })
                    // What a price is for belongs to it, and is read whole.
                    .when(sold && !is.note.is_empty(), |el| {
                        el.child(words(is.note, text::small(), 2, look.ink.secondary, s))
                    })
                    .when(sold && !is.site.is_empty(), |el| {
                        el.child(from(is.icon, is.site, &look, s))
                    }),
            )
            .when(pictured, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(s.at(PICTURE.0))
                        .h(s.at(PICTURE.1))
                        .child(Plate {
                            still: is.picture,
                            corner: radius::groove(),
                            air: space::s4(),
                            scale: s,
                        }),
                )
            });
        let ground = if self.over {
            look.tone.overlay
        } else {
            look.tone.raised
        };
        lifted(corner, &look)
            .rounded(corner)
            .bg(ground)
            .flex()
            .flex_col()
            .gap(s.of(space::s12()))
            .p(s.at(IN))
            .child(head)
            .child(div().flex().flex_col().gap(s.of(space::s8())).children(
                self.told.into_iter().enumerate().map(|(i, (name, runs))| {
                    div()
                        .flex()
                        .flex_col()
                        .when(!name.is_empty(), |el| {
                            el.child(words(name, text::small(), 1, look.ink.tertiary, s))
                        })
                        .child(Prose {
                            id: format!("{}-{i}", self.id).into(),
                            runs,
                            step: text::body(),
                            ink: look.ink.secondary,
                            lines: Some(4),
                            trace: trace.clone(),
                            open: self.open.clone(),
                            scale: s,
                        })
                }),
            ))
    }
}

/// Where it is to be had.
fn from(icon: Option<Arc<RenderImage>>, site: SharedString, look: &Look, s: Scale) -> Div {
    div()
        .flex()
        .items_center()
        .gap(s.of(space::s6()))
        .mt(s.of(space::s4()))
        .child(site_mark(icon, &site, 14., look, s))
        .child(words(site, text::small(), 1, look.ink.tertiary, s).min_w_0())
}

/// A picture of a thing with air around it, on the ground it was taken on.
/// Any other fills its place.
#[derive(IntoElement)]
pub struct Plate {
    pub still: Still,
    pub corner: Pixels,
    pub air: Pixels,
    pub scale: Scale,
}

impl RenderOnce for Plate {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, corner) = (self.scale, self.scale.of(self.corner));
        match self.still {
            Still::Ready {
                image,
                ground: Some(ground),
                seen,
            } => div()
                .relative()
                .size_full()
                .rounded(corner)
                .opacity(seen)
                .bg(ground)
                .child(
                    div().absolute().inset(s.of(self.air)).child(
                        img(image)
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                )
                .child(edge_layer(corner, pane_edge(&look)))
                .into_any_element(),
            still => Pane {
                still,
                corner: self.corner,
                scale: s,
            }
            .into_any_element(),
        }
    }
}
