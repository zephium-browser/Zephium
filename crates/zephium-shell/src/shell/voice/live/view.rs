use super::*;
use zephium_core::product::Revision;

pub(super) type Numbers = Vec<(CardId, Revision)>;

pub(super) struct Snapshot {
    /// In the order they are numbered for whoever names them.
    pub cards: Numbers,
    /// In the order they were pointed at.
    pointed: Vec<CardId>,
    found: Vec<(String, String)>,
    pub serial: u64,
    pub heard: String,
}

fn name(s: &str) -> String {
    if zephium_host::voice::contains_recognized_secret(s) || s.contains("://") {
        return String::new();
    }
    let mut value = String::new();
    for c in s.chars().filter(|c| !c.is_control()) {
        if value.len() + c.len_utf8() > 60 {
            break;
        }
        value.push(c)
    }
    value
}

/// The card that lies on top there.
pub(super) fn under(s: &Shell, at: Point) -> Option<CardId> {
    let on = |c: &&Arc<m::Card>| {
        let r = c.bounds.rect();
        at.x >= r.origin.x && at.y >= r.origin.y && at.x < r.end().x && at.y < r.end().y
    };
    s.cards().iter().rev().find(on).map(|c| c.id)
}

impl Snapshot {
    pub fn new(
        s: &Shell,
        selected: &[Selection],
        point: Option<Point>,
        found: Vec<(String, String)>,
    ) -> Self {
        let pointed: Vec<_> = point.and_then(|at| under(s, at)).into_iter().collect();
        let mut cards = Vec::new();
        for id in (pointed.iter().copied())
            .chain(selected.iter().map(|x| x.card))
            .chain(s.visible.iter().copied())
            .chain(s.cards().iter().map(|c| c.id))
        {
            if cards.len() == 32 {
                break;
            }
            if !cards.iter().any(|&(key, _)| key == id)
                && let Some(c) = s.card(id)
            {
                cards.push((id, c.changed))
            }
        }
        cards.sort_by_key(|(id, _)| s.card(*id).map(|c| c.bounds.x));
        Self {
            cards,
            pointed,
            found,
            serial: s.flow_serial(),
            heard: String::new(),
        }
    }

    pub fn describe(&self, s: &Shell, selected: &[Selection]) -> String {
        use zephium_host::voice::{self, Agent, Card};
        // Spend the byte budget on the front and selected cards first,
        // then restore spatial order without renumbering references.
        let mut order: Vec<_> = self.cards.iter().enumerate().collect();
        order.sort_by_key(|(_, (id, _))| {
            if Some(*id) == s.front_card() || self.pointed.contains(id) {
                0
            } else if selected.iter().any(|x| x.card == *id) {
                1
            } else if s.visible.contains(id) {
                2
            } else {
                3
            }
        });
        let cards = order.into_iter().filter_map(|(i, (id, _))| {
            let card = s.card(*id)?;
            let site = s
                .store
                .address(*id)
                .and_then(|a| url::Url::parse(a).ok())
                .filter(core::public_page)
                .and_then(|u| u.host_str().map(name));
            Some(Card {
                reference: i + 1,
                name: name(&card.title),
                site,
                front: Some(*id) == s.front_card(),
                pointed: self.pointed.iter().position(|p| p == id).map(|n| n + 1),
                selected: selected.iter().any(|x| x.card == *id),
            })
        });
        let runs = s
            .store
            .state
            .runs
            .entries
            .values()
            .filter(|run| Some(run.key.workspace) == s.store.scope().0.workspace);
        let agents: Vec<_> = runs
            .clone()
            .filter(|r| r.permission.is_some() || r.needs_page.is_some())
            .chain(runs.filter(|r| r.live && r.permission.is_none() && r.needs_page.is_none()))
            .take(5)
            .map(|r| Agent {
                name: r.by.as_deref().map(name),
                work: name(&r.words),
                state: r.state,
                waiting: r.permission.is_some() || r.needs_page.is_some(),
            })
            .collect();
        let things = s.voice.live.iter().flat_map(|a| &a.points.things);
        let things = things.enumerate().map(|(n, thing)| voice::Pointed {
            reference: format!("#{}", n + 1),
            kind: points::kind(thing.kind),
        });
        voice::describe(
            name(&s.workspace_name()),
            jiff::Zoned::now().datetime().to_string(),
            cards,
            self.found
                .iter()
                .enumerate()
                .map(|(i, (title, site))| voice::Found {
                    number: i + 1,
                    name: name(title),
                    site: name(site),
                }),
            agents,
            things.collect(),
            s.flow.stop.is_some() || !s.outside.is_empty() || !s.asking.is_empty(),
        )
    }

    /// Whether they point at another card than before.
    pub fn points(&mut self, card: CardId) -> bool {
        let new = self.pointed.last() != Some(&card);
        let known = self.cards.iter().any(|(id, _)| *id == card);
        if !new || !known || self.pointed.len() == 4 {
            return false;
        }
        self.pointed.retain(|id| *id != card);
        self.pointed.push(card);
        true
    }

    pub fn is_pointed(&self, card: CardId) -> bool {
        self.pointed.contains(&card)
    }

    fn alone_in_sight(&self, s: &Shell) -> Option<CardId> {
        let there = s.place == Place::Canvas;
        let mut seen = self.cards.iter().filter(|(id, _)| s.visible.contains(id));
        let first = seen.next().filter(|_| there)?.0;
        seen.next().is_none().then_some(first)
    }

    pub fn get(&self, s: &Shell, reference: &str, selected: &[Selection]) -> Option<CardId> {
        let reference = reference.trim();
        let id = match reference {
            // What they look at: what they point at, the page in front, what is
            // chosen, or the one thing in sight.
            "this" => (self.pointed.last().copied())
                .or_else(|| s.front_card())
                .or_else(|| match selected {
                    [x] => Some(x.card),
                    [] => self.alone_in_sight(s),
                    _ => None,
                })?,
            "left" | "right" => {
                let mut options = self.cards.iter().filter(|(id, _)| {
                    if selected.len() > 1 {
                        selected.iter().any(|x| x.card == *id)
                    } else {
                        s.visible.contains(id)
                    }
                });
                let first = if reference == "left" {
                    options.next()
                } else {
                    options.next_back()
                }?
                .0;
                if options.any(|(id, _)| {
                    s.card(*id).map(|c| c.bounds.x) == s.card(first).map(|c| c.bounds.x)
                }) {
                    return None;
                }
                first
            }
            _ if reference.starts_with('@') => {
                self.cards
                    .get(reference[1..].parse::<usize>().ok()?.checked_sub(1)?)?
                    .0
            }
            _ => {
                let mut found = s
                    .cards()
                    .iter()
                    .filter(|c| c.title.eq_ignore_ascii_case(reference));
                let id = found.next()?.id;
                if found.next().is_some() {
                    return None;
                }
                id
            }
        };
        let c = s.card(id)?;
        self.cards.contains(&(id, c.changed)).then_some(id)
    }
}
