//! How an answer comes. What was asked stands first, where the answer will
//! be said, and the pages stand large under it while they are read.

use gpui::prelude::FluentBuilder as _;
use zephium_ui::parts::found::{PageCard, Shelf, Still, Whose};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::size;

use super::foot::{Go, Leaf, LEAF};
use super::*;

/// How many pages are seen large.
const LARGE: usize = 2;
/// How many more stand under them.
const SMALL: usize = 5;
/// A question longer than this is set smaller.
const LONG: usize = 140;

impl AnswerLayer {
    pub(in super::super) fn asked_large(
        &mut self,
        q: &QuestionCard,
        width: f32,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (s, look) = (sight.scale, sight.look);
        self.settled = look.reduce_motion;
        let asked = zephium_host::cards::runs::regional(&super::super::after::first_line(&q.words));
        let step = if width >= BOTH && asked.chars().count() <= LONG {
            text::display()
        } else {
            text::heading()
        };
        let asked = look::words(asked, step, 4, look.ink.primary, s);
        let asked = self.coming("asked", asked, sight);
        let state = self.state(q, sight).map(IntoElement::into_any_element);
        let now = state.or_else(|| {
            let mark = Glyph::new(Sign::Agent)
                .size(s.of(size::icon_m() + space::s2()))
                .color(look.ink.secondary);
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s12()))
                    .child(mark)
                    .child(look::words(
                        self.step_now()?,
                        text::lead(),
                        2,
                        look.ink.secondary,
                        s,
                    ))
                    .into_any_element(),
            )
        });
        let trace = self.trace(cx);
        let (large, small) = self.leaves_of(q, sight, cx);
        let most = ((width + NEAR) / (LEAF + NEAR)) as usize;
        let small: Vec<_> = small.into_iter().take(SMALL.min(most)).collect();
        let high = small.iter().map(|l| l.card.height(LEAF, cx));
        let high = high.fold(0., f32::max);
        let small: Vec<_> = small
            .into_iter()
            .map(|leaf| self.leaf(leaf, (LEAF, high), sight, &trace, cx))
            .collect();
        let large = self.large(large, width, (sight, &trace), cx);
        div()
            .w(s.at(width))
            .flex()
            .flex_col()
            .child(asked)
            .children(now.map(|now| div().pt(s.of(space::s12())).child(now)))
            .children(large.map(|row| div().pt(s.at(APART)).child(row)))
            .when(!small.is_empty(), |el| {
                let row = div().flex().gap(s.at(NEAR)).children(small);
                el.child(div().pt(s.at(NEAR)).child(row))
            })
            .into_any_element()
    }

    /// The pages that are read for it, those worth their size first.
    pub(super) fn pages_read(
        &mut self,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> (Vec<Leaf>, Vec<Leaf>) {
        let Some(q) = self.question.take() else {
            return Default::default();
        };
        let leaves = self.leaves_of(&q, sight, cx);
        self.question = Some(q);
        leaves
    }

    fn leaves_of(
        &mut self,
        q: &QuestionCard,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> (Vec<Leaf>, Vec<Leaf>) {
        let mut seen = HashSet::new();
        let mut read: Vec<&Hit> = q
            .hits
            .iter()
            .filter(|h| h.fate == Fate::Read && seen.insert(h.url.as_str()))
            .collect();
        // In the order they were opened, so that none takes another's place.
        read.sort_by_key(|h| self.landed.get(&h.url).copied());
        let (mut large, mut small) = (Vec::new(), Vec::new());
        for hit in read {
            let own = || hit.picture.clone().map(super::super::parts::still);
            let picture = match self.look_of(&hit.url, cx) {
                Still::None => own().unwrap_or(Still::None),
                still => still,
            };
            let leaf = Leaf {
                key: key(("page", &hit.url)),
                go: hit.open.clone().map_or(Go::Nowhere, Go::Found),
                card: PageCard {
                    title: hit.title.clone(),
                    whose: Whose {
                        name: hit.site.clone(),
                        icon: self.tuned(&hit.icon, &sight.look),
                    },
                    note: SharedString::default(),
                    words: SharedString::default(),
                    price: SharedString::default(),
                    picture,
                    wide: 0.,
                    shelf: Shelf::default(),
                    scale: sight.scale,
                },
            };
            if leaf.card.picture.is_none() || large.len() >= LARGE {
                small.push(leaf);
            } else {
                large.push(leaf);
            }
        }
        (large, small)
    }

    pub(super) fn large(
        &mut self,
        leaves: Vec<Leaf>,
        width: f32,
        (sight, trace): (&Sight, &Trace),
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if leaves.is_empty() {
            return None;
        }
        let half = ((width - NEAR * (LARGE as f32 - 1.)) / LARGE as f32).round();
        let row: Vec<_> = leaves
            .into_iter()
            .map(|leaf| {
                let high = leaf.card.height(half, cx);
                self.leaf(leaf, (half, high), sight, trace, cx)
            })
            .collect();
        let row = div().flex().gap(sight.scale.at(NEAR)).children(row);
        Some(row.into_any_element())
    }

    /// What the run does right now, in words.
    pub(in super::super) fn step_now(&self) -> Option<SharedString> {
        Some(match self.now.as_ref().map(|n| &n.1)? {
            Now::Working(step) => step.clone(),
            Now::Starting => "Getting started".into(),
            Now::Stopping => "Stopping".into(),
            Now::NeedsPage(_) => "Waiting for a page to open".into(),
            _ => return None,
        })
    }
}
