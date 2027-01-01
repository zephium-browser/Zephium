//! One thing as a tile: seen first, then named, then what it is here for and
//! what it costs. The same in a set, beside others and on a shelf.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{Pane, Shelf};
use crate::sign::{Glyph, Sign};
use gpui::{px, IntoElement, RenderOnce};

#[derive(Clone, IntoElement)]
pub struct Piece {
    /// What it is here for: "Graphics card".
    pub role: SharedString,
    pub name: Val,
    /// The number of its model.
    pub code: SharedString,
    /// Why this one, in a line or two.
    pub why: SharedString,
    pub price: Val,
    pub of: Whose,
    pub picture: Still,
    /// Which of how many this is.
    pub among: (usize, usize),
    pub wide: f32,
    pub high: f32,
    pub shelf: Shelf,
    pub id: usize,
    pub does: Option<Does>,
    pub scale: Scale,
}

const EDGE: f32 = 6.;
const IN: f32 = 14.;
const SHAPE: f32 = 0.6;
const WHY: usize = 2;
const TURN: f32 = 24.;

impl Piece {
    fn room(&self) -> f32 {
        self.wide - 2. * IN
    }

    /// As high as it wants to be, so that tiles of a row can be as high as
    /// the highest of them.
    pub fn height(&self, cx: &App) -> f32 {
        let role = if self.role.is_empty() {
            0.
        } else {
            f32::from(text::small().line) + 2.
        };
        let name = match self.name.known() {
            Some(name) => high(
                text::label(),
                lines(name, text::label(), self.room(), 2, cx),
            ),
            None => high(text::label(), 1),
        };
        let why = high(
            text::small(),
            lines(&self.why, text::small(), self.room(), WHY, cx),
        );
        let why = if why > 0. { why + 4. } else { 0. };
        let foot = if self.price == Val::None && self.of.name.is_empty() {
            0.
        } else {
            34.
        };
        let name = name + code_high(&self.code);
        EDGE + self.seen() + 12. + role + name + why + foot + 12.
    }

    fn seen(&self) -> f32 {
        ((self.wide - 2. * EDGE) * SHAPE).round()
    }

    fn turns(&self, look: &Look) -> Option<Div> {
        let (at, of) = self.among;
        if of < 2 {
            return None;
        }
        let s = self.scale;
        let way = |sign, by: isize| {
            let el = div()
                .size(s.at(TURN))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(|el| el.bg(look.fill.quiet_hover))
                .child(Glyph::new(sign).size(s.at(14.)).color(look.ink.secondary));
            let deed = Deed::Swap { part: self.id, by };
            let id = ("swap", self.id * 2 + usize::from(by > 0));
            let name = if by > 0 { "Next one" } else { "The one before" };
            pressed(id, name, el, deed, &self.does, look)
        };
        let told = say(
            format!("{} of {of}", at + 1),
            text::caption(),
            1,
            look.ink.tertiary,
            s,
        );
        Some(
            div()
                .flex()
                .items_center()
                .flex_none()
                .mr(s.at(-6.))
                .child(way(Sign::Previous, -1))
                .child(told.figures())
                .child(way(Sign::Next, 1)),
        )
    }
}

impl RenderOnce for Piece {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let room = self.room();
        let picture = Pane {
            still: self.picture.clone(),
            corner: radius::card() - px(EDGE),
            scale: s,
        };
        let why = fit(&self.why, text::small(), room, WHY, cx);
        let bare = self.picture.is_none();
        let named = bare.then(|| {
            let name = self.name.known().cloned().unwrap_or_default();
            named(&name, &self.of, self.wide - 2. * EDGE, &look, s, cx)
        });
        let name = match &self.name {
            _ if bare => div(),
            Val::Is(name) => {
                let most = lines(name, text::label(), room, 2, cx);
                let name = fit(name, text::label(), room, 2, cx);
                say(name, text::label(), most, look.ink.primary, s)
            }
            _ => waits(text::label(), room * 0.7, &look, s),
        };
        let price = val(&self.price, text::title(), look.ink.primary, 64., &look, s);
        let turns = self.turns(&look);
        let mark = 118.;
        let foot = div()
            .mt_auto()
            .h(s.at(34.))
            .flex()
            .items_end()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(s.at(8.))
                    .min_w_0()
                    .children(price)
                    .when(turns.is_none(), |el| {
                        el.child(whose(&self.of, mark, &look, s, cx))
                    }),
            )
            .children(turns);
        let free = self.price == Val::None && self.of.name.is_empty();
        let tile = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(look.fill.card)
            .when(self.shelf.over, |el| el.bg(look.fill.quiet_hover))
            .lit(corner, look.edge(Relief::Raised, Reach::Control))
            .child(
                div()
                    .flex_none()
                    .m(s.at(EDGE))
                    .mb_0()
                    .h(s.at(self.seen()))
                    .map(|el| match named {
                        Some(named) => el.child(named),
                        None => el.child(picture.whole()),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .px(s.at(IN))
                    .pt(s.at(12.))
                    .pb(s.at(12.))
                    .when(!self.role.is_empty(), |el| {
                        let role = say(self.role.clone(), text::small(), 1, look.ink.tertiary, s);
                        el.child(role.mb(s.at(2.)))
                    })
                    .child(name)
                    .children(code(&self.code, &look, s))
                    .when(!why.is_empty(), |el| {
                        let why = say(why, text::small(), WHY, look.ink.secondary, s);
                        el.child(why.mt(s.at(4.)))
                    })
                    .when(!free, |el| el.child(foot)),
            );
        let tile = div()
            .w(s.at(self.wide))
            .h(s.at(self.high))
            .flex_none()
            .child(tile);
        let (id, deed) = (("piece", self.id), Deed::Open(self.id));
        pressed(id, self.name.said(), tile, deed, &self.does, &look)
    }
}
