//! Things to choose from: another one, as a card of its own, and several held
//! against each other. What one looks for in them stands large.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled,
    Window,
};

use super::{lifted, rule, site_mark, words, Hears, Prose, Run, Scale, Trace};
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook, Look, Step};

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
        let corner = s.of(radius::card());
        let pictured = !is.picture.is_none();
        let head = div()
            .flex()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(!is.figure.is_empty(), |el| {
                        el.child(words(is.figure, figure(), 1, look.ink.primary, s).figures())
                    })
                    .child(words(is.name, text::title(), 2, look.ink.primary, s))
                    .when(!is.note.is_empty(), |el| {
                        el.child(words(is.note, text::small(), 1, look.ink.tertiary, s))
                    }),
            )
            .when(pictured, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(s.at(PICTURE.0))
                        .h(s.at(PICTURE.1))
                        .child(Pane {
                            still: is.picture,
                            corner: radius::groove(),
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
            .justify_between()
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
                            trace: self.trace.clone(),
                            open: self.open.clone(),
                            scale: s,
                        })
                }),
            ))
    }
}

/// Several held against each other: each in a column, and what decides in
/// rows, so that one reads across.
#[derive(IntoElement)]
pub struct Against {
    pub id: u16,
    pub things: Vec<Offered>,
    pub rows: Vec<(SharedString, Vec<Vec<Run>>)>,
    pub pick: Option<usize>,
    pub width: f32,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

const LABEL: f32 = 152.;
/// A column is never wider than its words need.
const COLUMN: f32 = 480.;
/// A picture's width over its height.
const SHAPE: f32 = 2.;

impl Against {
    /// How wide each column is, and from where they begin.
    pub fn columns(things: usize, width: f32) -> (f32, f32) {
        let label = if width < 620. { 0. } else { LABEL };
        let each = (width - label) / things.max(1) as f32;
        (each.min(COLUMN), label)
    }

    fn head(is: Offered, tall: bool, wide: f32, look: &Look, s: Scale) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(s.at(wide))
            .px(s.at(IN))
            .pb(s.of(space::s16()))
            .when(tall, |el| {
                el.child(
                    div()
                        .w_full()
                        .aspect_ratio(SHAPE)
                        .mb(s.of(space::s12()))
                        .child(Pane {
                            still: is.picture,
                            corner: radius::groove(),
                            scale: s,
                        }),
                )
            })
            .child(words(is.name, figure(), 2, look.ink.primary, s))
            .when(!is.figure.is_empty(), |el| {
                el.child(words(is.figure, text::lead(), 1, look.ink.secondary, s).figures())
            })
            .when(!is.site.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s.of(space::s6()))
                        .mt(s.of(space::s4()))
                        .child(site_mark(is.icon, &is.site, 14., look, s))
                        .child(words(is.site, text::small(), 1, look.ink.tertiary, s)),
                )
            })
    }
}

impl RenderOnce for Against {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let hair = rule(&look);
        let (wide, label) = Self::columns(self.things.len(), self.width);
        let beside = label > 0.;
        let whole = label + wide * self.things.len() as f32;
        let pictured = self.things.iter().any(|t| !t.picture.is_none());
        let corner = s.of(radius::card());
        let ground = self.pick.map(|i| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(s.at(label + wide * i as f32))
                .w(s.at(wide))
                .child(lifted(corner, &look).rounded(corner))
        });
        let rows = self.rows.into_iter().enumerate().map(|(r, (name, cells))| {
            let name = words(name, text::small(), 2, look.ink.tertiary, s);
            let cells = cells.into_iter().enumerate().map(|(i, runs)| {
                let picked = self.pick == Some(i);
                div()
                    .flex_none()
                    .w(s.at(wide))
                    .px(s.at(IN))
                    .py(s.of(space::s12()))
                    .child(Prose {
                        id: format!("against-{}-{r}-{i}", self.id).into(),
                        runs,
                        step: text::reading(),
                        ink: if picked || self.pick.is_none() {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        },
                        lines: Some(4),
                        trace: self.trace.clone(),
                        open: self.open.clone(),
                        scale: s,
                    })
            });
            let line_ = div()
                .flex()
                .items_start()
                .border_t(line::edge())
                .border_color(hair);
            if beside {
                line_
                    .child(
                        name.flex_none()
                            .w(s.at(label))
                            .pr(s.of(space::s12()))
                            .pt(s.of(space::s16())),
                    )
                    .children(cells)
            } else {
                line_
                    .flex_col()
                    .pt(s.of(space::s8()))
                    .child(name.px(s.at(IN)))
                    .child(div().flex().children(cells))
            }
        });
        let heads = self.things.into_iter();
        div().relative().w(s.at(whole)).children(ground).child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(s.at(IN))
                .pb(s.of(space::s4()))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .when(beside, |el| el.child(div().flex_none().w(s.at(label))))
                        .children(heads.map(|t| Self::head(t, pictured, wide, &look, s))),
                )
                .children(rows),
        )
    }
}
