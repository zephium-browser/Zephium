//! A workspace's chronology is independent of sidebar order and last edit.
use super::{CanvasView, Card, CardId, CardKind};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasRun {
    pub root: CardId,
    pub started_ms: u64,
    pub requests: Vec<CardId>,
    pub pages: Vec<CardId>,
}

fn topic(words: &str) -> String {
    words
        .split_whitespace()
        .take(16)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl CanvasView {
    /// Shared by the canvas and tab tree. Grouping changes presentation only.
    pub fn timeline(&self) -> Vec<CanvasRun> {
        let cards: Vec<_> = self
            .cards
            .iter()
            .map(AsRef::as_ref)
            .chain(self.run_cards.values())
            .collect();
        group(cards, |card| {
            self.searches
                .get(&card.id)
                .map(|subject| topic(&subject.request().query))
                .unwrap_or_else(|| topic(&card.title))
        })
    }
}

fn group(mut cards: Vec<&Card>, name_for: impl Fn(&Card) -> String) -> Vec<CanvasRun> {
    cards.sort_unstable_by_key(|c| c.id);
    cards.dedup_by_key(|c| c.id);
    let mut runs: Vec<CanvasRun> = Vec::new();
    let mut owner = HashMap::new();
    let mut topics = HashMap::new();
    let requests = |c: &Card| matches!(c.kind, CardKind::AgentSession(_) | CardKind::Search(_));
    let by_id: HashMap<_, _> = cards.iter().map(|c| (c.id, *c)).collect();
    for card in &cards {
        if !requests(card) && !matches!(card.kind, CardKind::Page(_)) {
            continue;
        }
        let mut ancestor = card.origin.parent();
        let mut root = card.id;
        // Do not assume that origins are ordered or even acyclic.
        for _ in 0..64 {
            let Some(parent) = ancestor.and_then(|id| by_id.get(&id)) else {
                break;
            };
            if requests(parent) || matches!(parent.kind, CardKind::Page(_)) {
                root = parent.id;
            }
            ancestor = parent.origin.parent();
        }
        if root != card.id {
            continue;
        }
        let name = if requests(card) {
            name_for(card)
        } else {
            String::new()
        };
        // Join exact repeats and refinements of a known multi-word subject.
        let related = requests(card)
            .then(|| {
                topics.get(&name).copied().or_else(|| {
                    name.rmatch_indices(' ')
                        .filter(|(at, _)| name[..*at].contains(' '))
                        .find_map(|(at, _)| topics.get(&name[..at]).copied())
                })
            })
            .flatten();
        let index = related.unwrap_or_else(|| {
            runs.push(CanvasRun {
                root,
                started_ms: (u128::from_be_bytes(root.bytes()) >> 80) as u64,
                requests: vec![],
                pages: vec![],
            });
            runs.len() - 1
        });
        if !name.is_empty() {
            topics.insert(name, index);
        }
        owner.insert(root, index);
    }
    for card in cards {
        if !requests(card) && !matches!(card.kind, CardKind::Page(_)) {
            continue;
        }
        let mut at = card;
        for _ in 0..=64 {
            if let Some(&i) = owner.get(&at.id) {
                if matches!(card.kind, CardKind::Page(_)) {
                    runs[i].pages.push(card.id);
                } else if matches!(card.kind, CardKind::AgentSession(_))
                    || owner.contains_key(&card.id)
                {
                    // Searches performed by an agent belong to its answer.
                    runs[i].requests.push(card.id);
                }
                break;
            }
            let Some(parent) = at.origin.parent().and_then(|id| by_id.get(&id)) else {
                break;
            };
            at = parent;
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::product::{Bounds, Origin, PlacedBy, SearchId};
    fn card(index: u128, name: &str, origin: Origin) -> Card {
        Card {
            id: CardId::from(index << 80),
            kind: if name.is_empty() {
                CardKind::Page(index.into())
            } else {
                CardKind::Search(SearchId::generate())
            },
            title: name.into(),
            origin,
            group: index.into(),
            placed_by: PlacedBy::System,
            bounds: Bounds {
                x: 0,
                y: 0,
                width: 500,
                height: 300,
            },
            open: false,
            changed: 0,
        }
    }

    #[test]
    fn reopening_a_result_or_reordering_tabs_does_not_move_its_run() {
        let first = card(1, "Kyoto hotels", Origin::Field);
        let other = card(2, "Kyoto", Origin::Field);
        let again = card(3, "kyoto   hotels near station", Origin::Field);
        let result = card(4, "", Origin::Result(again.id, 25));
        let next = card(5, "", Origin::Card(result.id));
        let page = card(6, "", Origin::Field);
        let rows = group(vec![&next, &page, &other, &result, &again, &first], |c| {
            topic(&c.title)
        });
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].requests, [first.id, again.id]);
        assert_eq!(rows[0].pages, [result.id, next.id]);
        assert_eq!(rows[1].root, other.id);
        assert_eq!(rows[2].pages, [page.id]);
    }
}
