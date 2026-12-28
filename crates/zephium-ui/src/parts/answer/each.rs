//! Several things told each as itself, where words decide between them and not
//! values: a photograph, its name, what speaks for it and what against it, and
//! once under all of them what is true of every one.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled, Window};

use super::{lifted, Room, Scale};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, ActiveLook, Step};

/// One of them. Its reasons are drawn already.
pub struct Told {
    pub head: AnyElement,
    pub good: Option<AnyElement>,
    pub bad: Option<AnyElement>,
}

#[derive(IntoElement)]
pub struct Each {
    pub things: Vec<Told>,
    /// Which of them is taken, or how far it is on its way to another.
    pub pick: Option<f32>,
    /// How far that one has been lifted out of the others.
    pub taken: f32,
    /// What is true of all of them.
    pub all: Option<AnyElement>,
    /// How many of them stand beside each other.
    pub across: usize,
    pub room: Room,
    /// How the reasons are set.
    pub step: Step,
    pub scale: Scale,
}

impl Each {
    const BETWEEN: f32 = 32.;
    /// A sentence needs so much to be read.
    const LEAST: f32 = 196.;
    const MOST: f32 = 440.;

    /// How many of them stand beside each other in this width: never so many
    /// that one is alone below, while another number of them is even.
    pub fn across(wide: f32, count: usize) -> usize {
        let fit = ((wide + Self::BETWEEN) / (Self::LEAST + Self::BETWEEN)).max(1.) as usize;
        match fit.min(count.max(1)) {
            3 if count == 4 => 2,
            across => across,
        }
    }

    /// Where each of them stands then.
    pub fn room(wide: f32, across: usize) -> Room {
        let each = (wide - Self::BETWEEN * (across - 1) as f32) / across as f32;
        Room {
            names: 0.,
            before: false,
            from: 0.,
            each: each.min(Self::MOST).floor(),
            between: Self::BETWEEN,
        }
    }
}

impl RenderOnce for Each {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, room, step) = (self.scale, self.room, self.step);
        let past = s.at(room.between / 2.);
        let corner = s.of(radius::card());
        let reason = |sign: Sign, said: AnyElement| {
            let glyph = Glyph::new(sign)
                .size(s.of(size::icon_s()))
                .color(look.ink.tertiary);
            div()
                .flex()
                .items_start()
                .gap(s.of(space::s8()))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(s.of(step.line))
                        .child(glyph),
                )
                .child(div().flex_1().min_w_0().child(said))
        };
        let across = self.across.max(1);
        let mut rows: Vec<Div> = vec![];
        for (i, thing) in self.things.into_iter().enumerate() {
            let col = (i % across) as i16 + 1;
            if col == 1 {
                let wide = (room.each + room.between) * across as f32 - room.between;
                let row = div().grid().grid_cols(across as u16).w(s.at(wide)).py(past);
                rows.push(row.gap_x(s.at(room.between)).gap_y(s.of(space::s12())));
            }
            let at = |row: i16, el: Div| el.min_w_0().col_start(col).row_start(row);
            let taken = self.pick.map_or(0., |at| 1. - (at - i as f32).abs()) * self.taken;
            let ground = (taken > 0.).then(|| {
                let ground = lifted(corner, &look).absolute().size_auto();
                let ground = ground.top(-past).bottom(-past).left(-past).right(-past);
                let ground = ground.rounded(corner).opacity(taken);
                div().relative().size_full().child(ground)
            });
            // What speaks for each stands on one line, and what against it.
            let parts = [
                Some(div().child(thing.head)),
                thing.good.map(|said| reason(Sign::Add, said)),
                thing.bad.map(|said| reason(Sign::Minus, said)),
            ];
            let last = rows.pop().unwrap_or_else(div);
            let under = parts.len() as i16 + 1;
            let last = last.children(ground.map(|el| at(1, el).row_end(under)));
            let parts = parts.into_iter().zip(1..);
            rows.push(last.children(parts.filter_map(|(el, row)| Some(at(row, el?)))));
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .children(rows)
            .when_some(self.all, |el, all| el.child(all))
    }
}

#[test]
fn they_stand_evenly_in_any_width() {
    assert_eq!(Each::across(1108., 4), 4);
    assert_eq!(Each::across(700., 4), 2);
    assert_eq!(Each::across(700., 3), 3);
    assert_eq!(Each::across(330., 3), 1);
    // Two of them are no wider than one can read.
    assert!(Each::room(1108., 2).each <= Each::MOST);
}
