//! The field: the window's own material, hanging from the top edge into the
//! canvas. Closed it is one line; open it is the line, one row with
//! everything, and what was found.

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, px, size as area, App, Bounds, IntoElement, ParentElement, Pixels,
    RenderOnce, Styled, Window,
};

use super::pages::Page;
use super::pictures::{Pictures, PRODUCT};
use crate::controls::{
    Button, ButtonKind, KeyHint, ListRow, MenuButton, Segment, Segmented, Typed as _,
};
use crate::glyph::{Glyph, Sign};
use crate::material::{CanvasCut, Outline, Reach, Relief};
use crate::motion::{self, Spring};
use crate::tokens::{line, motion as time, radius, size, space, text, ActiveLook as _, Depth};

/// What was typed for the pictures.
const ASKED: &str = "quiet headphones for long flights with glasses under $450";
/// Rows under the field when it is open.
const ROWS: usize = 5;
const PAD: Pixels = space::S12;

/// How far the field is open, and where it is going.
#[derive(Clone, Copy, Debug)]
pub struct Opening(Spring);

impl Opening {
    /// The spring counts in steps far finer than can be seen.
    const WHOLE: f32 = 1000.;

    pub fn at(open: bool) -> Self {
        Self(Spring::at(if open { Self::WHOLE } else { 0. }, time::OPEN))
    }
    pub fn turn(&mut self, open: bool, reduce: bool) {
        let (target, response) = if open {
            (Self::WHOLE, time::OPEN)
        } else {
            (0., time::CLOSE)
        };
        self.0.aim(target, response, reduce);
    }
    /// Moves on to `now` and says whether another frame is needed.
    pub fn step(&mut self, now: Instant) -> bool {
        self.0.step(now)
    }
    pub fn part(&self) -> f32 {
        (self.0.value() / Self::WHOLE).clamp(0., 1.)
    }
}

/// The height of the field when it is open.
pub fn open_height() -> Pixels {
    size::FIELD_BAR
        + space::S4
        + size::CONTROL_M
        + space::S12
        + size::CONTROL_L * ROWS as f32
        + space::S8
}

/// How the canvas is cut around the field at `open`, from 0 to 1. The width
/// runs ahead of the height.
pub fn cut(well: Bounds<Pixels>, open: f32) -> CanvasCut {
    let mix = |a: Pixels, b: Pixels, t: f32| a + (b - a) * t;
    let wide = (open / time::WIDTH_AHEAD).min(1.);
    let width = mix(size::FIELD_CLOSED, size::FIELD_OPEN, wide).round();
    let height = mix(size::FIELD_BAR, open_height(), open);
    let middle = well.center().x;
    CanvasCut {
        well,
        radius: radius::WELL,
        field_left: middle - width / 2.,
        field_right: middle + width / 2.,
        field_bottom: well.top() + height,
        field_radius: radius::WINDOW,
        shoulder: radius::WELL,
    }
}

/// The field's body and the one edge around it and the canvas. `origin` is
/// the window's corner.
pub fn body(well: Bounds<Pixels>, open: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let look = cx.look();
            let cut = cut(well, open);
            let hung = Bounds::new(
                gpui::point(cut.field_left, well.top()),
                area(
                    cut.field_right - cut.field_left,
                    cut.field_bottom - well.top(),
                ),
            );
            // What is under the open field falls into its shadow.
            window.with_content_mask(Some(gpui::ContentMask { bounds: well }), |window| {
                let mut shadow = look.shadow(Depth::Overlay);
                for s in &mut shadow {
                    s.color = s.color.opacity(open);
                }
                window.paint_drop_shadows(hung, gpui::Corners::all(cut.field_radius), &shadow);
            });
            cut.paint_field(look.tone.material, look.tone.material, window);
            Outline::canvas_cut(&cut).paint(&look.edge(Relief::Raised, Reach::Window), window);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[derive(IntoElement)]
pub struct Field {
    pub well: Bounds<Pixels>,
    pub open: f32,
    pub pictures: Pictures,
}

impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let open = self.open;
        let cut = cut(self.well, open);
        let height = cut.field_bottom - self.well.top();
        let width = cut.field_right - cut.field_left;
        let product = |page: Page| {
            img(self
                .pictures
                .product(page)
                .unwrap_or_else(|| self.pictures.icon(page)))
            .size(PRODUCT - space::S4)
            .rounded(radius::MARK)
        };
        let end = |words: &'static str| {
            div()
                .step(text::BODY)
                .text_color(look.ink.secondary)
                .child(words)
        };
        let lead = |sign: Sign| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(PRODUCT - space::S4)
                .child(Glyph::new(sign))
        };
        let found = [
            ListRow::new("f0", "Search the web")
                .lead(lead(Sign::Search))
                .detail("quiet headphones for long flights with glasses")
                .chosen(true)
                .end(KeyHint("↩".into())),
            ListRow::new("f1", Page::Sony.title())
                .lead(product(Page::Sony))
                .detail("On this canvas")
                .end(end("$449")),
            ListRow::new("f2", Page::Bose.title())
                .lead(product(Page::Bose))
                .detail("On this canvas")
                .end(end("$449")),
            ListRow::new("f3", Page::Sennheiser.title())
                .lead(product(Page::Sennheiser))
                .detail("Opened on Tuesday")
                .end(end("$379")),
            ListRow::new("f4", "Tokyo in January")
                .lead(lead(Sign::Trip))
                .detail("Workspace with your flight in it"),
        ];
        let shown = motion::arrival(open, time::ROWS_FROM);
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S8)
            .h(size::CONTROL_M)
            .opacity(shown)
            .child(Segmented::new(
                "ask-who",
                "Who answers",
                vec![
                    Segment::new("Search").sign(Sign::Search),
                    Segment::new("Agent").sign(Sign::Agent),
                ],
                0,
            ))
            .child(MenuButton::new("mode", "Shopping").sign(Sign::Shopping))
            .child(div().flex_1())
            .child(Button::icon("add", Sign::Add, "Add"))
            .child(Button::icon("voice", Sign::Speak, "Speak"))
            .child(Button::icon("send", Sign::Send, "Search").kind(ButtonKind::Main));
        // The hint leaves before the words come, so they never lie over each other.
        let turned = (open / time::WORDS_BY).min(1.);
        let hint = 1. - motion::arrival(turned * 2., 0.);
        let typed = motion::arrival(turned, 0.5);
        let line_of = || {
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .flex()
                .items_center()
                .whitespace_nowrap()
        };
        let words = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(hint > 0., |el| {
                el.child(
                    line_of()
                        .opacity(hint)
                        .text_color(look.ink.tertiary)
                        .child("Search, ask or open"),
                )
            })
            .when(typed > 0., |el| {
                el.child(
                    line_of()
                        .opacity(typed)
                        .text_color(look.ink.primary)
                        .child(ASKED)
                        .child(
                            div()
                                .ml(px(1.))
                                .w(line::FOCUS)
                                .h(text::READING.size * 1.2)
                                .rounded_full()
                                .bg(look.accent.solid),
                        ),
                )
            });
        let closed = 1. - motion::arrival(open, 0.);
        div()
            .absolute()
            .left(cut.field_left)
            .top(self.well.top())
            .w(width)
            .h(height)
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(PAD)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::S8)
                            .pl(space::S6)
                            .h(size::FIELD_BAR)
                            .step(text::READING)
                            .when(closed > 0., |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .w((size::ICON_M + space::S2) * closed)
                                        .overflow_hidden()
                                        .opacity(closed)
                                        .child(Glyph::new(Sign::Search).color(look.ink.secondary)),
                                )
                            })
                            .child(words)
                            .when(closed > 0., |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .opacity(closed)
                                        .child(KeyHint("⌘L".into())),
                                )
                            }),
                    )
                    .when(open > 0., |el| {
                        el.child(div().flex_none().h(space::S4))
                            .child(controls)
                            .child(div().flex_none().h(space::S12))
                            .child(div().flex().flex_col().mx(-space::S4).children(
                                found.into_iter().enumerate().map(|(i, row)| {
                                    let from = time::ROWS_FROM + time::ROW_STAGGER * i as f32;
                                    let here = motion::arrival(open, from);
                                    div()
                                        .opacity(here)
                                        .pt(px(time::ROW_RISE * (1. - here)))
                                        .child(row)
                                }),
                            ))
                    }),
            )
    }
}
