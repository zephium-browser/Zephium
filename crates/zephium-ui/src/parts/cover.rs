//! One subject seen from far away: what one knows it by, what it is called,
//! and what came of it.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderImage, RenderOnce, Role, SharedString, Size, StatefulInteractiveElement as _,
    Styled, StyledImage as _, Window,
};

use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::material::{edge_layer, focus_ring, Reach, Relief};
use crate::tokens::{line as hair, radius, size, space, text, ActiveLook as _, Look};

/// What one sees of it.
#[derive(Clone, Default)]
pub enum Inside {
    /// Nothing is known yet.
    #[default]
    Waits,
    /// The one that says most stands first, and large.
    Pictures(Vec<Arc<RenderImage>>),
    /// What somebody wrote, or the sentence that came of it.
    Words(SharedString),
    /// Its first lines and columns, as many as there is room for.
    Table(super::table::TableData),
    /// Nothing but its site or its name.
    Mark(Option<Arc<RenderImage>>),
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

fn piece(picture: Arc<RenderImage>, (wide, high): (Pixels, Pixels), side: Side) -> Div {
    let round = radius::card();
    let on = |is: bool| if is { round } else { px(0.) };
    let (left, top, bottom) = match side {
        Side::All => (true, true, true),
        Side::Left => (true, false, false),
        Side::Right => (false, true, true),
        Side::RightTop => (false, true, false),
        Side::RightBottom => (false, false, true),
    };
    let seen = img(picture)
        .w(wide)
        .h(high)
        .aspect_ratio(wide / high.max(px(1.)))
        .object_fit(gpui::ObjectFit::Cover)
        .rounded_tl(on(left))
        .rounded_bl(on(left))
        .rounded_tr(on(top))
        .rounded_br(on(bottom));
    div().flex_none().w(wide).h(high).child(seen)
}

fn pictures(all: Vec<Arc<RenderImage>>, size: Size<Pixels>, alone: f32) -> Div {
    let gap = space::s2();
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
    let rows = all.into_iter().take(fits).map(|(mark, name)| {
        let mark = mark.map(|mark| img(mark).size(size::favicon()).rounded(radius::mark()));
        div()
            .flex()
            .items_center()
            .gap(space::s8())
            .child(div().flex_none().size(size::favicon()).children(mark))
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

fn table(data: &super::table::TableData, size: Size<Pixels>, look: &Look, window: &Window) -> Div {
    let (pad, line) = (space::s16(), text::body().line + space::s12());
    let (mut left, mut columns) = (size.width - pad * 2., Vec::new());
    for (at, (wide, right)) in super::table::column_widths(data, window)
        .into_iter()
        .enumerate()
    {
        // The last one may be cut, as long as a word of it is seen.
        if left < px(wide).min(line * 2.) {
            break;
        }
        columns.push((at, px(wide).min(left), right));
        left -= px(wide);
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

fn written(words: SharedString, high: Pixels, look: &Look) -> Div {
    let (pad, step) = (space::s16(), text::reading());
    let fits = ((high - pad * 2.) / step.line).floor().max(1.) as usize;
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
        let is_picture = matches!(self.inside, Inside::Pictures(_));
        let inside: AnyElement = match self.inside {
            Inside::Waits => div().into_any_element(),
            Inside::Mark(mark) => super::tile::stand_in(mark, &self.name, (round, px(0.)), &look),
            Inside::Pictures(all) => pictures(all, self.size, self.alone).into_any_element(),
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
                    .when(!is_picture, |el| el.bg(look.tone.raised))
                    .child(inside)
                    .child(edge_layer(round, edge))
                    .when(self.ring, |el| el.child(focus_ring(round, &look))),
            )
            .child(words);
        touch.wire(el, self.press)
    }
}
