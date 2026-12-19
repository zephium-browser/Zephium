//! Things against what decides between them.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};
use gpui::{relative, InteractiveElement as _};

use super::{fresh, rule, words, Cite, Fresh, Scale, Trace};
use crate::material::mix;
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook};

/// One cell, as it is read.
#[derive(Clone, Default)]
pub struct GridCell {
    pub words: SharedString,
    pub source: Option<Cite>,
    /// A number or a price, which stands out from words.
    pub figure: bool,
    /// Nobody says.
    pub empty: bool,
    pub new: Fresh,
}

/// Criteria down, options across, the pick on one ground from top to foot.
#[derive(IntoElement)]
pub struct Grid {
    pub id: u16,
    /// The first names the rows.
    pub heads: Vec<SharedString>,
    /// A picture over each option, where all of them have one.
    pub pictures: Vec<Still>,
    pub rows: Vec<(SharedString, Vec<GridCell>)>,
    /// Rows that add the others up.
    pub sums: Vec<bool>,
    /// The picked column from 1, and how far its ground has come to it from
    /// the one before.
    pub pick: Option<usize>,
    pub from: Option<(usize, f32)>,
    pub trace: Trace,
    pub scale: Scale,
}

/// How far the pick's ground reaches past its words.
const OUT: f32 = 12.;
const PICTURE: f32 = 92.;

impl Grid {
    /// How much of the width each column takes: its name's, then the others.
    fn shares(&self) -> Vec<f32> {
        let many = self.heads.len().max(1);
        let names = self.rows.iter().map(|r| r.0.chars().count()).max();
        let names = (names.unwrap_or(0) as f32).clamp(10., 18.);
        let long = |col: usize| {
            let cells = self.rows.iter().filter_map(|r| r.1.get(col));
            let most = cells.map(|c| c.words.chars().count()).max().unwrap_or(0);
            let head = self.heads.get(col + 1).map_or(0, |h| h.chars().count());
            (most.max(head) as f32).clamp(11., 24.)
        };
        let mut all = vec![names];
        // Options are weighed alike, so they get the same room.
        if self.pick.is_some() || many > 3 {
            let widest = (0..many - 1).map(long).fold(11., f32::max);
            all.extend(std::iter::repeat_n(widest.max(names * 1.1), many - 1));
        } else {
            all.extend((0..many - 1).map(long));
        }
        let whole: f32 = all.iter().sum();
        all.iter().map(|w| w / whole).collect()
    }
}

impl RenderOnce for Grid {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let shares = self.shares();
        let share = |i: usize| shares.get(i).copied().unwrap_or(0.1);
        let left = |i: usize| shares.iter().take(i).sum::<f32>();
        let out = s.at(OUT);
        let ground = self.pick.map(|pick| {
            let (mut x, mut w) = (left(pick), share(pick));
            if let Some((from, part)) = self.from {
                x = left(from) + (x - left(from)) * part;
                w = share(from) + (w - share(from)) * part;
            }
            div()
                .absolute()
                .top_0()
                .bottom(-s.of(space::s4()))
                .left(relative(x))
                .w(relative(w))
                .rounded(s.of(radius::card()))
                .bg(look.fill.slip)
        });
        let pictured =
            !self.pictures.is_empty() && self.pictures.iter().all(|picture| !picture.is_none());
        let mut pictures = self.pictures.into_iter();
        let head = div()
            .flex()
            .items_end()
            .pt(s.of(space::s12()))
            .pb(s.of(space::s8()))
            .children(self.heads.iter().enumerate().map(|(i, name)| {
                let ink = if i == 0 {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                };
                div()
                    .w(relative(share(i)))
                    .flex_none()
                    .when(i > 0, |el| el.px(out))
                    .when(i > 0 && pictured, |el| {
                        el.children(pictures.next().map(|still| {
                            div().h(s.at(PICTURE)).mb(s.of(space::s8())).child(Pane {
                                still,
                                corner: radius::row(),
                                scale: s,
                            })
                        }))
                    })
                    .when(self.pick == Some(i), |el| {
                        el.child(words("Best fit", text::caption(), 1, look.ink.tertiary, s))
                    })
                    .child(words(name.clone(), text::label(), 2, ink, s))
            }));
        let trace = &self.trace;
        let hair = rule(&look);
        let sums = self.sums;
        let rows = self.rows.into_iter().enumerate().map(|(r, (name, cells))| {
            let sum = sums.get(r).copied().unwrap_or(false);
            let title = name.clone();
            div()
                .flex()
                .items_stretch()
                .border_t(line::edge())
                .border_color(if sum {
                    mix(hair, look.ink.faint, 0.8)
                } else {
                    hair
                })
                .child(
                    div()
                        .w(relative(share(0)))
                        .flex_none()
                        .py(s.of(space::s8()))
                        .pr(s.of(space::s12()))
                        .child(words(
                            name,
                            if sum { text::label() } else { text::body() },
                            3,
                            if sum {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            },
                            s,
                        )),
                )
                .children(cells.into_iter().enumerate().map(|(i, cell)| {
                    let picked = self.pick == Some(i + 1);
                    let lit = trace.is(cell.source);
                    let step = if cell.figure || sum {
                        text::label()
                    } else {
                        text::body()
                    };
                    let ink = if cell.empty {
                        look.ink.faint
                    } else if cell.figure || picked || sum {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    };
                    let spoken = format!("{title}: {}", cell.words).into();
                    let said =
                        words(cell.words, step, 4, ink, s).when(cell.figure, |el| el.figures());
                    let el = div()
                        .id(("cell", (self.id as usize) << 16 | r << 6 | i))
                        .w(relative(share(i + 1)))
                        .flex_none()
                        .py(s.of(space::s8()))
                        .px(out)
                        .child(
                            div()
                                .rounded(s.of(radius::mark()))
                                .bg(if lit {
                                    look.fill.quiet_on
                                } else {
                                    fresh(cell.new, &look)
                                })
                                .px(s.of(space::s4()))
                                .mx(-s.of(space::s4()))
                                .child(said),
                        );
                    trace.wire(el, cell.source, spoken, s.of(radius::mark()), &look)
                }))
        });
        div().relative().flex().flex_col().children(ground).child(
            div()
                .relative()
                .flex()
                .flex_col()
                .child(head)
                .children(rows),
        )
    }
}
