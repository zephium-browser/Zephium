//! What belongs together in a workspace. Things that came from one search, or
//! were opened together, are one subject, and stand as one row that folds.
//! This is the one place that says so: a subject is a group of the canvas.

use std::collections::{HashMap, HashSet};

use zephium_core::ids::GroupId;

use super::*;

/// How many rows a workspace shows before what is not looked at stays folded.
const CALM: usize = 12;
/// How many marks a folded one shows of what is in it.
const MARKS: usize = 3;

/// One subject of the workspace in front.
pub(super) struct Subject {
    pub id: GroupId,
    /// What it is called. Without that, the first thing in it stands for it.
    pub name: Option<SharedString>,
    /// The search it came from.
    pub asked: Option<CardId>,
}

pub(super) fn subject_key(id: GroupId) -> u128 {
    u128::from_be_bytes(id.bytes())
}

impl Shell {
    /// What a card belongs to: what it was opened with, or else what the
    /// search it came from belongs to.
    fn subject_of_card(&self, card: &m::Card, shared: &HashSet<GroupId>) -> GroupId {
        if shared.contains(&card.group) {
            return card.group;
        }
        let mut at = card;
        for _ in 0..32 {
            let parent = at.origin.parent();
            let Some(parent) = parent.and_then(|id| self.store.state.canvas.row(id)) else {
                break;
            };
            at = parent;
        }
        at.group
    }

    pub(super) fn subject_key_of(&self, card: &m::Card) -> u128 {
        subject_key(self.subject_of_card(card, &self.shared_groups()))
    }

    pub(super) fn subject_named(&self, id: GroupId) -> Subject {
        let canvas = &self.store.state.canvas;
        let group = canvas.groups.iter().find(|group| group.id == id);
        let mut inside = canvas.cards.iter().filter(|card| card.group == id);
        let asked = inside.find(|card| matches!(card.kind, CardKind::Search(_)));
        let named = group.map(|group| group.name.trim());
        let named = named.filter(|name| !name.is_empty());
        let words = asked.map(|card| card.title.trim());
        let words = words.filter(|words| !words.is_empty());
        Subject {
            id,
            name: named.or(words).map(|name| name.to_owned().into()),
            asked: asked.map(|card| card.id),
        }
    }

    /// The cards of a subject that the list shows, in its order.
    pub(super) fn cards_of(&self, id: GroupId) -> Vec<CardId> {
        let canvas = &self.store.state.canvas;
        let shared = self.shared_groups();
        let of = |id: &&CardId| canvas.row(**id);
        let rows = canvas.outline.iter();
        rows.filter(|card| of(card).is_some_and(|c| self.subject_of_card(c, &shared) == id))
            .copied()
            .collect()
    }

    fn shared_groups(&self) -> HashSet<GroupId> {
        let canvas = &self.store.state.canvas;
        let mut seen = HashSet::new();
        let rows = canvas.outline.iter().filter_map(|id| canvas.row(*id));
        rows.filter_map(|card| (!seen.insert(card.group)).then_some(card.group))
            .collect()
    }

    /// Puts the rows of the workspace in front together, each subject where
    /// the first of it stood.
    pub(super) fn by_subject(&self, rows: Vec<SidebarRow>) -> Vec<SidebarRow> {
        let canvas = &self.store.state.canvas;
        let shared = self.shared_groups();
        let calm = rows.len() <= CALM;
        let mut order: Vec<(Option<GroupId>, Vec<SidebarRow>)> = Vec::new();
        let mut at: HashMap<GroupId, usize> = HashMap::new();
        for row in rows {
            let card = match row.key {
                RowKey::Item(OutlineKey::Record(id)) => canvas.row(id.into()),
                _ => None,
            };
            let Some(id) = card.map(|card| self.subject_of_card(card, &shared)) else {
                order.push((None, vec![row]));
                continue;
            };
            let n = *at.entry(id).or_insert(order.len());
            match order.get_mut(n) {
                Some((_, rows)) => rows.push(row),
                None => order.push((Some(id), vec![row])),
            }
        }
        let rows = order.into_iter().map(|(id, mut rows)| match id {
            Some(id) if rows.len() > 1 => self.subject_row(id, rows, calm),
            _ => rows.remove(0),
        });
        rows.collect()
    }

    fn subject_row(&self, id: GroupId, mut rows: Vec<SidebarRow>, calm: bool) -> SidebarRow {
        let subject = self.subject_named(id);
        let first = rows.first().map(|row| row.name.clone());
        let name = subject.name.filter(|name| Some(name) != first.as_ref());
        let mut row = match name {
            Some(name) => {
                let sign = match subject.asked {
                    Some(_) => Sign::Search,
                    None => Sign::Canvas,
                };
                let key = RowKey::Subject(subject_key(id));
                SidebarRow::new(key, name, Lead::Sign(sign))
            }
            // It would say the same twice, so the first of it leads the rest.
            None => rows.remove(0),
        };
        let here = |row: &SidebarRow| row.chosen || row.selected;
        let stands = rows.iter().any(here) || here(&row);
        row.arrow = Some(self.subject_open(subject_key(id), stands, calm));
        let mut seen: Vec<SharedString> = Vec::new();
        for inside in &rows {
            let site = crate::media::site(&inside.address).unwrap_or_default();
            // Two parts of one site look alike.
            let mut parts = site.rsplit('.');
            let ends = (parts.next(), parts.next());
            let site = format!(
                "{}.{}",
                ends.1.unwrap_or_default(),
                ends.0.unwrap_or_default()
            );
            let new = !seen.iter().any(|known| **known == *site);
            if row.marks.len() < MARKS && new && matches!(inside.lead, Lead::Picture(_)) {
                seen.push(site.into());
                row.marks.push(inside.lead.clone());
            }
        }
        // Work in it is told while it is folded.
        row.run = row.run.or_else(|| {
            let run = |row: &SidebarRow| match row.lead {
                Lead::Run(run) | Lead::By(run, _) => Some(run),
                _ => row.run,
            };
            rows.iter()
                .filter(|_| row.arrow == Some(false))
                .find_map(run)
        });
        row.moves = true;
        row.inside = rows;
        row
    }
}
