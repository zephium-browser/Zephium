//! What lies over the map and does not grow with it: a longer look at one
//! thing.

use super::draw::Sight;
use super::reads::Seen;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_search::{Entry, Value};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::{say, Pane, Scale, Still};
use zephium_ui::parts::{Button, ButtonKind, Typed as _};
use zephium_ui::tokens::{motion, radius, space, text, ActiveLook, Depth, Look};

const LOOK_WIDTH: f32 = 420.;
const LOOK_PICTURE: f32 = 220.;
/// Between a thing and the longer look at it.
const BESIDE: f32 = 20.;
pub(super) const NAMES: f32 = 96.;
/// The field hangs over this much of the canvas.
const TOP: f32 = 64.;

/// A panel over the canvas.
pub(super) fn panel(look: &Look) -> Div {
    let corner = radius::card();
    div()
        .occlude()
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .lit(corner, look.edge(Relief::Raised, Reach::Panel))
}

/// What a value is called and said as, for the facts a search gives.
fn value(fact: &zephium_search::Fact) -> String {
    let said = match &fact.value {
        Value::Text(t) => t.clone(),
        Value::Money(m) => zephium_search::price(m),
        Value::Number(n) => n.to_string(),
        Value::Flag(yes) => if *yes { "Yes" } else { "No" }.into(),
        Value::Series { points } => points.last().map(|(_, v)| v.clone()).unwrap_or_default(),
    };
    match &fact.unit {
        Some(unit) => format!("{said} {unit}"),
        None => said,
    }
}

pub(super) type Act = fn(&mut SearchLayer, &mut Context<SearchLayer>);

pub(super) fn act(act: Act, cx: &Context<SearchLayer>) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = cx.weak_entity();
    move |_, cx| {
        let _ = weak.update(cx, act);
    }
}

impl SearchLayer {
    pub(super) fn panels(
        &mut self,
        view: Point,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(look) = self.look_panel(view, sight, cx) {
            out.push(look);
        } else if !self.marked.is_empty() {
            out.push(self.marked_panel(view, cx));
        } else if self.subject_in(sight.seen) && self.now.is_some() {
            out.push(
                div()
                    .absolute()
                    .bottom(space::s16())
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .gap(space::s8())
                    .child(
                        Button::new("open-results", "Open search page")
                            .kind(ButtonKind::Usual)
                            .size(zephium_ui::parts::ButtonSize::Small)
                            .on_press(act(Self::open_engine, cx)),
                    )
                    .when(self.can_deepen(), |el| {
                        el.child(
                            Button::new("deeper-search", "Look deeper")
                                .kind(ButtonKind::Usual)
                                .size(zephium_ui::parts::ButtonSize::Small)
                                .on_press(act(Self::deepen, cx)),
                        )
                    })
                    .into_any_element(),
            );
        }
        out
    }

    pub(super) fn seen_still(&self, seen: Seen) -> Still {
        match seen {
            Seen::None => Still::None,
            Seen::Coming => Still::Coming,
            Seen::Ready(url) => {
                self.reads
                    .ready(&url)
                    .map_or(Still::Coming, |(i, g, _)| Still::Ready {
                        image: i.clone(),
                        ground: g,
                        seen: 1.,
                    })
            }
        }
    }

    /// All that is known about one thing, without leaving the map.
    fn look_panel(&self, view: Point, sight: &Sight, cx: &mut Context<Self>) -> Option<AnyElement> {
        let spot = self.look?;
        let now = self.now.as_ref()?;
        let look = cx.look();
        let one = Scale(1.);
        let (title, url, source, when, still, words, facts) = match spot {
            Spot::Subject => {
                let about = &now.story.about;
                (
                    about.name.clone(),
                    about.url.clone(),
                    about.source.clone(),
                    None,
                    self.seen_still(self.subject_seen()),
                    about.text.clone(),
                    about.facts.clone(),
                )
            }
            Spot::Cell(arm, i) => {
                let e = self.entry(arm, i)?;
                (
                    e.title.clone(),
                    e.url.clone(),
                    e.source.clone(),
                    e.when.clone(),
                    self.seen_still(self.entry_seen(e)),
                    self.whole_text(e),
                    self.facts(e),
                )
            }
            _ => return None,
        };
        let at = sight.at(self.world(self.rect(spot)?));
        // On the side with more room, level with what it is about.
        let right = view.x - at.end().x;
        let on_right = right >= at.origin.x;
        let room = right.max(at.origin.x) - BESIDE * 2.;
        let width = LOOK_WIDTH.min(view.x - 48.).min(room.max(300.));
        let opens = url.is_some();
        let below = div()
            .flex()
            .flex_col()
            .gap(space::s8())
            .p(space::s16())
            .child(say(title, text::title(), 3, look.ink.primary, one))
            .children(words.map(|w| say(w, text::body(), 8, look.ink.secondary, one)))
            .when(!facts.is_empty(), |el| {
                el.child(
                    div()
                        .pt(space::s4())
                        .children(facts.into_iter().take(6).map(|(name, value)| {
                            div()
                                .flex()
                                .h(space::s24())
                                .items_center()
                                .child(
                                    say(name, text::small(), 1, look.ink.tertiary, one)
                                        .flex_none()
                                        .w(px(NAMES)),
                                )
                                .child(say(value, text::body(), 1, look.ink.primary, one).figures())
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .pt(space::s8())
                    .child(
                        say(
                            match (source, when) {
                                (Some(a), Some(b)) => format!("{a} · {b}"),
                                (a, b) => a.or(b).unwrap_or_default(),
                            },
                            text::small(),
                            1,
                            look.ink.tertiary,
                            one,
                        )
                        .flex_1(),
                    )
                    .child(
                        Button::new("look-close", "Close")
                            .kind(ButtonKind::Bare)
                            .on_press(act(
                                |this, cx| {
                                    this.look = None;
                                    cx.notify();
                                },
                                cx,
                            )),
                    )
                    .when(opens, |el| {
                        el.child(
                            Button::new("look-open", "Open")
                                .kind(ButtonKind::Main)
                                .keys("↩")
                                .on_press(act(
                                    |this, cx| {
                                        if let Some(spot) = this.look {
                                            this.choose(spot, false, None, cx);
                                        }
                                    },
                                    cx,
                                )),
                        )
                    }),
            );
        let t = if look.reduce_motion {
            1.
        } else {
            let t = self.looked.elapsed().as_secs_f32() / motion::lead().as_secs_f32();
            arrival(t.min(1.), 0.)
        };
        // It comes out of the thing, sideways.
        let out = (1. - t) * BESIDE;
        let x = if on_right {
            at.end().x + BESIDE - out
        } else {
            at.origin.x - BESIDE - width + out
        };
        let x = x.clamp(24., (view.x - width - 24.).max(24.));
        // Under the field at the top, and over the edge at the bottom.
        let (top, bottom) = (TOP, view.y - 24.);
        let hangs = at.origin.y < (top + bottom) / 2.;
        let y = at.origin.y.clamp(top, bottom);
        let card = panel(&look)
            .id("look-card")
            .absolute()
            .left(px(x))
            .w(px(width))
            .opacity(t)
            .overflow_y_scroll()
            .map(|el| {
                if hangs {
                    el.top(px(y)).max_h(px(bottom - y))
                } else {
                    let end = at.end().y.clamp(top, bottom);
                    el.bottom(px(view.y - end)).max_h(px(end - top))
                }
            })
            .when(!still.is_none(), |el| {
                el.child(div().p(space::s4()).pb_0().child(
                    div().h(px(LOOK_PICTURE.min(view.y * 0.3))).child(Pane {
                        still,
                        corner: radius::inner(radius::card(), space::s4()),
                        scale: one,
                    }),
                ))
            })
            .child(below);
        Some(
            div()
                .id("look")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.look = None;
                    this.cursor = None;
                    cx.notify();
                }))
                .child(card)
                .into_any_element(),
        )
    }

    /// Everything a page says of itself, where it was read.
    pub(super) fn whole_text(&self, e: &Entry) -> Option<String> {
        let read = e
            .url
            .as_ref()
            .and_then(|u| self.now.as_ref()?.details.get(u))
            .and_then(|d| d.text.clone());
        let found = self.subject().and_then(|s| {
            let item = &s.find(&e.id)?.first.item;
            item.text.clone()
        });
        match (read, found) {
            (Some(a), Some(b)) => Some(if a.len() >= b.len() { a } else { b }),
            (a, b) => a.or(b).or_else(|| e.text.clone()),
        }
    }

    /// What can be held against another thing of its kind.
    pub(super) fn facts(&self, e: &Entry) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if let Some(price) = &e.price {
            out.push(("Price".into(), zephium_search::price(price)));
        }
        if let Some((tenths, count)) = e.rating {
            let of = format!("{}.{} of 5", tenths / 10, tenths % 10);
            out.push((
                "Rated".into(),
                count.map_or(of.clone(), |n| format!("{of}, by {n}")),
            ));
        }
        if let Some(stock) = e.stock {
            out.push(("In stock".into(), if stock { "Yes" } else { "No" }.into()));
        }
        out.extend(e.traits.iter().cloned());
        let given = self
            .subject()
            .and_then(|s| s.find(&e.id))
            .into_iter()
            .flat_map(|h| h.records())
            .flat_map(|r| &r.item.facts);
        for fact in given {
            let known = out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&fact.name));
            if !known && out.len() < 12 {
                out.push((fact.name.clone(), value(fact)));
            }
        }
        out
    }
}
