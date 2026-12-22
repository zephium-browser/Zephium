//! The parts that say what something is: a film, a program, a place. Each
//! stands alone and says itself where it was read, so an answer of any kind
//! can be put together from them.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::{width, Shelf};
use super::{high, lifted, lines, say, site_mark, Pane, Scale, Still};
use crate::material::focus_ring;
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook};

/// Where something was read.
#[derive(Clone, Default)]
pub struct Whose {
    pub name: SharedString,
    pub icon: Option<Arc<RenderImage>>,
}

const MARK: f32 = 24.;
const AIR: f32 = 10.;

/// One figure that says how good, how much or how new, and who says so.
#[derive(Clone, IntoElement)]
pub struct Mark {
    pub value: SharedString,
    /// What the figure counts, or who gives it.
    pub note: SharedString,
    pub whose: Whose,
    pub scale: Scale,
}

impl Mark {
    pub const HEIGHT: f32 = 36.;

    fn lead(&self) -> f32 {
        if self.whose.icon.is_some() {
            MARK + AIR
        } else {
            0.
        }
    }

    pub fn width(&self, cx: &App) -> f32 {
        // Its digits are all as wide as the widest.
        let figures = |c: char| if c.is_ascii_digit() { '0' } else { c };
        let value = self.value.chars().map(figures).collect::<String>();
        let value = width(&value, text::title(), cx) + 2.;
        value.max(width(&self.note, text::small(), cx)) + self.lead() + 1.
    }
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(s.at(AIR))
            .when(self.whose.icon.is_some(), |el| {
                let mark = site_mark(self.whose.icon.clone(), &self.whose.name, MARK, &look, s);
                el.child(mark)
            })
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(say(self.value, text::title(), 1, look.ink.primary, s).figures())
                    .child(say(self.note, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

/// A page as a thing one can take: what it looks like or what it says, where
/// it is, and its title.
#[derive(Clone, IntoElement)]
pub struct PageCard {
    /// Empty where it says no more than the name of the thing: then the site
    /// is what tells it apart.
    pub title: SharedString,
    pub whose: Whose,
    /// What it says of itself.
    pub words: SharedString,
    pub price: SharedString,
    pub picture: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl PageCard {
    const IN: f32 = 12.;
    const SIGN: f32 = 14.;
    /// The side of its picture. Those that come with a page of results are
    /// not made for more.
    const SEEN: f32 = 56.;

    /// How many lines its title may take.
    fn titled(&self) -> usize {
        match self.words.is_empty() {
            true => 3,
            false => 2,
        }
    }

    /// How many lines of words there may be.
    fn told(&self) -> usize {
        match (self.words.is_empty(), self.title.is_empty()) {
            (true, _) => 0,
            (_, true) => 4,
            (_, false) => 3,
        }
    }

    /// How high what stands beside its picture is, and what is under both.
    fn blocks(&self, wide: f32, cx: &App) -> (f32, f32) {
        let inner = wide - 2. * Self::IN;
        let aside = match self.picture.is_none() {
            true => 0.,
            false => Self::SEEN + Self::IN,
        };
        let told = |wide| lines(&self.words, text::body(), wide, self.told(), cx);
        if self.title.is_empty() {
            let mut top = high(text::label(), 1);
            if self.told() > 0 {
                top += 4. + high(text::body(), told(inner - aside));
            }
            return (top, 0.);
        }
        let title = lines(&self.title, text::label(), inner - aside, self.titled(), cx);
        let top = high(text::small(), 1) + 4. + high(text::label(), title);
        match self.told() {
            0 => (top, 0.),
            _ => (top, 8. + high(text::body(), told(inner))),
        }
    }

    /// In a row where it is this wide.
    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let (mut top, under) = self.blocks(wide, cx);
        if !self.picture.is_none() {
            top = top.max(Self::SEEN);
        }
        2. * Self::IN + top + under
    }
}

impl RenderOnce for PageCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (told, titled) = (self.told(), self.titled());
        let bare = self.title.is_empty();
        let (step, ink) = match bare {
            true => (text::label(), look.ink.primary),
            false => (text::small(), look.ink.secondary),
        };
        let named = say(self.whose.name.clone(), step, 1, ink, s);
        let corner = s.of(radius::card());
        let pictured = !self.picture.is_none();
        let ground = if self.shelf.open || self.shelf.over {
            look.tone.overlay
        } else {
            look.tone.raised
        };
        let mark = site_mark(self.whose.icon, &self.whose.name, Self::SIGN, &look, s);
        let price = (!self.price.is_empty()).then(|| {
            say(self.price, text::label(), 1, look.ink.primary, s)
                .flex_none()
                .figures()
        });
        let site = div()
            .flex()
            .items_center()
            .gap(s.of(space::s6()))
            .child(mark)
            .child(named.flex_1())
            .children(price);
        let words = (told > 0).then(|| say(self.words, text::body(), told, look.ink.secondary, s));
        let (beside, under) = match bare {
            true => (words, None),
            false => (None, words),
        };
        let title = (!bare)
            .then(|| say(self.title, text::label(), titled, look.ink.primary, s).mt(s.at(4.)));
        let top = div()
            .flex()
            .gap(s.at(Self::IN))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(site)
                    .children(title)
                    .children(beside.map(|words| words.mt(s.at(4.)))),
            )
            .when(pictured, |el| {
                let seen = Pane {
                    still: self.picture,
                    corner: radius::row(),
                    scale: s,
                };
                el.child(div().flex_none().size(s.at(Self::SEEN)).child(seen))
            });
        lifted(corner, &look)
            .relative()
            .rounded(corner)
            .overflow_hidden()
            .bg(ground)
            .p(s.at(Self::IN))
            .child(top)
            .children(under.map(|words| words.mt(s.at(8.))))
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
    const SIGN: f32 = 14.;

    pub fn width(&self, cx: &App) -> f32 {
        let lead = self.icon.as_ref().map_or(0., |_| Self::SIGN + 6.);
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
                    .map(|icon| gpui::img(icon).flex_none().size(s.at(Self::SIGN))),
            )
            .child(say(self.name, text::label(), 1, ink, s))
            .when(!self.note.is_empty(), |el| {
                el.child(say(self.note, text::label(), 1, look.ink.tertiary, s).flex_none())
            })
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}
