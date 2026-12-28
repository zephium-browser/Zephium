//! Something that was copied, as itself and as large as there is room: words
//! as words and where they stood, a table as a table, a colour as its colour.
//! Below it, once, where it is from.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, Font, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, StyledText, TextRun, Window,
};

use crate::look::text::mono;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::field::under::{corner, pad};
use crate::parts::Typed;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Step};

/// Columns of a table.
const COLUMNS: usize = 4;
/// More than this is a text, however wide it is.
const SHORT: usize = 400;

pub enum PieceLook {
    /// The words, and what stood on each side of them where they are from.
    Words([SharedString; 3]),
    Code(SharedString),
    Table(Vec<Vec<SharedString>>),
    /// The colour, how it was written, and another way to write it.
    Colour(Hsla, SharedString, SharedString),
    /// Its picture, once it was read, and how large it was.
    Picture(Option<Arc<RenderImage>>, [u32; 2]),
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

/// Where it is from.
pub struct Origin {
    /// Drawn [`size::control_s`] large.
    pub mark: AnyElement,
    pub name: SharedString,
    /// When, and how much it is.
    pub facts: SharedString,
    /// The way back there.
    pub back: Option<AnyElement>,
}

#[derive(IntoElement)]
pub struct Piece {
    pub look: PieceLook,
    pub origin: Origin,
    /// A long text is read by scrolling in it.
    pub scroll: ScrollHandle,
}

fn inset() -> Pixels {
    space::s16()
}

impl Piece {
    /// How wide what is in it can be.
    fn wide() -> Pixels {
        size::launcher() - size::launcher_list() - pad() - inset() * 2.
    }

    /// How high the ground is that it lies on.
    fn high() -> Pixels {
        size::launcher_high() - size::launcher_line() - super::foot_high() - Self::origin_high()
    }

    fn origin_high() -> Pixels {
        text::label().line + text::small().line + space::s12()
    }
}

/// As large as it can be set: a word fills the ground, a sentence is easy to
/// read, and more is a text.
fn fit(words: &SharedString, cx: &App) -> Step {
    if words.chars().nth(SHORT).is_some() {
        return text::body();
    }
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let lines = |step: Step| -> Option<usize> {
        let run = run(step.font(), words.len(), gpui::black());
        let wide = Some(Piece::wide());
        let shaped = system.shape_text(words.clone(), step.size, &[run], wide, None);
        let lines = shaped.ok()?;
        Some(lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum())
    };
    [(text::large(), 3), (text::lead(), 9)]
        .into_iter()
        .find(|(step, most)| lines(*step).is_some_and(|many| many <= *most))
        .map_or(text::body(), |(step, _)| step)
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

/// A few short lines of code are set larger, if they fit. Every letter of it
/// is equally wide, so counting is enough.
fn code_step(lines: &[SharedString]) -> Step {
    const LETTER: f32 = 0.61;
    let long = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    [(text::lead(), 4), (text::body(), 14)]
        .into_iter()
        .find(|(step, most)| {
            lines.len() <= *most && step.size * LETTER * long as f32 <= Piece::wide()
        })
        .map_or(text::small(), |(step, _)| step)
}

/// A picture whole, no larger than the room and than it is itself.
fn framed(picture: Arc<RenderImage>, sides: [u32; 2], room: [Pixels; 2], cx: &App) -> Div {
    let look = cx.look();
    let [wide, high] = sides.map(|side| side.max(1) as f32);
    // As fine as the screen: a picture of it has two points to one here.
    let part = (room[0] / gpui::px(wide / 2.))
        .min(room[1] / gpui::px(high / 2.))
        .min(1.);
    let (wide, high) = (gpui::px(wide / 2. * part), gpui::px(high / 2. * part));
    let round = radius::inner(corner(), space::s6());
    div()
        .relative()
        .flex_none()
        .w(wide)
        .h(high)
        .rounded(round)
        .overflow_hidden()
        .child(
            img(picture)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(round),
        )
        .child(edge_layer(round, pane_edge(&look)))
}

fn words(parts: [SharedString; 3], cx: &App) -> Div {
    let look = cx.look();
    let step = fit(&format!("{}{}{}", parts[0], parts[1], parts[2]).into(), cx);
    let (from, to) = (parts[0].len(), parts[0].len() + parts[1].len());
    let right = from_right(&parts[1]);
    let all: SharedString = parts.concat().into();
    // The sentence is quiet, and the words themselves stand out of it.
    let part = |len, ink| run(step.font(), len, ink);
    let runs = vec![
        part(from, look.ink.tertiary),
        part(to - from, look.ink.primary),
        part(all.len() - to, look.ink.tertiary),
    ];
    let runs = runs.into_iter().filter(|run| run.len > 0).collect();
    div()
        .w_full()
        .when(right, |el| el.text_right())
        .step(step)
        .figures()
        .child(StyledText::new(all).with_runs(runs))
}

/// Words in this ink. A highlight over other words keeps how clear those are.
fn run(font: Font, len: usize, color: Hsla) -> TextRun {
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// The names and numbers in a line of code. Its marks, its strings and what is
/// said about it are quieter, in whatever language it is.
fn names(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut names: Vec<std::ops::Range<usize>> = Vec::new();
    let mut within = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        let rest = &line[at..];
        if within.is_some() {
            if within == Some(c) && before != '\\' {
                within = None;
            }
        } else if matches!(c, '"' | '`') || c == '\'' && !before.is_alphanumeric() {
            // An apostrophe alone, as before a lifetime, begins nothing.
            within = rest[1..].contains(c).then_some(c);
        } else if rest.starts_with("//") || rest.starts_with("# ") || rest.starts_with("/*") {
            break;
        } else if c.is_alphanumeric() || c == '_' {
            let end = at + c.len_utf8();
            match names.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => names.push(at..end),
            }
        }
        before = c;
    }
    names
}

fn table(rows: Vec<Vec<SharedString>>, cx: &App) -> Div {
    let look = cx.look();
    let many = rows.iter().map(Vec::len).max().unwrap_or(1).min(COLUMNS);
    let row = |(n, row): (usize, Vec<SharedString>)| {
        let mut cells = row.into_iter();
        div()
            .flex()
            .flex_none()
            .w_full()
            .gap(space::s12())
            .py(space::s6())
            .when(n > 0, |el| {
                el.border_t_1()
                    .border_color(look.ink.primary.opacity(look.picture_line))
            })
            .step(text::body())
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
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .children(rows.into_iter().enumerate().map(row))
}

fn named(name: SharedString, about: SharedString, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_col()
        .items_center()
        .max_w_full()
        .gap(space::s4())
        .text_center()
        .child(
            div()
                .max_w_full()
                .step(text::title())
                .figures()
                .text_color(look.ink.primary)
                .lines(2)
                .child(name),
        )
        .when(!about.is_empty(), |el| {
            el.child(
                div()
                    .max_w_full()
                    .step(text::body())
                    .figures()
                    .text_color(look.ink.secondary)
                    .one_line()
                    .child(about),
            )
        })
}

impl RenderOnce for Piece {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let high = Self::high() - inset() * 2.;
        // What is read begins at the top, what is looked at lies in the middle.
        let reads = matches!(
            self.look,
            PieceLook::Words(_) | PieceLook::Code(_) | PieceLook::Table(_) | PieceLook::Files(..)
        );
        let filled = match &self.look {
            PieceLook::Colour(colour, ..) => Some(*colour),
            _ => None,
        };
        let shown = match self.look {
            PieceLook::Words(parts) => words(parts, cx),
            PieceLook::Code(words) => {
                let lines = code(&words);
                let step = code_step(&lines);
                let font = Font {
                    family: mono().into(),
                    ..step.font()
                };
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .step(step)
                    .font_family(mono())
                    .children(lines.into_iter().map(|line| {
                        let mut runs = Vec::new();
                        let mut end = 0;
                        let mut ink = |to: usize, ink| {
                            if to > end {
                                runs.push(run(font.clone(), to - end, ink));
                                end = to;
                            }
                        };
                        for name in names(&line) {
                            ink(name.start, look.ink.secondary);
                            ink(name.end, look.ink.primary);
                        }
                        ink(line.len(), look.ink.secondary);
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .min_h(step.line)
                            .child(StyledText::new(line).with_runs(runs))
                    }))
            }
            PieceLook::Table(rows) => table(rows, cx),
            PieceLook::Colour(colour, written, other) => {
                // It is the ground itself, and its name is read on it.
                let ink = if colour.l > 0.6 || colour.a < 0.5 {
                    gpui::black()
                } else {
                    gpui::white()
                };
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s2())
                    .text_color(ink)
                    .child(div().step(text::display()).figures().child(written))
                    .child(div().step(text::body()).figures().opacity(0.7).child(other))
            }
            PieceLook::Picture(picture, sides) => div()
                .children(picture.map(|picture| framed(picture, sides, [Self::wide(), high], cx))),
            PieceLook::Link {
                picture,
                mark,
                name,
                address,
            } => {
                let below = text::title().line * 2. + text::body().line + space::s16() * 2.;
                let shown = match picture {
                    Some(picture) => {
                        let sides = picture.size(0);
                        let sides = [sides.width.0 as u32 * 2, sides.height.0 as u32 * 2];
                        framed(picture, sides, [Self::wide(), high - below], cx).into_any_element()
                    }
                    None => mark,
                };
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .max_w_full()
                    .gap(space::s16())
                    .child(shown)
                    .child(named(name, address, cx))
            }
            PieceLook::Files(files, more) => div()
                .flex()
                .flex_col()
                .w_full()
                .gap(space::s8())
                .children(files.into_iter().map(|(mark, name)| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::s8())
                        .step(text::label())
                        .text_color(look.ink.primary)
                        .child(mark)
                        .child(div().min_w_0().one_line().child(name))
                }))
                .when(more > 0, |el| {
                    el.child(
                        div()
                            .step(text::body())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .child(format!("and {more} more")),
                    )
                }),
            PieceLook::Secret(about, does) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(space::s16())
                .child(
                    Glyph::new(Sign::Key)
                        .size(size::control_s())
                        .color(look.ink.secondary),
                )
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(about),
                )
                .child(div().flex().gap(space::s4()).children(does)),
        };
        let ground = div()
            .id("piece")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .rounded(corner())
            .bg(filled.unwrap_or(look.fill.quiet))
            .when(filled.is_some(), |el| {
                el.child(edge_layer(corner(), pane_edge(&look)))
            })
            .child(
                div()
                    .id("piece-room")
                    .size_full()
                    .p(inset())
                    .flex()
                    .flex_col()
                    .when(reads, |el| {
                        el.overflow_y_scroll().track_scroll(&self.scroll)
                    })
                    .when(!reads, |el| {
                        el.items_center().justify_center().overflow_hidden()
                    })
                    .child(shown.flex_none()),
            );
        let origin = self.origin;
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(Self::origin_high())
            .px(space::s4())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(size::control_s())
                    .child(origin.mark),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .one_line()
                            .child(origin.name),
                    )
                    .child(
                        div()
                            .step(text::small())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .one_line()
                            .child(origin.facts),
                    ),
            )
            .children(origin.back.map(|back| div().flex_none().child(back)));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(ground)
            .child(foot)
    }
}
