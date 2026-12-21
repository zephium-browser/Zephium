//! What a search finds, drawn on the canvas. The canvas grows and shrinks, so
//! everything here takes a [`Scale`] and multiplies the look's own lengths.
//!
//! Each part knows how high it is at its natural size, so a map can be laid
//! out before anything on it is drawn, and fills whatever place it is given.

mod cable;
mod entry;
mod figures;
mod goods;
mod needs;
mod picture;
mod subject;

pub use cable::{cables, paint_cable, Cable};
pub use entry::{Film, Line, Past, Plate, Remark, Shelf, View, ViewKind};
pub use figures::{Paper, Series};
pub use goods::{Offer, Product};
pub use needs::{Budget, Choice, Needs};
pub use picture::{ground_for, Pane, Still};
pub use subject::{PartRow, SubjectCard};

use gpui::{
    div, px, App, Div, Hsla, IntoElement, ParentElement, Pixels, RenderImage, SharedString, Styled,
    TextRun, WindowTextSystem,
};
use std::sync::Arc;

use super::Typed as _;
use crate::tokens::{radius, space, text, Look, Step};

/// How large the canvas is drawn. 1 is its natural size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale(pub f32);

impl Scale {
    pub fn of(self, length: Pixels) -> Pixels {
        length * self.0
    }
    pub fn at(self, length: f32) -> Pixels {
        px(length * self.0)
    }
    pub fn step(self, step: Step) -> Step {
        Step {
            size: (self.of(step.size) * 2.).round() / 2.,
            line: self.of(step.line),
            weight: step.weight,
        }
    }
    /// Smaller than this, letters are dust; a bar says there are words.
    fn reads(self, step: Step) -> bool {
        f32::from(self.of(step.size)) >= 5.5
    }
}

/// Words at this scale, on at most `lines` lines.
pub fn say(
    words: impl Into<SharedString>,
    step: Step,
    lines: usize,
    color: Hsla,
    scale: Scale,
) -> Div {
    let words = words.into();
    let shown = scale.step(step);
    if !scale.reads(step) {
        let long = words.len() as f32 * f32::from(shown.size) * 0.46;
        return div().h(shown.line).flex().items_center().child(
            div()
                .w(px(long))
                .max_w_full()
                .h(shown.size * 0.5)
                .rounded_full()
                .bg(color.opacity(color.a * 0.3)),
        );
    }
    div()
        .min_w_0()
        .step(shown)
        .text_color(color)
        .lines(lines)
        .child(words)
}

/// How many lines `words` take in `width`, up to `most`.
pub fn lines(words: &str, step: Step, width: f32, most: usize, cx: &App) -> usize {
    if words.is_empty() {
        return 0;
    }
    // A short label fits even at the widest Latin advance. Avoid a
    // separate text layout before the window shapes it for painting.
    if most == 1
        || (words.len() as f32 * f32::from(step.size) * 1.25 <= width
            && words.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
    {
        return 1;
    }
    // Shaped as it is drawn, so a line that just fits is not counted as two.
    let run = TextRun {
        len: words.len(),
        font: step.font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = WindowTextSystem::new(cx.text_system().clone()).shape_text(
        words.to_owned().into(),
        step.size,
        &[run],
        Some(px(width)),
        None,
    );
    let count = shaped.map_or(1, |lines| {
        lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum()
    });
    count.min(most)
}

fn high(step: Step, lines: usize) -> f32 {
    f32::from(step.line) * lines as f32
}

/// Where something comes from, with its mark, and what else is worth a word.
#[derive(Clone, Default)]
pub struct Source {
    pub icon: Option<Arc<RenderImage>>,
    pub name: SharedString,
    /// Such as a date.
    pub end: SharedString,
}

impl Source {
    fn is_empty(&self) -> bool {
        self.name.is_empty() && self.end.is_empty()
    }

    fn draw(self, look: &Look, scale: Scale) -> Div {
        self.byline(look, scale, text::small(), MARK)
    }

    fn byline(self, look: &Look, scale: Scale, step: Step, side: f32) -> Div {
        let initial = self.name.chars().find(|c| c.is_alphanumeric());
        let words = match (self.name.is_empty(), self.end.is_empty()) {
            (false, false) => format!("{}  ·  {}", self.name, self.end).into(),
            (true, _) => self.end,
            (_, true) => self.name,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .h(scale.of(step.line).max(scale.at(side)))
            .gap(scale.of(space::s6()))
            .children(match (self.icon, initial) {
                (Some(icon), _) => {
                    Some(mark(icon, Scale(scale.0 * side / MARK)).into_any_element())
                }
                (None, Some(letter)) => Some(
                    div()
                        .flex_none()
                        .size(scale.at(side))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(scale.of(radius::mark() * 0.6))
                        .bg(look.fill.slip)
                        .child(say(
                            letter.to_ascii_uppercase().to_string(),
                            if side > MARK {
                                text::title()
                            } else {
                                text::caption()
                            },
                            1,
                            look.ink.primary,
                            scale,
                        ))
                        .into_any_element(),
                ),
                _ => None,
            })
            .child(say(words, step, 1, look.ink.secondary, scale).flex_1())
    }
}

/// The side of a site's mark here.
const MARK: f32 = 16.;

fn mark(icon: Arc<RenderImage>, scale: Scale) -> impl IntoElement {
    gpui::img(icon)
        .flex_none()
        .size(scale.at(MARK))
        .rounded(scale.of(radius::mark() * 0.6))
}

/// The name over what hangs together on the map.
pub fn heading(name: &'static str, count: Option<usize>, look: &Look, scale: Scale) -> Div {
    div()
        .flex()
        .items_center()
        .gap(scale.of(space::s6()))
        .child(say(name, text::title(), 1, look.ink.primary, scale))
        .children(
            count.map(|n| say(n.to_string(), text::label(), 1, look.ink.tertiary, scale).figures()),
        )
}

/// Unfolds the rest of an arm, or folds it again.
pub fn more(words: impl Into<SharedString>, lit: bool, look: &Look, scale: Scale) -> Div {
    let ink = if lit {
        look.ink.primary
    } else {
        look.ink.tertiary
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .child(say(words, text::small(), 1, ink, scale))
}
