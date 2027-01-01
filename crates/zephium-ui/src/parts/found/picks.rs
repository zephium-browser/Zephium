//! What somebody who tested them names as the best, each for what it is best
//! at. The first is seen larger than the others.

use super::sheet::{ground, width, PAD};
use super::*;
use crate::tokens::{radius, text, ActiveLook};
use gpui::{relative, IntoElement, RenderOnce, Window};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// The one they would take.
    First,
    Other,
    /// One of a few places, each as good an answer as the others.
    Place,
}

#[derive(Clone, IntoElement)]
pub struct Pick {
    /// For whom it is the best, or its place among them.
    pub role: SharedString,
    pub name: SharedString,
    pub why: SharedString,
    /// Who says so, and their signs before that.
    pub by: SharedString,
    pub marks: Vec<Arc<RenderImage>>,
    pub price: SharedString,
    /// The same as it was said, where that is in another money.
    pub costs: SharedString,
    pub picture: Still,
    /// None of them is there yet.
    pub coming: bool,
    pub size: Size,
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
    /// Over who says so.
    const UNDER: f32 = 4.;

    /// How wide and how high it is seen.
    fn place(&self) -> (f32, f32) {
        match self.size {
            _ if !self.seen => (0., 0.),
            Size::First => (184., 138.),
            Size::Other => (84., 64.),
            // No larger than what is shown of them is sharp.
            Size::Place => (92., 92.),
        }
    }

    fn name_step(&self) -> crate::tokens::Step {
        match self.size {
            Size::First => text::heading(),
            Size::Place => text::title(),
            Size::Other => text::label(),
        }
    }

    fn why_step(&self) -> crate::tokens::Step {
        match self.size {
            Size::First => text::reading(),
            Size::Place => text::body(),
            Size::Other => text::small(),
        }
    }

    fn says(&self) -> usize {
        match self.size {
            Size::First => 3,
            _ => 2,
        }
    }

    fn room(&self) -> f32 {
        let (wide, _) = self.place();
        let seen = if self.seen { wide + Self::BETWEEN } else { 0. };
        self.wide - seen
    }

    /// How wide what it costs is, at the right of everything else.
    fn aside(&self, cx: &App) -> f32 {
        let price = width(&self.price, self.name_step(), cx);
        price.max(width(&self.costs, text::small(), cx)).ceil()
    }

    /// The room for the words beside that.
    fn words(&self, cx: &App) -> f32 {
        match self.aside(cx) {
            0. => self.room(),
            aside => self.room() - aside - 20.,
        }
    }

    /// How wide the names of those who say so can be.
    fn whose(&self, cx: &App) -> f32 {
        self.words(cx) - self.marks.len() as f32 * (Self::MARK + 6.)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let count = |words: &SharedString, step, room, most| {
            let words = fit(words, step, room, most, cx);
            lines(&words, step, room, most, cx)
        };
        let words = match self.coming {
            true => high(self.name_step(), 1) + high(self.why_step(), self.says()),
            false => {
                let room = self.words(cx);
                let role = usize::from(!self.role.is_empty());
                let name = count(&self.name, self.name_step(), room, 2).max(1);
                let why = count(&self.why, self.why_step(), room, self.says());
                let by = usize::from(!self.by.is_empty());
                let top = if by > 0 { Self::UNDER } else { 0. };
                let words = high(self.name_step(), name) + high(self.why_step(), why);
                words + high(text::small(), role + by) + top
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
        let (room, step) = (self.words(cx), self.name_step());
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
                .children((0..says).map(|i| bar(0.94 - 0.2 * i as f32, self.why_step()))),
            false => {
                let name = fit(&self.name, step, room, 2, cx);
                let why_step = self.why_step();
                let why = fit(&self.why, why_step, room, says, cx);
                let by = fit(&self.by, text::small(), self.whose(cx), 1, cx);
                let role = Some(&self.role).filter(|role| !role.is_empty());
                let role = role.map(|role| {
                    let role = fit(role, text::small(), room, 1, cx);
                    say(role, text::small(), 1, look.ink.tertiary, s)
                });
                words
                    .children(role)
                    .child(say(name, step, 2, look.ink.primary, s))
                    .when(!why.is_empty(), |el| {
                        el.child(say(why, why_step, says, look.ink.secondary, s))
                    })
                    .when(!by.is_empty(), |el| {
                        let mark = |mark| site_mark(Some(mark), Self::MARK, &look, s);
                        let marks: Vec<_> = self.marks.into_iter().map(mark).collect();
                        let by = say(by, text::small(), 1, look.ink.tertiary, s);
                        let row = div().flex().items_center().gap(s.at(6.));
                        let row = row.mt(s.at(Self::UNDER)).children(marks);
                        el.child(row.child(by.min_w_0()))
                    })
            }
        };
        // It stands beside the name, whatever is said over that.
        let aside = (!self.coming && !self.price.is_empty()).then(|| {
            let over = if self.role.is_empty() { 0 } else { 1 };
            let price = say(self.price, step, 1, look.ink.primary, s).figures();
            let costs = Some(self.costs).filter(|costs| !costs.is_empty());
            let costs = costs.map(|costs| {
                let costs = say(costs, text::small(), 1, look.ink.tertiary, s);
                costs.figures()
            });
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_end()
                .pt(s.at(high(text::small(), over)))
                .child(price)
                .children(costs)
        });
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
            .children(aside)
    }
}
