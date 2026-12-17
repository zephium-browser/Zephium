use super::{Id, Point, Rect};
use rstar::{AABB, RTree, RTreeObject};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    id: Id,
    rect: Rect,
    order: u64,
}

fn envelope(r: Rect) -> AABB<[f32; 2]> {
    AABB::from_corners([r.origin.x, r.origin.y], [r.end().x, r.end().y])
}

impl RTreeObject for Entry {
    type Envelope = AABB<[f32; 2]>;
    fn envelope(&self) -> Self::Envelope {
        envelope(self.rect)
    }
}

#[derive(Default, Clone, Debug)]
pub struct SpatialIndex {
    items: BTreeMap<Id, Entry>,
    tree: RTree<Entry>,
    sequence: u64,
}

impl SpatialIndex {
    /// Insertion order is paint order. Geometry edits preserve it.
    pub fn set(&mut self, id: Id, rect: Rect) -> bool {
        if !rect.valid() {
            return false;
        }
        let order = if let Some(old) = self.items.get(&id) {
            self.tree.remove(old);
            old.order
        } else {
            self.sequence += 1;
            self.sequence
        };
        let entry = Entry { id, rect, order };
        self.items.insert(id, entry);
        self.tree.insert(entry);
        true
    }
    pub fn remove(&mut self, id: Id) -> Option<Rect> {
        let old = self.items.remove(&id)?;
        self.tree.remove(&old);
        Some(old.rect)
    }
    pub fn rect(&self, id: Id) -> Option<Rect> {
        self.items.get(&id).map(|item| item.rect)
    }
    pub fn items(&self) -> impl Iterator<Item = (Id, Rect)> + '_ {
        self.items.values().map(|e| (e.id, e.rect))
    }
    pub fn query(&self, area: Rect) -> Vec<Id> {
        let mut found: Vec<_> = self
            .tree
            .locate_in_envelope_intersecting(&envelope(area))
            .collect();
        found.sort_unstable_by_key(|e| e.order);
        found.into_iter().map(|e| e.id).collect()
    }
    pub fn hit(&self, p: Point) -> Option<Id> {
        self.tree
            .locate_in_envelope_intersecting(&AABB::from_point([p.x, p.y]))
            .max_by_key(|e| e.order)
            .map(|e| e.id)
    }
    /// Prefer stops whose spans overlap perpendicular to the requested direction.
    pub fn next(&self, from: Option<Id>, direction: Direction) -> Option<Id> {
        let vertical = matches!(direction, Direction::Up | Direction::Down);
        let sign = if matches!(direction, Direction::Up | Direction::Left) {
            -1.
        } else {
            1.
        };
        let axes = |p: Point| if vertical { (p.y, p.x) } else { (p.x, p.y) };
        let Some(here) = from.and_then(|id| self.rect(id)) else {
            return self.reading_order().first().copied();
        };
        let (along, across) = axes(here.center());
        self.items()
            .filter_map(|(id, r)| {
                let (a, b) = axes(r.center());
                let forward = (a - along) * sign;
                let off = (b - across).abs();
                let gap = (off - axes(here.size + r.size).1 / 2.).max(0.);
                (forward > 0.).then_some((id, forward + 3. * gap + 0.1 * off))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
    pub fn reading_order(&self) -> Vec<Id> {
        let mut cards: Vec<_> = self.items().collect();
        cards.sort_by(|(_, a), (_, b)| {
            a.origin
                .y
                .total_cmp(&b.origin.y)
                .then(a.origin.x.total_cmp(&b.origin.x))
        });
        cards.into_iter().map(|(id, _)| id).collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Default, Clone, Debug)]
pub struct Selection {
    pub ids: BTreeSet<Id>,
    pub focus: Option<Id>,
}

impl Selection {
    pub fn select(&mut self, id: Id, toggle: bool) {
        if !toggle {
            self.ids.clear();
        }
        if !self.ids.insert(id) {
            self.ids.remove(&id);
        }
        self.focus = Some(id);
    }
    pub fn marquee(&mut self, index: &SpatialIndex, area: Rect, base: &BTreeSet<Id>) {
        self.ids = base.iter().copied().chain(index.query(area)).collect();
        self.focus = self.ids.first().copied();
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Detail {
    #[default]
    Full,
    Simplified,
    Far,
}

impl Detail {
    pub fn at(self, zoom: f32) -> Self {
        if zoom < 0.5 || (self == Self::Far && zoom <= 0.6) {
            Self::Far
        } else if zoom < 0.8 || (self != Self::Full && zoom <= 0.9) {
            Self::Simplified
        } else {
            Self::Full
        }
    }
}

#[derive(Default)]
pub struct Culling {
    pub near: BTreeSet<Id>,
    pub detail: Detail,
}

impl Culling {
    pub fn update(&mut self, index: &SpatialIndex, view: Rect, zoom: f32) -> Vec<Id> {
        let outer = envelope(view.expand(view.size.scaled(3.)));
        self.near.retain(|id| {
            index.rect(*id).is_some_and(|r| {
                use rstar::Envelope;
                outer.intersects(&envelope(r))
            })
        });
        self.near.extend(index.query(view.expand(view.size)));
        self.detail = self.detail.at(zoom);
        index.query(view)
    }
}
