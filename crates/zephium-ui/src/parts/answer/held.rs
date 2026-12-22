//! Several things held against each other on one sheet: what decides down the
//! side, each of them in a column, and the one that is taken lifted off it.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, IntoElement, ParentElement, RenderImage, RenderOnce, SharedString,
    Styled, Window,
};

use super::{lifted, rule, site_mark, words, Scale};
use crate::tokens::{line, radius, space, text, ActiveLook, Look, Step};

/// What is said of one of them, and how much that is of the most any of them
/// has of it, where it can be measured.
pub struct Measure {
    pub said: AnyElement,
    pub part: Option<f32>,
}

#[derive(IntoElement)]
pub struct Held {
    /// What each is, drawn with `head`.
    pub heads: Vec<AnyElement>,
    pub rows: Vec<(SharedString, Vec<Measure>)>,
    /// Which of them is lifted, or how far it is on its way to another.
    pub pick: Option<f32>,
    /// How far the measures have grown.
    pub grown: f32,
    pub width: f32,
    pub scale: Scale,
}

/// The room inside the sheet.
const IN: f32 = 20.;
/// From here on the names of the rows have a column of their own.
const BESIDE: f32 = 520.;
/// A column narrower than this has smaller words, and less room around them.
const CLOSE: f32 = 176.;
/// No column is wider than this. A sheet with room left is narrower.
const MOST: f32 = 292.;
const MARK: f32 = 32.;
const BAR: f32 = 4.;

struct Columns {
    names: f32,
    each: f32,
}

impl Columns {
    fn close(&self) -> bool {
        self.each < CLOSE
    }
    /// The room inside a column.
    fn cell(&self) -> f32 {
        if self.close() {
            12.
        } else {
            16.
        }
    }
}

fn columns(things: usize, width: f32) -> Columns {
    let names = if width >= BESIDE {
        (width * 0.2).clamp(128., 220.).round()
    } else {
        0.
    };
    let each = ((width - IN * 2. - names) / things.max(1) as f32).min(MOST);
    Columns {
        names,
        each: each.floor(),
    }
}

impl Held {
    /// How wide the sheet is where it may take this much.
    pub fn wide(things: usize, width: f32) -> f32 {
        let columns = columns(things, width);
        IN * 2. + columns.names + columns.each * things as f32
    }

    /// How a value is set in the column that is taken, and in the others.
    pub fn step(taken: bool, things: usize, width: f32) -> Step {
        let step = match columns(things, width).close() {
            true => text::body(),
            false => text::reading(),
        };
        Step {
            weight: match taken {
                true => text::title().weight,
                false => step.weight,
            },
            ..step
        }
    }

    /// What one of them is: its own mark, its name, and whose choice it is.
    pub fn head(
        name: SharedString,
        icon: Option<Arc<RenderImage>>,
        choice: Option<SharedString>,
        (things, width): (usize, f32),
        look: &Look,
        s: Scale,
    ) -> Div {
        let cell = columns(things, width).cell();
        let mark = site_mark(icon, &name, MARK, look, s);
        div()
            .flex()
            .flex_col()
            .px(s.at(cell))
            .pt(s.of(space::s16()))
            .pb(s.of(space::s12()))
            .gap(s.of(space::s8()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s8()))
                    .child(mark)
                    .children(
                        choice.map(|says| words(says, text::label(), 1, look.ink.secondary, s)),
                    ),
            )
            .child(words(name, text::title(), 2, look.ink.primary, s))
    }
}

impl RenderOnce for Held {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let things = self.heads.len();
        let room = columns(things, self.width);
        let cell = room.cell();
        let Columns { names, each } = room;
        let beside = names > 0.;
        let corner = s.of(radius::card());
        let hair = rule(&look);
        let ground = self.pick.map(|at| {
            let inner = s.of(radius::groove());
            div()
                .absolute()
                .top(s.of(space::s8()))
                .bottom(s.of(space::s8()))
                .left(s.at(IN + names + at * each))
                .w(s.at(each))
                .child(
                    lifted(inner, &look)
                        .size_full()
                        .rounded(inner)
                        .bg(look.tone.overlay),
                )
        });
        let taken = self.pick.map(|at| at.round() as usize);
        let grown = self.grown;
        let last = self.rows.len().saturating_sub(1);
        let rows = self.rows.into_iter().enumerate().map(|(r, (name, cells))| {
            let called = words(name, text::label(), 2, look.ink.secondary, s);
            let inset = cell;
            let cells = cells.into_iter().enumerate().map(|(i, cell)| {
                let ink = match taken == Some(i) {
                    true => look.ink.primary,
                    false => look.ink.tertiary.opacity(look.ink.tertiary.a * 0.6),
                };
                div()
                    .flex_none()
                    .w(s.at(each))
                    .px(s.at(inset))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(s.of(space::s6()))
                    .py(s.of(space::s12()))
                    .child(cell.said)
                    .children(cell.part.map(|part| {
                        let round = s.at(BAR / 2.);
                        div()
                            .w_full()
                            .h(s.at(BAR))
                            .rounded(round)
                            .bg(look.fill.quiet_on)
                            .child(
                                div()
                                    .h_full()
                                    // The least of it is still seen.
                                    .min_w(s.at(BAR))
                                    .w(gpui::relative(part.clamp(0., 1.) * grown))
                                    .rounded(round)
                                    .bg(ink),
                            )
                    }))
            });
            let cells = div().flex().items_stretch().children(cells);
            let row = div()
                .border_t(line::edge())
                .border_color(hair)
                .when(r == last, |el| el.pb(s.of(space::s8())));
            match beside {
                true => row
                    .flex()
                    .items_stretch()
                    .child(
                        div()
                            .flex_none()
                            .w(s.at(names))
                            .flex()
                            .items_center()
                            .pr(s.of(space::s12()))
                            .child(called),
                    )
                    .child(cells),
                false => row
                    .child(div().px(s.at(cell)).pt(s.of(space::s12())).child(called))
                    .child(cells),
            }
        });
        let heads = self.heads.into_iter();
        let heads = heads.map(|head| div().flex_none().w(s.at(each)).child(head));
        lifted(corner, &look)
            .relative()
            .w(s.at(Self::wide(things, self.width)))
            .rounded(corner)
            .bg(look.tone.raised)
            .children(ground)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .px(s.at(IN))
                    .py(s.of(space::s8()))
                    .child(div().flex().items_stretch().pl(s.at(names)).children(heads))
                    .children(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_no_wider_than_it_needs() {
        assert!(Held::wide(2, 1108.) < 860.);
        assert!(Held::wide(3, 1108.) <= 1108.);
        assert!(Held::wide(6, 1108.) <= 1108.);
        // In a column beside a page the names of the rows stand above them.
        assert!(Held::wide(3, 380.) <= 380. && columns(3, 380.).names == 0.);
    }
}
