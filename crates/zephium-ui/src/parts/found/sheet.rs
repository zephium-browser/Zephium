//! What a search found, as one calm page on the canvas: no boxes, one edge
//! for the eye, and a ground only under what is pointed at.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Div, FontWeight, HighlightStyle, IntoElement, ParentElement, RenderImage, RenderOnce,
    SharedString, Styled, StyledText, TextRun, Window,
};

use super::{fit, fit_line, fit_told, high, lines, say, site_mark, Pane, Scale, Still, Whose};
use crate::material::focus_ring;
use crate::parts::{tabular, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Look, Step};

/// What the pointer and the keyboard do with one of these.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shelf {
    pub over: bool,
    /// What it leads to lies open beside it.
    pub open: bool,
    pub focused: bool,
}

/// How far a ground reaches past its words, as the layout has it.
pub(super) const PAD: f32 = 12.;
/// From the mark of a site to the words.
const WORDS: f32 = 36.;
const MARK: f32 = 20.;

/// The ground under a row: nothing, until it is pointed at.
pub(super) fn ground(shelf: Shelf, look: &Look, scale: Scale) -> Div {
    let corner = scale.of(radius::groove());
    div()
        .relative()
        .size_full()
        .rounded(corner)
        .when(shelf.over || shelf.open, |el| el.bg(look.fill.quiet))
        .when(shelf.focused, |el| el.child(focus_ring(corner, look)))
}

/// How wide `words` are in one line.
pub fn width(words: &str, step: Step, cx: &App) -> f32 {
    wide(words, step, step.font(), cx)
}

/// The same with figures that are all as wide as each other.
pub(super) fn width_of_figures(words: &str, step: Step, cx: &App) -> f32 {
    let mut font = step.font();
    font.features = tabular();
    wide(words, step, font, cx)
}

fn wide(words: &str, step: Step, font: gpui::Font, cx: &App) -> f32 {
    let run = TextRun {
        len: words.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = gpui::WindowTextSystem::new(cx.text_system().clone()).shape_line(
        words.to_owned().into(),
        step.size,
        &[run],
        None,
    );
    f32::from(shaped.width()).ceil()
}

/// `front`, and `rest` after it as one text.
fn told_as_one(front: &str, rest: &str) -> String {
    let between = if front.is_empty() || rest.is_empty() {
        ""
    } else {
        "   "
    };
    format!("{front}{between}{rest}")
}

/// `words` with as much of them in the stronger ink as stands before the rest.
fn told(
    front: usize,
    words: SharedString,
    step: Step,
    most: usize,
    look: &Look,
    scale: Scale,
) -> Div {
    let front = front.min(words.len());
    if !scale.reads(step) {
        return say(words, step, most, look.ink.tertiary, scale);
    }
    let strong = HighlightStyle {
        color: Some(look.ink.primary.opacity(0.86)),
        font_weight: Some(FontWeight(text::label().weight)),
        ..HighlightStyle::default()
    };
    div()
        .min_w_0()
        .step(scale.step(step))
        .text_color(look.ink.secondary)
        .lines(most)
        .child(StyledText::new(words).with_highlights([(0..front, strong)]))
}

/// A page, by its title, with where it is and what it says of itself.
#[derive(Clone, IntoElement)]
pub struct PageRow {
    /// The first of them is read before the others, so it is larger.
    pub first: bool,
    pub title: SharedString,
    pub site: SharedString,
    /// A date, or who writes there.
    pub aside: SharedString,
    /// What it costs there, at the end of the title's line.
    pub price: SharedString,
    pub words: SharedString,
    pub icon: Option<Arc<RenderImage>>,
    /// Stands there instead of a mark, for what has no site of its own.
    pub sign: Option<Sign>,
    pub picture: Still,
    /// Others beside it have a picture. It keeps the place, so that their
    /// prices end on one line.
    pub keeps: bool,
    /// It was made for a small place, and is soft in a large one.
    pub slight: bool,
    /// How wide it stands there.
    pub wide: f32,
    /// It stands in a slimmer list than the one it was measured in, and keeps
    /// its height.
    pub slim_from: Option<f32>,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl PageRow {
    const PICTURE: f32 = 64.;
    const FIRST_PICTURE: f32 = 104.;

    fn steps(first: bool) -> (Step, Step, usize) {
        if first {
            (text::heading(), text::reading(), 3)
        } else {
            (text::title(), text::body(), 2)
        }
    }

    /// How wide the place for its picture is.
    fn beside(&self) -> f32 {
        let kept = if self.keeps { Self::PICTURE } else { 0. };
        self.picture().max(kept)
    }

    fn picture(&self) -> f32 {
        match (self.picture.is_none(), self.first) {
            (true, _) => 0.,
            (_, true) if !self.slight => Self::FIRST_PICTURE,
            _ => Self::PICTURE,
        }
    }

    fn front(&self) -> String {
        if self.aside.is_empty() {
            self.site.to_string()
        } else if self.site.is_empty() {
            self.aside.to_string()
        } else {
            format!("{}, {}", self.site, self.aside)
        }
    }

    /// How wide its title and its words are in a list this wide.
    fn widths(&self, wide: f32, cx: &App) -> (f32, f32) {
        let picture = self.beside();
        let beside = if picture > 0. { picture + 16. } else { 0. };
        let wide = wide - WORDS - beside;
        let price = match self.price.is_empty() {
            true => 0.,
            false => width(&self.price, Self::steps(self.first).0, cx) + 16.,
        };
        (wide - price, wide)
    }

    /// Its title, and its words with what stands before them, as far as there
    /// is room for `most` lines of each.
    fn fitted(&self, wide: f32, most: (usize, usize), cx: &App) -> (SharedString, SharedString) {
        let (title, words, _) = Self::steps(self.first);
        let (of_title, of_words) = self.widths(wide, cx);
        let said = SharedString::from(told_as_one(&self.front(), &self.words));
        (
            fit(&self.title, title, of_title, most.0, cx),
            fit_told(&said, words, of_words, most.1, cx),
        )
    }

    /// The lines of its title and of its words, in a list this wide.
    fn lines(&self, wide: f32, cx: &App) -> (usize, usize) {
        let (title, words, most) = Self::steps(self.first);
        let (said, told) = self.fitted(wide, (2, most), cx);
        let (of_title, of_words) = self.widths(wide, cx);
        (
            lines(&said, title, of_title, 2, cx),
            lines(&told, words, of_words, most, cx),
        )
    }

    /// With its room above and below, in a list this wide.
    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let (title, words, _) = Self::steps(self.first);
        let lines = self.lines(wide, cx);
        let all = high(title, lines.0) + 2. + high(words, lines.1);
        all.max(self.picture()) + 2. * self.room()
    }

    fn room(&self) -> f32 {
        if self.first {
            PAD
        } else {
            10.
        }
    }
}

impl RenderOnce for PageRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (title, words, _) = Self::steps(self.first);
        let (of_title, of_words) = match self.slim_from {
            Some(wide) => self.lines(wide, cx),
            None => (2, Self::steps(self.first).2),
        };
        let (picture, beside) = (self.picture(), self.beside());
        let front = self.front();
        let (said, told_) = self.fitted(self.wide, (of_title, of_words), cx);
        let lift = (f32::from(title.line) - MARK) / 2.;
        ground(self.shelf, &look, s)
            .flex()
            .px(s.at(PAD))
            .py(s.at(self.room()))
            .child(
                div()
                    .flex_none()
                    .w(s.at(WORDS))
                    .pt(s.at(lift))
                    .map(|el| match self.sign {
                        Some(sign) => {
                            let ink = look.ink.secondary;
                            el.child(Glyph::new(sign).size(s.at(MARK)).color(ink))
                        }
                        None if self.icon.is_none() && self.site.is_empty() => el,
                        None => el.child(site_mark(self.icon, &self.site, MARK, &look, s)),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.at(2.))
                    .child(
                        div()
                            .flex()
                            .gap(s.at(16.))
                            .child(
                                say(said, title, of_title, look.ink.primary, s)
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .when(!self.price.is_empty(), |el| {
                                let price = say(self.price, title, 1, look.ink.primary, s);
                                el.child(price.flex_none())
                            }),
                    )
                    .child(told(front.len(), told_, words, of_words, &look, s)),
            )
            .when(beside > 0., |el| {
                el.child(
                    div()
                        .flex_none()
                        .ml(s.at(16.))
                        .w(s.at(beside))
                        .h(s.at(picture))
                        .child(Pane {
                            still: self.picture,
                            corner: radius::row(),
                            scale: s,
                        }),
                )
            })
    }
}

/// Something to watch.
#[derive(Clone, IntoElement)]
pub struct ClipRow {
    pub title: SharedString,
    /// Whose it is, how long and since when, as far as there is room.
    pub by: Vec<SharedString>,
    pub picture: Still,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl ClipRow {
    const PICTURE: (f32, f32) = (104., 58.);
    const ROOM: f32 = 8.;

    fn beside(&self) -> f32 {
        if self.picture.is_none() {
            0.
        } else {
            Self::PICTURE.0 + 12.
        }
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let beside = self.beside();
        let title = fit(&self.title, text::label(), wide - beside, 2, cx);
        let title = lines(&title, text::label(), wide - beside, 2, cx);
        let words = high(text::label(), title) + 2. + high(text::small(), 1);
        words.max(if beside > 0. { Self::PICTURE.1 } else { 0. }) + 2. * Self::ROOM
    }
}

impl RenderOnce for ClipRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (w, h) = Self::PICTURE;
        let room = self.wide - self.beside();
        let title = fit(&self.title, text::label(), room, 2, cx);
        let by: Vec<&str> = self.by.iter().map(AsRef::as_ref).collect();
        let by = fit_line(&by, text::small(), room, cx);
        ground(self.shelf, &look, s)
            .flex()
            .gap(s.at(12.))
            .px(s.at(PAD))
            .py(s.at(Self::ROOM))
            .when(!self.picture.is_none(), |el| {
                el.child(div().flex_none().w(s.at(w)).h(s.at(h)).child(Pane {
                    still: self.picture,
                    corner: radius::row(),
                    scale: s,
                }))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(s.at(2.))
                    .child(say(title, text::label(), 2, look.ink.primary, s))
                    .child(say(by, text::small(), 1, look.ink.tertiary, s)),
            )
    }
}

/// A question that can be asked next, or a shop and what it wants.
#[derive(Clone, IntoElement)]
pub struct Short {
    pub words: SharedString,
    pub end: SharedString,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Short {
    const ROOM: f32 = 6.;

    fn end(&self) -> f32 {
        if self.end.is_empty() {
            0.
        } else {
            90.
        }
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let wide = wide - self.end();
        let words = fit(&self.words, text::body(), wide, 2, cx);
        high(text::body(), lines(&words, text::body(), wide, 2, cx)) + 2. * Self::ROOM
    }
}

impl RenderOnce for Short {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let ink = if self.shelf.over || !self.end.is_empty() {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let words = fit(&self.words, text::body(), self.wide - self.end(), 2, cx);
        ground(self.shelf, &look, s)
            .flex()
            .gap(s.of(space::s12()))
            .px(s.at(PAD))
            .py(s.at(Self::ROOM))
            .child(say(words, text::body(), 2, ink, s).flex_1())
            .when(!self.end.is_empty(), |el| {
                el.child(
                    say(self.end, text::label(), 1, look.ink.primary, s)
                        .flex_none()
                        .figures(),
                )
            })
    }
}

/// What stands under the pages: more of them, or the engine's own page.
#[derive(Clone, IntoElement)]
pub struct Foot {
    pub words: SharedString,
    pub sign: Option<Sign>,
    pub mark: Option<Arc<RenderImage>>,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Foot {
    const MARK: f32 = 14.;

    pub fn width(&self, cx: &App) -> f32 {
        let lead = if self.sign.is_some() || self.mark.is_some() {
            Self::MARK + 7.
        } else {
            0.
        };
        width(&self.words, text::label(), cx) + lead + 2. * PAD + 1.
    }
}

impl RenderOnce for Foot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let ink = if self.shelf.over {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        ground(self.shelf, &look, s)
            .flex()
            .items_center()
            .gap(s.at(7.))
            .px(s.at(PAD))
            .children(
                self.sign
                    .map(|sign| Glyph::new(sign).size(s.at(Self::MARK)).color(ink)),
            )
            .children(
                self.mark
                    .map(|mark| gpui::img(mark).flex_none().size(s.at(Self::MARK))),
            )
            .child(say(self.words, text::label(), 1, ink, s))
    }
}

/// The name of a search over what it found, and what is known without
/// opening anything.
#[derive(Clone, IntoElement)]
pub struct Head {
    pub name: SharedString,
    /// The name is of something worth its size: a film, a place, a person.
    pub grand: bool,
    /// The name next to it, which is as large.
    pub next: SharedString,
    /// Its own mark, before its name.
    pub icon: Option<Arc<RenderImage>>,
    /// One line on what it is.
    pub about: SharedString,
    /// A few lines more, for who wants to know.
    pub words: SharedString,
    /// What is answered, and the answer.
    pub said: Option<(SharedString, SharedString)>,
    /// What the answer looks like, before it.
    pub sign: Option<Sign>,
    /// Each meaning of a word.
    pub meanings: Vec<SharedString>,
    /// What it is waiting for, or what went wrong.
    pub state: SharedString,
    pub time: SharedString,
    /// How wide it stands there.
    pub wide: f32,
    /// Pressing the name leads to all that is known of it. Otherwise it folds
    /// that away.
    pub leads: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

/// When it was stands in the margin, like the hours of a diary.
fn margin(time: SharedString, over: f32, line: f32, look: &Look, scale: Scale) -> Div {
    div()
        .absolute()
        .left(-scale.at(MARGIN + over))
        .w(scale.at(MARGIN))
        .top_0()
        .h(scale.at(line))
        .flex()
        .items_center()
        .child(say(time, text::caption(), 1, look.ink.tertiary, scale).figures())
}

/// The room for the hours beside the column.
pub const MARGIN: f32 = 44.;

impl Head {
    /// How far under its name the middle of a big answer is.
    pub fn level(&self, cx: &App) -> f32 {
        let step = self.name_step(cx);
        f32::from(step.line) + 6. + high(text::display(), 1) / 2.
    }

    /// How wide the answer is.
    pub fn answered(&self, cx: &App) -> f32 {
        let sign = self.sign.map_or(0., |_| ITS_SIGN + 12.);
        let said = self.said.as_ref();
        said.map_or(0., |(_, said)| sign + width(said, text::display(), cx))
    }

    /// A name that would be cut is told smaller instead.
    fn name_step(&self, cx: &App) -> Step {
        if !self.grand {
            return text::title();
        }
        let room = self.wide - self.icon.as_ref().map_or(0., |_| ITS_MARK + 14.);
        let fits = |name| lines(name, text::display(), room, 3, cx) < 3;
        if fits(&self.name) && fits(&self.next) {
            text::display()
        } else {
            text::heading()
        }
    }

    /// Its few lines more, as far as there is room for them.
    fn told(&self, wide: f32, cx: &App) -> SharedString {
        let wide = wide.min(LINE);
        fit_told(&self.words, text::reading(), wide, WORDS_OF_IT, cx)
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let step = self.name_step(cx);
        let mut high_ = high(step, lines(&self.name, step, wide, 2, cx));
        if self.said.is_some() {
            high_ += 6. + high(text::display(), 1);
        }
        for meaning in &self.meanings {
            high_ += 10.
                + high(
                    text::reading(),
                    lines(meaning, text::reading(), LINE, 3, cx),
                );
        }
        if !self.about.is_empty() {
            high_ += 4. + high(text::reading(), 1);
        }
        if !self.words.is_empty() {
            let words = self.told(wide, cx);
            let said = lines(&words, text::reading(), wide.min(LINE), WORDS_OF_IT, cx);
            high_ += 10. + high(text::reading(), said);
        }
        if !self.state.is_empty() {
            high_ += 6.
                + high(
                    text::reading(),
                    lines(&self.state, text::reading(), LINE, 2, cx),
                );
        }
        high_
    }
}

/// Prose is read in lines no longer than this.
const LINE: f32 = 660.;
const WORDS_OF_IT: usize = 3;
/// A thing's own mark beside its name.
const ITS_MARK: f32 = 40.;
const ITS_SIGN: f32 = 34.;

impl RenderOnce for Head {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let step = self.name_step(cx);
        let words = self.told(self.wide, cx);
        let line = |words: SharedString, most| {
            say(words, text::reading(), most, look.ink.secondary, s).max_w(s.at(LINE))
        };
        let ink = if self.said.is_some() && !self.shelf.over {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(margin(self.time, PAD, f32::from(step.line), &look, s))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s6()))
                    .children(self.icon.map(|icon| {
                        site_mark(Some(icon), "", ITS_MARK, &look, s).mr(s.of(space::s8()))
                    }))
                    .child(say(self.name, step, 2, ink, s))
                    .when(self.shelf.over || self.shelf.focused, |el| {
                        el.child(
                            Glyph::new(if self.leads { Sign::Next } else { Sign::Up })
                                .size(s.of(size::icon_s()))
                                .color(look.ink.secondary),
                        )
                    }),
            )
            .children(self.said.map(|(asked, said)| {
                let big = |words: SharedString, ink| say(words, text::display(), 1, ink, s);
                div()
                    .mt(s.at(6.))
                    .flex()
                    .items_center()
                    .gap(s.at(12.))
                    .figures()
                    .children(self.sign.map(|sign| {
                        Glyph::new(sign)
                            .size(s.at(ITS_SIGN))
                            .color(look.ink.primary)
                    }))
                    .when(!asked.is_empty(), |el| {
                        el.child(big(asked, look.ink.tertiary))
                    })
                    .child(big(said, look.ink.primary))
            }))
            .when(!self.about.is_empty(), |el| {
                el.child(line(self.about, 1).mt(s.at(4.)))
            })
            .when(!words.is_empty(), |el| {
                el.child(line(words, WORDS_OF_IT).mt(s.at(10.)))
            })
            .children(self.meanings.into_iter().map(|m| {
                say(m, text::reading(), 3, look.ink.primary, s)
                    .max_w(s.at(LINE))
                    .mt(s.at(10.))
            }))
            .when(!self.state.is_empty(), |el| {
                el.child(line(self.state, 2).mt(s.at(6.)))
            })
    }
}

/// What it is, in a few lines of prose.
#[derive(Clone, IntoElement)]
pub struct Told {
    pub words: SharedString,
    /// Who says it, where that is a page of its own.
    pub whose: Option<Whose>,
    /// It is what was looked for, and is read before anything else.
    pub grand: bool,
    /// How wide it stands there.
    pub wide: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Told {
    const SIGN: f32 = 14.;
    const ABOVE: f32 = 8.;

    fn step(&self) -> Step {
        match self.grand {
            // As large as a name, but still a sentence.
            true => Step {
                weight: text::reading().weight,
                ..text::heading()
            },
            false => text::reading(),
        }
    }

    pub fn height(&self, wide: f32, cx: &App) -> f32 {
        let step = self.step();
        let words = fit_told(&self.words, step, wide, WORDS_OF_IT, cx);
        let words = high(step, lines(&words, step, wide, WORDS_OF_IT, cx));
        let whose = self.whose.as_ref();
        words + whose.map_or(0., |_| Self::ABOVE + high(text::label(), 1))
    }
}

impl RenderOnce for Told {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let near = self.shelf.over || self.shelf.open;
        let ink = if near {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let step = self.step();
        let words = match self.grand {
            true => look.ink.primary,
            false => look.ink.secondary,
        };
        let whose = self.whose.map(|whose| {
            div()
                .mt(s.at(Self::ABOVE))
                .flex()
                .items_center()
                .gap(s.of(space::s6()))
                .child(site_mark(whose.icon, &whose.name, Self::SIGN, &look, s))
                .child(say(whose.name, text::label(), 1, ink, s))
        });
        div()
            .size_full()
            .relative()
            .child(say(
                fit_told(&self.words, step, self.wide, WORDS_OF_IT, cx),
                step,
                WORDS_OF_IT,
                words,
                s,
            ))
            .children(whose)
            .when(self.shelf.focused, |el| {
                el.child(focus_ring(s.of(radius::row()), &look))
            })
    }
}

/// An earlier search, folded: what it was, what came of it, and when.
#[derive(Clone, IntoElement)]
pub struct Strip {
    pub name: SharedString,
    /// The answer itself, where that was all there was to it.
    pub said: SharedString,
    /// The sites it found, and their names in one line.
    pub marks: Vec<Arc<RenderImage>>,
    pub found: SharedString,
    /// The pages opened from it, by name.
    pub opened: Vec<(SharedString, Option<Arc<RenderImage>>)>,
    /// What says that it was written down.
    pub noted: SharedString,
    pub time: SharedString,
    /// It continues the search over it.
    pub follows: bool,
    /// How much of its end its pages take.
    pub taken: f32,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Strip {
    pub fn height(&self) -> f32 {
        if self.is_tall() {
            // What came of it lies in it, small.
            TALL
        } else {
            self.height_line()
        }
    }

    fn is_tall(&self) -> bool {
        !self.opened.is_empty() || !self.noted.is_empty()
    }
}

/// The side of a site's mark in a line, and the height of a line with pages.
const TINY: f32 = 14.;
const TALL: f32 = 100.;

fn tiny(mark: Arc<RenderImage>, scale: Scale) -> gpui::Img {
    gpui::img(mark)
        .size(scale.at(TINY))
        .flex_none()
        .rounded(scale.of(radius::mark() * 0.6))
}

impl RenderOnce for Strip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let tall = self.is_tall();
        // There is room for two lines of what came of it.
        let named = 2 - usize::from(!self.noted.is_empty());
        let more = self.opened.len().saturating_sub(named);
        let line_high = self.height_line();
        let name = if self.follows {
            text::label()
        } else {
            text::title()
        };
        let quiet = |words: SharedString| say(words, text::body(), 1, look.ink.tertiary, s);
        let line = div()
            .flex()
            .items_center()
            .gap(s.at(12.))
            .min_w_0()
            // It ends where the line does, and never under what lies beside it.
            .child(
                div()
                    .flex_none()
                    .max_w(gpui::relative(1.))
                    .child(say(self.name, name, 1, look.ink.primary, s).max_w(s.at(460.))),
            )
            .when(!self.said.is_empty(), |el| {
                el.child(say(self.said, text::body(), 1, look.ink.secondary, s).figures())
            })
            .when(!tall && !self.found.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(s.at(5.))
                        .children(self.marks.into_iter().map(|mark| tiny(mark, s))),
                )
                .child(quiet(self.found))
            });
        ground(self.shelf, &look, s)
            .flex()
            .flex_col()
            .justify_center()
            .gap(s.at(4.))
            .pl(s.at(if self.follows { PAD + 20. } else { PAD }))
            .pr(s.at(PAD + self.taken + if self.taken > 0. { 16. } else { 0. }))
            .child(margin(
                self.time,
                0.,
                if tall { TALL } else { line_high },
                &look,
                s,
            ))
            .child(line)
            .when(!self.noted.is_empty(), |el| {
                let sign = Glyph::new(Sign::Note)
                    .size(s.at(TINY))
                    .color(look.ink.tertiary);
                let noted = say(self.noted, text::body(), 1, look.ink.secondary, s);
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s.at(8.))
                        .child(sign)
                        .child(noted),
                )
            })
            .children(
                self.opened
                    .into_iter()
                    .take(named)
                    .enumerate()
                    .map(|(i, (title, mark))| {
                        let title = say(title, text::body(), 1, look.ink.secondary, s);
                        div()
                            .flex()
                            .items_center()
                            .gap(s.at(8.))
                            .child(match mark {
                                Some(mark) => tiny(mark, s).into_any_element(),
                                None => Glyph::new(Sign::Page)
                                    .size(s.at(TINY))
                                    .color(look.ink.tertiary)
                                    .into_any_element(),
                            })
                            .child(title.min_w_0())
                            .when(i + 1 == named && more > 0, |el| {
                                el.child(quiet(format!("and {more} more").into()).flex_none())
                            })
                    }),
            )
    }
}

impl Strip {
    fn height_line(&self) -> f32 {
        if self.follows {
            30.
        } else {
            40.
        }
    }
}

/// The name of what stands beside the pages.
pub fn heading(name: impl Into<SharedString>, look: &Look, scale: Scale) -> Div {
    say(name, text::label(), 1, look.ink.tertiary, scale)
}

/// A picture of what was searched for.
#[derive(Clone, IntoElement)]
pub struct Shot {
    pub picture: Still,
    /// Where it leads, once it is pointed at.
    pub leads: SharedString,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl RenderOnce for Shot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = radius::groove();
        div()
            .relative()
            .size_full()
            .child(Pane {
                still: self.picture,
                corner,
                scale: s,
            })
            .when(self.shelf.over && !self.leads.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .left(s.of(space::s8()))
                        .bottom(s.of(space::s8()))
                        .max_w(gpui::relative(0.9))
                        .px(s.of(space::s8()))
                        .py(s.of(space::s4()))
                        .rounded_full()
                        .bg(look.tone.overlay)
                        .child(say(self.leads, text::small(), 1, look.ink.primary, s)),
                )
            })
            .when(self.shelf.focused, |el| {
                el.child(focus_ring(s.of(corner), &look))
            })
    }
}
