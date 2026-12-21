//! A workspace's chronology is independent of sidebar order and last edit.
use super::{CanvasView, Card, CardId, CardKind, ResourceId, RunsView};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasRun {
    pub root: CardId,
    pub started_ms: u64,
    pub requests: Vec<CardId>,
    pub pages: Vec<CardId>,
    /// Nearest session for each page, including pages reached via a search.
    pub opened_by: HashMap<CardId, CardId>,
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
    pub fn timeline(&self, runs: &RunsView) -> Vec<CanvasRun> {
        let cards: Vec<_> = self
            .cards
            .iter()
            .map(AsRef::as_ref)
            .chain(self.run_cards.values())
            .collect();
        group(
            cards,
            |id| {
                runs.entries
                    .get(&id)
                    .filter(|row| row.key.scope() == self.scope)
                    .map(|row| row.thread)
            },
            |card| {
                self.searches
                    .get(&card.id)
                    .map(|subject| topic(&subject.request().query))
                    .unwrap_or_else(|| topic(&card.title))
            },
        )
    }
}

fn group(
    mut cards: Vec<&Card>,
    thread_for: impl Fn(ResourceId) -> Option<ResourceId>,
    name_for: impl Fn(&Card) -> String,
) -> Vec<CanvasRun> {
    cards.sort_unstable_by_key(|c| c.id);
    cards.dedup_by_key(|c| c.id);
    let mut runs: Vec<CanvasRun> = Vec::new();
    let mut owner = HashMap::new();
    let mut topics = HashMap::new();
    let requests = |c: &Card| matches!(c.kind, CardKind::AgentSession(_) | CardKind::Search(_));
    let by_id: HashMap<_, _> = cards.iter().map(|c| (c.id, *c)).collect();
    let mut threads = HashMap::new();
    for card in &cards {
        if !requests(card) && !matches!(card.kind, CardKind::Page(_)) {
            continue;
        }
        let parent = |c: &Card| c.origin.parent().and_then(|id| by_id.get(&id).copied());
        let thread = if let CardKind::AgentSession(mut id) = card.kind {
            // A conversation beside a page stays with its page.
            if parent(card).is_some_and(|p| matches!(p.kind, CardKind::Page(_))) {
                continue;
            }
            // Only follow saved answer origins while the run is outside
            // the projection cache. The first projected thread wins.
            let mut session = *card;
            for _ in 0..64 {
                if let Some(thread) = thread_for(id) {
                    id = thread;
                    break;
                }
                let Some(answer) =
                    parent(session).filter(|c| matches!(c.kind, CardKind::Answer(_)))
                else {
                    break;
                };
                let Some(previous) = parent(answer) else {
                    break;
                };
                let CardKind::AgentSession(run) = previous.kind else {
                    break;
                };
                id = run;
                session = previous;
            }
            Some(id)
        } else {
            // Only top-level pages and searches start a new row.
            let mut ancestor = parent(card);
            let mut nested = false;
            for _ in 0..64 {
                let Some(p) = ancestor else { break };
                if requests(p) || matches!(p.kind, CardKind::Page(_)) {
                    nested = true;
                    break;
                }
                ancestor = parent(p);
            }
            if nested {
                continue;
            }
            None
        };
        let root = card.id;
        let name = if matches!(card.kind, CardKind::Search(_)) {
            name_for(card)
        } else {
            String::new()
        };
        // Join exact repeats and refinements of a known multi-word subject.
        let related = if let Some(id) = thread {
            threads.get(&id).copied()
        } else {
            topics.get(&name).copied().or_else(|| {
                name.rmatch_indices(' ')
                    .filter(|(at, _)| name[..*at].contains(' '))
                    .find_map(|(at, _)| topics.get(&name[..at]).copied())
            })
        };
        let index = related.unwrap_or_else(|| {
            runs.push(CanvasRun {
                root,
                started_ms: (u128::from_be_bytes(root.bytes()) >> 80) as u64,
                requests: vec![],
                pages: vec![],
                opened_by: HashMap::new(),
            });
            runs.len() - 1
        });
        if !name.is_empty() {
            topics.insert(name, index);
        }
        if let Some(thread) = thread {
            threads.insert(thread, index);
        }
        owner.insert(root, index);
    }
    for card in cards {
        if !requests(card) && !matches!(card.kind, CardKind::Page(_)) {
            continue;
        }
        let mut at = card;
        let mut session = None;
        for _ in 0..=64 {
            if matches!(at.kind, CardKind::AgentSession(_)) {
                session.get_or_insert(at.id);
            }
            if let Some(&i) = owner.get(&at.id) {
                if matches!(card.kind, CardKind::Page(_)) {
                    runs[i].pages.push(card.id);
                    if let Some(session) = session {
                        runs[i].opened_by.insert(card.id, session);
                    }
                } else if owner.contains_key(&card.id) {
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
    fn only_a_shared_thread_joins_agent_turns_even_when_the_origin_is_missing() {
        let session = |n, title| {
            let mut c = card(n, title, Origin::Field);
            c.kind = CardKind::AgentSession(n.into());
            c
        };
        let first = session(1, "Compare cameras");
        let other = session(2, "Compare cameras");
        let follow = session(3, "For travel?");
        let search = card(4, "Lenses", Origin::Agent(follow.id));
        let page = card(5, "", Origin::Result(search.id, 1));
        let rows = group(
            vec![&follow, &search, &first, &page, &other],
            |id| Some(if id == 3.into() { 1.into() } else { id }),
            |c| topic(&c.title),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].requests, [first.id, follow.id]);
        assert_eq!(rows[0].opened_by[&page.id], follow.id);
    }

    #[test]
    fn reopening_a_result_or_reordering_tabs_does_not_move_its_run() {
        let first = card(1, "Kyoto hotels", Origin::Field);
        let other = card(2, "Kyoto", Origin::Field);
        let again = card(3, "kyoto   hotels near station", Origin::Field);
        let result = card(4, "", Origin::Result(again.id, 25));
        let next = card(5, "", Origin::Card(result.id));
        let page = card(6, "", Origin::Field);
        let rows = group(
            vec![&next, &page, &other, &result, &again, &first],
            |_| None,
            |c| topic(&c.title),
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].requests, [first.id, again.id]);
        assert_eq!(rows[0].pages, [result.id, next.id]);
        assert_eq!(rows[1].root, other.id);
        assert_eq!(rows[2].pages, [page.id]);
    }
}
