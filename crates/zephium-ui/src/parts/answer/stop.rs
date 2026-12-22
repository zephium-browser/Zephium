//! A stop of a day: which one it is, what is there and when.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::{words, Scale, Trace};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{size, space, text, ActiveLook};

#[derive(IntoElement)]
pub struct Stop {
    pub number: usize,
    pub at: SharedString,
    pub name: SharedString,
    pub why: Option<AnyElement>,
    /// It leads somewhere, and the pointer is on it.
    pub over: Option<bool>,
    pub trace: Trace,
    pub scale: Scale,
}

const DISC: f32 = 20.;

/// Where a day leads on, in line with its stops.
#[derive(IntoElement)]
pub struct Led {
    pub sign: Sign,
    pub words: SharedString,
    pub ink: gpui::Hsla,
    pub scale: Scale,
}

impl RenderOnce for Led {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let s = self.scale;
        div()
            .flex()
            .items_center()
            .gap(s.of(space::s12()))
            .child(
                div()
                    .flex_none()
                    .w(s.at(DISC))
                    .flex()
                    .justify_center()
                    .child(
                        Glyph::new(self.sign)
                            .size(s.of(size::icon_s()))
                            .color(self.ink),
                    ),
            )
            .child(words(self.words, text::label(), 1, self.ink, s))
    }
}

impl RenderOnce for Stop {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let lit = self.over == Some(true);
        let mut trace = self.trace;
        if self.over.is_some() {
            trace.marks = trace.marks.pressed();
        }
        let (ground, ink) = match lit {
            true => (look.ink.primary, look.tone.well),
            false => (look.fill.quiet, look.ink.secondary),
        };
        let disc = div()
            .flex_none()
            .size(s.at(DISC))
            .rounded_full()
            .bg(ground)
            .flex()
            .items_center()
            .justify_center()
            .child(words(self.number.to_string(), text::caption(), 1, ink, s).figures());
        let line = s.of(text::reading().line);
        let name = trace.words(self.name, text::reading(), 3, look.ink.primary, s);
        div()
            .flex()
            .items_start()
            .gap(s.of(space::s12()))
            .child(div().flex().items_center().h(line).child(disc))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(s.of(space::s12()))
                            .child(name.flex_1())
                            .when(!self.at.is_empty(), |el| {
                                let at = words(self.at, text::small(), 1, look.ink.tertiary, s);
                                let at = at.figures().flex_none();
                                el.child(div().flex_none().flex().items_center().h(line).child(at))
                            }),
                    )
                    .children(self.why),
            )
    }
}
