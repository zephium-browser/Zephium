//! A few things side by side, on what sets them apart.

use super::panels::{act, panel, NAMES};
use super::*;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled,
};
use zephium_search::Entry;
use zephium_ui::parts::found::{say, Pane, Scale, Still};
use zephium_ui::parts::{Button, ButtonKind, Typed as _};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook, Look};

/// What can be held against each other even if only one of them says it.
const COMMON: [&str; 6] = ["Price", "Rated", "Date", "Length", "Written by", "Place"];
const COLUMN: f32 = 210.;

/// One thing said of each: its name, and the value of every one of them.
struct Row {
    name: String,
    values: Vec<Option<String>>,
}

/// What is said of more than one, what differs and what is the same for all.
fn rows(facts: &[Vec<(String, String)>]) -> (Vec<Row>, Vec<String>) {
    let mut apart: Vec<Row> = Vec::new();
    let mut same: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (name, _) in facts.iter().flatten() {
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let of = |f: &Vec<(String, String)>| {
            let found = f.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
            found.map(|(_, v)| v.clone())
        };
        let values: Vec<Option<String>> = facts.iter().map(of).collect();
        let said = values.iter().flatten().count();
        if said == values.len() && values.iter().all(|v| *v == values[0]) {
            same.extend(values.into_iter().next().flatten());
        } else if said > 1 || COMMON.contains(&name.as_str()) {
            let name = name.clone();
            apart.push(Row { name, values });
        }
    }
    (apart, same)
}

/// Which of them costs the least, where that is one of them.
fn lowest(entries: &[Entry]) -> Option<usize> {
    let currency = entries
        .iter()
        .find_map(|e| e.price.as_ref())?
        .currency
        .clone();
    let mut costs: Vec<(usize, f64)> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let Some(price) = &entry.price else { continue };
        if price.currency != currency {
            return None;
        }
        costs.push((i, price.amount.parse().ok()?));
    }
    costs.sort_by(|a, b| a.1.total_cmp(&b.1));
    match costs[..] {
        [(i, least), (_, next), ..] if least < next => Some(i),
        _ => None,
    }
}

/// What to call one beside the others: its name, or where all are one thing
/// as little of what sets it apart as tells them from each other.
fn which(e: &Entry, all: &[Entry]) -> String {
    let Some(short) = &e.short else {
        return e.title.clone();
    };
    if all.iter().any(|o| o.short.is_none()) {
        return e.title.clone();
    }
    let of = |o: &Entry, name: &str| {
        let found = o.traits.iter().find(|t| t.0 == name);
        found.map(|t| t.1.clone())
    };
    // Only what each of them says, and not all the same.
    let names = e.traits.iter().map(|t| t.0.as_str()).filter(|name| {
        let said: Vec<_> = all.iter().map(|o| of(o, name)).collect();
        said.iter().all(Option::is_some) && said.iter().any(|v| *v != said[0])
    });
    let names: Vec<&str> = names.collect();
    let call = |o: &Entry, n: usize| {
        let words: Vec<String> = names[..n].iter().filter_map(|name| of(o, name)).collect();
        words.join(" · ")
    };
    let apart = |n: &usize| {
        let called: HashSet<String> = all.iter().map(|o| call(o, *n)).collect();
        called.len() == all.len()
    };
    let enough = (2.min(names.len())..=names.len()).find(apart);
    enough
        .filter(|n| *n > 0)
        .map_or_else(|| short.clone(), |n| call(e, n))
}

impl SearchLayer {
    /// All that can be said of a thing beside another.
    fn compared(&self, e: &Entry) -> Vec<(String, String)> {
        let details = self.now.as_ref().map(|n| &n.details);
        let page = e.url.as_ref().and_then(|u| details?.get(u));
        let mut out = self.facts(e);
        let mut add = |name: &str, value: Option<String>| {
            out.extend(value.map(|v| (name.to_owned(), v)));
        };
        add("From", e.source.clone());
        add("Written by", page.and_then(|p| p.author.clone()));
        add("Date", e.when.clone());
        add("Length", e.seconds.map(super::draw::clock));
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

    /// The things that are chosen: how many, and side by side when asked.
    pub(super) fn marked_panel(&self, view: Point, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let one = Scale(1.);
        let entries = self.marked_entries();
        let n = entries.len();
        let words = match n {
            1 => "1 chosen. Choose another to compare.".to_owned(),
            n => format!("{n} chosen"),
        };
        // What has no page of its own cannot become a card.
        let pages = entries.iter().filter(|e| e.url.is_some()).count();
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
            .when(self.comparing, |el| {
                el.child(
                    Button::new("close-compare", "Close")
                        .on_press(act(|this, cx| this.compare(false, cx), cx)),
                )
            })
            .when(pages > 0 && pages == n, |el| {
                let words = if n == 1 { "Keep" } else { "Keep all" };
                let kind = if self.comparing {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                };
                el.child(
                    Button::new("keep-marks", words)
                        .kind(kind)
                        .on_press(act(Self::keep_marked, cx)),
                )
            })
            .when(n > 1 && !self.comparing, |el| {
                el.child(
                    Button::new("compare-marks", "Compare")
                        .kind(ButtonKind::Main)
                        .on_press(act(|this, cx| this.compare(true, cx), cx)),
                )
            });
        let table = (self.comparing && n > 1).then(|| self.table(&entries, view, &look));
        let weak = cx.weak_entity();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(space::s24())
            .flex()
            .justify_center()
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
        let (apart, same) = rows(&facts);
        let least = lowest(entries);
        let column = COLUMN.min((view.x - 64. - NAMES) / entries.len() as f32);
        let cell = || {
            div()
                .flex_none()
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
        let alike = entries.iter().all(|e| e.short.is_some());
        let stills: Vec<Still> = entries
            .iter()
            .map(|e| self.seen_still(self.entry_seen(e)))
            .collect();
        let pictured = stills.iter().any(|s| !s.is_none());
        let heads = line()
            .pt(space::s16())
            .pb(space::s8())
            .child(label(String::new()))
            .children(entries.iter().zip(stills).map(|(e, still)| {
                let corner = radius::badge();
                let face = if still.is_none() {
                    // Who sells it stands where the others are seen.
                    let from = e.source.clone().unwrap_or_default();
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(corner)
                        .bg(look.fill.quiet)
                        .child(say(from, text::small(), 1, look.ink.tertiary, one))
                        .into_any_element()
                } else {
                    Pane {
                        still,
                        corner,
                        scale: one,
                    }
                    .into_any_element()
                };
                cell()
                    .flex()
                    .flex_col()
                    .gap(space::s8())
                    .when(pictured, |el| {
                        el.child(div().flex_none().h(px(column * 0.5)).child(face))
                    })
                    .child(say(
                        which(e, entries),
                        text::label(),
                        2,
                        look.ink.primary,
                        one,
                    ))
            }));
        let told = apart.into_iter().map(|row| {
            let price = row.name == "Price";
            let step = if price { text::title() } else { text::body() };
            let values = row.values.into_iter().enumerate().map(|(i, value)| {
                let ink = match value {
                    Some(_) => look.ink.primary,
                    None => look.ink.tertiary,
                };
                let value = value.unwrap_or("–".into());
                cell()
                    .flex()
                    .items_baseline()
                    .gap(space::s8())
                    .child(say(value, step, 2, ink, one).figures())
                    .when(price && least == Some(i), |el| {
                        el.child(
                            say("Lowest", text::small(), 1, look.ink.tertiary, one).flex_none(),
                        )
                    })
            });
            line()
                .items_baseline()
                .py(space::s4())
                .child(label(row.name))
                .children(values)
        });
        let texts: Vec<Option<String>> = entries.iter().map(|e| self.whole_text(e)).collect();
        // One text for all of them says nothing of any, nor does what a shop
        // writes under each kind of the same thing.
        let differ = !alike && texts.iter().any(|t| *t != texts[0]);
        let says = differ.then(|| {
            line()
                .py(space::s4())
                .child(label("In short".into()))
                .children(texts.into_iter().map(|t| {
                    let words = t.unwrap_or("–".into());
                    cell().child(say(words, text::small(), 6, look.ink.secondary, one))
                }))
        });
        let room = px(column * entries.len() as f32);
        let same = (!same.is_empty()).then(|| {
            line()
                .py(space::s4())
                .child(label("The same in all".into()))
                .child(cell().w(room).child(say(
                    same.join(" · "),
                    text::body(),
                    2,
                    look.ink.secondary,
                    one,
                )))
        });
        let list: Div = div()
            .child(heads)
            .children(told)
            .children(says)
            .children(same)
            .child(div().h(space::s8()));
        div()
            .id("compared")
            .max_h(px(view.y * 0.5))
            .overflow_y_scroll()
            .child(list)
    }
}
