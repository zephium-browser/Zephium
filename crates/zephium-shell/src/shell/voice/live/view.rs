use super::*;
use zephium_core::product::Revision;

pub(super) struct Snapshot {
    cards: Vec<(CardId, Revision)>,
    pointed: Option<CardId>,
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

impl Snapshot {
    pub fn new(s: &Shell, selected: &[Selection], point: Option<Point>) -> Self {
        let pointed = point.and_then(|at| {
            s.cards()
                .iter()
                .rev()
                .find(|c| {
                    let r = c.bounds.rect();
                    at.x >= r.origin.x && at.y >= r.origin.y && at.x < r.end().x && at.y < r.end().y
                })
                .map(|c| c.id)
        });
        let mut cards = Vec::new();
        for id in pointed
            .into_iter()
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
            serial: s.flow_serial(),
            heard: String::new(),
        }
    }

    pub fn describe(&self, s: &Shell, selected: &[Selection]) -> String {
        let mut cards = Vec::new();
        let mut size = 0;
        // Spend the byte budget on the front and selected cards first,
        // then restore spatial order without renumbering references.
        let mut order: Vec<_> = self.cards.iter().enumerate().collect();
        order.sort_by_key(|(_, (id, _))| {
            if Some(*id) == s.front_card() || Some(*id) == self.pointed {
                0
            } else if selected.iter().any(|x| x.card == *id) {
                1
            } else if s.visible.contains(id) {
                2
            } else {
                3
            }
        });
        for (i, (id, _)) in order {
            let Some(card) = s.card(*id) else { continue };
            let site = s
                .store
                .address(*id)
                .and_then(|a| url::Url::parse(a).ok())
                .filter(core::public_page)
                .and_then(|u| u.host_str().map(name));
            let row = serde_json::json!({
                "ref": i+1, "name": name(&card.title), "site": site,
                "front": Some(*id)==s.front_card(), "pointed": Some(*id)==self.pointed,
                "selected": selected.iter().any(|x|x.card==*id)
            });
            size += row.to_string().len() + 1;
            if size > 2700 {
                break;
            }
            cards.push((i, row))
        }
        cards.sort_by_key(|(i, _)| *i);
        let cards: Vec<_> = cards.into_iter().map(|(_, row)| row).collect();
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
            .map(|r| {
                serde_json::json!({
                    "name": r.by.as_deref().map(name), "state": r.state,
                    "waiting": r.permission.is_some() || r.needs_page.is_some()
                })
            })
            .collect();
        let now = jiff::Zoned::now();
        serde_json::json!({
            "workspace": name(&s.workspace_name()), "local_time": now.datetime().to_string(),
            "cards_left_to_right":cards, "agents":agents,
            "question":s.flow.stop.is_some() || !s.outside.is_empty() || !s.asking.is_empty()
        })
        .to_string()
    }
    pub fn get(&self, s: &Shell, reference: &str, selected: &[Selection]) -> Option<CardId> {
        let reference = reference.trim();
        let id = match reference {
            "this" => self.pointed.or(match selected {
                [x] => Some(x.card),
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
