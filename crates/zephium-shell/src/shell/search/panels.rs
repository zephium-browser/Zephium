//! What lies over the map and does not grow with it: a longer look at one
//! thing, a few things side by side, and what something may cost.

use super::draw::Sight;
use super::reads::Seen;
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_search::{Entry, Money, Value};
use zephium_ui::material::{Lit as _, Reach, Relief};
use zephium_ui::movement::arrival;
use zephium_ui::parts::found::{say, Pane, Scale, Still};
use zephium_ui::parts::{Button, ButtonKind, Slider, Typed as _};
use zephium_ui::tokens::{motion, radius, size, space, text, ActiveLook, Depth, Look};

const LOOK_WIDTH: f32 = 420.;
const LOOK_PICTURE: f32 = 220.;
/// Between a thing and the longer look at it.
const BESIDE: f32 = 20.;
/// What can be held against each other even if only one of them says it.
const COMMON: [&str; 6] = ["Price", "Rated", "Date", "Length", "Written by", "Place"];
const COLUMN: f32 = 210.;
const NAMES: f32 = 96.;
/// The field hangs over this much of the canvas.
const TOP: f32 = 64.;

/// A panel over the canvas.
fn panel(look: &Look) -> Div {
    let corner = radius::card();
    div()
        .occlude()
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .lit(corner, look.edge(Relief::Raised, Reach::Panel))
}

/// Its place: the middle of the canvas, near the lower edge.
fn low() -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(space::s24())
        .flex()
        .justify_center()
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

type Act = fn(&mut SearchLayer, &mut Context<SearchLayer>);

fn act(act: Act, cx: &Context<SearchLayer>) -> impl Fn(&mut Window, &mut App) + 'static {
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
        } else if let Some(budget) = self.budget_panel(cx) {
            out.push(budget);
        }
        out
    }

    fn seen_still(&self, seen: Seen) -> Still {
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
            let t = self.looked.elapsed().as_secs_f32() / motion::fold().as_secs_f32();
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
    fn whole_text(&self, e: &Entry) -> Option<String> {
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
    fn facts(&self, e: &Entry) -> Vec<(String, String)> {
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

    /// The same, with what stands beside its name on the map.
    fn compared(&self, e: &Entry) -> Vec<(String, String)> {
        let page = e
            .url
            .as_ref()
            .and_then(|u| self.now.as_ref()?.details.get(u));
        let mut out = Vec::new();
        let mut add = |name: &str, value: Option<String>| {
            out.extend(value.map(|v| (name.to_owned(), v)));
        };
        add("From", e.source.clone());
        add("Written by", page.and_then(|p| p.author.clone()));
        add("Date", e.when.clone());
        add("Length", e.seconds.map(super::draw::clock));
        out.extend(self.facts(e));
        out
    }

    fn marked_entries(&self) -> Vec<Entry> {
        let Some(now) = &self.now else {
            return Vec::new();
        };
        let all = || now.story.branches.iter().flat_map(|b| &b.entries);
        self.marked
            .iter()
            .filter_map(|k| all().find(|e| key(&e.id) == *k).cloned())
            .collect()
    }

    /// The things that are marked: how many, and side by side when asked.
    fn marked_panel(&self, view: Point, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let one = Scale(1.);
        let entries = self.marked_entries();
        let n = entries.len();
        let words = match n {
            1 => "1 marked. Mark another to compare.".to_owned(),
            n => format!("{n} marked"),
        };
        let bar = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .p(space::s8())
            .pl(space::s16())
            .child(say(words, text::body(), 1, look.ink.secondary, one).flex_1())
            .child(
                Button::new("clear-marks", "Clear")
                    .kind(ButtonKind::Bare)
                    .on_press(act(
                        |this, cx| {
                            this.marked.clear();
                            this.compare(false, cx);
                        },
                        cx,
                    )),
            )
            .child(
                Button::new("keep-marks", if n == 1 { "Keep" } else { "Keep all" })
                    .on_press(act(Self::keep_marked, cx)),
            )
            .when(n > 1, |el| {
                let words = if self.comparing { "Fold" } else { "Compare" };
                el.child(
                    Button::new("compare-marks", words)
                        .kind(ButtonKind::Main)
                        .on_press(act(|this, cx| this.compare(!this.comparing, cx), cx)),
                )
            });
        let table = (self.comparing && n > 1).then(|| self.table(&entries, view, &look));
        let weak = cx.weak_entity();
        low()
            .on_children_prepainted(move |all, _, cx| {
                if let Some(sheet) = all.first() {
                    let high = f32::from(sheet.size.height);
                    let _ = weak.update(cx, |this, cx| this.sheet_is(high, cx));
                }
            })
            .child(
                panel(&look)
                    .flex()
                    .flex_col()
                    .max_w(px(view.x - 32.))
                    .min_w(size::sidebar())
                    .children(table)
                    .child(bar),
            )
            .into_any_element()
    }

    fn table(&self, entries: &[Entry], view: Point, look: &Look) -> impl IntoElement + use<> {
        let one = Scale(1.);
        let facts: Vec<Vec<(String, String)>> = entries.iter().map(|e| self.compared(e)).collect();
        // What only one of them says cannot be compared, but for what most
        // things have.
        let mut names: Vec<String> = Vec::new();
        for (name, _) in facts.iter().flatten() {
            let said = facts
                .iter()
                .filter(|f| f.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
                .count();
            if (said > 1 || name == "From" || COMMON.contains(&name.as_str()))
                && !names.iter().any(|n| n.eq_ignore_ascii_case(name))
            {
                names.push(name.clone());
            }
        }
        let column = COLUMN.min((view.x - 64. - NAMES) / entries.len() as f32);
        let cell = |el: Div| {
            el.flex_none()
                .w(px(column))
                .pr(space::s16())
                .overflow_hidden()
        };
        let line = || div().flex().px(space::s16());
        let label = |name: String| {
            say(name, text::small(), 1, look.ink.tertiary, one)
                .flex_none()
                .w(px(NAMES))
        };
        let heads = line()
            .pt(space::s16())
            .pb(space::s8())
            .child(label(String::new()))
            .children(entries.iter().map(|e| {
                cell(div()).child(say(
                    e.title.clone(),
                    text::label(),
                    2,
                    look.ink.primary,
                    one,
                ))
            }));
        // Pictures only where each has one, so nothing stands across a hole.
        let stills: Vec<Still> = entries
            .iter()
            .map(|e| self.seen_still(self.entry_seen(e)))
            .collect();
        let pictured = stills.iter().all(|s| !s.is_none());
        let pictures = pictured.then(|| {
            line()
                .pt(space::s16())
                .child(label(String::new()))
                .children(stills.into_iter().map(|still| {
                    cell(div()).child(div().h(px(column * 0.5)).child(Pane {
                        still,
                        corner: radius::badge(),
                        scale: one,
                    }))
                }))
        });
        let rows = names.into_iter().map(|name| {
            let values: Vec<String> = facts
                .iter()
                .map(|f| {
                    f.iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case(&name))
                        .map_or("–".to_owned(), |(_, v)| v.clone())
                })
                .collect();
            line()
                .py(space::s4())
                .child(label(name))
                .children(values.into_iter().map(|v| {
                    cell(div()).child(say(v, text::body(), 2, look.ink.primary, one).figures())
                }))
        });
        let texts: Vec<Option<String>> = entries.iter().map(|e| self.whole_text(e)).collect();
        let says = texts.iter().any(Option::is_some).then(|| {
            line()
                .py(space::s4())
                .child(label("In short".into()))
                .children(texts.into_iter().map(|t| {
                    cell(div()).child(say(
                        t.unwrap_or("–".into()),
                        text::small(),
                        6,
                        look.ink.secondary,
                        one,
                    ))
                }))
        });
        div()
            .id("compared")
            .max_h(px(view.y * 0.5))
            .overflow_y_scroll()
            .children(pictures)
            .child(heads)
            .children(rows)
            .children(says)
            .child(div().h(space::s8()))
    }

    /// What may be spent, between the lowest and the highest price there is.
    fn budget_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (low_end, high_end, currency) = self.now.as_ref()?.story.prices()?;
        let look = cx.look();
        let one = Scale(1.);
        // Whole steps that read well on a price tag.
        let step = (10f32).powf(((high_end - low_end) / 20.).log10().ceil().max(0.));
        let (from, to) = (
            (low_end / step).ceil() * step,
            (high_end / step).ceil() * step,
        );
        let most = self.budget.unwrap_or(to).clamp(from, to);
        let money = |v: f32| {
            zephium_search::price(&Money {
                amount: format!("{v:.0}"),
                currency: currency.clone(),
            })
        };
        let words = if most >= to {
            "Any price".to_owned()
        } else {
            format!("Up to {}", money(most))
        };
        let at = (most - from) / (to - from).max(f32::EPSILON);
        let weak = cx.weak_entity();
        Some(
            low()
                .child(
                    panel(&look)
                        .flex()
                        .items_center()
                        .gap(space::s12())
                        .py(space::s8())
                        .px(space::s16())
                        .child(
                            say(words, text::label(), 1, look.ink.primary, one)
                                .figures()
                                .flex_none()
                                .w(px(NAMES)),
                        )
                        .child(Slider::new("budget", "What it may cost", at).on_change(
                            move |part, _, cx| {
                                let v = from + (to - from) * part;
                                let v = (v / step).round() * step;
                                let _ = weak.update(cx, |this, cx| {
                                    this.budget = (v < to).then_some(v);
                                    cx.notify();
                                });
                            },
                        )),
                )
                .into_any_element(),
        )
    }
}
