//! Where things are: a quiet map with what matters on it. A stop of a day
//! has its number, a place one can take its price, and the one that is taken
//! is the lightest thing on it.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::{Pane, Still};
use crate::tokens::Depth;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone)]
pub struct Pin {
    pub at: (f32, f32),
    /// Its number, or what it costs.
    pub says: SharedString,
    pub name: SharedString,
    pub picture: Still,
    /// It is one of the stops of the days and has a number.
    pub numbered: bool,
    pub strong: bool,
    /// It is where they have to get to from the others.
    pub reach: bool,
    pub part: usize,
}

/// The name of a town or a river, written where it lies.
#[derive(Clone, Default)]
pub struct Written {
    pub at: (f32, f32),
    pub says: SharedString,
    pub town: bool,
}

#[derive(Clone, IntoElement)]
pub struct Places {
    pub name: SharedString,
    pub ground: Still,
    pub names: Vec<Written>,
    pub pins: Vec<Pin>,
    pub wide: f32,
    pub high: f32,
    /// What there is to say of the ground's makers.
    pub credit: SharedString,
    pub does: Option<Does>,
    pub scale: Scale,
}

const PIN: f32 = 24.;
const IN: f32 = 8.;
/// The dot before the name of a place they have to get to.
const DOT: f32 = 8.;
/// A picture on the map, its rim, and the number at its foot.
const ROUND: f32 = 40.;
const RIM: f32 = 2.;
const MARK: f32 = 18.;

impl Places {
    pub fn height(&self) -> f32 {
        name_high(&self.name) + self.high
    }

    fn size(pin: &Pin, cx: &App) -> (f32, f32) {
        let pictured = !matches!(pin.picture, Still::None) && pin.numbered;
        if pictured {
            return (ROUND, ROUND);
        }
        let says = crate::parts::found::width(&pin.says, text::label(), cx);
        let least = if pin.says.is_empty() { MARK } else { PIN };
        let dot = if pin.reach { DOT + 6. } else { 0. };
        ((says + 2. * IN + dot).max(least), least)
    }

    /// Where each stands, so that none hides another: those that would are
    /// moved apart, by as little as it takes.
    fn stand(&self, cx: &App) -> Vec<(f32, f32)> {
        let sizes: Vec<_> = self.pins.iter().map(|p| Self::size(p, cx)).collect();
        let mut at: Vec<_> = self.pins.iter().map(|p| p.at).collect();
        for _ in 0..12 {
            for a in 0..at.len() {
                for b in a + 1..at.len() {
                    let (x, y) = (at[b].0 - at[a].0, at[b].1 - at[a].1);
                    let wide = (sizes[a].0 + sizes[b].0) / 2. + 2.;
                    let high = (sizes[a].1 + sizes[b].1) / 2. + 2.;
                    let (over, under) = (wide - x.abs(), high - y.abs());
                    if over <= 0. || under <= 0. {
                        continue;
                    }
                    if over < under {
                        let by = if x < 0. { -over } else { over } / 2.;
                        (at[a].0, at[b].0) = (at[a].0 - by, at[b].0 + by);
                    } else {
                        let by = if y < 0. { -under } else { under } / 2.;
                        (at[a].1, at[b].1) = (at[a].1 - by, at[b].1 + by);
                    }
                }
            }
        }
        for (at, (wide, high)) in at.iter_mut().zip(sizes) {
            at.0 = at.0.clamp(wide / 2. + 6., self.wide - wide / 2. - 6.);
            at.1 = at.1.clamp(high / 2. + 6., self.high - high / 2. - 6.);
        }
        at
    }

    fn pin(&self, n: usize, at: (f32, f32), look: &Look, cx: &App) -> gpui::AnyElement {
        let (s, pin) = (self.scale, &self.pins[n]);
        let (wide, high) = Self::size(pin, cx);
        let (ground, ink) = match pin.strong {
            true => (look.ink.primary, look.ink.on_ink),
            false => (look.tone.overlay, look.ink.primary),
        };
        let el = div()
            .w(s.at(wide))
            .h(s.at(high))
            .bg(ground)
            .shadow(look.shadow(Depth::Control))
            .lit(s.at(high / 2.), look.edge(Relief::Raised, Reach::Control));
        let says = |size| say(pin.says.clone(), size, 1, ink, s).figures();
        let el = if wide == ROUND && high == ROUND {
            let pane = Pane {
                still: pin.picture.clone(),
                corner: (ROUND / 2. - RIM).into(),
                scale: s,
            };
            let picture = div()
                .absolute()
                .inset(s.at(RIM))
                .rounded(s.at(ROUND / 2. - RIM))
                .overflow_hidden()
                .child(pane.filled());
            let mark = div()
                .absolute()
                .right(s.at(-MARK / 4.))
                .bottom(s.at(-MARK / 4.))
                .min_w(s.at(MARK))
                .h(s.at(MARK))
                .flex()
                .items_center()
                .justify_center()
                .rounded(s.at(MARK / 2.))
                .bg(look.ink.primary)
                .child(say(pin.says.clone(), text::caption(), 1, look.ink.on_ink, s).figures());
            el.child(picture).child(mark)
        } else {
            el.flex()
                .items_center()
                .justify_center()
                .when(pin.reach, |el| {
                    let dot = div().size(s.at(DOT)).rounded_full().bg(look.ink.primary);
                    el.gap(s.at(6.)).child(dot.flex_none())
                })
                .child(says(text::label()))
        };
        div()
            .absolute()
            .left(s.at(at.0 - wide / 2.))
            .top(s.at(at.1 - high / 2.))
            .child(pressed(
                ("pin", n),
                pin.says.clone(),
                el,
                Deed::Open(pin.part),
                &self.does,
                look,
            ))
            .into_any_element()
    }
}

impl RenderOnce for Places {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let pane = Pane {
            still: self.ground.clone(),
            corner: radius::card(),
            scale: s,
        };
        let stand = self.stand(cx);
        let covered = |at: (f32, f32), wide: f32| {
            self.pins.iter().zip(&stand).any(|(pin, to)| {
                let size = Self::size(pin, cx);
                (at.0 - to.0).abs() < (wide + size.0) / 2. + 4.
                    && (at.1 - to.1).abs() < (18. + size.1) / 2.
            })
        };
        let names = self.names.iter().filter_map(|name| {
            let step = if name.town {
                text::label()
            } else {
                text::small()
            };
            let ink = match name.town {
                true => look.ink.secondary,
                false => look.ink.tertiary,
            };
            let wide = crate::parts::found::width(&name.says, step, cx) + 4.;
            let el = div()
                .absolute()
                .left(s.at(name.at.0 - wide / 2.))
                .top(s.at(name.at.1 - 9.))
                .w(s.at(wide))
                .child(say(name.says.clone(), step, 1, ink, s));
            (!covered(name.at, wide)).then_some(el)
        });
        let names: Vec<_> = names.collect();
        // The one that is taken lies over the others.
        let mut order: Vec<usize> = (0..self.pins.len()).collect();
        order.sort_by_key(|i| self.pins[*i].strong);
        let pins = order.iter().map(|i| self.pin(*i, stand[*i], &look, cx));
        let pins: Vec<_> = pins.collect();
        let credit = say(
            self.credit.clone(),
            text::caption(),
            1,
            look.ink.tertiary,
            s,
        );
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .relative()
                    .h(s.at(self.high))
                    .rounded(s.of(radius::card()))
                    .overflow_hidden()
                    .child(pane.filled())
                    .children(names)
                    .children(pins)
                    .child(
                        div()
                            .absolute()
                            .right(s.at(10.))
                            .bottom(s.at(6.))
                            .child(credit),
                    ),
            )
    }
}
