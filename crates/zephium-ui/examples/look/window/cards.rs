//! What lies on the canvas. Every card is a piece of the window's material.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, point, px, AnyElement, App, Div, IntoElement, ParentElement, Pixels, RenderImage,
    RenderOnce, SharedString, Styled, Window,
};

use super::pages::Page;
use super::pictures::{page_height, Pictures, CARD, FILE, PRODUCT, SMALL, THUMB};
use crate::controls::{
    Badge, Button, ButtonSize, Chip, Handler, RunMark, RunState, Tone, Typed as _,
};
use crate::glyph::{Glyph, Sign};
use crate::material::{edge_layer, Edge, Lit, Reach, Relief};
use crate::motion;
use crate::tokens::{
    glint, line, motion as time, radius, size, space, text, ActiveLook as _, Depth, Look,
};

/// The room between a page's picture and its card's edge.
fn frame() -> Pixels {
    space::s4()
}
fn head() -> Pixels {
    size::control_m()
}

/// What the hand does with a card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    /// 0 while it lies on the canvas, 1 in the hand.
    pub lift: f32,
    /// The pointer is on it.
    pub over: bool,
    pub chosen: bool,
}

/// A card's body.
fn piece(width: Pixels, hold: Hold, look: &Look) -> Div {
    let lift = hold.lift;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(width)
        .relative()
        .top(px(-time::lift_by() * lift))
        .bg(look.tone.raised)
        .shadow(look.lifted(lift))
        .rounded(radius::card())
}

fn close(card: Div, hold: Hold, look: &Look) -> Div {
    let held = 1. + (look.edge.hover_gain - 1.) * hold.lift;
    let over = if hold.over { look.edge.hover_gain } else { 1. };
    let edge = look.edge(Relief::Raised, Reach::Panel).gain(held.max(over));
    card.lit(radius::card(), edge).when(hold.chosen, |el| {
        el.child(crate::material::focus_ring(radius::card(), look))
    })
}

/// A picture that keeps a thin inner line, so a white page ends somewhere on
/// a white card and a dark one on a dark card.
fn pane(picture: Arc<RenderImage>, width: Pixels, corner: Pixels, look: &Look) -> Div {
    div()
        .relative()
        .flex_none()
        .child(img(picture).w(width).h(page_height(width)).rounded(corner))
        .child(edge_layer(
            corner,
            Edge::closed(look.ink.primary.opacity(look.picture_line), line::edge()),
        ))
}

/// A web page, live on the canvas.
#[derive(IntoElement)]
pub struct PageCard {
    pub page: Page,
    pub width: Pixels,
    pub pictures: Pictures,
    pub hold: Hold,
}

impl PageCard {
    pub fn height(width: Pixels) -> Pixels {
        head() + page_height(width - frame() * 2.) + frame()
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let inner = radius::inner(radius::card(), frame());
        let width = self.width - frame() * 2.;
        close(
            piece(self.width, self.hold, &look)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s8())
                        .h(head())
                        .px(space::s8() + space::s2())
                        .child(
                            img(self.pictures.icon(self.page))
                                .size(size::mark())
                                .rounded(radius::mark() * 0.7),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .step(text::small())
                                .text_color(look.ink.primary)
                                .child(self.page.title()),
                        ),
                )
                .child(div().px(frame()).pb(frame()).child(pane(
                    self.pictures.page(self.page, width),
                    width,
                    inner,
                    &look,
                ))),
            self.hold,
            &look,
        )
    }
}

/// Cards that belong together, under one name.
#[derive(IntoElement)]
pub struct Group {
    pub name: SharedString,
    pub pages: Vec<Page>,
    pub pictures: Pictures,
    pub hold: Hold,
}

impl Group {
    pub fn gap() -> Pixels {
        space::s16()
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s6())
                    .pl(space::s4())
                    .step(text::label())
                    .text_color(look.ink.secondary)
                    .child(Glyph::new(Sign::Folder))
                    .child(self.name)
                    .child(
                        div()
                            .text_color(look.ink.tertiary)
                            .child(self.pages.len().to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(Self::gap())
                    .children(self.pages.into_iter().map(|page| PageCard {
                        page,
                        width: SMALL,
                        pictures: self.pictures.clone(),
                        hold: self.hold,
                    })),
            )
    }
}

/// A note in your own words.
#[derive(IntoElement)]
pub struct NoteCard {
    pub title: SharedString,
    pub lines: Vec<SharedString>,
    pub width: Pixels,
    pub hold: Hold,
}

impl RenderOnce for NoteCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let card = piece(self.width, self.hold, &look)
            .px(space::s16())
            .pt(space::s12() + space::s2())
            .pb(space::s16())
            .gap(space::s6())
            .child(
                div()
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.title),
            )
            .children(self.lines.into_iter().map(|line| {
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .child(line)
            }));
        close(card, self.hold, &look)
    }
}

/// A file, with its first page.
#[derive(IntoElement)]
pub struct FileCard {
    pub pictures: Pictures,
    pub hold: Hold,
}

impl RenderOnce for FileCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let w = FILE;
        close(
            piece(CARD, self.hold, &look)
                .flex_row()
                .items_center()
                .gap(space::s12())
                .p(space::s8())
                .child(pane(
                    self.pictures.page(Page::Ticket, w),
                    w,
                    radius::inner(radius::card(), space::s8()),
                    &look,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .one_line()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .child("Flight to Tokyo"),
                        )
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .child("PDF, 2 pages"),
                        ),
                ),
            self.hold,
            &look,
        )
    }
}

/// An agent at work: what it is doing, the pages it has open, and a way to
/// stop it. The light goes round the page it is reading.
#[derive(IntoElement)]
pub struct AgentCard {
    pub pictures: Pictures,
    pub run: RunState,
    /// How long it has worked.
    pub time: SharedString,
    /// Stops it, or sets it going again.
    pub turn: Option<Handler>,
    pub hold: Hold,
}

impl RenderOnce for AgentCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let inner = radius::inner(radius::card(), space::s4());
        let step = |done: bool, words: &'static str, site: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .h(space::s24())
                .step(text::small())
                .text_color(if done {
                    look.ink.secondary
                } else {
                    look.ink.primary
                })
                .child(RunMark::new(if done { RunState::Done } else { self.run }))
                .child(div().flex_1().child(words))
                .child(div().text_color(look.ink.tertiary).child(site))
        };
        // The pages it has open lie behind the one it reads.
        let back = |page: Page, up: Pixels, shrink: f32| {
            let w = (THUMB * shrink).round();
            div().absolute().left((CARD - w) / 2.).top(up).child(
                pane(self.pictures.page(page, w), w, inner, &look).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(inner)
                        .bg(look.tone.raised.opacity(0.35)),
                ),
            )
        };
        let front = THUMB;
        let pages = div()
            .relative()
            .flex_none()
            .w(CARD)
            .h(page_height(front) + space::s24() + space::s4())
            .child(back(Page::Video, px(0.), 0.8))
            .child(back(Page::Thread, space::s8() + space::s2(), 0.9))
            .child(
                div()
                    .absolute()
                    .left((CARD - front) / 2.)
                    .top(space::s24())
                    .rounded(inner)
                    .shadow(look.shadow(Depth::Card))
                    .child(
                        pane(self.pictures.page(Page::Review, front), front, inner, &look)
                            .when_some(self.run.seconds(), |el, seconds| {
                                el.child(edge_layer(
                                    inner,
                                    Edge::travelling(
                                        look.accent.solid,
                                        glint::around(),
                                        line::focus(),
                                        motion::turning(seconds),
                                    ),
                                ))
                            }),
                    ),
            );
        close(
            piece(CARD, self.hold, &look)
                .pt(space::s12())
                .pb(space::s8())
                .child(
                    div()
                        .px(space::s12() + space::s2())
                        .pb(space::s12())
                        .child(
                            div()
                                .step(text::label())
                                .text_color(look.ink.primary)
                                .child("Checking prices"),
                        )
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .child(if self.run.seconds().is_some() {
                                    "Reading 3 of 6 pages"
                                } else {
                                    "Stopped at 3 of 6 pages"
                                }),
                        ),
                )
                .child(pages)
                .child(
                    div()
                        .px(space::s12() + space::s2())
                        .pt(space::s12())
                        .child(step(true, "Price and stock", "sony.com"))
                        .child(step(true, "Price and returns", "bose.com"))
                        .child(step(false, "Fit with glasses", "rtings.com")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pt(space::s8())
                        .pl(space::s12() + space::s2())
                        .pr(space::s8())
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(self.time)
                        .child(div().flex_1())
                        .child(
                            Button::new(
                                "turn-agent",
                                if self.run.seconds().is_some() {
                                    "Stop"
                                } else {
                                    "Go on"
                                },
                            )
                            .size(ButtonSize::Small)
                            .on_press(move |window, cx| {
                                if let Some(turn) = &self.turn {
                                    turn(window, cx);
                                }
                            }),
                        ),
                ),
            self.hold,
            &look,
        )
    }
}

/// One row of the comparison.
struct Pair {
    page: Option<Page>,
    name: &'static str,
    price: &'static str,
    weight: &'static str,
    lasts: &'static str,
    glasses: &'static str,
    best: bool,
}

const PAIRS: [Pair; 4] = [
    Pair {
        page: Some(Page::Sony),
        name: "Sony WH-1000XM6",
        price: "$449",
        weight: "254 g",
        lasts: "30 h",
        glasses: "Keeps its seal",
        best: true,
    },
    Pair {
        page: Some(Page::Bose),
        name: "Bose QuietComfort Ultra",
        price: "$449",
        weight: "250 g",
        lasts: "30 h",
        glasses: "Presses least",
        best: false,
    },
    Pair {
        page: Some(Page::Sennheiser),
        name: "Sennheiser Momentum 4",
        price: "$379",
        weight: "293 g",
        lasts: "60 h",
        glasses: "Leaks a little",
        best: false,
    },
    Pair {
        page: None,
        name: "AirPods Max",
        price: "$549",
        weight: "386 g",
        lasts: "20 h",
        glasses: "Heavy by hour 3",
        best: false,
    },
];

/// Widths of the columns after the name.
const COLUMNS: [(&str, Pixels); 4] = [
    ("Price", px(64.)),
    ("Weight", px(64.)),
    ("Battery", px(64.)),
    ("With glasses", px(116.)),
];

/// An answer, with what it was worked out from.
#[derive(IntoElement)]
pub struct AnswerCard {
    pub pictures: Pictures,
    pub width: Pixels,
    pub hold: Hold,
}

impl RenderOnce for AnswerCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let pad = space::s24();
        let cell = |words: &'static str, width: Pixels, ink| {
            let cell = div().flex_none().w(width).figures();
            cell.text_color(ink).child(words)
        };
        let head = div()
            .flex()
            .items_center()
            .h(space::s24())
            .px(pad)
            .step(text::small())
            .child(
                div()
                    .flex_1()
                    .text_color(look.ink.tertiary)
                    .child("Four that fit"),
            )
            .children(COLUMNS.map(|(name, w)| cell(name, w, look.ink.tertiary)));
        let rows = PAIRS.map(|pair| {
            let picture: AnyElement = match pair.page.and_then(|p| self.pictures.product(p)) {
                Some(picture) => img(picture)
                    .size(PRODUCT)
                    .rounded(radius::row())
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(PRODUCT)
                    .rounded(radius::row())
                    .bg(look.fill.quiet)
                    .child(Glyph::new(Sign::Headphones))
                    .into_any_element(),
            };
            let over = pair.price > "$450";
            let ink = look.ink.primary;
            let quiet = look.ink.secondary;
            let row = div()
                .flex()
                .flex_none()
                .items_center()
                .mx(space::s12())
                .px(pad - space::s12())
                .h(size::table_row())
                .step(text::body())
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(space::s12())
                        .child(picture)
                        .child(
                            div()
                                .step(text::label())
                                .text_color(ink)
                                .whitespace_nowrap()
                                .child(pair.name),
                        )
                        .when(pair.best, |el| {
                            el.child(Badge::new("Best fit", Tone::Plain))
                        }),
                )
                .child(cell(
                    pair.price,
                    COLUMNS[0].1,
                    if over { look.ink.tertiary } else { ink },
                ))
                .child(cell(pair.weight, COLUMNS[1].1, quiet))
                .child(cell(pair.lasts, COLUMNS[2].1, quiet))
                .child(cell(pair.glasses, COLUMNS[3].1, quiet));
            if pair.best {
                row.rounded(radius::groove()).bg(look.fill.slip)
            } else {
                row
            }
        });
        let source = |page: Page| {
            Chip::new(page.site(), page.site()).picture(
                img(self.pictures.icon(page))
                    .size(size::mark())
                    .rounded(radius::mark()),
            )
        };
        close(
            piece(self.width, self.hold, &look)
                .pt(space::s24() - space::s4())
                .pb(space::s16())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .px(pad)
                        .gap(space::s6())
                        .child(
                            div()
                                .step(text::heading())
                                .text_color(look.ink.primary)
                                .child("Take the Sony WH-1000XM6"),
                        )
                        .child(
                            div()
                                .step(text::reading())
                                .text_color(look.ink.secondary)
                                .child(
                                    "It quiets a cabin as well as the Bose, and its softer pads \
                                     keep their seal over thin frames. It also folds, so it fits \
                                     under the seat. If your head gets sore on long flights, take \
                                     the Bose instead.",
                                ),
                        ),
                )
                .child(div().flex_none().h(space::s16()))
                .child(head)
                .children(rows)
                .child(div().flex_none().h(space::s16()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s6())
                        .px(pad)
                        .child(source(Page::Review))
                        .child(source(Page::Thread))
                        .child(source(Page::Video))
                        .child(Chip::new("more-sources", "3 more"))
                        .child(div().flex_1())
                        .child(Button::icon("answer-share", Sign::Share, "Share"))
                        .child(Button::icon("answer-more", Sign::More, "More")),
                ),
            self.hold,
            &look,
        )
    }
}

/// Where a card stands, for the lines between them.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: Pixels,
    pub y: Pixels,
    pub w: Pixels,
    pub h: Pixels,
}

impl Place {
    pub fn right(&self, at: f32) -> gpui::Point<Pixels> {
        point(self.x + self.w, self.y + self.h * at)
    }
    pub fn left(&self, at: f32) -> gpui::Point<Pixels> {
        point(self.x, self.y + self.h * at)
    }
}
