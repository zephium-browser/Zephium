//! Things against what decides between them. The numbers stand out, and the
//! words about them step back.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, FontWeight, HighlightStyle, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, StyledText, Window,
};
use gpui::{relative, InteractiveElement as _};

use super::{fresh, lifted, reads, rule, words, Cite, Fresh, Scale, Trace};
use crate::material::mix;
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook, Look, Step};

/// One cell, as it is read.
#[derive(Clone, Default)]
pub struct GridCell {
    pub words: SharedString,
    pub source: Option<Cite>,
    /// Where the number or the price in it stands, which is read first.
    pub figure: Option<Range<usize>>,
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

/// Keeps a number and its unit on one line: "153 Wh/km" never breaks.
fn whole(said: &str, at: Range<usize>) -> (SharedString, Range<usize>) {
    let (Some(before), Some(figure), Some(after)) = (
        said.get(..at.start),
        said.get(at.clone()),
        said.get(at.end..),
    ) else {
        return (said.to_owned().into(), 0..0);
    };
    let figure = figure.replace(' ', "\u{a0}").replace('/', "/\u{2060}");
    let at = at.start..at.start + figure.len();
    (format!("{before}{figure}{after}").into(), at)
}

/// Words with one number in them, which is seen before them.
fn with_figure(
    said: SharedString,
    at: Range<usize>,
    step: Step,
    ink: Hsla,
    look: &Look,
    s: Scale,
) -> Div {
    let (said, at) = whole(&said, at);
    let strong = HighlightStyle {
        color: Some(look.ink.primary),
        font_weight: Some(FontWeight(text::title().weight)),
        ..Default::default()
    };
    if !reads(step, s) || said.get(at.clone()).is_none() {
        return words(said, step, 5, ink, s);
    }
    div()
        .min_w_0()
        .step(Step {
            size: s.step(step).size,
            line: s.of(step.line),
            weight: step.weight,
        })
        .text_color(ink)
        .line_clamp(5)
        .text_ellipsis()
        .child(StyledText::new(said).with_highlights([(at, strong)]))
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
                .child(lifted(s.of(radius::card()), &look))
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
                    .child((self.trace).words(name.clone(), text::label(), 3, ink, s))
            }));
        let trace = &self.trace;
        let hair = rule(&look);
        let sums = self.sums;
        let rows = self.rows.into_iter().enumerate().map(|(r, (name, cells))| {
            let sum = sums.get(r).copied().unwrap_or(false);
            let title = name.clone();
            let whole = |c: &GridCell| c.figure == Some(0..c.words.len());
            // Beside a large number, words stand at its height.
            let tall = cells.iter().any(whole);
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
                        .when(tall, |el| el.pt(s.at(10.)))
                        .child(words(
                            name,
                            if sum { text::label() } else { text::small() },
                            3,
                            if sum {
                                look.ink.primary
                            } else {
                                look.ink.tertiary
                            },
                            s,
                        )),
                )
                .children(cells.into_iter().enumerate().map(|(i, cell)| {
                    let lit = trace.is(cell.source);
                    let large = whole(&cell);
                    let spoken = match cell.words.as_ref() {
                        "" => format!("{title}: not known").into(),
                        words => format!("{title}: {words}").into(),
                    };
                    let said = if large {
                        (self.trace)
                            .words(cell.words, text::title(), 2, look.ink.primary, s)
                            .figures()
                    } else {
                        let ink = if sum {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        };
                        let step = text::small();
                        match cell.figure {
                            Some(at) => with_figure(cell.words, at, step, ink, &look, s),
                            None => self.trace.words(cell.words, step, 5, ink, s),
                        }
                    };
                    let el = div()
                        .id(("cell", (self.id as usize) << 16 | r << 6 | i))
                        .w(relative(share(i + 1)))
                        .flex_none()
                        .py(s.of(space::s8()))
                        .when(tall && !large, |el| el.pt(s.at(10.)))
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
