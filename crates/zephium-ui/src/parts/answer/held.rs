//! Several things held against each other, as two searches are: each in a
//! column of its own, what is known of all of them in rows across, and the one
//! that is taken on ground of its own from its name to the last row.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString,
    Styled, Window,
};

use super::{lifted, site_mark, words, Scale};
use crate::parts::found::{below, cell, HeldName};
use crate::tokens::{radius, space, text, ActiveLook, Look, Step};

/// What is said of one of them, and how much that is of the most any of them
/// has of it, where it can be measured.
pub struct Measure {
    pub said: AnyElement,
    pub part: Option<f32>,
}

/// Where the columns stand.
#[derive(Clone, Copy)]
pub struct Room {
    /// Before the first of them, where the names of the rows are.
    pub names: f32,
    /// The names stand before the values, and not over them.
    pub before: bool,
    pub from: f32,
    pub each: f32,
    pub between: f32,
}

impl Room {
    /// Too narrow for large words.
    const CLOSE: f32 = 176.;

    pub fn is_close(&self) -> bool {
        self.each < Self::CLOSE
    }

    /// How far the ground of the one that is taken reaches past its words.
    fn past(&self) -> f32 {
        self.between / 2.
    }
}

#[derive(IntoElement)]
pub struct Held {
    /// What each is, drawn with `head`.
    pub heads: Vec<AnyElement>,
    pub rows: Vec<(SharedString, Vec<Measure>)>,
    /// Which of them is taken, or how far it is on its way to another.
    pub pick: Option<f32>,
    /// How far the measures have grown.
    pub grown: f32,
    pub room: Room,
    pub scale: Scale,
}

/// The same where they do not fit beside each other: each has a stretch of
/// its own, with what is known of it under or behind its name.
#[derive(IntoElement)]
pub struct Below {
    pub heads: Vec<AnyElement>,
    pub rows: Vec<(SharedString, Vec<Measure>)>,
    pub pick: Option<f32>,
    pub grown: f32,
    pub room: Room,
    pub wide: f32,
    pub scale: Scale,
}

impl Below {
    /// From here on the names stand before the values.
    const BEFORE: f32 = 720.;
    const NAMES: f32 = 232.;
    const EACH: f32 = 128.;
    const BETWEEN: f32 = 24.;

    /// Where the values of each stand, so many of them.
    pub fn room(wide: f32, values: usize) -> Room {
        let before = wide >= Self::BEFORE;
        let from = if before { IN + Self::NAMES } else { IN };
        let left = wide - from - IN;
        let fit = ((left + Self::BETWEEN) / (Self::EACH + Self::BETWEEN)).max(1.) as usize;
        let across = fit.min(values.max(1)) as f32;
        let each = ((left - Self::BETWEEN * (across - 1.)) / across).floor();
        Room {
            names: if before {
                Self::NAMES - Self::BETWEEN
            } else {
                left
            },
            before,
            from,
            each,
            between: Self::BETWEEN,
        }
    }
}

impl RenderOnce for Below {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, room) = (self.scale, self.room);
        let mut of_each: Vec<Vec<AnyElement>> = self.heads.iter().map(|_| vec![]).collect();
        for (label, cells) in self.rows {
            for (values, one) in of_each.iter_mut().zip(cells) {
                let part = one.part.map(|part| part * self.grown);
                let value = div()
                    .flex_none()
                    .w(s.at(room.each))
                    .child(words(label.clone(), text::small(), 1, look.ink.tertiary, s))
                    .child(below(one.said, part, &look, s));
                values.push(value.into_any_element());
            }
        }
        let corner = s.of(radius::card());
        let pick = self.pick;
        let each = self.heads.into_iter().zip(of_each).enumerate();
        let each = each.map(|(i, (head, values))| {
            let taken = pick.map_or(0., |at| (1. - (at - i as f32).abs()).max(0.));
            let ground = (taken > 0.).then(|| {
                lifted(corner, &look)
                    .absolute()
                    .size_full()
                    .rounded(corner)
                    .bg(look.tone.raised)
                    .opacity(taken)
            });
            div().relative().children(ground).child(
                div()
                    .relative()
                    .flex()
                    .when(!room.before, |el| el.flex_col())
                    .gap(s.at(if room.before { room.between } else { 12. }))
                    .p(s.at(IN))
                    .child(div().flex_none().w(s.at(room.names)).child(head))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .flex_1()
                            .min_w_0()
                            .gap_x(s.at(room.between))
                            .gap_y(s.of(space::s12()))
                            .children(values),
                    ),
            )
        });
        div()
            .w(s.at(self.wide))
            .flex()
            .flex_col()
            .gap(s.of(space::s4()))
            .children(each)
    }
}

const MARK: f32 = 26.;
/// Over the names, and under the last row.
const IN: f32 = 16.;

impl Held {
    /// How a value is set: a figure is seen before it is read.
    pub fn step(figure: bool, room: &Room) -> Step {
        match (figure, room.is_close()) {
            (true, false) => text::heading(),
            (true, true) => text::title(),
            (false, false) => text::reading(),
            (false, true) => text::body(),
        }
    }

    /// How high a photograph of one of them is.
    pub fn shot(room: &Room) -> f32 {
        (room.each * 0.62).clamp(72., 184.).round()
    }

    /// What one of them is: its mark where things like it have one, its name,
    /// and under it whose choice it is or what more there is to its name.
    pub fn head(
        (name, more): (SharedString, SharedString),
        mark: Option<Option<Arc<RenderImage>>>,
        choice: Option<SharedString>,
        room: &Room,
        look: &Look,
        s: Scale,
    ) -> Div {
        let step = match room.is_close() {
            true => text::title(),
            false => text::heading(),
        };
        let mark = mark.map(|icon| site_mark(icon, &name, MARK, look, s));
        let taken = choice.is_some();
        let says = taken || !more.is_empty();
        let line = text::reading();
        let under = div()
            .flex()
            .gap(s.of(space::s6()))
            .h(s.of(line.line))
            .children(choice.map(|says| {
                let step = Step {
                    weight: text::label().weight,
                    ..line
                };
                words(says, step, 1, look.ink.primary, s).flex_none()
            }))
            .when(!more.is_empty(), |el| {
                let more = match taken {
                    true => format!("· {more}").into(),
                    false => more,
                };
                el.child(words(more, line, 1, look.ink.secondary, s))
            });
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s4()))
            .child(
                div()
                    .flex()
                    .when(room.is_close(), |el| el.flex_col())
                    .when(!room.is_close(), |el| el.items_center())
                    .gap(s.of(space::s8()))
                    .children(mark)
                    .child(words(name, step, 2, look.ink.primary, s)),
            )
            .children(says.then_some(under))
    }
}

impl RenderOnce for Held {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let room = self.room;
        let past = room.past();
        let ground = self.pick.map(|at| {
            let corner = s.of(radius::card());
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(s.at(room.from + at * (room.each + room.between) - past))
                .w(s.at(room.each + 2. * past))
                .child(
                    lifted(corner, &look)
                        .size_full()
                        .rounded(corner)
                        .bg(look.tone.raised),
                )
        });
        let grown = self.grown;
        let columns = |of: Vec<AnyElement>| {
            div()
                .flex()
                .items_stretch()
                .pl(s.at(room.from))
                .gap(s.at(room.between))
                .children(
                    of.into_iter()
                        .map(|el| div().flex_none().w(s.at(room.each)).child(el)),
                )
        };
        let rows = self.rows.into_iter().map(|(name, cells)| {
            let name = HeldName {
                name,
                wide: room.names,
                over: !room.before,
                scale: s,
            };
            let least = if room.before { name.least(cx) } else { 0. };
            let cells = cells.into_iter().map(|one| {
                cell(one.said, one.part.map(|part| part * grown), &look, s).into_any_element()
            });
            div()
                .relative()
                .min_h(s.at(least))
                .when(!room.before, |el| el.pt(s.at(HeldName::height())))
                .child(div().absolute().top_0().left_0().size_full().child(name))
                .child(columns(cells.collect()))
        });
        let rows: Vec<_> = rows.collect();
        div().relative().w_full().children(ground).child(
            div()
                .relative()
                .flex()
                .flex_col()
                .pt(s.at(IN))
                .pb(s.of(space::s4()))
                .child(columns(self.heads).pb(s.at(IN)))
                .children(rows),
        )
    }
}
