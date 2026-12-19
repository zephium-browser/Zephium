//! What lies on the sample canvas.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, point, px, AnyElement, App, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Window,
};

use super::pages::Page;
use super::pictures::{page_height, Pictures, CARD, PRODUCT, SMALL, THUMB};
use zephium_ui::parts::card::{
    close, piece, AgentCard, AgentStep, CardHead, GroupName, Hold, PageCard,
};
use zephium_ui::parts::{Badge, Button, Chip, Handler, Lead, RunState, Tone, Typed as _};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

/// A web page on the canvas.
pub fn page(page: Page, width: Pixels, pictures: &Pictures, hold: Hold) -> AnyElement {
    let (shown, size) = pictures.sized(page, PageCard::inside(width));
    PageCard {
        head: CardHead::new(Lead::Picture(pictures.icon(page)), page.title()),
        page: PageCard::picture(shown, size),
        width,
        hold,
    }
    .into_any_element()
}

/// How tall a page's card is.
pub fn page_card_height(width: Pixels) -> Pixels {
    PageCard::height(page_height(PageCard::inside(width)))
}

/// An agent that looks prices up.
pub fn agent(
    pictures: &Pictures,
    run: RunState,
    time: SharedString,
    turn: Handler,
    hold: Hold,
) -> AnyElement {
    let step = |state: RunState, words: &'static str, site: &'static str| AgentStep {
        state,
        words: words.into(),
        site: Some(site.into()),
    };
    let (detail, button) = if run.works() {
        ("Reading 3 of 6 pages", "Stop")
    } else {
        ("Stopped at 3 of 6 pages", "Go on")
    };
    AgentCard {
        name: "Checking prices".into(),
        detail: detail.into(),
        pages: vec![
            pictures.sized(Page::Review, THUMB),
            pictures.sized(Page::Thread, (THUMB * 0.9).round()),
            pictures.sized(Page::Video, (THUMB * 0.8).round()),
        ],
        steps: vec![
            step(RunState::Done, "Price and stock", "sony.com"),
            step(RunState::Done, "Price and returns", "bose.com"),
            step(run, "Fit with glasses", "rtings.com"),
        ],
        time,
        turn: Some((button.into(), turn)),
        width: CARD,
        hold,
    }
    .into_any_element()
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (pictures, hold) = (&self.pictures, self.hold);
        let pages = self.pages.iter();
        let cards = pages.map(|shown| page(*shown, SMALL, pictures, hold));
        div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .child(GroupName {
                name: self.name,
                count: self.pages.len(),
            })
            .child(div().flex().gap(Self::gap()).children(cards))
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
            piece(self.hold, &look)
                .w(self.width)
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
