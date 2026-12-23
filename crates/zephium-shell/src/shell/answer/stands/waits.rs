//! What waits for the person. Things that have to go one after the other
//! stand in a row with the way between them, what somebody asks stands in
//! their own words, and what can wait lies at the foot.

use gpui::prelude::FluentBuilder as _;
use zephium_host::cards::runs::{spoken, Wait};
use zephium_ui::parts::answer::{Act, Offered, Passed, Run, Then, There, Waiting};
use zephium_ui::parts::found::{PageCard, Shelf, Still, Whose};
use zephium_ui::tokens::space;

use super::choice::One;
use super::foot::{Go, Leaf};
use super::*;

/// At most this many beside each other.
const ACROSS: usize = 3;
/// How much of the width somebody's question takes beside others.
const ASKED: f32 = 0.42;
/// How much of what can wait has room at the foot.
pub(super) const LATER: usize = 4;

/// All of them, and the first that takes a press. Where none names one, they
/// are only pages to open, and each opens as a whole.
#[derive(Clone, Copy)]
struct All<'a> {
    items: &'a [Wait],
    lead: Option<usize>,
    /// All of it is there, which is said above them once.
    one: bool,
}

/// Where all of it is, if that is one place.
pub(super) fn place_of(items: &[Wait]) -> Option<String> {
    let mut sites = items
        .iter()
        .filter_map(|i| crate::media::site_name(&i.url))
        .filter(|s| !s.is_empty());
    let first = sites.next()?;
    let (mut n, mut one) = (1, true);
    for site in sites {
        n += 1;
        one &= site == first;
    }
    (n > 1 && one).then_some(first)
}

fn asks(item: &Wait) -> bool {
    !item.later && !item.says.is_empty() && (item.says.ends_with('?') || !item.reply.is_empty())
}

impl AnswerLayer {
    pub(super) fn waits(&mut self, layout: &Layout, on: On, cx: &mut Context<Self>) -> AnyElement {
        let Stands::Waits { items, chain } = &layout.stands else {
            return div().into_any_element();
        };
        let s = on.sight.scale;
        let place = place_of(items);
        let all = All {
            items,
            one: place.is_some(),
            lead: (items.iter())
                .any(|i| asks(i) || !i.reply.is_empty() || !i.press.is_empty())
                .then(|| items.iter().position(|i| !i.url.is_empty()))
                .flatten(),
        };
        self.stood = items.iter().filter_map(|i| page_of(i, on)).collect();
        let asked = (0..items.len()).find(|i| asks(&items[*i]) && !chain.contains(i));
        let others: Vec<usize> = (0..items.len())
            .filter(|i| !chain.contains(i) && Some(*i) != asked && !items[*i].later)
            .collect();
        let mut rows: Vec<AnyElement> = vec![];
        let place = place.map(|site| {
            let icon = self.site_mark_of(&site, on);
            There {
                whose: Whose {
                    name: site.into(),
                    icon,
                },
                scale: s,
            }
        });
        if !chain.is_empty() {
            rows.push(self.one_by_one(all, chain, on, cx));
        }
        let mut others = &others[..];
        if let Some(i) = asked {
            // One that would be left alone under them stands beside it too.
            let beside = match others.len() {
                _ if !on.both() => 0,
                3 => 1,
                n => n.min(2),
            };
            // They stand in the order to deal with them.
            let first = others.first().is_some_and(|o| *o < i);
            let gap = APART + NEAR;
            let (left, right) = match beside {
                0 => (on.width.min(LINE), 0.),
                // Its edge is that of the two below.
                1 => {
                    let half = ((on.width - NEAR) / 2.).floor();
                    (on.width - half - gap, half)
                }
                _ => ((on.width * ASKED).round(), on.width * (1. - ASKED) - gap),
            };
            let (near, after) = others.split_at(beside);
            others = after;
            let question = self.waiting(i, all, true, on.wide(left), cx);
            let near = (beside > 0).then(|| self.beside(all, near, beside, on.wide(right), cx));
            rows.push(
                div()
                    .flex()
                    .items_stretch()
                    .gap(s.at(gap))
                    .when(first, |el| el.flex_row_reverse().justify_end())
                    .child(div().flex_none().w(s.at(left)).child(question))
                    .children(near)
                    .into_any_element(),
            );
        }
        if !others.is_empty() {
            let across = match others.len() {
                _ if !on.both() => 1,
                2 | 4 => 2,
                _ => ACROSS,
            };
            rows.push(self.beside(all, others, across, on, cx));
        }
        let later: Vec<usize> = (0..items.len())
            .filter(|i| items[*i].later && !chain.contains(i))
            .collect();
        if later.len() > LATER || !on.free && !later.is_empty() {
            rows.push(self.later_rows(all, &later, on, cx));
        }
        div()
            .flex()
            .flex_col()
            .children(place.map(|place| div().pb(s.of(space::s12())).child(place)))
            .child(div().flex().flex_col().gap(s.at(APART)).children(rows))
            .into_any_element()
    }

    /// Each with the way to the one that waits for it.
    fn one_by_one(
        &mut self,
        all: All,
        chain: &[usize],
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let n = chain.len() as f32;
        let between = Then::LONG + NEAR;
        let row = on.width >= n * 220. + (n - 1.) * between;
        let wide = match row {
            true => ((on.width - (n - 1.) * between) / n).floor(),
            false => on.width,
        };
        let mut parts: Vec<AnyElement> = vec![];
        for (at, i) in chain.iter().enumerate() {
            if at > 0 {
                let then = Then {
                    down: !row,
                    scale: s,
                };
                let then = self.coming(("then", *i), then, on.sight);
                let then = then.flex_none().when(row, |el| el.mx(s.at(NEAR / 2.)));
                parts.push(then.into_any_element());
            }
            let card = self.waiting(*i, all, false, on.wide(wide), cx);
            let place = div().flex_none().w(s.at(wide)).child(card);
            parts.push(place.into_any_element());
        }
        div()
            .flex()
            .when(!row, |el| el.flex_col())
            .items_stretch()
            .children(parts)
            .into_any_element()
    }

    fn beside(
        &mut self,
        all: All,
        these: &[usize],
        across: usize,
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let wide = ((on.width - NEAR * (across as f32 - 1.)) / across as f32).floor();
        let mut rows = vec![];
        for these in these.chunks(across.max(1)) {
            let mut row = div().flex().items_stretch().gap(s.at(NEAR));
            for i in these {
                let card = self.waiting(*i, all, false, on.wide(wide), cx);
                row = row.child(div().flex_none().w(s.at(wide)).child(card));
            }
            rows.push(row);
        }
        // One row alone is as high as what is beside it.
        let alone = rows.len() == 1;
        div()
            .flex()
            .flex_col()
            .gap(s.at(NEAR))
            .children(
                rows.into_iter()
                    .map(|row| row.when(alone, |el| el.flex_1())),
            )
            .into_any_element()
    }

    fn waiting(
        &mut self,
        i: usize,
        all: All,
        asked: bool,
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let item = &all.items[i];
        let page = page_of(item, on);
        let site = crate::media::site_name(&item.url).unwrap_or_default();
        let icon = self.site_mark_of(&site, on);
        // Where it leads is said by itself already.
        let own = |run: &Run| matches!(run, Run::Mark(c) if Some(c.source) == page);
        let mut why = self.runs(on.doc, &item.why, on.sight);
        why.retain(|run| !own(run));
        if let Some(Run::Plain(first)) = why.first_mut() {
            *first = super::super::parts::capital(first).into();
        }
        let steps = item.steps.iter().map(|step| Passed {
            name: step.name.clone().into(),
            passed: step.passed,
            note: spoken(&step.note).into(),
        });
        let press = (all.lead).and_then(|lead| self.press((i, lead == i), item, page, on, cx));
        let card = Waiting {
            id: format!("waits-{i}").into(),
            name: item.name.clone().into(),
            who: item.who.clone().into(),
            whose: (!all.one).then(|| Whose {
                name: site.into(),
                icon,
            }),
            when: super::super::parts::capital(&spoken(&item.when)).into(),
            why,
            says: super::super::parts::capital(&item.says).into(),
            reply: item.reply.clone().into(),
            steps: steps.collect(),
            change: item.change,
            press,
            asked,
            over: self.at == Some(i),
            trace: on.trace.clone(),
            open: self.follows(cx),
            scale: s,
        };
        let one = One {
            is: Offered {
                name: item.name.clone().into(),
                ..Offered::default()
            },
            told: vec![],
            page,
            url: item.url.clone(),
            kept: [&item.name, &spoken(&item.why), &item.url]
                .into_iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join("\n"),
        };
        let card = self.thing(i, &one, card.into_any_element(), on, cx);
        self.coming(("waits", i), card, on.sight)
            .size_full()
            .into_any_element()
    }

    /// The one press it takes.
    fn press(
        &mut self,
        (i, lead): (usize, bool),
        item: &Wait,
        page: Option<Cite>,
        on: On,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if item.url.is_empty() {
            return None;
        }
        let (s, look, card) = (on.sight.scale, on.sight.look, on.doc.card);
        let act = if !item.reply.is_empty() {
            let name = match (item.press.is_empty(), item.who.is_empty()) {
                (false, _) => super::super::parts::capital(&item.press),
                (true, false) => format!("Answer {}", item.who),
                (true, true) => "Answer".to_owned(),
            };
            let (url, words) = (item.url.clone(), item.reply.clone());
            let go = self.act(cx, move |_, cx| {
                cx.emit(AnswerIntent::Reply {
                    card,
                    url: url.clone(),
                    words: words.clone(),
                })
            });
            Act::new(name, go)
        } else if !item.press.is_empty() {
            let go = match page {
                Some(n) => self.turn_to(n, on),
                None => self.lead_to(item.url.clone(), cx),
            };
            Act::new(super::super::parts::capital(&item.press), go)
        } else {
            let go = self.lead_to(item.url.clone(), cx);
            let name = match (asks(item), item.who.is_empty()) {
                (true, false) => format!("Answer {}", item.who),
                (true, true) => "Answer".to_owned(),
                (false, _) => "Open".to_owned(),
            };
            Act::new(name, go)
        };
        let act = if lead { act.main() } else { act };
        Some(act.draw(("press", i), &look, s).into_any_element())
    }

    fn site_mark_of(&mut self, site: &str, on: On) -> Option<Arc<RenderImage>> {
        let source = on
            .doc
            .sources
            .iter()
            .find(|s| s.site.as_ref() == site && s.icon.is_some())?;
        self.tuned(&source.icon, &on.sight.look)
    }

    /// What can wait, as it lies at the foot.
    pub(super) fn later(&mut self, layout: &Layout, on: On) -> Option<Vec<Leaf>> {
        let Stands::Waits { items, chain } = &layout.stands else {
            return None;
        };
        let later: Vec<usize> = (0..items.len())
            .filter(|i| items[*i].later && !chain.contains(i))
            .collect();
        let one = place_of(items).is_some();
        (!later.is_empty()).then(|| match later.len() > LATER {
            true => vec![],
            false => {
                let leaves = later.iter().map(|i| self.leaf_of(&items[*i], one, on));
                leaves.collect()
            }
        })
    }

    fn leaf_of(&mut self, item: &Wait, one: bool, on: On) -> Leaf {
        let site = crate::media::site_name(&item.url).unwrap_or_default();
        let icon = self.site_mark_of(&site, on);
        let when = super::super::parts::capital(&spoken(&item.when));
        let site = if one { String::new() } else { site };
        let name = [when, item.who.clone(), site];
        let name = name.into_iter().find(|s| !s.is_empty());
        let (name, title) = match name {
            Some(name) => (name, item.name.clone()),
            None => (item.name.clone(), String::new()),
        };
        let words = super::super::parts::capital(&spoken(&item.why));
        let page = page_of(item, on);
        Leaf {
            key: key(("later", &item.name)),
            card: PageCard {
                title: title.into(),
                whose: Whose {
                    name: name.into(),
                    icon,
                },
                note: SharedString::default(),
                words: words.into(),
                price: SharedString::default(),
                picture: Still::None,
                wide: 0.,
                high: None,
                shelf: Shelf::default(),
                scale: on.sight.scale,
            },
            go: match page {
                Some(n) => Go::Page(n),
                None if item.url.is_empty() => Go::Nowhere,
                None => Go::Found(AnswerIntent::OpenLink(on.doc.card, item.url.clone())),
            },
        }
    }

    fn later_rows(
        &mut self,
        all: All,
        later: &[usize],
        on: On,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = on.sight.scale;
        let across = if on.both() {
            later.len().clamp(3, 5)
        } else {
            2
        };
        let wide = ((on.width - NEAR * (across as f32 - 1.)) / across as f32).floor();
        let mut rows = vec![];
        for these in later.chunks(across) {
            let leaves: Vec<Leaf> = these
                .iter()
                .map(|i| self.leaf_of(&all.items[*i], all.one, on))
                .collect();
            let high = leaves.iter().map(|l| l.card.height(wide, cx));
            let high = high.fold(0., f32::max);
            let cards: Vec<AnyElement> = leaves
                .into_iter()
                .map(|l| self.leaf(l, (wide, high), on.sight, on.trace, cx))
                .collect();
            rows.push(div().flex().gap(s.at(NEAR)).children(cards));
        }
        div()
            .flex()
            .flex_col()
            .gap(s.at(NEAR))
            .pt(s.of(space::s4()))
            .children(rows)
            .into_any_element()
    }
}

/// The page it is dealt with on, where that was read.
fn page_of(item: &Wait, on: On) -> Option<Cite> {
    let there = |s: &Source| s.url.as_deref() == Some(item.url.as_str());
    let at = on.doc.sources.iter().position(there)?;
    Cite::try_from(at + 1).ok()
}
