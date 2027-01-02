//! A part that is announced and not there yet: what it will be called, and
//! its form so quiet that one sees what kind of thing is going to stand
//! there, and reads nothing into it.

use super::*;
use gpui::{IntoElement, RenderOnce};

/// What it will look like, from far enough away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Things beside each other, each with its picture.
    Tiles(usize),
    /// One of so many large, and the others under it.
    First(usize),
    /// Days, or whatever goes on in columns.
    Columns(usize),
    /// Lines under each other, with what each comes to at their end.
    Lines(usize),
    /// One surface: a map.
    Ground,
    /// Parts of a drawing with what leads from one to the next.
    Drawing,
}

#[derive(Clone, IntoElement)]
pub struct ToCome {
    pub title: SharedString,
    pub form: Form,
    pub wide: f32,
    pub scale: Scale,
}

const APART: f32 = 14.;
const LINE: f32 = 44.;
const NODE: f32 = 72.;
/// About as high as a card with its picture, a name and three facts is.
const TILE: f32 = 384.;

impl Form {
    fn high(self) -> f32 {
        match self {
            Self::Tiles(_) => TILE,
            Self::First(n) => Choice::least(n),
            Self::Columns(_) => 300.,
            Self::Lines(n) => n as f32 * LINE,
            Self::Ground => 440.,
            Self::Drawing => 3. * NODE + 2. * 56.,
        }
    }
}

impl ToCome {
    pub fn height(&self) -> f32 {
        name_high(&self.title) + self.form.high()
    }
}

impl RenderOnce for ToCome {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let quiet = look.ink.primary.opacity(0.045);
        let field = |wide: f32, high: f32| {
            let el = div().w(s.at(wide)).h(s.at(high)).bg(quiet);
            el.rounded(s.of(radius::groove()))
        };
        let words = |wide: f32| waits(text::body(), wide, &look, s);
        let shape = match self.form {
            Form::Tiles(n) => {
                let wide = (self.wide - APART * (n as f32 - 1.)) / n as f32;
                let tile = |_| {
                    div()
                        .w(s.at(wide))
                        .h(s.at(TILE))
                        .p(s.at(6.))
                        .rounded(s.of(radius::card()))
                        .bg(quiet)
                        .flex()
                        .flex_col()
                        .gap(s.at(14.))
                        .child(field(wide - 12., (wide - 12.) * 0.66))
                        .child(div().pl(s.at(10.)).child(words(wide * 0.6)))
                        .child(div().pl(s.at(10.)).child(words(wide * 0.4)))
                };
                let row = div().flex().gap(s.at(APART));
                row.children((0..n).map(tile))
            }
            Form::First(n) => {
                let apart = 12.;
                let others = n.saturating_sub(1).max(1) as f32;
                let high = Choice::least(1);
                let under = Choice::least(n) - high - apart;
                let wide = (self.wide - apart * (others - 1.)) / others;
                let large = div()
                    .w(s.at(self.wide))
                    .h(s.at(high))
                    .p(s.at(6.))
                    .rounded(s.of(radius::card()))
                    .bg(quiet)
                    .flex()
                    .gap(s.at(28.))
                    .child(field(self.wide * 0.48, high - 12.))
                    .child(
                        div()
                            .pt(s.at(28.))
                            .flex()
                            .flex_col()
                            .gap(s.at(14.))
                            .children([0.3, 0.22, 0.26].map(|part| words(self.wide * part))),
                    );
                let small = |_| field(wide, under).rounded(s.of(radius::card()));
                let small = div().flex().gap(s.at(apart)).children((1..n).map(small));
                div()
                    .flex()
                    .flex_col()
                    .gap(s.at(apart))
                    .child(large)
                    .when(n > 1, |el| el.child(small))
            }
            Form::Columns(n) => {
                let wide = (self.wide - 28. * (n as f32 - 1.)) / n as f32;
                let column = |at: usize| {
                    let part = |n: usize| {
                        div()
                            .flex()
                            .items_center()
                            .gap(s.at(12.))
                            .child(field(44., 44.))
                            .child(words(wide * [0.55, 0.42, 0.62][(at + n) % 3]))
                    };
                    let column = div().w(s.at(wide)).flex().flex_col().gap(s.at(24.));
                    column.child(words(wide * 0.5)).children((0..4).map(part))
                };
                let row = div().flex().gap(s.at(28.));
                row.children((0..n).map(column))
            }
            Form::Lines(n) => {
                let line = |at: usize| {
                    div()
                        .h(s.at(LINE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(words(self.wide * [0.42, 0.56, 0.34][at % 3]))
                        .child(words(56.))
                };
                div().flex().flex_col().children((0..n).map(line))
            }
            Form::Ground => div().child(field(self.wide, self.form.high())),
            Form::Drawing => {
                let row = |n: usize| {
                    let row = div().w_full().flex().justify_center().gap(s.at(64.));
                    row.children((0..n).map(|_| field(208., NODE)))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(s.at(56.))
                    .children([1, 3, 1].map(row))
            }
        };
        div()
            .w(s.at(self.wide))
            .flex()
            .flex_col()
            .children(name_of(&self.title, &look, s))
            .child(shape.h(s.at(self.form.high())))
    }
}
