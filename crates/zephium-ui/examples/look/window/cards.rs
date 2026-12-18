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
    Badge, Button, ButtonKind, ButtonSize, Chip, Handler, RunMark, RunState, Tone, Typed as _,
};
use crate::glyph::{Glyph, Sign};
use crate::material::{edge_layer, Edge, Lit, Reach, Relief};
use crate::motion;
use crate::tokens::{
    light, line, motion as time, radius, size, space, text, ActiveLook as _, Depth, Look,
};

/// The room between a page's picture and its card's edge.
const FRAME: Pixels = space::S4;
const HEAD: Pixels = size::CONTROL_M;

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
        .top(px(-time::LIFT_BY * lift))
        .bg(look.tone.raised)
        .shadow(look.lifted(lift))
        .rounded(radius::CARD)
}

fn close(card: Div, hold: Hold, look: &Look) -> Div {
    let held = 1. + (look.edge.hover_gain - 1.) * hold.lift;
    let over = if hold.over { look.edge.hover_gain } else { 1. };
    let edge = look.edge(Relief::Raised, Reach::Panel).gain(held.max(over));
    card.lit(radius::CARD, edge).when(hold.chosen, |el| {
        el.child(crate::material::focus_ring(radius::CARD, look))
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
            Edge::closed(look.ink.primary.opacity(look.picture_line), line::EDGE),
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
        HEAD + page_height(width - FRAME * 2.) + FRAME
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let inner = radius::inner(radius::CARD, FRAME);
        let width = self.width - FRAME * 2.;
        close(
            piece(self.width, self.hold, &look)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::S8)
                        .h(HEAD)
                        .px(space::S8 + space::S2)
                        .child(
                            img(self.pictures.icon(self.page))
                                .size(size::MARK)
                                .rounded(radius::MARK * 0.7),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .step(text::SMALL)
                                .text_color(look.ink.primary)
                                .child(self.page.title()),
                        ),
                )
                .child(div().px(FRAME).pb(FRAME).child(pane(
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
    pub const GAP: Pixels = space::S16;
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_col()
            .gap(space::S8)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S6)
                    .pl(space::S4)
                    .step(text::LABEL)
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
                    .gap(Self::GAP)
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
            .px(space::S16)
            .pt(space::S12 + space::S2)
            .pb(space::S16)
            .gap(space::S6)
            .child(
                div()
                    .step(text::TITLE)
                    .text_color(look.ink.primary)
                    .child(self.title),
            )
            .children(self.lines.into_iter().map(|line| {
                div()
                    .step(text::BODY)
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
                .gap(space::S12)
                .p(space::S8)
                .child(pane(
                    self.pictures.page(Page::Ticket, w),
                    w,
                    radius::inner(radius::CARD, space::S8),
                    &look,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .one_line()
                                .step(text::LABEL)
                                .text_color(look.ink.primary)
                                .child("Flight to Tokyo"),
                        )
                        .child(
                            div()
                                .step(text::SMALL)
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
        let inner = radius::inner(radius::CARD, space::S4);
        let step = |done: bool, words: &'static str, site: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(space::S8)
                .h(space::S24)
                .step(text::SMALL)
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
            .h(page_height(front) + space::S24 + space::S4)
            .child(back(Page::Video, px(0.), 0.8))
            .child(back(Page::Thread, space::S8 + space::S2, 0.9))
            .child(
                div()
                    .absolute()
                    .left((CARD - front) / 2.)
                    .top(space::S24)
                    .rounded(inner)
                    .shadow(look.shadow(Depth::Card))
                    .child(
                        pane(self.pictures.page(Page::Review, front), front, inner, &look)
                            .when_some(self.run.seconds(), |el, seconds| {
                                el.child(edge_layer(
                                    inner,
                                    Edge::travelling(
                                        look.accent.solid,
                                        light::AROUND,
                                        line::FOCUS,
                                        motion::turning(seconds),
                                    ),
                                ))
                            }),
                    ),
            );
        close(
            piece(CARD, self.hold, &look)
                .pt(space::S12)
                .pb(space::S8)
                .child(
                    div()
                        .px(space::S12 + space::S2)
                        .pb(space::S12)
                        .child(
                            div()
                                .step(text::LABEL)
                                .text_color(look.ink.primary)
                                .child("Checking prices"),
                        )
                        .child(div().step(text::SMALL).text_color(look.ink.tertiary).child(
                            if self.run.seconds().is_some() {
                                "Reading 3 of 6 pages"
                            } else {
                                "Stopped at 3 of 6 pages"
                            },
                        )),
                )
                .child(pages)
                .child(
                    div()
                        .px(space::S12 + space::S2)
                        .pt(space::S12)
                        .child(step(true, "Price and stock", "sony.com"))
                        .child(step(true, "Price and returns", "bose.com"))
                        .child(step(false, "Fit with glasses", "rtings.com")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pt(space::S8)
                        .pl(space::S12 + space::S2)
                        .pr(space::S8)
                        .step(text::SMALL)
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
                            .kind(ButtonKind::Normal)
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
        let pad = space::S24;
        let cell = |words: &'static str, width: Pixels, ink| {
            div().flex_none().w(width).text_color(ink).child(words)
        };
        let head = div()
            .flex()
            .items_center()
            .h(space::S24)
            .px(pad)
            .step(text::SMALL)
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
                    .rounded(radius::ROW)
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(PRODUCT)
                    .rounded(radius::ROW)
                    .bg(look.fill.chosen)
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
                .mx(space::S12)
                .px(pad - space::S12)
                .h(size::TABLE_ROW)
                .step(text::BODY)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(space::S12)
                        .child(picture)
                        .child(
                            div()
                                .step(text::LABEL)
                                .text_color(ink)
                                .whitespace_nowrap()
                                .child(pair.name),
                        )
                        .when(pair.best, |el| {
                            el.child(Badge::new("Best fit", Tone::Accent))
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
                row.bg(look.fill.slip)
                    .shadow(look.shadow(look.slip_depth()))
                    .lit(radius::GROOVE, look.edge(Relief::Raised, Reach::Panel))
            } else {
                row
            }
        });
        let source = |page: Page| {
            Chip::new(page.site(), page.site()).picture(
                img(self.pictures.icon(page))
                    .size(size::MARK)
                    .rounded(radius::MARK),
            )
        };
        close(
            piece(self.width, self.hold, &look)
                .pt(space::S24 - space::S4)
                .pb(space::S16)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .px(pad)
                        .gap(space::S6)
                        .child(
                            div()
                                .step(text::HEADING)
                                .text_color(look.ink.primary)
                                .child("Take the Sony WH-1000XM6"),
                        )
                        .child(
                            div()
                                .step(text::READING)
                                .text_color(look.ink.secondary)
                                .child(
                                    "It quiets a cabin as well as the Bose, and its softer pads \
                                     keep their seal over thin frames. It also folds, so it fits \
                                     under the seat. If your head gets sore on long flights, take \
                                     the Bose instead.",
                                ),
                        ),
                )
                .child(div().flex_none().h(space::S16))
                .child(head)
                .children(rows)
                .child(div().flex_none().h(space::S16))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S6)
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
