//! What somebody who tested them names as the best, each for what it is best
//! at. The first is seen larger than the others.

use super::sheet::{ground, width, PAD};
use super::*;
use crate::tokens::{radius, text, ActiveLook};
use gpui::{relative, IntoElement, RenderOnce, Window};

#[derive(Clone, IntoElement)]
pub struct Pick {
    /// For whom it is the best, or its place among them.
    pub role: SharedString,
    pub name: SharedString,
    pub why: SharedString,
    /// The signs of those who say so, before that.
    pub marks: Vec<Arc<RenderImage>>,
    pub price: SharedString,
    pub picture: Still,
    /// None of them is there yet.
    pub coming: bool,
    /// The one they would take.
    pub first: bool,
    /// Others here are shown, so a place is kept for it.
    pub seen: bool,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Pick {
    const PAD: f32 = 10.;
    const BETWEEN: f32 = 16.;
    const MARK: f32 = 15.;

    /// How wide and how high it is seen.
    fn place(&self) -> (f32, f32) {
        match (self.seen, self.first) {
            (false, _) => (0., 0.),
            (_, true) => (152., 116.),
            (_, false) => (84., 64.),
        }
    }

    fn name_step(&self) -> crate::tokens::Step {
        match self.first {
            true => text::title(),
            false => text::label(),
        }
    }

    fn says(&self) -> usize {
        if self.first {
            3
        } else {
            2
        }
    }

    fn room(&self) -> f32 {
        let (wide, _) = self.place();
        let seen = if self.seen { wide + Self::BETWEEN } else { 0. };
        self.wide - seen
    }

    /// How wide what is said of it can be.
    fn said(&self) -> f32 {
        self.room() - self.marks.len() as f32 * (Self::MARK + 6.)
    }

    fn named(&self, cx: &App) -> f32 {
        match self.price.is_empty() {
            true => self.room(),
            false => self.room() - width(&self.price, self.name_step(), cx) - 14.,
        }
    }

    pub fn height(&self, cx: &App) -> f32 {
        let count = |words: &SharedString, step, room, most| {
            let words = fit(words, step, room, most, cx);
            lines(&words, step, room, most, cx)
        };
        let words = match self.coming {
            true => high(self.name_step(), 1) + high(text::small(), self.says()),
            false => {
                let role = usize::from(!self.role.is_empty());
                let name = count(&self.name, self.name_step(), self.named(cx), 2).max(1);
                let why = count(&self.why, text::small(), self.said(), self.says());
                let top = if self.marks.is_empty() { 0. } else { 4. };
                high(text::small(), role + why) + high(self.name_step(), name) + top
            }
        };
        words.max(self.place().1) + 2. * Self::PAD
    }
}

impl RenderOnce for Pick {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (wide, tall) = self.place();
        let (room, named, step) = (self.room(), self.named(cx), self.name_step());
        let says = self.says();
        let bar = |part: f32, step: crate::tokens::Step| {
            let bar = div().h(s.of(step.size) * 0.62).w(relative(part));
            let bar = bar.rounded_full().bg(look.ink.primary.opacity(0.06));
            div().h(s.of(step.line)).flex().items_center().child(bar)
        };
        let words = div().flex_1().min_w_0();
        let words = match self.coming {
            true => words
                .child(bar(0.46, step))
                .children((0..says).map(|i| bar(0.94 - 0.2 * i as f32, text::small()))),
            false => {
                let name = fit(&self.name, step, named, 2, cx);
                let why = fit(&self.why, text::small(), self.said(), says, cx);
                let price = say(self.price, step, 1, look.ink.primary, s);
                let head = div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(s.at(14.))
                    .child(say(name, step, 2, look.ink.primary, s).max_w(s.at(named)))
                    .child(price.flex_none().figures());
                words
                    .when(!self.role.is_empty(), |el| {
                        let role = fit(&self.role, text::small(), room, 1, cx);
                        el.child(say(role, text::small(), 1, look.ink.tertiary, s))
                    })
                    .child(head)
                    .when(!why.is_empty(), |el| {
                        let marks = self.marks.into_iter();
                        let mark = |mark| site_mark(Some(mark), Self::MARK, &look, s);
                        let marks: Vec<_> = marks.map(mark).collect();
                        let top = if marks.is_empty() { 0. } else { 4. };
                        let why = say(why, text::small(), says, look.ink.secondary, s);
                        let row = div().flex().items_center().gap(s.at(6.)).mt(s.at(top));
                        el.child(row.children(marks).child(why.min_w_0()))
                    })
            }
        };
        let picture = Pane {
            still: match self.coming {
                true => Still::Coming,
                false => self.picture,
            },
            corner: radius::groove(),
            scale: s,
        };
        ground(self.shelf, &look, s)
            .flex()
            .items_start()
            .gap(s.at(Self::BETWEEN))
            .px(s.at(PAD))
            .py(s.at(Self::PAD))
            .when(self.seen, |el| {
                let place = div().flex_none().w(s.at(wide)).h(s.at(tall));
                el.child(place.child(picture.whole()))
            })
            .child(words)
    }
}
