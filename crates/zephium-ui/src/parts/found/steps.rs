//! How something is done: its steps beside each other, each with its picture
//! or in words alone, and one of them by itself, to be read from where the
//! hands are full.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, Div, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::fit::first_sentence;
use super::sheet::{ground, PAD};
use super::{fit_told, high, lines, say, Pane, Scale, Shelf, Still};
use crate::material::{focus_ring, Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, space, text, ActiveLook, Depth, Look, Step};

/// The number of a step, and the words after it.
const NUMBER: f32 = 22.;
const LARGE_NUMBER: f32 = 28.;
const UNDER: f32 = 8.;
const PLAY: f32 = 44.;

/// One step among all of them.
#[derive(Clone, IntoElement)]
pub struct StepCard {
    pub number: usize,
    /// What it is called, where it has a name before its words.
    pub title: SharedString,
    pub words: SharedString,
    /// The place its picture has over the words, which they fill where there is
    /// none. None where words tell all of it.
    pub picture: Option<Still>,
    /// How many lines the words have at most.
    pub most: usize,
    /// Read, and not only looked through.
    pub large: bool,
    pub wide: f32,
    /// How high the words beside it are, where they stand in one row.
    pub row: f32,
    /// How high that place is.
    pub high: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl StepCard {
    const ROOM: f32 = 5.;
    const TILE: f32 = 14.;

    fn step(&self) -> Step {
        match self.large {
            true => text::reading(),
            false => text::body(),
        }
    }

    fn named(&self) -> Step {
        match self.large {
            true => text::title(),
            false => text::label(),
        }
    }

    fn number(&self) -> f32 {
        if self.large {
            LARGE_NUMBER
        } else {
            NUMBER
        }
    }

    /// The words that find room beside its name, and how high both are.
    fn told(&self, cx: &App) -> (SharedString, SharedString, f32) {
        let room = self.wide - self.number();
        let title = fit_told(&self.title, self.named(), room, self.most.min(2), cx);
        let named = lines(&title, self.named(), room, 2, cx);
        let left = self.most.saturating_sub(named);
        let words = match left {
            0 => SharedString::default(),
            _ => fit_told(&self.words, self.step(), room, left, cx),
        };
        let told = lines(&words, self.step(), room, left, cx);
        let tall = high(self.named(), named) + high(self.step(), told);
        (title, words, tall)
    }

    /// How high its words are, and all of it where it is only words.
    pub fn height(&self, cx: &App) -> f32 {
        match &self.picture {
            Some(Still::None) => 0.,
            Some(_) => self.told(cx).2,
            None => self.told(cx).2 + 2. * Self::ROOM,
        }
    }

    /// The same as words alone, for the place of a picture.
    fn filling(mut self) -> Self {
        self.wide -= 2. * Self::TILE;
        let room = self.high - 2. * Self::TILE;
        self.most = (room / high(self.step(), 1)).max(1.) as usize;
        self.row = 0.;
        self
    }
}

impl RenderOnce for StepCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let place = self.high;
        let fills = self.picture.as_ref().is_some_and(Still::is_none);
        let card = if fills { self.filling() } else { self };
        let (title, words, tall) = card.told(cx);
        let (step, named, number) = (card.step(), card.named(), card.number());
        let most = card.most;
        let of = match title.is_empty() {
            true => step,
            false => named,
        };
        let ink = match title.is_empty() {
            true => look.ink.primary,
            false => look.ink.secondary,
        };
        let told = div()
            .flex_none()
            .h(s.at(tall.max(card.row)))
            .flex()
            .child(
                say(card.number.to_string(), of, 1, look.ink.tertiary, s)
                    .flex_none()
                    .w(s.at(number)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .when(!title.is_empty(), |el| {
                        el.child(say(title, named, 2, look.ink.primary, s))
                    })
                    .when(!words.is_empty(), |el| {
                        el.child(say(words, step, most, ink, s))
                    }),
            );
        let Some(still) = card.picture else {
            return ground(card.shelf, &look, s)
                .px(s.at(PAD))
                .py(s.at(Self::ROOM))
                .child(told);
        };
        let corner = s.of(radius::card());
        if fills {
            let over = card.shelf.over;
            let tile = div()
                .relative()
                .w_full()
                .h(s.at(place))
                .p(s.at(Self::TILE))
                .rounded(corner)
                .bg(if over {
                    look.fill.slip
                } else {
                    look.fill.quiet
                })
                .child(told)
                .when(card.shelf.focused, |el| el.child(focus_ring(corner, &look)));
            return div().size_full().child(tile);
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(s.at(UNDER))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .rounded(corner)
                    .child(Pane {
                        still,
                        corner: radius::card(),
                        scale: s,
                    })
                    .when(card.shelf.over, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(corner)
                                .bg(look.fill.quiet),
                        )
                    })
                    .when(card.shelf.focused, |el| el.child(focus_ring(corner, &look))),
            )
            .child(told)
    }
}

/// The film of it. It can be begun here.
#[derive(IntoElement)]
pub struct Film {
    pub still: Still,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl RenderOnce for Film {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let round = s.at(PLAY / 2.);
        let play = div()
            .size(s.at(PLAY))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .child(
                Glyph::new(Sign::Play)
                    .size(s.at(PLAY * 0.42))
                    .color(look.ink.primary),
            )
            .lit(round, look.edge(Relief::Raised, Reach::Control));
        let middle = div().absolute().inset_0().flex();
        div()
            .relative()
            .size_full()
            .rounded(corner)
            .when(self.still.is_none(), |el| el.bg(look.fill.quiet))
            .child(Pane {
                still: self.still,
                corner: radius::card(),
                scale: s,
            })
            .when(self.shelf.over, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(corner)
                        .bg(look.fill.quiet),
                )
            })
            .child(middle.items_center().justify_center().child(play))
            .when(self.shelf.focused, |el| el.child(focus_ring(corner, &look)))
    }
}

/// What to have ready before it begins.
#[derive(Clone, IntoElement)]
pub struct Needs {
    pub name: SharedString,
    pub things: Vec<SharedString>,
    pub wide: f32,
    pub scale: Scale,
}

impl Needs {
    const MOST: usize = 3;
    const GAP: f32 = 7.;
    const HEAD: f32 = 26.;

    /// Short things stand in two columns where one would be half empty.
    fn columns(&self, cx: &App) -> (usize, f32) {
        let half = (self.wide - 24.) / 2.;
        let is_short = |thing: &SharedString| super::width(thing, text::body(), cx) <= half;
        match self.wide >= 380. && self.things.len() > 3 && self.things.iter().all(is_short) {
            true => (2, half),
            false => (1, self.wide),
        }
    }

    pub fn height(&self, cx: &App) -> f32 {
        let (across, wide) = self.columns(cx);
        let tall = |thing: &SharedString| {
            high(
                text::body(),
                lines(thing, text::body(), wide, Self::MOST, cx),
            ) + Self::GAP
        };
        let rows = self.things.len().div_ceil(across);
        let all = self.things.iter().take(rows).map(tall);
        match across {
            1 => Self::HEAD + self.things.iter().map(tall).sum::<f32>() - Self::GAP,
            _ => Self::HEAD + all.sum::<f32>() - Self::GAP,
        }
    }
}

impl RenderOnce for Needs {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (across, wide) = self.columns(cx);
        let rows = self.things.len().div_ceil(across).max(1);
        let column = |things: &[SharedString]| {
            let mut column = div().w(s.at(wide)).flex().flex_col().gap(s.at(Self::GAP));
            for thing in things {
                let told = fit_told(thing, text::body(), wide, Self::MOST, cx);
                column = column.child(say(told, text::body(), Self::MOST, look.ink.primary, s));
            }
            column
        };
        let columns: Vec<Div> = self.things.chunks(rows).map(column).collect();
        div()
            .size_full()
            .child(say(self.name, text::label(), 1, look.ink.tertiary, s).h(s.at(Self::HEAD)))
            .child(div().flex().gap(s.at(24.)).children(columns))
    }
}

/// One of them by itself, in all the room there is: its picture, its words as
/// large as they can be, and what comes then.
#[derive(IntoElement)]
pub struct OneStep {
    /// Where it stands among them: "3 of 7".
    pub count: SharedString,
    pub title: SharedString,
    pub words: SharedString,
    /// What to have ready, each in a line of its own.
    pub things: Vec<SharedString>,
    pub picture: Still,
    /// The next one, with its picture. None after the last.
    pub next: Option<(Still, SharedString)>,
    /// What stands where the next one would.
    pub end: SharedString,
    /// How it goes on, for whoever does not know yet.
    pub hint: SharedString,
    pub wide: f32,
    pub high: f32,
}

/// How large the words may be, for the largest letters there are.
const SIZES: [f32; 9] = [1.4, 1.2, 1., 0.88, 0.78, 0.68, 0.6, 0.54, 0.48];
/// Longer words are read, and heavy letters are for a few of them.
const FEW: usize = 110;
/// More large lines than this are not taken in at a glance, nor are any that
/// are smaller than this.
const GLANCE: usize = 5;
const LARGE: f32 = 1.;
/// How large the words are that stand under others.
const BELOW: f32 = 0.6;
/// Lines longer than this are lost on the way back.
const MEASURE: f32 = 820.;
const COUNT: f32 = 44.;
const THEN: f32 = 72.;
const BESIDE: f32 = 48.;

/// The largest letters, for words that are read and not taken in at once.
fn plain() -> Step {
    Step {
        weight: text::lead().weight,
        ..text::display()
    }
}

/// How large `words` are drawn for all of them to have room on `most` lines.
fn sized(words: &str, step: Step, wide: f32, room: f32, most: usize, cx: &App) -> Scale {
    let fits = |size: &f32| {
        let lines = lines(words, step, wide / size, 64, cx);
        lines <= most && high(step, lines) * size <= room
    };
    let least = SIZES[SIZES.len() - 1];
    Scale(SIZES.into_iter().find(fits).unwrap_or(least))
}

impl OneStep {
    /// The size its picture has in a place this large: whole, and no larger
    /// than it stays sharp.
    fn picture_size(&self, wide: f32, high: f32) -> Option<(f32, f32)> {
        let image = match &self.picture {
            Still::None => return None,
            Still::Coming => return Some((wide, wide.min(high) * 0.75)),
            Still::Ready { image, .. } => image.size(0),
        };
        let (w, h) = (image.width.0.max(1) as f32, image.height.0.max(1) as f32);
        let by = (wide / w).min(high / h).min(1.4);
        Some(((w * by).floor(), (h * by).floor()))
    }

    fn told(&self, wide: f32, room: f32, look: &Look, cx: &App) -> Div {
        let one = Scale(1.);
        let mut told = div().w(px(wide)).flex().flex_col().child(
            say(
                self.count.clone(),
                text::heading(),
                1,
                look.ink.tertiary,
                one,
            )
            .h(px(COUNT)),
        );
        if !self.things.is_empty() {
            let all = self.things.join("\n");
            let columns = if self.things.len() > 6 && wide >= 560. {
                2.
            } else {
                1.
            };
            let each = (wide - BESIDE * (columns - 1.)) / columns;
            let step = match all.len() {
                0..=FEW => text::display(),
                _ => plain(),
            };
            let size = sized(&all, step, each, (room - COUNT) * columns * 0.92, 64, cx);
            let size = Scale(size.0.min(0.68));
            let rows = self.things.len().div_ceil(columns as usize);
            let columns = self.things.chunks(rows.max(1)).map(|things| {
                let mut column = div().w(px(each)).flex().flex_col().gap(space::s12());
                for thing in things {
                    column = column.child(say(thing.clone(), step, 6, look.ink.primary, size));
                }
                column
            });
            return told.child(div().flex().gap(px(BESIDE)).children(columns));
        }
        let mut room = room - COUNT;
        let (first, rest) = self.leading(wide, room, cx);
        let part = if rest.is_empty() { 1. } else { 0.5 };
        let step = text::display();
        let size = sized(&first, step, wide, room * part, GLANCE, cx);
        let tall = high(step, lines(&first, step, wide / size.0, 64, cx)) * size.0;
        told = told.child(say(first, step, 64, look.ink.primary, size));
        if !rest.is_empty() {
            room -= tall + f32::from(space::s16());
            let size = sized(&rest, plain(), wide, room, 64, cx);
            let size = Scale(size.0.min(BELOW));
            let rest = say(rest, plain(), 64, look.ink.secondary, size);
            told = told.child(rest.mt(space::s16()));
        }
        told
    }

    /// What is read from far away, and what stands smaller under it: the name
    /// of the step and its words, or the first sentence of many and the rest.
    fn leading(&self, wide: f32, room: f32, cx: &App) -> (SharedString, SharedString) {
        if !self.title.is_empty() {
            return (self.title.clone(), self.words.clone());
        }
        let size = sized(&self.words, text::display(), wide, room, GLANCE, cx);
        let (first, rest) = first_sentence(&self.words);
        match size.0 >= LARGE || rest.is_empty() {
            true => (self.words.clone(), SharedString::default()),
            false => (first.to_owned().into(), rest.to_owned().into()),
        }
    }

    fn then(&self, wide: f32, look: &Look, cx: &App) -> Div {
        let one = Scale(1.);
        let row = div()
            .flex_none()
            .w(px(wide))
            .h(px(THEN))
            .flex()
            .items_center();
        let Some((still, words)) = &self.next else {
            return row.child(say(
                self.end.clone(),
                text::lead(),
                2,
                look.ink.tertiary,
                one,
            ));
        };
        // As wide as it is, and no wider than most are.
        let shape = match still {
            Still::None => None,
            Still::Coming => Some(4. / 3.),
            Still::Ready { image, .. } => {
                let size = image.size(0);
                let shape = size.width.0.max(1) as f32 / size.height.0.max(1) as f32;
                Some(shape.clamp(0.6, 4. / 3.))
            }
        };
        let picture = shape.map(|shape| (THEN * shape).floor());
        let room = wide - picture.map_or(0., |picture| picture + f32::from(space::s16()));
        let told = fit_told(words, text::lead(), room, 2, cx);
        row.gap(space::s16())
            .children(picture.map(|picture| {
                div().flex_none().w(px(picture)).h_full().child(Pane {
                    still: still.clone(),
                    corner: radius::groove(),
                    scale: one,
                })
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(say("Then", text::label(), 1, look.ink.tertiary, one))
                    .child(say(told, text::lead(), 2, look.ink.secondary, one)),
            )
    }
}

impl RenderOnce for OneStep {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let edge = (self.wide * 0.06).clamp(24., 72.);
        let (wide, tall) = (
            self.wide - 2. * edge,
            self.high - 2. * f32::from(space::s32()),
        );
        // The picture stands over the words in a narrow place, and in a high
        // one if it is wide.
        let is_wide = self.picture_size(100., 100.).is_some_and(|(w, h)| w > h);
        let is_beside = wide >= 620. && (wide > tall || !is_wide);
        let gap = f32::from(space::s32());
        let picture = match is_beside {
            true => self.picture_size(wide * 0.52, tall),
            false => self.picture_size(wide, tall * 0.46),
        };
        let words = match picture {
            Some((w, _)) if is_beside => (wide - w - BESIDE).min(MEASURE),
            _ => wide.min(MEASURE),
        };
        let left = match picture {
            Some((_, h)) if !is_beside => tall - h - gap,
            _ => tall,
        };
        let told = self.told(words, left - THEN - gap, &look, cx);
        let then = self.then(words, &look, cx);
        let least = picture.filter(|_| is_beside).map_or(0., |(_, h)| h);
        let words = div()
            .w(px(words))
            .min_h(px(least))
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(told)
            .child(div().flex_1())
            .child(then);
        let picture = picture.map(|(w, h)| {
            div().flex_none().w(px(w)).h(px(h)).child(Pane {
                still: self.picture,
                corner: radius::card(),
                scale: Scale(1.),
            })
        });
        let row = div().flex().justify_center().map(|el| match is_beside {
            true => el.items_center().gap(px(BESIDE)),
            false => el.flex_col().items_center().gap(px(gap)),
        });
        div()
            .relative()
            .size_full()
            .bg(look.tone.well)
            .flex()
            .items_center()
            .justify_center()
            .child(row.children(picture).child(words))
            .when(!self.hint.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(space::s8())
                        .flex()
                        .justify_center()
                        .child(say(
                            self.hint,
                            text::small(),
                            1,
                            look.ink.tertiary,
                            Scale(1.),
                        )),
                )
            })
    }
}
