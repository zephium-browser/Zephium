//! Something that was copied, as itself and as large as there is room: words
//! as words and where they stood, a table as a table, a colour as its colour.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, Font, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, StyledText, TextRun,
};

use crate::look::text::mono;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::Typed;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Step};

/// Columns of a table.
const COLUMNS: usize = 4;
/// More than this is a text, however wide it is.
const SHORT: usize = 400;
/// And this fills the piece from its top to its foot.
const LONG: usize = 1200;

pub enum PieceLook {
    /// The words, and what stood on each side of them where they are from.
    Words([SharedString; 3]),
    /// How a note goes on after its name.
    Note(SharedString),
    Code(SharedString),
    Table(Vec<Vec<SharedString>>),
    Colour(Hsla),
    /// Its picture, once it was read, and how large it was.
    Picture(Option<Arc<RenderImage>>, [u32; 2]),
    /// Each with its mark, drawn [`size::launcher_lead`] large.
    Files(Vec<(AnyElement, SharedString)>),
    /// Nothing of it is shown.
    Secret,
}

/// So many lines of what one reads lie on the plate, so none of them is cut.
const LINES: f32 = 7.;

fn inset() -> Pixels {
    (size::launcher_face().1 - text::reading().line * LINES) / 2.
}

/// How wide what is in it can be.
fn wide() -> Pixels {
    size::launcher_face().0 - inset() * 2.
}

/// How many lines the words have when they are set like this.
fn lines(words: &SharedString, step: Step, cx: &App) -> Option<usize> {
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    let run = run(step.font(), words.len(), gpui::black());
    let shaped = system.shape_text(words.clone(), step.size, &[run], Some(wide()), None);
    let lines = shaped.ok()?;
    Some(lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum())
}

fn file_height() -> Pixels {
    size::launcher_lead() + space::s6()
}

fn high() -> Pixels {
    size::launcher_face().1 - inset() * 2.
}

/// As large as it can be set: a word fills the ground, a sentence is easy to
/// read, and more is a text.
fn fit(words: &SharedString, cx: &App) -> Step {
    if words.chars().nth(SHORT).is_some() {
        return text::reading();
    }
    [(text::large(), 3), (text::lead(), 6)]
        .into_iter()
        .find(|(step, most)| lines(words, *step, cx).is_some_and(|many| many <= *most))
        .map_or(text::reading(), |(step, _)| step)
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
    [(text::lead(), 4), (text::body(), 9)]
        .into_iter()
        .find(|(step, most)| lines.len() <= *most && step.size * LETTER * long as f32 <= wide())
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
    let round = radius::mark();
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
            .step(text::reading())
            .text_size(text::body().size)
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

impl PieceLook {
    /// How tall the plate is that holds all of it, for what is read.
    pub(super) fn height(&self, cx: &App) -> Option<Pixels> {
        let set = |words: &SharedString, step: Option<Step>| {
            if words.chars().nth(LONG).is_some() {
                return size::launcher_piece();
            }
            let step = step.unwrap_or_else(|| fit(words, cx));
            step.line * lines(words, step, cx).unwrap_or(1) as f32
        };
        let own = match self {
            Self::Words(parts) => set(&parts.concat().into(), None),
            Self::Note(words) => set(words, Some(text::reading())),
            Self::Code(words) => {
                let lines = code(words);
                code_step(&lines).line * lines.len() as f32
            }
            Self::Table(rows) => text::reading().line * rows.len() as f32,
            Self::Files(files) => file_height() * files.len() as f32,
            Self::Secret => text::reading().line,
            Self::Colour(_) | Self::Picture(..) => return None,
        };
        Some(own + inset() * 2.)
    }

    /// It is a picture of nearly the form of the plate, which it fills then.
    pub(super) fn covers(&self) -> bool {
        let Self::Picture(Some(_), sides) = self else {
            return false;
        };
        let [wide, high] = sides.map(|side| side.max(1) as f32);
        (1.2..2.2).contains(&(wide / high)) && wide >= 320.
    }

    pub(super) fn shown(self, scroll: &ScrollHandle, cx: &App) -> AnyElement {
        let look = cx.look();
        // What is read begins at the top, what is looked at lies in the middle.
        let reads = matches!(
            self,
            Self::Words(_)
                | Self::Note(..)
                | Self::Code(_)
                | Self::Table(_)
                | Self::Files(..)
                | Self::Secret
        );
        let shown = match self {
            PieceLook::Words(parts) => words(parts, cx),
            PieceLook::Note(words) => div()
                .w_full()
                .step(text::reading())
                .text_color(look.ink.name)
                .child(words),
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
            // It is the ground itself.
            PieceLook::Colour(_) => div(),
            PieceLook::Picture(picture, sides) => {
                div().children(picture.map(|picture| framed(picture, sides, [wide(), high()], cx)))
            }
            PieceLook::Files(files) => {
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .children(files.into_iter().map(|(mark, name)| {
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::s8())
                            .h(file_height())
                            .step(text::label())
                            .text_color(look.ink.primary)
                            .child(mark)
                            .child(div().min_w_0().one_line().child(name))
                    }))
            }
            PieceLook::Secret => div()
                .flex()
                .items_center()
                .gap(space::s8())
                .step(text::reading())
                .text_color(look.ink.secondary)
                .child(
                    Glyph::new(Sign::Key)
                        .size(size::icon_m())
                        .color(look.ink.secondary),
                )
                .child("This looks like a password"),
        };
        div()
            .id("piece-room")
            .absolute()
            .left_0()
            .top(inset())
            .bottom(inset())
            .w_full()
            .px(inset())
            .flex()
            .flex_col()
            .when(reads, |el| el.overflow_y_scroll().track_scroll(scroll))
            .when(!reads, |el| {
                el.items_center().justify_center().overflow_hidden()
            })
            .child(shown.flex_none())
            .into_any_element()
    }
}
