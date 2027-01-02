//! The parts of a form: a thing told large, and the short rows, tiles and
//! pages that go out from it. Each fills the place it is given, and says how
//! high that has to be.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, relative, App, Div, Hsla,
    IntoElement, ParentElement, PathBuilder, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use super::sheet::{ground, width, PAD};
use super::{
    fit, fit_line, fit_told, high, lifted, lines, say, site_mark, Pane, Scale, Shelf, Still,
};
use crate::material::{edge_layer, focus_ring, Lit as _, Reach, Relief};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, text, ActiveLook, Depth, Look, Step};

/// How large a mark is beside a name in a line.
const SIGN: f32 = 18.;
const AFTER_SIGN: f32 = 10.;

/// How loud something is said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Loud {
    #[default]
    Primary,
    Secondary,
    Tertiary,
}

impl Loud {
    fn ink(self, look: &Look) -> Hsla {
        match self {
            Self::Primary => look.ink.primary,
            Self::Secondary => look.ink.secondary,
            Self::Tertiary => look.ink.tertiary,
        }
    }
}

/// Words that are only read.
#[derive(Clone, IntoElement)]
pub struct Words {
    pub words: SharedString,
    pub step: Step,
    pub most: usize,
    pub loud: Loud,
    /// It may end with a sentence.
    pub told: bool,
    pub wide: f32,
    pub scale: Scale,
}

impl Words {
    /// Where its first line ends, and the middle of that.
    pub fn end(&self, cx: &App) -> (f32, f32) {
        let words = self.fitted(cx);
        let first = words.lines().next().unwrap_or_default();
        let end = width(first, self.step, cx).min(self.wide);
        (end, f32::from(self.step.line) / 2.)
    }
    /// The same as it is set: with the end of each of its lines.
    pub fn fitted(&self, cx: &App) -> SharedString {
        match self.told {
            true => fit_told(&self.words, self.step, self.wide, self.most, cx),
            false => fit(&self.words, self.step, self.wide, self.most, cx),
        }
    }
    pub fn height(&self, cx: &App) -> f32 {
        let words = self.fitted(cx);
        high(
            self.step,
            lines(&words, self.step, self.wide, self.most, cx),
        )
    }
}

impl RenderOnce for Words {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let words = self.fitted(cx);
        say(
            words,
            self.step,
            self.most,
            self.loud.ink(&look),
            self.scale,
        )
    }
}

/// The mark a thing goes by, as large as its name.
#[derive(Clone)]
pub enum Crest {
    /// How far it has come in.
    Whole(Arc<RenderImage>, f32),
    /// One that was made for a line of text lies on a tile: larger it would
    /// only be blurred.
    Small(Arc<RenderImage>),
    /// Its place, as long as it is on its way.
    Coming,
}

impl Crest {
    fn draw(self, side: f32, look: &Look, scale: Scale) -> Div {
        let at = scale.at(side);
        let corner = at * 0.24;
        let place = div().flex_none().size(at).rounded(corner);
        match self {
            Self::Whole(image, seen) => {
                // One that is higher than wide keeps its shape.
                let real = image.size(0).map(|side| side.0.max(1) as f32);
                let most = real.width.max(real.height);
                let mark = gpui::img(image)
                    .w(at * (real.width / most))
                    .h(at * (real.height / most))
                    .rounded(corner)
                    .opacity(seen);
                place.flex().items_center().justify_center().child(mark)
            }
            Self::Small(image) => place
                .flex()
                .items_center()
                .justify_center()
                .bg(look.fill.card)
                .lit(corner, look.edge(Relief::Raised, Reach::Control))
                .child(site_mark(Some(image), side / 2., look, scale)),
            Self::Coming => place,
        }
    }
}

/// The name of a thing, with its mark before it.
#[derive(Clone, IntoElement)]
pub struct Named {
    pub name: SharedString,
    pub crest: Option<Crest>,
    pub tight: bool,
    pub wide: f32,
    pub scale: Scale,
}

impl Named {
    const GAP: f32 = 14.;
    const LINES: usize = 2;

    fn crest_side(&self) -> f32 {
        match self.tight {
            true => 44.,
            false => 64.,
        }
    }

    /// One line is said as loud as there is. A longer name is said a step
    /// lower, so that it does not fill the place of everything else.
    fn step(&self, cx: &App) -> (Step, f32) {
        let own = self
            .crest
            .as_ref()
            .map_or(0., |_| self.crest_side() + Self::GAP);
        let room = self.wide - own;
        let steps = match self.tight {
            true => [text::display(), text::large()],
            false => [text::grand(), text::display()],
        };
        let fits = |step: &Step| width(&self.name, *step, cx) <= room;
        let step = steps.iter().copied().find(fits);
        (step.unwrap_or(steps[1]), room)
    }

    /// As it is set: with the end of each of its lines.
    pub fn set(&self, cx: &App) -> SharedString {
        let (step, room) = self.step(cx);
        fit(&self.name, step, room, Self::LINES, cx)
    }

    pub fn height(&self, cx: &App) -> f32 {
        let (step, room) = self.step(cx);
        let name = high(step, lines(&self.name, step, room, Self::LINES, cx));
        match self.crest {
            Some(_) => name.max(self.crest_side()),
            None => name,
        }
    }

    /// Where its first line ends, and the middle of that.
    pub fn end(&self, cx: &App) -> (f32, f32) {
        let (step, room) = self.step(cx);
        let own = self.wide - room;
        let name = self.set(cx);
        let line = name.lines().next().unwrap_or_default();
        let end = width(line, step, cx).min(room);
        let middle = match name.contains('\n') {
            false => self.height(cx) / 2.,
            true => f32::from(step.line) / 2.,
        };
        (own + end, middle)
    }
}

impl RenderOnce for Named {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (step, _) = self.step(cx);
        let name = self.set(cx);
        let side = self.crest_side();
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(s.at(Self::GAP))
            .children(self.crest.map(|crest| crest.draw(side, &look, s)))
            .child(say(name, step, Self::LINES, look.ink.primary, s))
    }
}

/// One of the two things that are done with it at once.
#[derive(Clone, IntoElement)]
pub struct Press {
    pub words: SharedString,
    pub sign: Option<Sign>,
    pub main: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Press {
    pub const HEIGHT: f32 = 40.;
    const IN: f32 = 18.;
    const SIGN: f32 = 16.;
    const GAP: f32 = 8.;

    pub fn width(&self, cx: &App) -> f32 {
        let sign = self.sign.map_or(0., |_| Self::SIGN + Self::GAP - 2.);
        (width(&self.words, text::named(), cx) + 2. * Self::IN + sign).ceil() + 1.
    }
}

/// What opens the rest of a table, in the middle under its rows.
#[derive(Clone, IntoElement)]
pub struct Fold {
    pub words: SharedString,
    pub open: bool,
    pub shelf: Shelf,
    pub wide: f32,
    pub scale: Scale,
}

impl Fold {
    pub const HEIGHT: f32 = 44.;
}

impl RenderOnce for Fold {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let ink = match self.shelf.over || self.shelf.focused {
            true => look.ink.primary,
            false => look.ink.tertiary,
        };
        let sign = if self.open { Sign::Up } else { Sign::Down };
        let words = div().step(s.step(text::body())).text_color(ink);
        // The line goes as far as those of the table over it.
        let line = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(s.at(4.))
            .border_t(crate::tokens::line::edge())
            .border_color(look.guide)
            .child(words.child(self.words))
            .child(Glyph::new(sign).size(s.at(16.)).color(ink));
        // Its words alone answer to being pointed at.
        let shelf = Shelf {
            over: false,
            open: false,
            ..self.shelf
        };
        ground(shelf, &look, s)
            .w(s.at(self.wide))
            .h(s.at(Self::HEIGHT))
            .px(s.at(PAD))
            .child(line)
    }
}

impl RenderOnce for Press {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let round = s.at(Self::HEIGHT / 2.);
        let over = self.shelf.over || self.shelf.open;
        let ink = match self.main {
            true => look.ink.on_ink,
            false => look.ink.primary,
        };
        let m = look.main;
        let (top, bottom) = match over {
            true => (m.hover_top, m.hover_bottom),
            false => (m.top, m.bottom),
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(s.at(Self::GAP))
            .rounded(round)
            .shadow(look.shadow(Depth::Control))
            .map(|el| match self.main {
                true => el.bg(linear_gradient(
                    180.,
                    linear_color_stop(top, 0.),
                    linear_color_stop(bottom, 1.),
                )),
                false if over => el.bg(look.fill.hover),
                false => el.bg(look.fill.rest),
            })
            .children(
                self.sign
                    .map(|sign| Glyph::new(sign).size(s.at(Self::SIGN)).color(ink)),
            )
            .child(say(self.words, text::named(), 1, ink, s))
            .when(!self.main, |el| {
                el.child(edge_layer(round, look.edge(Relief::Raised, Reach::Control)))
            })
            .when(self.shelf.focused, |el| el.child(focus_ring(round, &look)))
    }
}

/// Where else it speaks for itself: only the mark of that place.
#[derive(Clone, IntoElement)]
pub struct Social {
    pub name: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Social {
    /// All of it can be pressed, and only its mark is seen.
    pub const SIDE: f32 = 36.;
    const MARK: f32 = 20.;
}

impl RenderOnce for Social {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        ground(self.shelf, &look, s)
            .flex()
            .items_center()
            .justify_center()
            .child(site_mark(self.icon, Self::MARK, &look, s))
    }
}

/// How good it is, and who says so, with the mark of that place.
#[derive(Clone, IntoElement)]
pub struct Rate {
    pub value: SharedString,
    pub who: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Rate {
    pub const HEIGHT: f32 = 48.;
    const MARK: f32 = 28.;

    pub fn width(&self, cx: &App) -> f32 {
        let figures = |c: char| if c.is_ascii_digit() { '0' } else { c };
        let value: String = self.value.chars().map(figures).collect();
        let value = width(&value, text::typed(), cx) * 1.06 + 2.;
        let own = self.icon.as_ref().map_or(0., |_| Self::MARK + AFTER_SIGN);
        own + value.max(width(&self.who, text::small(), cx)) + 1.
    }
}

impl RenderOnce for Rate {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.shelf.over || self.shelf.focused;
        let behind = div()
            .absolute()
            .left(s.at(-8.))
            .right(s.at(-8.))
            .top_0()
            .bottom_0();
        let step = Step {
            weight: text::title().weight,
            ..text::typed()
        };
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .gap(s.at(AFTER_SIGN))
            .when(near, |el| {
                el.child(behind.child(ground(self.shelf, &look, s)))
            })
            .children(
                self.icon
                    .map(|icon| site_mark(Some(icon), Self::MARK, &look, s)),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(say(self.value, step, 1, look.ink.primary, s).figures())
                    .child(say(self.who, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

/// What a branch is called. Where there is more of it, it leads there.
#[derive(Clone, IntoElement)]
pub struct Limb {
    pub name: SharedString,
    pub grows: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Limb {
    /// How far the place that can be pressed reaches past its words.
    pub const AROUND: (f32, f32) = (8., 4.);
    pub fn width(&self, cx: &App) -> f32 {
        let step = Step {
            weight: text::label().weight,
            ..text::small()
        };
        width(&self.name, step, cx) + if self.grows { 18. } else { 2. }
    }
}

impl RenderOnce for Limb {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.shelf.over || self.shelf.focused;
        let ink = match near && self.grows {
            true => look.ink.primary,
            false => look.ink.tertiary,
        };
        let row = div().size_full().flex().items_center().gap(s.at(3.)).child(
            say(self.name, text::small(), 1, ink, s)
                .font_weight(gpui::FontWeight(text::label().weight)),
        );
        if !self.grows {
            return row.into_any_element();
        }
        ground(self.shelf, &look, s)
            .px(s.at(Self::AROUND.0))
            .child(row.child(Glyph::new(Sign::Next).size(s.at(12.)).color(ink)))
            .into_any_element()
    }
}

/// A part of its place, on a branch of its own.
#[derive(Clone, IntoElement)]
pub struct Part {
    pub name: SharedString,
    pub note: SharedString,
    pub sign: Sign,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Part {
    pub const HEIGHT: f32 = 34.;
    /// From where its branch turns off to its sign.
    pub const STEM: f32 = 22.;
}

impl RenderOnce for Part {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.shelf.over || self.shelf.focused;
        let room = self.wide - SIGN - AFTER_SIGN;
        let name = fit(&self.name, text::label(), room, 1, cx);
        let left = room - width(&name, text::label(), cx) - AFTER_SIGN;
        let note = match self.note.is_empty() || left < 60. {
            true => SharedString::default(),
            false => fit(&self.note, text::small(), left, 1, cx),
        };
        ground(self.shelf, &look, s)
            .flex()
            .items_center()
            .px(s.at(PAD))
            .child(div().flex_none().w(s.at(SIGN + AFTER_SIGN)).child(
                Glyph::new(self.sign).size(s.at(16.)).color(match near {
                    true => look.ink.primary,
                    false => look.ink.secondary,
                }),
            ))
            .child(say(name, text::label(), 1, look.ink.primary, s))
            .when(!note.is_empty(), |el| {
                el.child(say(note, text::small(), 1, look.ink.tertiary, s).ml(s.at(AFTER_SIGN)))
            })
    }
}

/// A place it can be had from: whose it is, and what it costs there.
#[derive(Clone, IntoElement)]
pub struct Tile {
    pub name: SharedString,
    pub note: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    pub picture: Still,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Tile {
    pub const HEIGHT: f32 = 62.;
    const IN: f32 = 14.;
    const MARK: f32 = 30.;
    const SEEN: f32 = 42.;
}

impl RenderOnce for Tile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let (side, has_picture) = match self.picture.is_none() {
            true => (Self::MARK, false),
            false => (Self::SEEN, true),
        };
        let has_mark = has_picture || self.icon.is_some();
        let own = if has_mark { side + 12. } else { 0. };
        let room = self.wide - 2. * Self::IN - own;
        let mark = match has_picture {
            true => div()
                .flex_none()
                .size(s.at(side))
                .child(Pane {
                    still: self.picture,
                    corner: radius::row(),
                    scale: s,
                })
                .into_any_element(),
            false => site_mark(self.icon, side, &look, s).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(s.at(12.))
            .px(s.at(Self::IN))
            .bg(look.fill.card)
            .when(self.shelf.over, |el| el.bg(look.fill.quiet_hover))
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .when(has_mark, |el| el.child(mark))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(say(
                        fit(&self.name, text::label(), room, 1, cx),
                        text::label(),
                        1,
                        look.ink.primary,
                        s,
                    ))
                    .when(!self.note.is_empty(), |el| {
                        let note = fit(&self.note, text::small(), room, 1, cx);
                        el.child(say(note, text::small(), 1, look.ink.secondary, s).figures())
                    }),
            )
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

impl Tile {
    /// Seen large, with what it is under it.
    pub fn shown(self) -> Goods {
        Goods(self)
    }
}

/// Something that is sold, as it is seen in a shop.
#[derive(Clone, IntoElement)]
pub struct Goods(Tile);

impl Goods {
    /// Around its picture, and around its words.
    const EDGE: f32 = 6.;
    const IN: f32 = 12.;
    const UNDER: f32 = 9.;

    const SHAPE: f32 = 0.74;

    /// How much room its words have.
    pub fn room(wide: f32) -> f32 {
        wide - 2. * Self::IN
    }

    fn seen(wide: f32) -> f32 {
        ((wide - 2. * Self::EDGE) * Self::SHAPE).round()
    }

    /// How high one is over how wide, and what is added to that.
    pub fn shape() -> (f32, f32) {
        (
            Self::SHAPE,
            Self::height(2. * Self::EDGE) - 2. * Self::EDGE * Self::SHAPE,
        )
    }

    pub fn height(wide: f32) -> f32 {
        let words = f32::from(text::label().line) + f32::from(text::small().line);
        Self::EDGE + Self::seen(wide) + Self::UNDER + words + Self::IN
    }
}

impl RenderOnce for Goods {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Tile {
            name,
            note,
            picture,
            wide,
            shelf,
            scale: s,
            ..
        } = self.0;
        let corner = s.of(radius::card());
        let room = Self::room(wide);
        let line = |words: &SharedString, step, ink| {
            let words = fit(words, step, room, 1, cx);
            say(words, step, 1, ink, s).mx(s.at(Self::IN))
        };
        let name = line(&name, text::label(), look.ink.primary).mt(s.at(Self::UNDER));
        let note = line(&note, text::small(), look.ink.secondary).figures();
        let picture = Pane {
            still: picture,
            corner: radius::card() - px(Self::EDGE),
            scale: s,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(look.fill.card)
            .when(shelf.over, |el| el.bg(look.fill.quiet_hover))
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(
                div()
                    .flex_none()
                    .m(s.at(Self::EDGE))
                    .mb_0()
                    .h(s.at(Self::seen(wide)))
                    .child(picture.whole()),
            )
            .child(name)
            .child(note)
            .when(shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// A page in two short lines: what it is called, and whose it is since when.
#[derive(Clone, IntoElement)]
pub struct Line {
    pub title: SharedString,
    /// Whose it is and when, as far as there is room.
    pub by: Vec<SharedString>,
    /// A few of its own words, in at most so many lines. Whose it is then
    /// stands at the end of its title.
    pub said: SharedString,
    pub says: usize,
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    pub sign: Option<Sign>,
    /// What stands at its end, such as a price.
    pub end: SharedString,
    pub picture: Still,
    /// Of a longer title as much is said as so many lines hold.
    pub most: usize,
    /// It tells whose it is under its title, with the mark there.
    pub story: bool,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Line {
    const ROOM: f32 = 6.;
    const SEEN: (f32, f32) = (76., 50.);
    /// The least of one that shows a picture.
    const PICTURED: f32 = Self::SEEN.1 + 2. * Self::ROOM;
    /// How much of a line whose it is may take from what is said there.
    const WHOSE: f32 = 0.5;
    const BETWEEN: f32 = 10.;

    fn room(&self, cx: &App) -> f32 {
        let end = match self.end.is_empty() {
            true => 0.,
            false => width(&self.end, text::label(), cx) + 12.,
        };
        let seen = match self.picture.is_none() {
            true => 0.,
            false => Self::SEEN.0 + 14.,
        };
        let mark = match self.story {
            true => 0.,
            false => SIGN + AFTER_SIGN,
        };
        self.wide - mark - end - seen
    }

    /// Whose it is, where what is said there goes on beside it, and the room
    /// that leaves for it.
    fn whose(&self, room: f32, cx: &App) -> Option<(SharedString, f32)> {
        if self.said.is_empty() || self.by.is_empty() || self.story || self.says > 1 {
            return None;
        }
        let by: Vec<&str> = self.by.iter().map(AsRef::as_ref).collect();
        let by = fit_line(&by, text::small(), room * Self::WHOSE, cx);
        let left = room - width(&by, text::small(), cx) - Self::BETWEEN;
        Some((by, left))
    }

    pub fn height(&self, cx: &App) -> f32 {
        let room = self.room(cx);
        let title = fit(&self.title, text::label(), room, self.most, cx);
        let title = lines(&title, text::label(), room, self.most, cx);
        let by = usize::from(!self.by.is_empty());
        let said = match self.said.is_empty() || self.whose(room, cx).is_some() {
            true => 0,
            false => {
                let said = fit(&self.said, text::small(), room, self.says, cx);
                lines(&said, text::small(), room, self.says, cx)
            }
        };
        let words = high(text::label(), title) + high(text::small(), by + said) + 2. * Self::ROOM;
        match self.picture.is_none() {
            true => words,
            false => words.max(Self::PICTURED),
        }
    }
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let room = self.room(cx);
        let title = fit(&self.title, text::label(), room, self.most, cx);
        let whose = self.whose(room, cx);
        let left = whose.as_ref().map_or(room, |(_, left)| *left);
        let said = match self.said.is_empty() {
            true => SharedString::default(),
            false => fit(&self.said, text::small(), left, self.says, cx),
        };
        let by: Vec<&str> = match &whose {
            None => self.by.iter().map(AsRef::as_ref).collect(),
            Some(_) => Vec::new(),
        };
        let own = self.icon.clone().filter(|_| self.story);
        let own = own.map(|icon| site_mark(Some(icon), Seen::MARK, &look, s));
        let by = match own.is_some() {
            true => fit_line(&by, text::small(), room - Seen::MARK - 6., cx),
            false => fit_line(&by, text::small(), room, cx),
        };
        let mark = match self.sign {
            _ if self.story => None,
            Some(sign) => {
                let sign = Glyph::new(sign).size(s.at(SIGN));
                Some(sign.color(look.ink.secondary).into_any_element())
            }
            None => Some(site_mark(self.icon.clone(), SIGN, &look, s).into_any_element()),
        };
        let has_picture = !self.picture.is_none();
        ground(self.shelf, &look, s)
            .flex()
            .items_center()
            .gap(s.at(AFTER_SIGN))
            .px(s.at(PAD))
            .children(mark.map(|mark| {
                let mark = div().flex_none().h_full().child(mark);
                mark.pt(s.at(Self::ROOM))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(say(title, text::label(), self.most, look.ink.primary, s))
                    .map(|el| {
                        let Some((by, _)) = whose else {
                            return el.when(!said.is_empty(), |el| {
                                let ink = look.ink.secondary;
                                el.child(say(said, text::small(), self.says, ink, s))
                            });
                        };
                        let by = say(by, text::small(), 1, look.ink.secondary, s).flex_none();
                        let said = say(said, text::small(), 1, look.ink.tertiary, s);
                        let line = div().flex().items_baseline().gap(s.at(Self::BETWEEN));
                        el.child(line.child(by).child(said.flex_1().min_w_0()))
                    })
                    .when(!by.is_empty(), |el| {
                        let by = say(by, text::small(), 1, look.ink.tertiary, s);
                        let line = div().flex().items_center().gap(s.at(6.));
                        el.child(line.children(own).child(by))
                    }),
            )
            .when(!self.end.is_empty(), |el| {
                el.child(
                    say(self.end, text::label(), 1, look.ink.primary, s)
                        .flex_none()
                        .figures(),
                )
            })
            .when(has_picture, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(s.at(Self::SEEN.0))
                        .h(s.at(Self::SEEN.1))
                        .child(Pane {
                            still: self.picture,
                            corner: radius::row(),
                            scale: s,
                        }),
                )
            })
    }
}

/// What somebody wrote, in their own words.
#[derive(Clone, IntoElement)]
pub struct Quote {
    pub words: SharedString,
    pub by: Vec<SharedString>,
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Quote {
    const ROOM: f32 = 8.;
    const LINES: usize = 3;
    const UNDER: f32 = 8.;
    const MARK: f32 = 16.;

    fn step() -> Step {
        Step {
            weight: text::label().weight,
            ..text::lead()
        }
    }

    pub fn height(&self, cx: &App) -> f32 {
        let words = high(
            Self::step(),
            lines(&self.words, Self::step(), self.wide, Self::LINES, cx),
        );
        words + Self::UNDER + high(text::small(), 1) + 2. * Self::ROOM
    }
}

impl RenderOnce for Quote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let by: Vec<&str> = self.by.iter().map(AsRef::as_ref).collect();
        let by = fit_line(&by, text::small(), self.wide - Self::MARK - 8., cx);
        ground(self.shelf, &look, s)
            .px(s.at(PAD))
            .py(s.at(Self::ROOM))
            .flex()
            .flex_col()
            .child(say(
                self.words,
                Self::step(),
                Self::LINES,
                look.ink.primary,
                s,
            ))
            .child(
                div()
                    .mt(s.at(Self::UNDER))
                    .flex()
                    .items_center()
                    .gap(s.at(8.))
                    .child(site_mark(self.icon, Self::MARK, &look, s))
                    .child(say(by, text::small(), 1, look.ink.secondary, s)),
            )
    }
}

/// Somebody or something that is looked for by its name.
#[derive(Clone, IntoElement)]
pub struct Chip {
    pub name: SharedString,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Chip {
    pub const HEIGHT: f32 = 32.;
    pub fn width(&self, cx: &App) -> f32 {
        (width(&self.name, text::label(), cx) + 28.).ceil()
    }
}

impl RenderOnce for Chip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let round = s.at(Self::HEIGHT / 2.);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(match self.shelf.over {
                true => look.fill.quiet_hover,
                false => look.fill.card,
            })
            .lit(round, look.edge(Relief::Raised, Reach::Control))
            .child(say(self.name, text::label(), 1, look.ink.primary, s))
            .when(self.shelf.focused, |el| el.child(focus_ring(round, &look)))
    }
}

/// A page that is read here before it is opened: what it is called, whose it
/// A part of what a page says, in our own type.
#[derive(Clone, Debug, PartialEq)]
pub enum Passage {
    /// What the next parts are about.
    Head(SharedString),
    Words(SharedString),
    /// Several short ones, each on a line of its own.
    Points(Vec<SharedString>),
    Code(Vec<SharedString>),
}

impl Passage {
    /// Under each of them.
    const AFTER: f32 = 12.;
    const POINT: f32 = 16.;
    /// Around code.
    const PAD: f32 = 12.;
    const CODE: usize = 12;
    /// More air over a name than under it.
    const OVER: f32 = 6.;
    const LONG: usize = 4;

    fn height(&self, step: Step, wide: f32, cx: &App) -> f32 {
        match self {
            Self::Head(words) => {
                Self::OVER + high(text::label(), lines(words, text::label(), wide, 2, cx))
            }
            Self::Words(words) => high(step, lines(words, step, wide, 40, cx)),
            Self::Points(all) => {
                let one = |w: &SharedString| lines(w, step, wide - Self::POINT, Self::LONG, cx);
                high(step, all.iter().map(one).sum())
            }
            Self::Code(all) => high(text::small(), all.len().min(Self::CODE)) + 2. * Self::PAD,
        }
    }

    /// As much of it as has room: whole lines, and words that end where a
    /// sentence does. The first one is always there.
    fn fitted(
        &self,
        step: Step,
        wide: f32,
        left: f32,
        first: bool,
        cx: &App,
    ) -> Option<(Self, f32)> {
        let most = (left / f32::from(step.line)).floor().max(0.) as usize;
        match self {
            // A name stands with some of what it is about, or not at all.
            Self::Head(words) => {
                let takes =
                    Self::OVER + high(text::label(), lines(words, text::label(), wide, 2, cx));
                (left > takes + high(step, 3)).then(|| {
                    let words = fit(words, text::label(), wide, 2, cx);
                    (Self::Head(words), takes)
                })
            }
            Self::Words(words) => {
                if most < 2 && !first || most == 0 {
                    return None;
                }
                let told = fit_told(words, step, wide, most, cx);
                let takes = high(step, lines(&told, step, wide, most, cx));
                Some((Self::Words(told), takes))
            }
            Self::Points(all) => {
                let mut room = most;
                let mut out = Vec::new();
                for one in all {
                    let takes = lines(one, step, wide - Self::POINT, Self::LONG, cx);
                    if takes > room {
                        break;
                    }
                    room -= takes;
                    out.push(fit(one, step, wide - Self::POINT, Self::LONG, cx));
                }
                (!out.is_empty()).then(|| (Self::Points(out), high(step, most - room)))
            }
            Self::Code(all) => {
                let own = text::small();
                let room = left - 2. * Self::PAD;
                let most = (room / f32::from(own.line)).floor().max(0.) as usize;
                let most = most.min(Self::CODE).min(all.len());
                // Half of a thing to copy is worth nothing.
                (most == all.len() || most > 4).then(|| {
                    (
                        Self::Code(all[..most].to_vec()),
                        high(own, most) + 2. * Self::PAD,
                    )
                })
            }
        }
    }

    fn shown(self, step: Step, look: &Look, s: Scale) -> Div {
        let ink = look.ink.secondary;
        match self {
            Self::Head(words) => {
                say(words, text::label(), 2, look.ink.primary, s).pt(s.at(Self::OVER))
            }
            Self::Words(words) => say(words, step, 40, ink, s),
            Self::Points(all) => div().flex().flex_col().children(all.into_iter().map(|one| {
                let dot = div()
                    .flex_none()
                    .mt(s.of(step.line) * 0.5 - s.at(2.))
                    .size(s.at(4.))
                    .rounded_full()
                    .bg(look.ink.tertiary);
                div()
                    .flex()
                    .items_start()
                    .gap(s.at(Self::POINT - 4.))
                    .child(dot)
                    .child(say(one, step, Self::LONG, ink, s).flex_1())
            })),
            Self::Code(all) => div()
                .w_full()
                .overflow_hidden()
                .p(s.at(Self::PAD))
                .rounded(s.of(radius::groove()))
                .bg(look.fill.quiet)
                .children(all.into_iter().map(|one| {
                    say(one, text::small(), 1, look.ink.primary, s)
                        .font_family(crate::look::text::mono())
                        .min_h(s.of(text::small().line))
                })),
        }
    }
}

/// is and since when, its picture, and its first lines in our type.
#[derive(Clone, IntoElement)]
pub struct SetPage {
    pub title: SharedString,
    pub site: SharedString,
    /// Who wrote it and when.
    pub by: Vec<SharedString>,
    pub icon: Option<Arc<RenderImage>>,
    /// Its picture, and how wide that is over how high.
    pub picture: Still,
    pub shape: f32,
    /// One that is only good for a small place beside its name.
    pub aside: Still,
    /// What decides between it and the next: what it costs, how good it is.
    pub figure: SharedString,
    /// A few facts, where it is more than something to read.
    pub facts: SharedString,
    pub words: Vec<Passage>,
    /// How far they have come in.
    pub came: f32,
    pub wide: f32,
    pub high: f32,
    pub tight: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl SetPage {
    pub const CORNER: f32 = 16.;
    const LINES: usize = 3;
    const ASIDE: f32 = 64.;
    /// How long the lines are that stand for its words until they are there.
    const WAITS: [f32; 6] = [1., 0.94, 0.98, 0.62, 0.96, 0.4];

    fn pad(&self) -> f32 {
        if self.tight {
            16.
        } else {
            20.
        }
    }
    fn title_step(&self) -> Step {
        match self.tight {
            true => text::title(),
            false => text::heading(),
        }
    }
    fn words_step(&self) -> Step {
        match self.tight {
            true => text::about(),
            false => text::reading(),
        }
    }
    fn title_wide(&self) -> f32 {
        let wide = self.wide - 2. * self.pad();
        if self.aside.is_none() {
            wide
        } else {
            wide - Self::ASIDE - 14.
        }
    }
    fn over_facts(&self) -> f32 {
        if self.figure.is_empty() {
            12.
        } else {
            4.
        }
    }
    fn seen(&self) -> f32 {
        let wide = self.wide - 2. * self.pad();
        (wide / self.shape.clamp(1.3, 2.4)).round()
    }

    /// How much air there is between its name and its facts, so that these
    /// stand clear of the picture beside the name.
    fn under_aside(&self, cx: &App) -> f32 {
        if self.aside.is_none() || self.facts.is_empty() {
            return 0.;
        }
        let title = lines(
            &self.title,
            self.title_step(),
            self.title_wide(),
            Self::LINES,
            cx,
        );
        let head = high(self.title_step(), title) + 10. + 18.;
        (Self::ASIDE - head).max(0.)
    }

    /// Down to where its words begin, and how high those are in full.
    fn heights(&self, cx: &App) -> (f32, f32) {
        let wide = self.wide - 2. * self.pad();
        let title = self.title_wide();
        let title = lines(&self.title, self.title_step(), title, Self::LINES, cx);
        let mut top = self.pad() + high(self.title_step(), title) + 10. + 18.;
        if !self.figure.is_empty() {
            top += 14. + high(text::large(), 1);
        }
        if !self.facts.is_empty() {
            top += self.over_facts() + high(text::label(), 1);
        }
        if !self.aside.is_none() {
            // The facts are as wide as the page and stand under it.
            top += self.under_aside(cx);
        }
        if !self.picture.is_none() {
            top += 16. + self.seen();
        }
        let step = self.words_step();
        let each = self.words.iter();
        let each = each.map(|part| part.height(step, wide, cx) + Passage::AFTER);
        (top, each.sum::<f32>())
    }

    /// What it needs to say all it has.
    pub fn height(&self, cx: &App) -> f32 {
        let (top, words) = self.heights(cx);
        top + if words > 0. { 14. + words } else { 0. } + self.pad()
    }
}

impl RenderOnce for SetPage {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // Who looked for how something is written sees that before a picture.
        let has_code = self.words.iter().any(|p| matches!(p, Passage::Code(_)));
        if has_code && self.height(cx) > self.high {
            self.picture = Still::None;
        }
        let s = self.scale;
        let corner = s.at(Self::CORNER);
        let (pad, wide) = (self.pad(), self.wide - 2. * self.pad());
        let (top, _) = self.heights(cx);
        let (title_step, step) = (self.title_step(), self.words_step());
        let title_wide = self.title_wide();
        let title = fit(&self.title, title_step, title_wide, Self::LINES, cx);
        let by: Vec<&str> = std::iter::once(&self.site)
            .chain(&self.by)
            .map(AsRef::as_ref)
            .filter(|by| !by.is_empty())
            .collect();
        let by = fit_line(&by, text::small(), title_wide - 26., cx);
        let seen = self.seen();
        let over = self.over_facts() + self.under_aside(cx);
        let mut left = self.high - top - 14. - pad;
        let mut words = Vec::new();
        let is_coming = self.came <= 0.;
        for part in self.words.iter().filter(|_| !is_coming) {
            let Some((part, takes)) = part.fitted(step, wide, left, words.is_empty(), cx) else {
                break;
            };
            left -= takes + Passage::AFTER;
            words.push(part);
        }
        let came = self.came;
        div()
            .size_full()
            .relative()
            .rounded(corner)
            .child(lifted(corner, &look))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .overflow_hidden()
                    .rounded(corner)
                    .when(self.shelf.over, |el| el.bg(look.fill.quiet))
                    .p(s.at(pad))
                    .flex()
                    .flex_col()
                    .when(!self.aside.is_none(), |el| {
                        let side = s.at(Self::ASIDE);
                        el.child(
                            div()
                                .absolute()
                                .top(s.at(pad))
                                .right(s.at(pad))
                                .size(side)
                                .child(
                                    Pane {
                                        still: self.aside,
                                        corner: radius::groove(),
                                        scale: s,
                                    }
                                    .filled(),
                                ),
                        )
                    })
                    .child(
                        say(title, title_step, Self::LINES, look.ink.primary, s)
                            .w(s.at(title_wide)),
                    )
                    .child(
                        div()
                            .mt(s.at(10.))
                            .h(s.at(18.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(s.at(8.))
                            .when(!self.site.is_empty(), |el| {
                                el.child(site_mark(self.icon, 16., &look, s))
                            })
                            .child(say(by, text::small(), 1, look.ink.tertiary, s)),
                    )
                    .when(!self.figure.is_empty(), |el| {
                        el.child(
                            say(self.figure, text::large(), 1, look.ink.primary, s)
                                .mt(s.at(14.))
                                .figures(),
                        )
                    })
                    .when(!self.facts.is_empty(), |el| {
                        let facts = fit(&self.facts, text::label(), wide, 1, cx);
                        el.child(
                            say(facts, text::label(), 1, look.ink.secondary, s)
                                .mt(s.at(over))
                                .figures(),
                        )
                    })
                    .when(!self.picture.is_none(), |el| {
                        el.child(
                            div()
                                .mt(s.at(16.))
                                .w_full()
                                .h(s.at(seen))
                                .flex_none()
                                .child(
                                    Pane {
                                        still: self.picture,
                                        corner: radius::groove(),
                                        scale: s,
                                    }
                                    .filled(),
                                ),
                        )
                    })
                    .when(is_coming, |el| {
                        let line = f32::from(step.line);
                        let most = ((left / line).max(0.) as usize).min(Self::WAITS.len());
                        let bar = |part: &f32| {
                            let bar = div()
                                .h(s.of(step.size) * 0.62)
                                .w(relative(*part))
                                .rounded_full()
                                .bg(look.ink.primary.opacity(0.06));
                            div().h(s.at(line)).flex().items_center().child(bar)
                        };
                        let bars = Self::WAITS[..most].iter().map(bar);
                        el.child(div().mt(s.at(14.)).children(bars))
                    })
                    .children(words.into_iter().enumerate().map(|(i, part)| {
                        let air = if i == 0 { 14. } else { Passage::AFTER };
                        part.shown(step, &look, s).mt(s.at(air)).opacity(came)
                    })),
            )
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// What something costs now, large, with what it did today.
#[derive(Clone, IntoElement)]
pub struct Price {
    pub price: SharedString,
    pub unit: SharedString,
    pub change: SharedString,
    pub up: bool,
    /// When it was that much.
    pub when: SharedString,
    pub scale: Scale,
}

impl Price {
    pub const HEIGHT: f32 = 100.;
}

impl RenderOnce for Price {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let tint = if self.up {
            look.status.good
        } else {
            look.status.bad
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(s.at(10.))
                    .child(say(self.price, text::figure(), 1, look.ink.primary, s).figures())
                    .child(say(self.unit, text::lead(), 1, look.ink.tertiary, s)),
            )
            .child(
                div()
                    .mt(s.at(6.))
                    .flex()
                    .items_baseline()
                    .gap(s.at(10.))
                    .child(say(self.change, text::named(), 1, tint.text, s).figures())
                    .child(say(self.when, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

/// How a day went, as one line with a soft ground under it.
pub fn day_line(heights: Vec<f32>, up: bool, look: &Look, scale: Scale) -> impl IntoElement {
    let ink = match up {
        true => look.status.good.solid,
        false => look.status.bad.solid,
    };
    canvas(
        |_, _, _| (),
        move |place, _, window, _| {
            if heights.len() < 2 {
                return;
            }
            let last = (heights.len() - 1) as f32;
            let at = |(i, h): (usize, &f32)| {
                let x = place.origin.x + place.size.width * (i as f32 / last);
                // The line itself has a width.
                let room = place.size.height - scale.at(6.);
                point(x, place.origin.y + scale.at(3.) + room * (1. - h))
            };
            let points: Vec<_> = heights.iter().enumerate().map(at).collect();
            let mut under = PathBuilder::fill();
            under.move_to(point(points[0].x, place.bottom()));
            points.iter().for_each(|p| under.line_to(*p));
            under.line_to(point(points[points.len() - 1].x, place.bottom()));
            under.close();
            if let Ok(path) = under.build() {
                let fade = linear_gradient(
                    180.,
                    linear_color_stop(ink.opacity(0.16), 0.),
                    linear_color_stop(ink.opacity(0.), 1.),
                );
                window.paint_path(path, fade);
            }
            let mut line = PathBuilder::stroke(line::link().max(px(1.)) * 1.5);
            line.move_to(points[0]);
            points[1..].iter().for_each(|p| line.line_to(*p));
            if let Ok(path) = line.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .size_full()
}

/// Who stands where.
#[derive(Clone, IntoElement)]
pub struct Standings {
    pub columns: Vec<SharedString>,
    pub rows: Vec<Standing>,
    pub wide: f32,
    pub scale: Scale,
}

#[derive(Clone)]
pub struct Standing {
    pub place: SharedString,
    pub name: SharedString,
    pub values: Vec<SharedString>,
    pub own: bool,
}

impl Standings {
    const ROW: f32 = 36.;
    const HEAD: f32 = 26.;
    const PLACE: f32 = 26.;
    const VALUE: f32 = 46.;

    pub fn height(rows: usize) -> f32 {
        Self::HEAD + Self::ROW * rows as f32
    }

    /// How many of its columns stand beside the names.
    fn across(&self) -> usize {
        let room = self.wide - Self::PLACE - 130.;
        self.columns
            .len()
            .min((room / Self::VALUE).max(1.) as usize)
    }
}

impl RenderOnce for Standings {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        // The last ones decide who is first.
        let from = self.columns.len() - self.across();
        let cell = |words: SharedString, step: Step, ink: Hsla| {
            div()
                .flex_none()
                .w(s.at(Self::VALUE))
                .flex()
                .justify_end()
                .child(say(words, step, 1, ink, s).figures())
        };
        let last = self.columns.len().saturating_sub(1);
        let head = div()
            .h(s.at(Self::HEAD))
            .flex()
            .items_start()
            .child(div().flex_1())
            .children(
                self.columns[from..]
                    .iter()
                    .map(|name| cell(name.clone(), text::small(), look.ink.tertiary)),
            );
        let row = |row: Standing| -> Div {
            let step = |strong: bool| match strong {
                true => text::label(),
                false => text::body(),
            };
            div()
                .relative()
                .h(s.at(Self::ROW))
                .flex()
                .items_center()
                .when(row.own, |el| {
                    let behind = div().absolute().top_0().bottom_0();
                    el.child(
                        behind
                            .left(s.at(-PAD))
                            .right(s.at(-PAD))
                            .rounded(s.of(radius::groove()))
                            .bg(look.fill.quiet_on),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .w(s.at(Self::PLACE))
                        .child(say(row.place, text::body(), 1, look.ink.tertiary, s).figures()),
                )
                .child(div().flex_1().min_w_0().child(say(
                    row.name,
                    text::label(),
                    1,
                    look.ink.primary,
                    s,
                )))
                .children(
                    row.values
                        .into_iter()
                        .enumerate()
                        .skip(from)
                        .map(|(i, value)| {
                            let strong = row.own || i == last;
                            let ink = match strong {
                                true => look.ink.primary,
                                false => look.ink.secondary,
                            };
                            cell(value, step(strong), ink)
                        }),
                )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .children(self.rows.into_iter().map(row))
    }
}

/// Something to watch that stands small: its still, and under it one line
/// that begins with the mark of where it is shown.
#[derive(Clone, IntoElement)]
pub struct Seen {
    pub title: SharedString,
    pub length: SharedString,
    pub picture: Still,
    pub icon: Option<Arc<RenderImage>>,
    pub site: SharedString,
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Seen {
    /// The mark of where it is, in the line under its title.
    const MARK: f32 = 14.;
}

impl RenderOnce for Seen {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let title = fit(&self.title, text::small(), self.wide - 22., 1, cx);
        let mark = site_mark(self.icon.clone(), Self::MARK, &look, s);
        let near = self.shelf.over || self.shelf.focused;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                super::watch::Film {
                    picture: self.picture,
                    length: self.length,
                    icon: self.icon,
                    wide: self.wide,
                    near,
                    scale: s,
                }
                .draw(&look),
            )
            .child(
                div()
                    .mt(s.at(6.))
                    .flex()
                    .items_center()
                    .gap(s.at(7.))
                    .child(mark)
                    .child(say(
                        title,
                        text::small(),
                        1,
                        match near {
                            true => look.ink.primary,
                            false => look.ink.secondary,
                        },
                        s,
                    )),
            )
    }
}
