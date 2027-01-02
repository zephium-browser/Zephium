//! A way from here to there at an hour, as the ticket it will be: who takes
//! one, when it leaves and lands, how long that is and what it costs.

use super::*;
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::found::Shelf;
use crate::tokens::line;
use gpui::{IntoElement, RenderOnce};

#[derive(Clone, Default)]
pub struct Leg {
    pub day: SharedString,
    pub leaves: Val,
    pub from: SharedString,
    pub lands: Val,
    pub to: SharedString,
    pub takes: SharedString,
    /// "Direct", or where one changes.
    pub stops: SharedString,
}

#[derive(Clone, Default)]
pub struct Ticket {
    pub by: Whose,
    pub price: Val,
    /// For whom that is: "for two, there and back".
    pub note: SharedString,
    pub legs: Vec<Leg>,
    pub shelf: Shelf,
}

#[derive(Clone, IntoElement)]
pub struct Tickets {
    pub name: SharedString,
    pub all: Vec<Ticket>,
    pub taken: usize,
    pub wide: f32,
    pub does: Option<Does>,
    pub scale: Scale,
}

const IN: f32 = 20.;
const HEAD: f32 = 54.;
const LEG: f32 = 84.;
const FEET: f32 = 16.;
const LOW: f32 = 46.;
const GAP: f32 = 8.;
const TIME: f32 = 76.;

impl Tickets {
    fn whole(ticket: &Ticket) -> f32 {
        HEAD + LEG * ticket.legs.len().max(1) as f32 + FEET
    }

    pub fn height(&self) -> f32 {
        let Some(taken) = self.all.get(self.taken) else {
            return 0.;
        };
        let others = self.all.len() - 1;
        name_high(&self.name) + Self::whole(taken) + (LOW + GAP) * others as f32
    }

    fn leg(&self, leg: &Leg, look: &Look, s: Scale) -> Div {
        let end = |time: &Val, at: &SharedString, right: bool| {
            let time = val(time, text::heading(), look.ink.primary, 58., look, s);
            div()
                .w(s.at(TIME))
                .flex_none()
                .flex()
                .flex_col()
                .when(right, |el| el.items_end())
                .children(time)
                .child(say(at.clone(), text::small(), 1, look.ink.tertiary, s))
        };
        let dot = || {
            div()
                .size(s.at(5.))
                .flex_none()
                .rounded_full()
                .bg(look.ink.tertiary)
        };
        let way = div()
            .flex()
            .items_center()
            .child(dot())
            .child(div().flex_1().h(line::edge()).bg(look.link))
            .child(dot());
        let middle =
            div()
                .flex_1()
                .min_w_0()
                .px(s.at(10.))
                .child(div().flex().justify_center().h(s.at(18.)).child(
                    say(leg.takes.clone(), text::small(), 1, look.ink.secondary, s).figures(),
                ))
                .child(way)
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .h(s.at(18.))
                        .items_end()
                        .child(say(
                            leg.stops.clone(),
                            text::small(),
                            1,
                            look.ink.tertiary,
                            s,
                        )),
                );
        div()
            .h(s.at(LEG))
            .px(s.at(IN))
            .flex()
            .flex_col()
            .justify_center()
            .child(say(leg.day.clone(), text::small(), 1, look.ink.tertiary, s).mb(s.at(4.)))
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(end(&leg.leaves, &leg.from, false))
                    .child(middle)
                    .child(end(&leg.lands, &leg.to, true)),
            )
    }
}

impl RenderOnce for Tickets {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let mut out = vec![];
        for (i, ticket) in self.all.iter().enumerate() {
            let price = val(
                &ticket.price,
                text::title(),
                look.ink.primary,
                72.,
                &look,
                s,
            );
            let by = div()
                .flex()
                .items_center()
                .gap(s.at(8.))
                .min_w_0()
                .when_some(ticket.by.icon.clone(), |el, icon| {
                    el.child(site_mark(Some(icon), 20., &look, s))
                })
                .child(say(
                    ticket.by.name.clone(),
                    text::label(),
                    1,
                    look.ink.primary,
                    s,
                ));
            if i != self.taken {
                let leg = ticket.legs.first().cloned().unwrap_or_default();
                let hours = match (leg.leaves.known(), leg.lands.known()) {
                    (Some(a), Some(b)) => format!("{a} – {b}  ·  {}", leg.stops),
                    _ => leg.stops.to_string(),
                };
                let row = div()
                    .h(s.at(LOW))
                    .px(s.at(IN))
                    .flex()
                    .items_center()
                    .gap(s.at(12.))
                    .rounded(corner)
                    .hover(|el| el.bg(look.fill.quiet))
                    .child(div().w(s.at(150.)).flex_none().child(by))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(say(hours, text::small(), 1, look.ink.tertiary, s).figures()),
                    )
                    .children(price);
                let (id, name) = (("way", i), ticket.by.name.clone());
                let row = pressed(id, name, row, Deed::Take(i), &self.does, &look);
                out.push((1, row));
                continue;
            }
            let legs = ticket.legs.iter().enumerate().map(|(n, leg)| {
                let el = self.leg(leg, &look, s);
                el.when(n > 0, |el| {
                    el.border_t(line::edge()).border_color(look.guide)
                })
            });
            let note = say(ticket.note.clone(), text::small(), 1, look.ink.tertiary, s);
            let el = div()
                .h(s.at(Self::whole(ticket)))
                .bg(look.fill.card)
                .lit(corner, look.edge(Relief::Raised, Reach::Control))
                .child(
                    div()
                        .h(s.at(HEAD))
                        .px(s.at(IN))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b(line::edge())
                        .border_color(look.guide)
                        .child(by)
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(s.at(8.))
                                .child(note)
                                .children(price),
                        ),
                )
                .children(legs);
            let (id, name) = (("way", i), ticket.by.name.clone());
            let el = pressed(id, name, el, Deed::Open(i), &self.does, &look);
            out.push((0, el));
        }
        // The one that is taken stands first, wherever it was told.
        out.sort_by_key(|(after, _)| *after);
        div()
            .w(s.at(self.wide))
            .children(name_of(&self.name, &look, s))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(s.at(GAP))
                    .children(out.into_iter().map(|(_, el)| el)),
            )
    }
}
