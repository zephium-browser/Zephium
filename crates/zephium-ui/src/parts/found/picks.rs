//! Places one can choose from, each with its picture, how good it is and where.

use super::sheet::{ground, width, PAD};
use super::*;
use crate::tokens::{radius, text, ActiveLook};
use gpui::{IntoElement, RenderOnce, Window};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Other,
    /// One of a few places, each as good an answer as the others.
    Place,
}

#[derive(Clone, IntoElement)]
pub struct Pick {
    /// What is to be had there.
    pub role: SharedString,
    pub name: SharedString,
    pub why: SharedString,
    /// How good it is, and how many say so.
    pub good: SharedString,
    pub of: SharedString,
    pub picture: Still,
    pub size: Size,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Pick {
    const PAD: f32 = 10.;
    const BETWEEN: f32 = 16.;

    /// How wide and how high it is seen.
    fn place(&self) -> (f32, f32) {
        match self.size {
            Size::Other => (84., 64.),
            // No larger than what is shown of them is sharp.
            Size::Place => (92., 92.),
        }
    }

    fn name_step(&self) -> crate::tokens::Step {
        match self.size {
            Size::Place => text::title(),
            Size::Other => text::label(),
        }
    }

    fn why_step(&self) -> crate::tokens::Step {
        match self.size {
            Size::Place => text::body(),
            Size::Other => text::small(),
        }
    }

    fn room(&self) -> f32 {
        self.wide - self.place().0 - Self::BETWEEN
    }

    /// How wide that is, at the right of everything else.
    fn aside(&self, cx: &App) -> f32 {
        let good = width(&self.good, self.name_step(), cx);
        good.max(width(&self.of, text::small(), cx)).ceil()
    }

    /// The room for the words beside that.
    fn words(&self, cx: &App) -> f32 {
        match self.aside(cx) {
            0. => self.room(),
            aside => self.room() - aside - 20.,
        }
    }

    pub fn height(&self, cx: &App) -> f32 {
        let count = |words: &SharedString, step, room, most| {
            let words = fit(words, step, room, most, cx);
            lines(&words, step, room, most, cx)
        };
        let room = self.words(cx);
        let role = usize::from(!self.role.is_empty());
        let name = count(&self.name, self.name_step(), room, 2).max(1);
        let why = count(&self.why, self.why_step(), room, 2);
        let words = high(self.name_step(), name) + high(self.why_step(), why);
        let words = words + high(text::small(), role);
        words.max(self.place().1) + 2. * Self::PAD
    }
}

impl RenderOnce for Pick {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (wide, tall) = self.place();
        let (room, step) = (self.words(cx), self.name_step());
        let (name, why_step) = (fit(&self.name, step, room, 2, cx), self.why_step());
        let why = fit(&self.why, why_step, room, 2, cx);
        let role = Some(&self.role).filter(|role| !role.is_empty());
        let role = role.map(|role| {
            let role = fit(role, text::small(), room, 1, cx);
            say(role, text::small(), 1, look.ink.tertiary, s)
        });
        let words = div()
            .flex_1()
            .min_w_0()
            .children(role)
            .child(say(name, step, 2, look.ink.primary, s))
            .when(!why.is_empty(), |el| {
                el.child(say(why, why_step, 2, look.ink.secondary, s))
            });
        // It stands beside the name, whatever is said over that.
        let aside = (!self.good.is_empty()).then(|| {
            let over = if self.role.is_empty() { 0 } else { 1 };
            let good = say(self.good, step, 1, look.ink.primary, s).figures();
            let of = Some(self.of).filter(|of| !of.is_empty());
            let of = of.map(|of| say(of, text::small(), 1, look.ink.tertiary, s).figures());
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_end()
                .pt(s.at(high(text::small(), over)))
                .child(good)
                .children(of)
        });
        let picture = Pane {
            still: self.picture,
            corner: radius::groove(),
            scale: s,
        };
        ground(self.shelf, &look, s)
            .flex()
            .items_start()
            .gap(s.at(Self::BETWEEN))
            .px(s.at(PAD))
            .py(s.at(Self::PAD))
            .child(
                div()
                    .flex_none()
                    .w(s.at(wide))
                    .h(s.at(tall))
                    .child(picture.whole()),
            )
            .child(words)
            .children(aside)
    }
}
