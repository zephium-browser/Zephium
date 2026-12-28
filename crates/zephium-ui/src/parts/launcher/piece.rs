//! Something that was copied, as large as it takes to know it again: words as
//! words, a table as a table, a colour as its colour.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Pixels, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, Window,
};

use crate::look::text::mono;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::field::under::corner;
use crate::parts::{Handler, Held, Touch, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Step};

/// Lines of words there is room for, and of code, which is smaller.
const LINES: usize = 4;
const CODE: usize = 6;
/// Rows and columns of a table.
const ROWS: usize = 4;
const COLUMNS: usize = 5;
/// Lines that are set larger than a text is.
const FEW: usize = 3;
/// More than this is a text, however wide it is.
const SHORT: usize = 400;
/// A picture is never wider than this many times its height.
const WIDE: f32 = 4.;

pub enum PieceLook {
    Words(SharedString),
    Code(SharedString),
    Table(Vec<Vec<SharedString>>),
    /// The colour, how it was written, and another way to write it.
    Colour(Hsla, SharedString, SharedString),
    Picture(Option<Arc<RenderImage>>),
    /// Its picture where there is one, or its mark, drawn
    /// [`size::launcher_app`] large.
    Link {
        picture: Option<Arc<RenderImage>>,
        mark: AnyElement,
        name: SharedString,
        address: SharedString,
    },
    /// Each with its mark, drawn [`size::control_s`] large, and how many more
    /// there are.
    Files(Vec<(AnyElement, SharedString)>, usize),
    /// Nothing of it is shown. What is said about it, and what can be done.
    Secret(SharedString, Vec<AnyElement>),
}

#[derive(IntoElement)]
pub struct Piece {
    pub look: PieceLook,
    /// Where it is from and when, after the mark of its app.
    pub mark: Option<AnyElement>,
    pub from: SharedString,
    /// How much it is.
    pub much: SharedString,
    pub press: Handler,
}

impl Piece {
    pub fn height() -> Pixels {
        size::launcher_piece()
    }
}

/// As large as it can be set: one line fills the card, a few are easy to read
/// and more are a text. The size, and how many lines of it have room.
fn fit(words: &SharedString, cx: &App) -> (Step, usize) {
    let text = (text::body(), LINES);
    if words.chars().nth(SHORT).is_some() {
        return text;
    }
    let wide = size::launcher() - (space::s8() + space::s12()) * 2.;
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let lines = |step: Step| -> Option<usize> {
        let run = gpui::TextRun {
            len: words.len(),
            font: step.font(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = system.shape_text(words.clone(), step.size, &[run], Some(wide), None);
        let lines = shaped.ok()?;
        Some(lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum())
    };
    [(text::large(), 1), (text::lead(), FEW)]
        .into_iter()
        .find(|(step, most)| lines(*step).is_some_and(|many| many <= *most))
        .unwrap_or(text)
}

/// Whether it is written from the right, as its first letter says.
fn from_right(words: &str) -> bool {
    let first = words.chars().find(|c| c.is_alphabetic());
    first.is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'),
    )
}

/// Lines that are never broken: how they are set is part of what they say.
fn code(words: &SharedString) -> Vec<SharedString> {
    let deep = |line: &str| line.len() - line.trim_start().len();
    let lines: Vec<&str> = words
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .take(CODE)
        .collect();
    let left = lines.iter().filter(|line| !line.trim().is_empty());
    let left = left.map(|line| deep(line)).min().unwrap_or_default();
    lines
        .iter()
        .map(|line| {
            let line = line.get(left..).unwrap_or_default().replace('\t', "    ");
            // A space at the beginning of a line is drawn as nothing.
            let own = line.trim_start();
            let deep = "\u{a0}".repeat(line.len() - own.len());
            format!("{deep}{own}").into()
        })
        .collect()
}

/// A few short lines of code are set as large as they fit. Every letter of
/// it is equally wide, so counting is enough.
fn code_step(lines: &[SharedString]) -> Step {
    const LETTER: f32 = 0.61;
    let wide = size::launcher() - (space::s8() + space::s12()) * 2.;
    let long = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    [(text::large(), 1), (text::lead(), FEW)]
        .into_iter()
        .find(|(step, most)| lines.len() <= *most && step.size * LETTER * long as f32 <= wide)
        .map_or(text::small(), |(step, _)| step)
}

impl RenderOnce for Piece {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&"piece".into(), Held::default(), window, cx);
        let inner = radius::inner(corner(), space::s6());
        let high = Self::height() - space::s12() * 2. - space::s8() - text::small().line;
        let framed = |picture: Arc<RenderImage>, wide: Option<Pixels>| {
            let sides = picture.size(0);
            let ratio = sides.width.0 as f32 / sides.height.0.max(1) as f32;
            div()
                .relative()
                .flex_none()
                .h(high)
                .w(wide.unwrap_or(high * ratio.clamp(1. / WIDE, WIDE)))
                .rounded(inner)
                .overflow_hidden()
                .child(
                    img(picture)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(inner),
                )
                .child(edge_layer(inner, pane_edge(&look)))
        };
        let body = div()
            .flex()
            .flex_1()
            .items_center()
            .min_h_0()
            .w_full()
            .overflow_hidden();
        let body = match self.look {
            PieceLook::Words(words) => {
                let (step, lines) = fit(&words, cx);
                body.child(
                    div()
                        .min_w_0()
                        .w_full()
                        .when(from_right(&words), |el| el.text_right())
                        .step(step)
                        .figures()
                        .text_color(look.ink.primary)
                        .lines(lines)
                        .child(words),
                )
            }
            PieceLook::Code(words) => {
                let lines = code(&words);
                let step = code_step(&lines);
                body.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .w_full()
                        .step(step)
                        .font_family(mono())
                        .text_color(look.ink.primary)
                        .children(lines.into_iter().map(|line| {
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .min_h(step.line)
                                .child(line)
                        })),
                )
            }
            PieceLook::Table(rows) => {
                let many = rows.iter().map(Vec::len).max().unwrap_or(1).min(COLUMNS);
                body.child(div().flex().flex_col().w_full().children(
                    rows.into_iter().take(ROWS).enumerate().map(|(n, row)| {
                        let mut cells = row.into_iter();
                        div()
                            .flex()
                            .flex_none()
                            .w_full()
                            .gap(space::s12())
                            .py(space::s2())
                            .when(n > 0, |el| {
                                el.border_t_1()
                                    .border_color(look.ink.primary.opacity(look.picture_line))
                            })
                            .step(text::small())
                            .figures()
                            .text_color(if n == 0 {
                                look.ink.secondary
                            } else {
                                look.ink.primary
                            })
                            .children((0..many).map(|_| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .one_line()
                                    .child(cells.next().unwrap_or_default())
                            }))
                    }),
                ))
            }
            PieceLook::Colour(colour, written, other) => body
                .gap(space::s16())
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .h_full()
                        .w(size::launcher_picture().1)
                        .rounded(inner)
                        .bg(colour)
                        .child(edge_layer(inner, pane_edge(&look))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .gap(space::s2())
                        .child(
                            div()
                                .step(text::heading())
                                .figures()
                                .text_color(look.ink.primary)
                                .one_line()
                                .child(written),
                        )
                        .child(
                            div()
                                .step(text::body())
                                .figures()
                                .text_color(look.ink.secondary)
                                .one_line()
                                .child(other),
                        ),
                ),
            PieceLook::Picture(picture) => {
                body.children(picture.map(|picture| framed(picture, None)))
            }
            PieceLook::Link {
                picture,
                mark,
                name,
                address,
            } => body
                .gap(space::s16())
                .child(match picture {
                    Some(picture) => framed(picture, Some(high * 1.6)).into_any_element(),
                    None => mark,
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(space::s2())
                        .child(
                            div()
                                .step(text::title())
                                .text_color(look.ink.primary)
                                .lines(2)
                                .child(name),
                        )
                        .when(!address.is_empty(), |el| {
                            el.child(
                                div()
                                    .step(text::body())
                                    .text_color(look.ink.secondary)
                                    .one_line()
                                    .child(address),
                            )
                        }),
                ),
            PieceLook::Files(files, more) => body.child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .gap(space::s4())
                    .children(files.into_iter().map(|(mark, name)| {
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::s8())
                            .step(text::body())
                            .text_color(look.ink.primary)
                            .child(mark)
                            .child(div().min_w_0().one_line().child(name))
                    }))
                    .when(more > 0, |el| {
                        el.child(
                            div()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .child(format!("and {more} more")),
                        )
                    }),
            ),
            PieceLook::Secret(about, does) => body
                .gap(space::s16())
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(size::launcher_app())
                        .rounded(inner)
                        .bg(look.fill.quiet)
                        .child(
                            Glyph::new(Sign::Key)
                                .size(size::icon_l())
                                .color(look.ink.secondary),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .lines(2)
                        .child(about),
                )
                .child(div().flex().flex_none().gap(space::s4()).children(does)),
        };
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s6())
            .step(text::small())
            .figures()
            .text_color(look.ink.tertiary)
            .children(self.mark)
            .child(
                div()
                    .min_w_0()
                    .one_line()
                    .text_color(look.ink.secondary)
                    .child(self.from.clone()),
            )
            .child(div().flex_none().child(self.much));
        let el = div()
            .id("piece")
            .role(Role::Button)
            .aria_label(format!("Paste, {}", self.from))
            .flex()
            .flex_col()
            .flex_none()
            .h(Self::height())
            .gap(space::s8())
            .p(space::s12())
            .rounded(corner())
            .bg(look.fill.quiet)
            .child(body)
            .child(foot);
        touch.wire(el, Some(self.press))
    }
}
