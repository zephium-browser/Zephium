//! One subject seen from far away, or at rest in its place: what one knows it
//! by, what it is called, and what came of it.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Bounds, Corners, Div, ElementId, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString, Size,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use super::found::{lines, say, Scale};
use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line as hair, radius, size, space, text, ActiveLook as _, Look, Step};

/// A picture on a cover. One is known by its middle, a page by where it
/// begins: cut in the middle, its words would begin in the middle too.
#[derive(Clone)]
pub struct Seen {
    image: Arc<RenderImage>,
    page: bool,
}

impl Seen {
    pub fn picture(image: Arc<RenderImage>) -> Self {
        Self { image, page: false }
    }

    pub fn page(image: Arc<RenderImage>) -> Self {
        Self { image, page: true }
    }

    /// It fills its place.
    pub fn fill(self, corners: Corners<Pixels>) -> AnyElement {
        let Self { image, page } = self;
        if !page {
            return img(image)
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .rounded_tl(corners.top_left)
                .rounded_tr(corners.top_right)
                .rounded_br(corners.bottom_right)
                .rounded_bl(corners.bottom_left)
                .into_any_element();
        }
        let paint = move |at: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let real = image.size(0);
            let (wide, high) = (real.width.0 as f32, real.height.0 as f32);
            if wide < 1. || high < 1. {
                return;
            }
            let by = (at.size.width / wide).max(at.size.height / high);
            let whole = Bounds::new(at.origin, gpui::size(by * wide, by * high));
            let _ = window.paint_image(at, whole, corners, image, 0, false);
        };
        gpui::canvas(|_, _, _| (), paint)
            .size_full()
            .into_any_element()
    }
}

/// What one sees of it.
#[derive(Clone, Default)]
pub enum Inside {
    /// Nothing is known yet.
    #[default]
    Waits,
    /// The one that says most stands first, and large.
    Pictures(Vec<Seen>),
    /// What somebody wrote, or the sentence that came of it.
    Words(SharedString),
    /// Its first lines and columns, as many as there is room for.
    Table(super::table::TableData),
    /// Nothing but its site or its name.
    Mark(Option<Arc<RenderImage>>),
    /// Nothing of it is kept but its name. It is hollow, so that a few of them
    /// beside each other don't look like work that is gone.
    Bare(Sign),
    /// What was found, each with the mark of its site.
    Names(Vec<(Option<Arc<RenderImage>>, SharedString)>),
}

#[derive(IntoElement)]
pub struct Cover {
    id: ElementId,
    size: Size<Pixels>,
    inside: Inside,
    name: SharedString,
    said: SharedString,
    when: SharedString,
    marks: Vec<Arc<RenderImage>>,
    /// How far its words have come in.
    words: f32,
    /// How far the first picture has the place alone, as it has where it comes
    /// from.
    alone: f32,
    cursor: bool,
    ring: bool,
    press: Option<Handler>,
}

/// How high what stands under the picture is.
pub fn words_high() -> Pixels {
    space::s8() + text::label().line + space::s2() + text::small().line
}

/// How wide a picture is over how high, by what the subject has.
pub fn shape(things: usize) -> f32 {
    match things {
        0 | 1 => 1.5,
        2 => 1.7,
        _ => 2.1,
    }
}

const PICTURES: usize = 3;
/// How much of the width the first of several pictures takes.
const FIRST: f32 = 0.64;

impl Cover {
    pub fn new(
        id: impl Into<ElementId>,
        size: Size<Pixels>,
        name: impl Into<SharedString>,
        inside: Inside,
    ) -> Self {
        Self {
            id: id.into(),
            size,
            inside,
            name: name.into(),
            said: SharedString::default(),
            when: SharedString::default(),
            marks: Vec::new(),
            words: 1.,
            alone: 0.,
            cursor: false,
            ring: false,
            press: None,
        }
    }

    pub fn said(mut self, said: impl Into<SharedString>) -> Self {
        self.said = said.into();
        self
    }

    pub fn when(mut self, when: impl Into<SharedString>) -> Self {
        self.when = when.into();
        self
    }

    /// Of the sites it is made of, before what came of it.
    pub fn marks(mut self, marks: Vec<Arc<RenderImage>>) -> Self {
        self.marks = marks;
        self
    }

    /// It is on its way: this much of its words is seen, and the first picture
    /// is this much by itself.
    pub fn coming(mut self, words: f32, alone: f32) -> Self {
        (self.words, self.alone) = (words, alone);
        self
    }

    pub fn cursor(mut self, cursor: bool, ring: bool) -> Self {
        (self.cursor, self.ring) = (cursor, ring);
        self
    }

    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(std::rc::Rc::new(press));
        self
    }
}

/// Which corners of a picture are corners of the whole.
#[derive(Clone, Copy)]
enum Side {
    All,
    Left,
    Right,
    RightTop,
    RightBottom,
}

fn piece(picture: Seen, (wide, high): (Pixels, Pixels), side: Side, round: Pixels) -> Div {
    let on = |is: bool| if is { round } else { px(0.) };
    let (left, top, bottom) = match side {
        Side::All => (true, true, true),
        Side::Left => (true, false, false),
        Side::Right => (false, true, true),
        Side::RightTop => (false, true, false),
        Side::RightBottom => (false, false, true),
    };
    let corners = Corners {
        top_left: on(left),
        top_right: on(top),
        bottom_right: on(bottom),
        bottom_left: on(left),
    };
    let own = div().flex_none().w(wide).h(high);
    own.child(picture.fill(corners))
}

fn pictures(all: Vec<Seen>, size: Size<Pixels>, alone: f32, (gap, round): (Pixels, Pixels)) -> Div {
    let piece = |one, size, side| piece(one, size, side, round);
    let (wide, high) = (size.width, size.height);
    let first = (wide - gap) * (FIRST + (1. - FIRST) * alone);
    let rest = wide - gap - first;
    let row = div().size_full().flex().gap(gap);
    let some = if alone < 1. { PICTURES } else { 1 };
    let mut all = all.into_iter().take(some);
    match (all.next(), all.next(), all.next()) {
        (Some(one), Some(two), Some(three)) => {
            let half = (high - gap) / 2.;
            row.child(piece(one, (first, high), Side::Left)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(gap)
                    .child(piece(two, (rest, half), Side::RightTop))
                    .child(piece(three, (rest, half), Side::RightBottom)),
            )
        }
        (Some(one), Some(two), None) => row
            .child(piece(one, (first, high), Side::Left))
            .child(piece(two, (rest, high), Side::Right)),
        (Some(one), ..) => row.child(piece(one, (wide, high), Side::All)),
        _ => row,
    }
}

fn names(all: Vec<(Option<Arc<RenderImage>>, SharedString)>, high: Pixels, look: &Look) -> Div {
    let (pad, line) = (space::s16(), text::body().line + space::s8());
    let fits = ((high - pad * 2. + space::s8()) / line).floor().max(1.) as usize;
    // One sign among names without any only makes them start unevenly.
    let signs = all.iter().take(fits).all(|(mark, _)| mark.is_some());
    let rows = all.into_iter().take(fits).map(|(mark, name)| {
        let mark = mark.map(|mark| img(mark).size(size::favicon()).rounded(radius::mark()));
        let sign = div().flex_none().size(size::favicon()).children(mark);
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .children(signs.then_some(sign))
            .child(div().flex_1().min_w_0().one_line().child(name))
    });
    div()
        .size_full()
        .p(pad)
        .flex()
        .flex_col()
        .gap(space::s8())
        .step(text::body())
        .text_color(look.ink.secondary)
        .children(rows.collect::<Vec<_>>())
}

/// How much of a line its name has at the most.
const NAME: f32 = 0.6;

fn table(data: &super::table::TableData, size: Size<Pixels>, look: &Look, window: &Window) -> Div {
    let (pad, line) = (space::s16(), text::body().line + space::s12());
    let (mut left, mut columns) = (size.width - pad * 2., Vec::new());
    // What a line is called leaves room for what it says.
    let name = left * NAME;
    for (at, (wide, right)) in super::table::column_widths(data, window)
        .into_iter()
        .enumerate()
    {
        // The last one may be cut, as long as a word of it is seen.
        if left < px(wide).min(line * 2.) {
            break;
        }
        let most = match at {
            0 if data.columns.len() > 1 => name,
            _ => left,
        };
        let wide = px(wide).min(most);
        columns.push((at, wide, right));
        left -= wide;
    }
    let fits = ((size.height - pad) / line).floor().max(1.) as usize;
    let names = data.columns.iter().map(|column| &column.name).collect();
    let rows = data.rows.iter().map(|row| row.iter().collect());
    let rows = std::iter::once(names).chain(rows).take(fits).enumerate();
    let rows = rows.map(|(n, cells): (usize, Vec<&String>)| {
        let cells = columns.iter().map(|(at, wide, right)| {
            let cell = cells.get(*at).map(|cell| SharedString::from(*cell));
            let to = div().flex_none().w(*wide).pr(space::s12()).one_line();
            to.when(*right, |cell| cell.text_right()).children(cell)
        });
        div()
            .flex()
            .items_center()
            .h(line)
            .border_b(hair::edge())
            .border_color(super::answer::rule(look))
            .when(n == 0, |row| row.text_color(look.ink.tertiary))
            .children(cells.collect::<Vec<_>>())
    });
    div()
        .size_full()
        .px(pad)
        .pt(space::s8())
        .overflow_hidden()
        .step(text::body())
        .text_color(look.ink.secondary)
        .children(rows.collect::<Vec<_>>())
}

/// So many lines say what a text is about.
const LINES: usize = 6;

fn written(words: SharedString, high: Pixels, look: &Look) -> Div {
    let pad = space::s16();
    let fits = |step: Step| ((high - pad * 2.) / step.line).floor().max(1.) as usize;
    // Small, so that there is room for what it says.
    let reads = fits(text::reading()) >= LINES;
    let step = if reads { text::reading() } else { text::body() };
    let fits = fits(step);
    div().size_full().p(pad).child(
        div()
            .w_full()
            .lines(fits)
            .step(step)
            .text_color(look.ink.secondary)
            .child(words),
    )
}

impl RenderOnce for Cover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let round = radius::card();
        let level = look.edge(Relief::Level, Reach::Panel);
        let lit = level.gain(look.edge.hover_gain);
        let edge = match self.cursor {
            true => lit,
            false => warm.edge(level, lit, lit),
        };
        let is_bare = matches!(self.inside, Inside::Pictures(_) | Inside::Bare(_));
        let inside: AnyElement = match self.inside {
            Inside::Waits => div().into_any_element(),
            Inside::Bare(sign) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Glyph::new(sign)
                        .size(size::icon_l())
                        .color(look.ink.tertiary),
                )
                .into_any_element(),
            Inside::Mark(mark) => super::tile::stand_in(mark, &self.name, (round, px(0.)), &look),
            Inside::Pictures(all) => {
                pictures(all, self.size, self.alone, (space::s2(), round)).into_any_element()
            }
            Inside::Names(all) => names(all, self.size.height, &look).into_any_element(),
            Inside::Table(data) => table(&data, self.size, &look, window).into_any_element(),
            Inside::Words(words) => written(words, self.size.height, &look).into_any_element(),
        };
        let is_here = touch.pointer(cx) != Pointer::Away || self.cursor;
        let marks = self.marks.into_iter().map(|mark| {
            let mark = img(mark).size(size::icon_s()).rounded(radius::mark());
            div().flex_none().size(size::icon_s()).child(mark)
        });
        let said = div()
            .flex()
            .items_center()
            .gap(space::s4())
            .pt(space::s2())
            .step(text::small())
            .text_color(look.ink.tertiary)
            .children(marks.collect::<Vec<_>>())
            .child(div().flex_1().min_w_0().one_line().child(self.said))
            .child(div().flex_none().pl(space::s8()).child(self.when));
        let words = div()
            .pt(space::s8())
            .px(space::s4())
            .opacity(self.words)
            .child(
                div()
                    .one_line()
                    .step(text::label())
                    .text_color(match is_here {
                        true => look.ink.primary,
                        false => look.ink.name,
                    })
                    .child(self.name.clone()),
            )
            .child(said);
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.name)
            .aria_selected(self.cursor)
            .flex()
            .flex_col()
            .w(self.size.width)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(self.size.height)
                    .rounded(round)
                    .when(!is_bare, |el| el.bg(look.tone.raised))
                    .child(inside)
                    .child(edge_layer(round, edge))
                    .when(self.ring, |el| el.child(focus_ring(round, &look))),
            )
            .child(words);
        touch.wire(el, self.press)
    }
}

/// A subject nobody was at for a while, in the place it has on the canvas: its
/// pictures, and beside them what it is called and what came of it.
#[derive(IntoElement)]
pub struct Resting {
    id: ElementId,
    size: Size<Pixels>,
    scale: Scale,
    pictures: Vec<Seen>,
    name: SharedString,
    words: SharedString,
    said: SharedString,
    when: SharedString,
    marks: Vec<Arc<RenderImage>>,
    sign: Option<Arc<RenderImage>>,
    press: Option<Handler>,
}

/// How wide its pictures are over how high.
pub const SEEN: f32 = 1.6;

impl Resting {
    /// `size` as it is seen, and `scale` that of its letters.
    pub fn new(
        id: impl Into<ElementId>,
        size: Size<Pixels>,
        scale: Scale,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            size,
            scale,
            pictures: Vec::new(),
            name: name.into(),
            words: SharedString::default(),
            said: SharedString::default(),
            when: SharedString::default(),
            marks: Vec::new(),
            sign: None,
            press: None,
        }
    }

    pub fn pictures(mut self, pictures: Vec<Seen>) -> Self {
        self.pictures = pictures;
        self
    }

    /// What came of it.
    pub fn words(mut self, words: impl Into<SharedString>) -> Self {
        self.words = words.into();
        self
    }

    /// Whose it is or how it stands, and when that was.
    pub fn said(mut self, said: impl Into<SharedString>, when: impl Into<SharedString>) -> Self {
        (self.said, self.when) = (said.into(), when.into());
        self
    }

    pub fn marks(mut self, marks: Vec<Arc<RenderImage>>) -> Self {
        self.marks = marks;
        self
    }

    /// The sign of its site stands where nothing else is to be seen of it.
    pub fn sign(mut self, sign: Option<Arc<RenderImage>>) -> Self {
        self.sign = sign;
        self
    }

    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(std::rc::Rc::new(press));
        self
    }
}

impl RenderOnce for Resting {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let (scale, ink) = (self.scale, look.ink);
        let round = scale.of(radius::card());
        let level = look.edge(Relief::Level, Reach::Panel);
        let lit = level.gain(look.edge.hover_gain);
        let high = self.size.height;
        let sign = self.sign.filter(|_| self.pictures.is_empty());
        let has_pictures = !self.pictures.is_empty() || sign.is_some();
        let seen = has_pictures.then(|| {
            let around = scale.of(space::s8());
            let high = high - around * 2.;
            let size = gpui::size(high * SEEN, high);
            let inner = (scale.of(space::s2()), round - around);
            let all = match sign {
                Some(sign) => {
                    super::tile::stand_in(Some(sign), &self.name, (inner.1, px(0.)), &look)
                }
                None => pictures(self.pictures, size, 0., inner).into_any_element(),
            };
            let own = div().flex_none().w(size.width).h(high);
            own.m(around).mr_0().child(all)
        });
        let mark = scale.of(size::icon_s());
        let marks = self.marks.into_iter().map(|own| {
            let own = img(own).size(mark).rounded(scale.of(radius::mark()));
            div().flex_none().size(mark).child(own)
        });
        let marks: Vec<_> = marks.collect();
        let small = |words, color| say(words, text::small(), 1, color, scale);
        let foot = div()
            .flex()
            .items_center()
            .gap(scale.of(space::s4()))
            .children(marks)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(small(self.said, ink.tertiary)),
            )
            .child(div().flex_none().child(small(self.when, ink.tertiary)));
        let name = match touch.pointer(cx) {
            Pointer::Away => ink.name,
            _ => ink.primary,
        };
        let has_words = !self.words.is_empty();
        // A long name takes a line of what came of it.
        let ends = if has_pictures { high * SEEN } else { px(0.) };
        let wide = (self.size.width - ends) / scale.0 - space::s24() * 2.;
        let named = lines(&self.name, text::title(), wide.into(), 2, cx);
        let words = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(scale.of(space::s24()))
            .py(scale.of(space::s16()))
            .child(say(self.name.clone(), text::title(), 2, name, scale))
            .when(has_words, |el| {
                let room = 4 - named;
                // Several names stand one under the other, each on its line.
                let all: Vec<&str> = self.words.lines().take(room).collect();
                let each = if all.len() > 1 { 1 } else { room };
                let all = all.into_iter().map(|words| {
                    let words = SharedString::from(words.to_owned());
                    say(words, text::body(), each, ink.secondary, scale)
                });
                let all: Vec<_> = all.collect();
                el.child(div().pt(scale.of(space::s4())).children(all))
            })
            .child(div().flex_1())
            .child(foot);
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name)
            .relative()
            .flex()
            .w(self.size.width)
            .h(high)
            .rounded(round)
            .overflow_hidden()
            .bg(look.tone.raised)
            .children(seen)
            .child(words)
            .child(edge_layer(round, warm.edge(level, lit, lit)));
        touch.wire(el, self.press)
    }
}
