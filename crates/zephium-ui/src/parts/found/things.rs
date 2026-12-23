//! The parts that say what something is: a film, a program, a place. Each
//! stands alone and says itself where it was read, so an answer of any kind
//! can be put together from them.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::{ground, width, Shelf};
use super::{fit, fit_told, high, lifted, lines, say, site_mark, Pane, Scale, Still};
use crate::material::focus_ring;
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook};

/// Where something was read.
#[derive(Clone, Default)]
pub struct Whose {
    pub name: SharedString,
    pub icon: Option<Arc<RenderImage>>,
}

/// The mark of a site beside its name. Those that come with a page of results
/// are drawn for a line of text, and larger they are soft.
const SIGN: f32 = 14.;
const NEAR: f32 = 6.;

/// One figure that says how good, how much or how new, and who says so.
#[derive(Clone, IntoElement)]
pub struct Mark {
    pub value: SharedString,
    /// What the figure counts, or who gives it.
    pub note: SharedString,
    pub whose: Whose,
    /// Where a page gives it, it leads there.
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Mark {
    pub const HEIGHT: f32 = 36.;
    /// How far its ground reaches past it.
    const AROUND: [f32; 2] = [8., 4.];

    pub fn width(&self, cx: &App) -> f32 {
        // Its digits are all as wide as the widest.
        let figures = |c: char| if c.is_ascii_digit() { '0' } else { c };
        let value = self.value.chars().map(figures).collect::<String>();
        let value = width(&value, text::title(), cx) + 2.;
        let lead = self.whose.icon.as_ref().map_or(0., |_| SIGN + NEAR);
        value.max(width(&self.note, text::small(), cx) + lead) + 1.
    }
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let mark = self
            .whose
            .icon
            .is_some()
            .then(|| site_mark(self.whose.icon.clone(), &self.whose.name, SIGN, &look, s));
        let [x, y] = Self::AROUND.map(|past| s.at(-past));
        let near = self.shelf.over || self.shelf.open || self.shelf.focused;
        let behind = div().absolute().left(x).right(x).top(y).bottom(y);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .justify_center()
            .when(near, |el| {
                el.child(behind.child(ground(self.shelf, &look, s)))
            })
            .child(say(self.value, text::title(), 1, look.ink.primary, s).figures())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s.at(NEAR))
                    .children(mark)
                    .child(say(self.note, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

fn high_of_line() -> f32 {
    high(text::body(), 1)
}

/// A page as a thing one can take: whose it is, what it is good for, and what
/// it looks like. Everything it says stands in one column that begins the same
/// in every card, with a picture beside it or not.
#[derive(Clone, IntoElement)]
pub struct PageCard {
    /// What it is good for, or simply what it is called.
    pub title: SharedString,
    /// One more short thing under that.
    pub note: SharedString,
    pub whose: Whose,
    /// What it says of itself.
    pub words: SharedString,
    pub price: SharedString,
    pub picture: Still,
    /// How wide it stands there, so that its words can end where they should.
    pub wide: f32,
    /// How high its row is. It says as much as fits there.
    pub high: Option<f32>,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl PageCard {
    const IN: f32 = 12.;
    /// The side of its picture, as high as a card without words. Those that
    /// come with a page of results are not made for more.
    const SEEN: f32 = 56.;
    const TITLE: usize = 2;
    /// Under its site, under its title, and over what it says of itself.
    const AIR: [f32; 3] = [4., 2., 6.];

    /// How many lines of words there may be beside a picture or without one,
    /// and in the height of its row.
    fn told(&self, wide: f32, cx: &App) -> usize {
        let most = match self.picture.is_none() {
            true => 3,
            false => 4,
        };
        let Some(high) = self.high else {
            return most;
        };
        let left = high - 2. * Self::IN - self.named(wide, cx) - Self::AIR[2];
        most.min(((left + 0.5) / high_of_line()).max(0.) as usize)
    }

    /// How wide its words are in a card this wide.
    fn inner(&self, wide: f32) -> f32 {
        let aside = match self.picture.is_none() {
            true => 0.,
            false => Self::SEEN + Self::IN,
        };
        (wide - 2. * Self::IN - aside).max(0.)
    }

    /// What it says, as far as there is room for it.
    fn fitted(&self, wide: f32, cx: &App) -> (SharedString, SharedString) {
        let inner = self.inner(wide);
        (
            fit(&self.title, text::label(), inner, Self::TITLE, cx),
            fit_told(&self.words, text::body(), inner, self.told(wide, cx), cx),
        )
    }

    /// How high its site, its title and its note are together.
    fn named(&self, wide: f32, cx: &App) -> f32 {
        let inner = self.inner(wide);
        let [title_air, note_air, _] = Self::AIR;
        let title = fit(&self.title, text::label(), inner, Self::TITLE, cx);
        let mut all = high(text::small(), 1);
        if !title.is_empty() {
            let count = lines(&title, text::label(), inner, Self::TITLE, cx);
            all += title_air + high(text::label(), count);
        }
        if !self.note.is_empty() {
            all += note_air + high(text::small(), 1);
        }
        all
    }

    /// In a row where it is this wide.
    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        self.with(self.told(wide, cx), wide, cx)
    }

    fn with(&self, most: usize, wide: f32, cx: &App) -> f32 {
        let inner = self.inner(wide);
        let words = fit_told(&self.words, text::body(), inner, most, cx);
        let mut all = self.named(wide, cx);
        if !words.is_empty() {
            let count = lines(&words, text::body(), inner, most, cx);
            all += Self::AIR[2] + high(text::body(), count);
        }
        if !self.picture.is_none() {
            all = all.max(Self::SEEN);
        }
        2. * Self::IN + all
    }

    /// How high a row of them is. One with little to say does not stand empty
    /// beside one with much: that one says less.
    pub fn row(cards: &[Self], wide: f32, cx: &App) -> f32 {
        let all = cards.iter().map(|card| card.height(wide, cx));
        let least = all.clone().fold(f32::MAX, f32::min) + 2. * high_of_line();
        let short = cards.iter().map(|card| card.with(2, wide, cx));
        all.fold(0., f32::max).min(short.fold(least, f32::max))
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (title, words) = self.fitted(self.wide, cx);
        let told = self.told(self.wide, cx);
        let corner = s.of(radius::card());
        let pictured = !self.picture.is_none();
        let ground = if self.shelf.open || self.shelf.over {
            look.tone.overlay
        } else {
            look.tone.raised
        };
        let [title_air, note_air, words_air] = Self::AIR.map(|air| s.at(air));
        let site = div()
            .flex()
            .items_center()
            .gap(s.at(NEAR))
            .child(site_mark(self.whose.icon, &self.whose.name, SIGN, &look, s))
            .child(say(self.whose.name, text::small(), 1, look.ink.secondary, s).flex_1())
            .when(!self.price.is_empty(), |el| {
                let price = say(self.price, text::label(), 1, look.ink.primary, s);
                el.child(price.flex_none().figures())
            });
        let column = div()
            .flex_1()
            .min_w_0()
            .child(site)
            .when(!title.is_empty(), |el| {
                let title = say(title, text::label(), Self::TITLE, look.ink.primary, s);
                el.child(title.mt(title_air))
            })
            .when(!self.note.is_empty(), |el| {
                let note = say(self.note, text::small(), 1, look.ink.tertiary, s);
                el.child(note.mt(note_air))
            })
            .when(!words.is_empty(), |el| {
                let words = say(words, text::body(), told, look.ink.secondary, s);
                el.child(words.mt(words_air))
            });
        lifted(corner, &look)
            .relative()
            .rounded(corner)
            .overflow_hidden()
            .bg(ground)
            .p(s.at(Self::IN))
            .flex()
            .items_start()
            .gap(s.at(Self::IN))
            .child(column)
            .when(pictured, |el| {
                let seen = Pane {
                    still: self.picture,
                    corner: radius::row(),
                    scale: s,
                };
                el.child(div().flex_none().size(s.at(Self::SEEN)).child(seen))
            })
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// A way straight to something: the place itself, a part of it, or where else
/// it speaks.
#[derive(Clone, IntoElement)]
pub struct Way {
    pub name: SharedString,
    /// What it costs there, or another short word on it.
    pub note: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// The one most people want.
    pub main: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Way {
    pub const HEIGHT: f32 = 28.;
    const IN: f32 = 12.;

    pub fn width(&self, cx: &App) -> f32 {
        let lead = self.icon.as_ref().map_or(0., |_| SIGN + NEAR);
        let note = match self.note.is_empty() {
            true => 0.,
            false => width(&self.note, text::label(), cx) + 6.,
        };
        width(&self.name, text::label(), cx) + note + lead + 2. * Self::IN + 1.
    }
}

impl RenderOnce for Way {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.at(Self::HEIGHT / 2.);
        let ink = if self.main {
            look.ink.on_ink
        } else {
            look.ink.primary
        };
        let ground = match (self.main, self.shelf.over) {
            (true, true) => look.ink.primary.opacity(0.88),
            (true, false) => look.ink.primary,
            (false, true) => look.fill.slip,
            (false, false) => look.fill.quiet,
        };
        div()
            .relative()
            .size_full()
            .rounded(corner)
            .bg(ground)
            .flex()
            .items_center()
            .justify_center()
            .gap(s.of(space::s6()))
            .children(
                self.icon
                    .map(|icon| gpui::img(icon).flex_none().size(s.at(SIGN))),
            )
            .child(say(self.name, text::label(), 1, ink, s))
            .when(!self.note.is_empty(), |el| {
                let ink = match self.main {
                    true => look.ink.on_ink.opacity(0.64),
                    false => look.ink.tertiary,
                };
                el.child(say(self.note, text::label(), 1, ink, s).flex_none())
            })
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
