//! What a search finds, drawn on the canvas. The canvas grows and shrinks, so
//! everything here takes a [`Scale`] and multiplies the look's own lengths.
//!
//! Each part knows how high it is at its natural size, so a map can be laid
//! out before anything on it is drawn, and fills whatever place it is given.

mod best;
mod cable;
mod code;
mod course;
mod facts;
mod fit;
mod form;
mod held;
mod order;
mod picks;
mod picture;
mod read;
mod sheet;
mod spans;
mod steps;
mod things;
mod versus;
mod wall;
mod watch;

pub use best::Best;
pub use cable::{cables, paint_cable, Cable};
pub use code::coded;
pub use course::{Course, Moment};
pub use facts::{Fact, Facts, Source};
pub use fit::{fit, fit_line, fit_told};
pub use form::{
    day_line, Chip, Crest, Fold, Goods, Limb, Line, Loud, Named, Part, Passage, Press, Price,
    Quote, Rate, Seen, SetPage, Social, Standing, Standings, Tile, Words,
};
pub use held::{below, cell, Held, HeldName, DRAWN};
pub use order::Order;
pub use picks::{Pick, Size};
pub use picture::{ground_for, Pane, Still, Top};
pub use read::{PageSeen, Taken};
pub use sheet::{
    heading, width, ClipRow, Foot, Head, PageRow, Shelf, Short, Shot, Strip, Told, MARGIN,
};
pub use spans::Span;
pub use steps::{Film, Needs, OneStep, StepCard};
pub use things::{Mark, PageCard, Way, Whose};
pub use versus::{Party, Versus, VersusRow};
pub use wall::{WallButton, WallName, WallTold};
pub use watch::ClipCard;
pub(in crate::parts) use watch::Film as Filmed;

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, Div, Hsla, ParentElement, Pixels, RenderImage, SharedString, Styled, TextRun,
    WindowTextSystem,
};

use super::Typed as _;
use crate::material::{Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{Depth, Look, Step};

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
            size: crate::tokens::canvas_text_size(self.of(step.size)),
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
    let is_broken = lines > 1 && words.contains('\n');
    div()
        .min_w_0()
        .step(shown)
        .text_color(color)
        .lines(lines)
        .when(is_broken, |el| el.whitespace_nowrap())
        .map(|el| match code::Set::of(&words) {
            Some(set) => el.child(set.drawn()),
            None => el.child(words),
        })
}

/// How wide words may run so that their lines are about as long as each other
/// and no word is left alone on the last one.
pub fn even(words: &str, step: Step, width: f32, cx: &App) -> f32 {
    const MOST: usize = 9;
    let used = lines(words, step, width, MOST, cx);
    if used < 2 {
        return width;
    }
    // The least width that still holds them in as many lines.
    let (mut less, mut enough) = (width / 2., width);
    while enough - less > 4. {
        let middle = (less + enough) / 2.;
        match lines(words, step, middle, MOST, cx) == used {
            true => enough = middle,
            false => less = middle,
        }
    }
    enough.ceil()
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
    (shaped(words, step, width * fit::SPARE, cx).len() + 1).min(most)
}

/// Where each line of `words` after the first begins, shaped as it is drawn,
/// so a line that just fits is not counted as two.
fn shaped(words: &str, step: Step, width: f32, cx: &App) -> Vec<usize> {
    if let Some(set) = code::Set::of(words) {
        let begins = begins(&set.words, &set.runs(step), step, width, cx);
        return begins.into_iter().map(|at| set.back(at)).collect();
    }
    let run = TextRun {
        len: words.len(),
        font: step.font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    begins(words, &[run], step, width, cx)
}

fn begins(words: &str, runs: &[TextRun], step: Step, width: f32, cx: &App) -> Vec<usize> {
    let shaped = WindowTextSystem::new(cx.text_system().clone()).shape_text(
        words.to_owned().into(),
        step.size,
        runs,
        Some(px(width)),
        None,
    );
    let mut out = Vec::new();
    let mut from = 0;
    for line in shaped.iter().flatten() {
        if from > 0 {
            out.push(from);
        }
        let runs = &line.unwrapped_layout.runs;
        let begins = line.wrap_boundaries().iter();
        out.extend(begins.map(|at| from + runs[at.run_ix].glyphs[at.glyph_ix].index));
        from += line.len() + 1;
    }
    out
}

pub fn high(step: Step, lines: usize) -> f32 {
    f32::from(step.line) * lines as f32
}

/// A piece that lies on the canvas, lifted a little.
pub fn lifted(corner: Pixels, look: &Look) -> Div {
    div()
        .size_full()
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Control))
        .lit(corner, look.edge(Relief::Raised, Reach::Control))
}

/// A site's own mark. One that has none is a site like any other, not a letter
/// in a square.
pub fn site_mark(icon: Option<Arc<RenderImage>>, side: f32, look: &Look, scale: Scale) -> Div {
    let at = scale.at(side);
    let corner = at * 0.24;
    let place = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(at)
        .rounded(corner);
    match icon {
        Some(icon) => place.child(gpui::img(icon).size(at).rounded(corner)),
        None => place.child(
            Glyph::new(Sign::Page)
                .size(at * 0.9)
                .color(look.ink.tertiary),
        ),
    }
}
