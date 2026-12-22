//! Things to choose from: another one, as a card of its own, and several held
//! against each other. What one looks for in them stands large.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage,
    RenderOnce, SharedString, Styled, StyledImage as _, Window,
};

use super::{lifted, rule, site_mark, words, Hears, Prose, Run, Scale, Trace};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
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
                    .when(!is.figure.is_empty(), |el| {
                        el.child(
                            trace
                                .words(is.figure, figure(), 1, look.ink.primary, s)
                                .figures(),
                        )
                    })
                    .child(trace.words(is.name, text::title(), 2, look.ink.primary, s))
                    .when(sold && !is.site.is_empty(), |el| {
                        el.child(from(is.icon, is.site, is.note, &look, s))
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

/// Several held against each other: each in a column, the one to take
/// first and wider, and what decides in rows, so that one reads across.
#[derive(IntoElement)]
pub struct Against {
    pub id: u16,
    /// What each is, drawn with `head`.
    pub heads: Vec<AnyElement>,
    pub rows: Vec<(SharedString, Vec<Vec<Run>>)>,
    pub pick: bool,
    pub width: f32,
    pub trace: Trace,
    pub open: Hears<SharedString>,
    pub scale: Scale,
}

/// How high their pictures stand, and how much of the width the one to take
/// has more than another.
const PLATE: f32 = 216.;
const MORE: f32 = 1.36;

impl Against {
    /// How wide each column is.
    pub fn columns(things: usize, pick: bool, width: f32) -> Vec<f32> {
        let shares = things.max(1) as f32 + if pick { MORE - 1. } else { 0. };
        let one = width / shares;
        (0..things)
            .map(|i| if pick && i == 0 { one * MORE } else { one })
            .collect()
    }

    /// What one of them is, in a column this `wide`: its picture, its name
    /// and what one looks for first. All of them give the name as much room.
    pub fn head(
        is: Offered,
        pick: bool,
        (wide, names): (f32, usize),
        pictured: bool,
        look: &Look,
        s: Scale,
    ) -> Div {
        let price = if pick {
            text::display()
        } else {
            text::heading()
        };
        let price = Step {
            weight: text::title().weight,
            ..price
        };
        let high = f32::from(name().line) * names as f32;
        div()
            .flex()
            .flex_col()
            .w(s.at(wide))
            .p(s.at(IN))
            .pb(s.of(space::s12()))
            .when(pictured, |el| {
                let plate = Plate {
                    still: is.picture,
                    corner: radius::groove(),
                    air: space::s12(),
                    scale: s,
                };
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(s.at(PLATE))
                        .mb(s.of(space::s16()))
                        .child(plate),
                )
            })
            .child(
                div()
                    .h(s.at(high))
                    .child(words(is.name, name(), 2, look.ink.primary, s)),
            )
            .when(!is.figure.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_end()
                        .h(s.at(f32::from(text::display().line)))
                        .child(words(is.figure, price, 1, look.ink.primary, s).figures()),
                )
            })
            .when(!is.site.is_empty(), |el| {
                el.child(from(is.icon, is.site, is.note, look, s))
            })
    }
}

/// Where it is to be had, and what is said with its price.
fn from(
    icon: Option<Arc<RenderImage>>,
    site: SharedString,
    note: SharedString,
    look: &Look,
    s: Scale,
) -> Div {
    let said = match note.is_empty() {
        true => site.clone(),
        false => format!("{site} · {note}").into(),
    };
    div()
        .flex()
        .items_center()
        .gap(s.of(space::s6()))
        .mt(s.of(space::s4()))
        .child(site_mark(icon, &site, 14., look, s))
        .child(words(said, text::small(), 1, look.ink.tertiary, s).min_w_0())
}

/// How the name of one of several is set.
pub fn name() -> Step {
    Step {
        weight: text::title().weight,
        ..text::lead()
    }
}

impl RenderOnce for Against {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let hair = rule(&look);
        let columns = Self::columns(self.heads.len(), self.pick, self.width);
        let corner = s.of(radius::card());
        let ground = self.pick.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(s.at(columns[0]))
                .child(lifted(corner, &look).rounded(corner))
        });
        let last = self.rows.len().saturating_sub(1);
        let rows = self.rows.into_iter().enumerate().map(|(r, (name, cells))| {
            let cells = cells.into_iter().zip(&columns).enumerate();
            let cells = cells.map(|(i, (runs, wide))| {
                let ink = if self.pick && i > 0 {
                    look.ink.secondary
                } else {
                    look.ink.primary
                };
                div().flex_none().w(s.at(*wide)).px(s.at(IN)).child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s2()))
                        .py(s.of(space::s12()))
                        .border_t(line::edge())
                        .border_color(hair)
                        .when(r == last, |el| el.pb(s.of(space::s16())))
                        .when(!runs.is_empty(), |el| {
                            let name = name.clone();
                            el.child(words(name, text::small(), 1, look.ink.tertiary, s))
                                .child(Prose {
                                    id: format!("against-{}-{r}-{i}", self.id).into(),
                                    runs,
                                    step: text::reading(),
                                    ink,
                                    lines: Some(4),
                                    trace: self.trace.clone(),
                                    open: self.open.clone(),
                                    scale: s,
                                })
                        }),
                )
            });
            div().flex().items_stretch().children(cells)
        });
        let heads = self.heads.into_iter().zip(&columns);
        let heads = heads.map(|(head, wide)| div().flex_none().w(s.at(*wide)).child(head));
        div().relative().w(s.at(self.width)).children(ground).child(
            div()
                .relative()
                .flex()
                .flex_col()
                .child(div().flex().items_stretch().children(heads))
                .children(rows),
        )
    }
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
