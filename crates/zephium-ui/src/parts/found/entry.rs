//! One thing found, in the shape its kind asks for.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, relative, App, Bounds, Div, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, RenderOnce, SharedString, Styled, Window,
};

use super::{high, lines, say, Pane, Scale, Source, Still};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth, Look, Step};

/// How far the ground of a pointed row reaches past its words.
const OUT: f32 = 8.;

/// What the pointer and the keyboard do with one of these.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shelf {
    pub over: bool,
    pub focused: bool,
    /// Chosen, to be compared or kept with others.
    pub marked: bool,
}

/// The ground under a row: nothing, until it is pointed at.
fn row(shelf: Shelf, look: &Look, scale: Scale) -> Div {
    let corner = scale.of(radius::row());
    let out = scale.at(OUT);
    div().relative().size_full().child(
        div()
            .absolute()
            .top(-scale.at(OUT / 2.))
            .bottom(-scale.at(OUT / 2.))
            .left(-out)
            .right(-out)
            .rounded(corner)
            .when(shelf.over, |el| el.bg(look.fill.quiet))
            .when(shelf.marked, |el| el.bg(look.fill.slip))
            .when(shelf.focused, |el| el.child(focus_ring(corner, look))),
    )
}

/// A tick on what is marked.
fn tick(look: &Look, scale: Scale) -> Div {
    let side = scale.at(18.);
    div()
        .absolute()
        .top(scale.of(space::s6()))
        .right(scale.of(space::s6()))
        .size(side)
        .rounded_full()
        .bg(look.main.top)
        .shadow(look.shadow(Depth::Control))
        .flex()
        .items_center()
        .justify_center()
        .child(
            Glyph::new(Sign::Tick)
                .size(scale.of(size::icon_s()))
                .color(look.ink.on_ink),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    /// The first of its arm, with a wide picture.
    Lead,
    Row,
}

/// A page that shows the subject from another side.
#[derive(IntoElement)]
pub struct View {
    pub kind: ViewKind,
    pub title: SharedString,
    pub words: SharedString,
    pub source: Source,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl View {
    const PICTURE: f32 = 156.;
    const SMALL: (f32, f32) = (92., 60.);
    const WORDS: usize = 4;

    /// With a picture, or the room kept for one.
    pub fn height(kind: ViewKind, title: &str, width: f32, cx: &App) -> f32 {
        match kind {
            ViewKind::Lead => {
                let title = high(text::label(), lines(title, text::label(), width, 2, cx));
                Self::PICTURE + 10. + title + 4. + high(text::small(), 1)
            }
            ViewKind::Row => Self::SMALL.1,
        }
    }

    /// A row that is only words.
    pub fn bare(words: bool) -> f32 {
        let said = if words {
            high(text::small(), 1) + 2.
        } else {
            0.
        };
        high(text::label(), 1) + said + 2. + high(text::small(), 1)
    }

    /// A lead that is only words, as high as they are.
    pub fn told(title: &str, words: &str, width: f32, cx: &App) -> f32 {
        let said = if words.is_empty() {
            0.
        } else {
            high(
                text::reading(),
                lines(words, text::reading(), width, Self::WORDS, cx),
            ) + 8.
        };
        let title = high(text::title(), lines(title, text::title(), width, 3, cx));
        title + said + 10. + high(text::small(), 1)
    }
}

impl RenderOnce for View {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let bare = self.picture.is_none();
        let marked = self.shelf.marked;
        let pane = |still, corner| Pane {
            still,
            corner,
            scale: s,
        };
        let title =
            |step: Step, n: usize, name: SharedString| say(name, step, n, look.ink.primary, s);
        let inside = match self.kind {
            ViewKind::Lead => div()
                .size_full()
                .flex()
                .flex_col()
                .when(!bare, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .h(s.at(Self::PICTURE))
                            .mb(s.at(10.))
                            .child(pane(self.picture, radius::row())),
                    )
                    .child(title(text::label(), 2, self.title.clone()))
                })
                .when(bare, |el| {
                    // The words take the picture's room.
                    el.child(title(text::title(), 3, self.title.clone()))
                        .when(!self.words.is_empty(), |el| {
                            el.child(div().pt(s.at(8.)).child(say(
                                self.words,
                                text::reading(),
                                Self::WORDS,
                                look.ink.secondary,
                                s,
                            )))
                        })
                        .pb(s.at(6.))
                })
                .child(div().pt(s.at(4.)).child(self.source.draw(&look, s))),
            ViewKind::Row => div()
                .size_full()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .when(!bare, |el| {
                    let (w, h) = Self::SMALL;
                    el.child(
                        div()
                            .flex_none()
                            .w(s.at(w))
                            .h(s.at(h))
                            .child(pane(self.picture, radius::badge())),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s2()))
                        .child(title(text::label(), if bare { 1 } else { 2 }, self.title))
                        .when(bare && !self.words.is_empty(), |el| {
                            el.child(say(self.words, text::small(), 1, look.ink.secondary, s))
                        })
                        .child(self.source.draw(&look, s)),
                ),
        };
        row(self.shelf, &look, s)
            .child(inside)
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A line of news: when it was, what happened and who says so.
#[derive(IntoElement)]
pub struct Line {
    pub when: SharedString,
    pub title: SharedString,
    pub source: Source,
    pub shelf: Shelf,
    pub scale: Scale,
}

/// The room dates and years have beside what they date.
const WHEN: f32 = 52.;

impl Line {
    fn titles(title: &str, width: f32, cx: &App) -> usize {
        lines(title, text::body(), width - WHEN, 2, cx)
    }
    pub fn height(title: &str, dated: bool, sourced: bool, width: f32, cx: &App) -> f32 {
        // Without a date the words have the whole column.
        let width = if dated { width } else { width + WHEN };
        let source = if sourced { high(text::small(), 1) } else { 0. };
        high(text::body(), Self::titles(title, width, cx)) + source + 2.
    }
}

/// Something with its date beside it, level with its first line.
fn dated(when: SharedString, look: &Look, scale: Scale) -> Div {
    let step = text::small();
    let down = (text::body().line - step.line) / 2.;
    div()
        .flex_none()
        .w(scale.at(WHEN))
        .pt(scale.of(down))
        .child(say(when, step, 1, look.ink.tertiary, scale).figures())
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .when(!self.when.is_empty(), |el| {
                        el.child(dated(self.when, &look, s))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(say(self.title, text::body(), 2, look.ink.primary, s))
                            .when(!self.source.is_empty(), |el| {
                                el.child(self.source.draw(&look, s))
                            }),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// One real sentence someone said.
#[derive(IntoElement)]
pub struct Remark {
    pub words: SharedString,
    /// Where the sentence is only a title, it is not set as one said aloud.
    pub said: bool,
    pub source: Source,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Remark {
    const IN: f32 = 14.;
    const MOST: usize = 4;
    pub fn height(words: &str, width: f32, cx: &App) -> f32 {
        let n = lines(words, text::reading(), width - Self::IN, Self::MOST, cx);
        high(text::reading(), n) + 6. + high(text::small(), 1)
    }
}

impl RenderOnce for Remark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        let words = if self.said {
            format!("“{}”", self.words).into()
        } else {
            self.words
        };
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .relative()
                    .pl(s.at(Self::IN))
                    .flex()
                    .flex_col()
                    .gap(s.at(6.))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(s.at(2.))
                            .bottom(s.at(2.))
                            .w(s.at(2.))
                            .rounded_full()
                            .bg(look.ink.faint),
                    )
                    .child(say(words, text::reading(), Self::MOST, look.ink.primary, s))
                    .child(self.source.draw(&look, s)),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A video: its still, how long it runs, and what it is.
#[derive(IntoElement)]
pub struct Film {
    pub title: SharedString,
    pub length: SharedString,
    pub source: Source,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Film {
    pub fn height(width: f32) -> f32 {
        width * 9. / 16. + 10. + high(text::label(), 1) + 4. + high(text::small(), 1)
    }
}

/// The mark in the middle of a still.
fn play(scale: Scale) -> impl IntoElement {
    let side = scale.at(44.);
    div()
        .absolute()
        .top(relative(0.5))
        .left(relative(0.5))
        .mt(-side / 2.)
        .ml(-side / 2.)
        .size(side)
        .rounded_full()
        .bg(gpui::black().opacity(0.55))
        .child(
            canvas(
                |_, _, _| (),
                move |b: Bounds<Pixels>, _, window, _: &mut App| {
                    let (c, r) = (b.center(), b.size.width * 0.19);
                    let mut path = PathBuilder::fill();
                    // A little to the right, where a triangle looks centred.
                    path.move_to(point(c.x - r * 0.7, c.y - r));
                    path.line_to(point(c.x + r * 1.1, c.y));
                    path.line_to(point(c.x - r * 0.7, c.y + r));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, gpui::white());
                    }
                },
            )
            .size_full(),
        )
}

/// Words on a picture, on their own dark ground.
fn over_picture(words: SharedString, scale: Scale) -> Div {
    div()
        .px(scale.of(space::s6()))
        .py(scale.of(space::s2()))
        .rounded(scale.of(radius::mark()))
        .bg(gpui::black().opacity(0.66))
        .child(
            say(
                words,
                text::caption(),
                1,
                gpui::white().opacity(0.95),
                scale,
            )
            .figures(),
        )
}

impl RenderOnce for Film {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .mb(s.at(10.))
                            .child(Pane {
                                still: self.picture,
                                corner: radius::row(),
                                scale: s,
                            })
                            .child(play(s))
                            .when(!self.length.is_empty(), |el| {
                                el.child(
                                    over_picture(self.length, s)
                                        .absolute()
                                        .right(s.of(space::s6()))
                                        .bottom(s.of(space::s6())),
                                )
                            }),
                    )
                    .child(say(self.title, text::label(), 1, look.ink.primary, s).flex_none())
                    .child(
                        div()
                            .flex_none()
                            .pt(s.at(4.))
                            .child(self.source.draw(&look, s)),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A picture among pictures. Pointed at, it says where it is from.
#[derive(IntoElement)]
pub struct Plate {
    pub title: SharedString,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl RenderOnce for Plate {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::badge());
        div()
            .relative()
            .size_full()
            .child(Pane {
                still: self.picture,
                corner: radius::badge(),
                scale: s,
            })
            .when(
                (self.shelf.over || self.shelf.focused) && !self.title.is_empty(),
                |el| {
                    let inset = s.of(space::s4());
                    el.child(
                        over_picture(self.title, s)
                            .absolute()
                            .left(inset)
                            .bottom(inset)
                            .max_w(relative(0.94)),
                    )
                },
            )
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
            .when(self.shelf.marked, |el| el.child(tick(&look, s)))
    }
}

/// Something for sale.
#[derive(IntoElement)]
pub struct Product {
    /// Some of those beside it have a picture, so all are as high as that.
    pub pictured: bool,
    pub title: SharedString,
    pub price: SharedString,
    pub source: Source,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Product {
    const PICTURE: f32 = 148.;
    const PAD: f32 = 12.;
    /// Where none of those beside it has a picture, nothing keeps room for one.
    pub fn height(pictured: bool) -> f32 {
        let picture = if pictured {
            f32::from(space::s4()) + Self::PICTURE
        } else {
            0.
        };
        picture
            + Self::PAD * 2.
            + high(text::title(), 1)
            + 2.
            + high(text::small(), 2)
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
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(s.at(Self::PAD))
                    .flex()
                    .flex_col()
                    .when(bare, |el| el.justify_end())
                    .gap(s.of(space::s2()))
                    .when(priced, |el| {
                        el.child(say(self.price, text::title(), 1, look.ink.primary, s).figures())
                    })
                    .child(say(
                        self.title,
                        text::small(),
                        if bare && self.pictured {
                            5
                        } else if priced {
                            2
                        } else {
                            3
                        },
                        look.ink.secondary,
                        s,
                    ))
                    .when(!bare, |el| el.child(div().flex_1()))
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
        row(self.shelf, &look, s)
            .child(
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
                    .when(!self.price.is_empty(), |el| {
                        el.child(
                            say(self.price, text::label(), 1, look.ink.primary, s)
                                .figures()
                                .flex_none(),
                        )
                    }),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A paper: its year, its name and what it claims.
#[derive(IntoElement)]
pub struct Paper {
    pub year: SharedString,
    pub title: SharedString,
    pub claim: SharedString,
    pub source: Source,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Paper {
    const CLAIM: usize = 3;
    pub fn height(title: &str, claim: &str, width: f32, cx: &App) -> f32 {
        let inside = width - WHEN;
        let claim = match lines(claim, text::body(), inside, Self::CLAIM, cx) {
            0 => 0.,
            n => high(text::body(), n) + 2.,
        };
        high(text::label(), lines(title, text::label(), inside, 2, cx))
            + claim
            + 4.
            + high(text::small(), 1)
    }
}

impl RenderOnce for Paper {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .child(dated(self.year, &look, s))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(say(self.title, text::label(), 2, look.ink.primary, s))
                            .when(!self.claim.is_empty(), |el| {
                                el.child(div().pt(s.at(2.)).child(say(
                                    self.claim,
                                    text::body(),
                                    Self::CLAIM,
                                    look.ink.secondary,
                                    s,
                                )))
                            })
                            .child(div().pt(s.at(4.)).child(self.source.draw(&look, s))),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A figure over time: where it stands, where it went.
#[derive(IntoElement)]
pub struct Series {
    pub name: SharedString,
    pub value: SharedString,
    /// The change over the whole line, and whether it is a gain.
    pub change: Option<(SharedString, bool)>,
    pub from: SharedString,
    pub to: SharedString,
    pub points: Vec<f32>,
    /// One line high, its course beside it, after a first one shown large.
    pub small: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Series {
    const COURSE: f32 = 104.;
    pub fn height(small: bool) -> f32 {
        if small {
            high(text::small(), 1) + high(text::label(), 1) + 10.
        } else {
            198.
        }
    }
}

/// The line itself over a faint ground, its last point marked.
fn drawn(points: Vec<f32>, ink: Hsla, scale: Scale) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window, _: &mut App| {
            let (low, high) = points
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            if points.len() < 2 || !(high - low).is_finite() {
                return;
            }
            let span = (high - low).max(f32::EPSILON);
            let pad = f32::from(scale.at(4.));
            let (w, h) = (
                f32::from(b.size.width) - pad,
                f32::from(b.size.height) - pad * 2.,
            );
            let at = |i: usize| {
                point(
                    b.left() + px(w * i as f32 / (points.len() - 1) as f32),
                    b.top() + px(pad + h * (1. - (points[i] - low) / span)),
                )
            };
            let mut ground = PathBuilder::fill();
            ground.move_to(point(b.left(), b.bottom()));
            let mut path = PathBuilder::stroke(line::link() * 1.2);
            path.move_to(at(0));
            for i in 0..points.len() {
                ground.line_to(at(i));
                if i > 0 {
                    path.line_to(at(i));
                }
            }
            let last = at(points.len() - 1);
            ground.line_to(point(last.x, b.bottom()));
            ground.close();
            if let Ok(ground) = ground.build() {
                window.paint_path(ground, ink.opacity(0.07));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            let r = scale.at(3.);
            let dot = Bounds::new(point(last.x - r, last.y - r), gpui::size(r * 2., r * 2.));
            window.paint_quad(gpui::fill(dot, ink).corner_radii(r));
        },
    )
    .size_full()
}

impl RenderOnce for Series {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        let end = |words| say(words, text::small(), 1, look.ink.tertiary, s).figures();
        let change = self.change.map(|(words, good)| {
            let tint = if good {
                look.status.good
            } else {
                look.status.bad
            };
            say(words, text::label(), 1, tint.text, s).figures()
        });
        if self.small {
            return row(self.shelf, &look, s)
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(s.of(space::s12()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(say(self.name, text::small(), 1, look.ink.secondary, s))
                                .child(
                                    div()
                                        .flex()
                                        .gap(s.of(space::s8()))
                                        .child(
                                            say(self.value, text::label(), 1, look.ink.primary, s)
                                                .figures(),
                                        )
                                        .children(change),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(s.at(Self::COURSE))
                                .h_full()
                                .py(s.of(space::s4()))
                                .child(drawn(self.points, look.ink.secondary, s)),
                        ),
                )
                .when(marked, |el| el.child(tick(&look, s)));
        }
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(say(self.name, text::body(), 1, look.ink.secondary, s))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s.of(space::s8()))
                            .child(
                                say(self.value, text::heading(), 1, look.ink.primary, s).figures(),
                            )
                            .children(change),
                    )
                    .child(div().flex_1().min_h_0().py(s.of(space::s8())).child(drawn(
                        self.points,
                        look.ink.primary,
                        s,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_between()
                            .child(end(self.from))
                            .child(end(self.to)),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// An earlier search, folded to its name.
#[derive(IntoElement)]
pub struct Past {
    pub name: SharedString,
    pub detail: SharedString,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl RenderOnce for Past {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let gain = if self.shelf.over {
            look.edge.hover_gain
        } else {
            1.
        };
        let side = s.at(36.);
        let bare = self.picture.is_none();
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .gap(s.of(space::s8()))
            .px(s.of(space::s8()))
            .bg(look.tone.raised)
            .rounded(corner)
            .shadow(look.shadow(Depth::Card))
            .child(
                div()
                    .flex_none()
                    .size(side)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(bare, |el| {
                        el.rounded(s.of(radius::badge())).bg(look.fill.quiet).child(
                            Glyph::new(Sign::Search)
                                .size(s.of(size::icon_m()))
                                .color(look.ink.secondary),
                        )
                    })
                    .when(!bare, |el| {
                        el.child(Pane {
                            still: self.picture,
                            corner: radius::badge(),
                            scale: s,
                        })
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(say(self.name, text::label(), 1, look.ink.primary, s))
                    .child(say(self.detail, text::small(), 1, look.ink.tertiary, s)),
            )
            .lit(corner, look.edge(Relief::Raised, Reach::Panel).gain(gain))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
