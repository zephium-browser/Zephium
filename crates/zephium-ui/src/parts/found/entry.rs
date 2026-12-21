//! One thing found, in the shape its kind asks for.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, relative, App, Bounds, Div, IntoElement, ParentElement, PathBuilder,
    Pixels, RenderOnce, SharedString, Styled, Window,
};

use super::{high, lines, say, Pane, Scale, Source, Still};
use crate::material::{focus_ring, Lit, Reach, Relief};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth, Look, Step};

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
pub(super) fn row(shelf: Shelf, look: &Look, scale: Scale) -> Div {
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
pub(super) fn tick(look: &Look, scale: Scale) -> Div {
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
    Video,
}

/// A page that shows the subject from another side.
#[derive(IntoElement)]
pub struct View {
    pub kind: ViewKind,
    pub length: SharedString,
    pub title: SharedString,
    pub words: SharedString,
    pub source: Source,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl View {
    const PICTURE: f32 = 182.;
    const SEAL: f32 = 24.;
    const SMALL: (f32, f32) = (104., 80.);
    const WORDS: usize = 4;

    /// With a picture, or the room kept for one.
    pub fn height(kind: ViewKind, title: &str, width: f32, cx: &App) -> f32 {
        match kind {
            ViewKind::Lead => {
                let width = width - 24.;
                let title = high(text::title(), lines(title, text::title(), width, 2, cx));
                Self::PICTURE + 10. + title + 4. + high(text::body(), 1) + 24.
            }
            ViewKind::Row | ViewKind::Video => Self::SMALL.1 + 16.,
        }
    }

    /// A row that is only words.
    pub fn bare(title: &str, words: bool, width: f32, cx: &App) -> f32 {
        let width = width - 24.;
        let said = if words {
            high(text::body(), 1) + 4.
        } else {
            0.
        };
        high(text::title(), lines(title, text::title(), width, 2, cx))
            + said
            + 4.
            + 24.
            + high(text::body(), 1)
    }

    /// A lead that is only words, as high as they are.
    pub fn told(title: &str, words: &str, width: f32, cx: &App) -> f32 {
        let width = width - 24.;
        let said = if words.is_empty() {
            0.
        } else {
            high(
                text::reading(),
                lines(words, text::reading(), width, Self::WORDS, cx),
            ) + 8.
        };
        let title = high(text::heading(), lines(title, text::heading(), width, 3, cx));
        (title + said + 12. + Self::SEAL + 24.).max(Self::SMALL.1 + 16.)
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
            ViewKind::Lead if bare => div()
                .size_full()
                .flex()
                .flex_col()
                .py(s.of(space::s12()))
                .child(self.source.byline(&look, s, text::label(), Self::SEAL))
                .child(
                    div()
                        .pt(s.of(space::s12()))
                        .child(title(text::heading(), 3, self.title)),
                )
                .when(!self.words.is_empty(), |el| {
                    el.child(div().pt(s.of(space::s8())).child(say(
                        self.words,
                        text::reading(),
                        Self::WORDS,
                        look.ink.secondary,
                        s,
                    )))
                }),
            ViewKind::Lead => div()
                .size_full()
                .flex()
                .flex_col()
                .py(s.of(space::s12()))
                .child(
                    div()
                        .flex_none()
                        .h(s.at(Self::PICTURE))
                        .mb(s.at(10.))
                        .child(pane(self.picture, radius::row())),
                )
                .child(title(text::title(), 2, self.title))
                .child(div().pt(s.at(4.)).child(self.source.byline(
                    &look,
                    s,
                    text::body(),
                    super::MARK,
                ))),
            ViewKind::Row | ViewKind::Video => div()
                .size_full()
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                .when(!bare, |el| {
                    let (w, h) = Self::SMALL;
                    let missing =
                        self.kind == ViewKind::Video && matches!(self.picture, Still::Coming);
                    el.child(
                        div()
                            .flex_none()
                            .relative()
                            .w(s.at(w))
                            .h(s.at(h))
                            .child(pane(self.picture, radius::badge()))
                            .when(missing, |el| el.child(play(Scale(s.0 * 0.52))))
                            .when(!self.length.is_empty(), |el| {
                                el.child(duration(self.length, s))
                            }),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s2()))
                        .child(title(text::title(), 2, self.title))
                        .when(bare && !self.words.is_empty(), |el| {
                            el.child(say(self.words, text::body(), 1, look.ink.secondary, s))
                        })
                        .child(self.source.byline(&look, s, text::body(), super::MARK)),
                ),
        };
        let corner = s.of(radius::row());
        row(self.shelf, &look, s)
            .bg(look.tone.raised)
            .rounded(corner)
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
            .child(inside.px(s.of(space::s12())).overflow_hidden())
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
pub(super) const WHEN: f32 = 52.;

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
pub(super) fn dated(when: SharedString, look: &Look, scale: Scale) -> Div {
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
        width * 9. / 16. + 10. + high(text::label(), 2) + 4. + high(text::small(), 1)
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

fn duration(length: SharedString, s: Scale) -> Div {
    over_picture(length, s)
        .absolute()
        .right(s.of(space::s6()))
        .bottom(s.of(space::s6()))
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
                                el.child(duration(self.length, s))
                            }),
                    )
                    .child(say(self.title, text::label(), 2, look.ink.primary, s).flex_none())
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
        let caption = self.picture.is_none() || self.shelf.over || self.shelf.focused;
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
            .when(caption && !self.title.is_empty(), |el| {
                let inset = s.of(space::s4());
                el.child(
                    over_picture(self.title, s)
                        .absolute()
                        .left(inset)
                        .bottom(inset)
                        .max_w(relative(0.94)),
                )
            })
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
            .when(self.shelf.marked, |el| el.child(tick(&look, s)))
    }
}

/// An earlier search, folded to its name.
#[derive(IntoElement)]
pub struct Past {
    pub sign: Sign,
    pub name: SharedString,
    pub detail: SharedString,
    pub pages: Vec<Still>,
    pub gap: SharedString,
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
        let side = s.at(if self.gap.is_empty() && self.pages.is_empty() {
            36.
        } else {
            52.
        });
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
                            Glyph::new(self.sign)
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
                    .when(!self.gap.is_empty(), |el| {
                        el.child(
                            say(
                                self.gap,
                                text::label(),
                                1,
                                if self.shelf.marked {
                                    look.link
                                } else {
                                    look.ink.secondary
                                },
                                s,
                            )
                            .figures(),
                        )
                    })
                    .child(say(self.name, text::title(), 1, look.ink.primary, s))
                    .child(say(self.detail, text::body(), 1, look.ink.secondary, s)),
            )
            .children(self.pages.into_iter().map(|still| {
                div().flex_none().w(s.at(40.)).h(s.at(48.)).child(Pane {
                    still,
                    corner: radius::badge(),
                    scale: s,
                })
            }))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel).gain(gain))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
