use super::{Id, Point, Rect, SpatialIndex};
use std::collections::BTreeSet;

const GAP: f32 = 24.;
const AISLE: f32 = 80.;
const GROUP_COLUMNS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub id: Id,
    pub opener: Option<Id>,
    pub rect: Rect,
    pub placed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Id,
    pub cards: Vec<Card>,
}

impl Group {
    pub fn bounds(&self) -> Option<Rect> {
        self.cards.iter().map(|c| c.rect).reduce(Rect::union)
    }
    fn fixed(&self) -> bool {
        self.cards.iter().any(|c| c.placed)
    }
}

/// Groups in creation order, including their durable placement flags.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Layout {
    groups: Vec<Group>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    Duplicate,
    Unknown,
    InvalidGeometry,
}

fn checked(rect: Rect) -> Result<Rect, LayoutError> {
    rect.valid()
        .then_some(rect)
        .ok_or(LayoutError::InvalidGeometry)
}

fn padded(rect: Rect, gap: f32) -> Rect {
    rect.expand(Point::new(gap, gap))
}

impl Layout {
    pub fn restore(groups: Vec<Group>) -> Result<Self, LayoutError> {
        let mut ids = BTreeSet::new();
        let mut roots = BTreeSet::new();
        for group in &groups {
            if group.cards.is_empty() {
                return Err(LayoutError::Unknown);
            }
            if !roots.insert(group.id) {
                return Err(LayoutError::Duplicate);
            }
            for card in &group.cards {
                checked(card.rect)?;
                if !ids.insert(card.id) {
                    return Err(LayoutError::Duplicate);
                }
            }
        }
        Ok(Self { groups })
    }
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }
    pub fn index(&self) -> SpatialIndex {
        let mut index = SpatialIndex::default();
        for card in self.groups.iter().flat_map(|g| &g.cards) {
            index.set(card.id, card.rect);
        }
        index
    }
    fn find(&self, id: Id) -> Option<(usize, &Card)> {
        self.groups
            .iter()
            .enumerate()
            .find_map(|(i, g)| g.cards.iter().find(|c| c.id == id).map(|c| (i, c)))
    }
    /// Moving or resizing by hand pins the card and anchors its group.
    pub fn place(&mut self, id: Id, rect: Rect) -> Result<(), LayoutError> {
        let card = self
            .groups
            .iter_mut()
            .flat_map(|g| &mut g.cards)
            .find(|c| c.id == id)
            .ok_or(LayoutError::Unknown)?;
        card.rect = checked(rect)?;
        card.placed = true;
        Ok(())
    }
    pub fn place_group(&mut self, id: Id, delta: Point) -> Result<(), LayoutError> {
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(LayoutError::Unknown)?;
        for card in &group.cards {
            checked(card.rect.translated(delta))?;
        }
        for card in &mut group.cards {
            card.rect = card.rect.translated(delta);
            card.placed = true;
        }
        Ok(())
    }
    pub fn remove(&mut self, id: Id) -> Option<Card> {
        let (group, _) = self.find(id)?;
        let cards = &mut self.groups[group].cards;
        let card = cards.remove(cards.iter().position(|c| c.id == id)?);
        if cards.is_empty() {
            self.groups.remove(group);
        }
        Some(card)
    }

    pub fn open(&mut self, id: Id, opener: Option<Id>, size: Point) -> Result<Rect, LayoutError> {
        checked(Rect {
            origin: Point::default(),
            size,
        })?;
        if self.find(id).is_some() || self.groups.iter().any(|g| g.id == id) {
            return Err(LayoutError::Duplicate);
        }
        let (group, rect) = if let Some(source) = opener {
            let (i, parent) = self.find(source).ok_or(LayoutError::Unknown)?;
            (i, self.beside(i, parent.rect, size)?)
        } else {
            (self.groups.len(), self.new_group(size)?)
        };
        let card = Card {
            id,
            opener,
            rect,
            placed: false,
        };
        if opener.is_none() {
            self.groups.push(Group {
                id,
                cards: vec![card],
            });
        } else {
            // Plan the entire push before mutating, including world-limit checks.
            let moves = self.pushes(group, rect)?;
            for (i, delta) in moves {
                for c in &mut self.groups[i].cards {
                    c.rect = c.rect.translated(delta);
                }
            }
            self.groups[group].cards.push(card);
        }
        Ok(rect)
    }

    fn new_group(&self, size: Point) -> Result<Rect, LayoutError> {
        let row = self.groups.len() / GROUP_COLUMNS * GROUP_COLUMNS;
        let boxes: Vec<_> = self.groups.iter().filter_map(Group::bounds).collect();
        let right = boxes[row..]
            .iter()
            .map(|r| r.end().x + AISLE)
            .fold(0., f32::max);
        let top = boxes[..row]
            .iter()
            .map(|r| r.end().y + AISLE)
            .fold(0., f32::max);
        checked(Rect {
            origin: Point::new(right, top),
            size,
        })
    }

    fn beside(&self, group: usize, parent: Rect, size: Point) -> Result<Rect, LayoutError> {
        let mut obstacles: Vec<_> = self.groups[group]
            .cards
            .iter()
            .map(|c| padded(c.rect, GAP))
            .collect();
        obstacles.extend(
            self.groups
                .iter()
                .enumerate()
                .filter(|(i, g)| *i != group && g.fixed())
                .flat_map(|(_, g)| g.cards.iter().map(|c| padded(c.rect, AISLE))),
        );
        // Try the opener's edges first. After those fill, use nearby row
        // and column edges so a large family doesn't grow in four long arms.
        let adjacent = |r: Rect, gap: f32| {
            [
                Point::new(r.end().x + gap, r.origin.y),
                Point::new(r.origin.x, r.end().y + gap),
                Point::new(r.origin.x - gap - size.x, r.origin.y),
                Point::new(r.origin.x, r.origin.y - gap - size.y),
            ]
        };
        let clear = |origin: Point| {
            let r = Rect { origin, size };
            (r.valid() && !obstacles.iter().any(|o| o.overlaps(r))).then_some(r)
        };
        if let Some(r) = adjacent(parent, GAP).into_iter().find_map(clear) {
            return Ok(r);
        }
        let distance = |r: Rect| {
            let d = r.center() - parent.center();
            (d.x / (parent.size.x + GAP)).hypot(d.y / (parent.size.y + GAP))
        };
        self.groups[group]
            .cards
            .iter()
            .flat_map(|c| adjacent(c.rect, GAP))
            .filter_map(clear)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .or_else(|| {
                obstacles
                    .iter()
                    .flat_map(|&r| adjacent(r, 0.))
                    .find_map(clear)
            })
            .ok_or(LayoutError::InvalidGeometry)
    }

    fn pushes(&self, source: usize, new: Rect) -> Result<Vec<(usize, Point)>, LayoutError> {
        let mut fixed = Vec::new();
        let mut automatic = Vec::new();
        for (i, g) in self.groups.iter().enumerate() {
            if i == source || g.fixed() {
                fixed.extend(g.cards.iter().map(|c| padded(c.rect, AISLE)));
            } else if let Some(bounds) = g.bounds() {
                automatic.push((i, bounds));
            }
        }
        let mut moves = Vec::new();
        let mut displaced = vec![padded(new, AISLE)];
        // Only move groups touched by this insertion or its chain of pushes.
        while let Some(i) = automatic
            .iter()
            .position(|(_, r)| displaced.iter().any(|d| d.overlaps(*r)))
        {
            let (group, original) = automatic.remove(i);
            let slide = |down: bool| {
                let mut r = original;
                for _ in 0..=fixed.len() + displaced.len() {
                    let Some(block) = displaced.iter().chain(&fixed).find(|b| b.overlaps(r)) else {
                        return Some(r);
                    };
                    if down {
                        r.origin.y = block.end().y;
                    } else {
                        r.origin.x = block.end().x;
                    }
                    if !r.valid() {
                        return None;
                    }
                }
                None
            };
            let rect = match (slide(false), slide(true)) {
                (Some(right), Some(down))
                    if down.origin.y - original.origin.y < right.origin.x - original.origin.x =>
                {
                    down
                }
                (Some(right), _) => right,
                (_, Some(down)) => down,
                _ => return Err(LayoutError::InvalidGeometry),
            };
            moves.push((group, rect.origin - original.origin));
            displaced.push(padded(rect, AISLE));
        }
        Ok(moves)
    }
}

/// Place ordered branches alternately to the right and left of a fixed subject.
/// Each branch is an outward row, with its own trunk connection.
pub fn search_map(
    subject: (Id, Rect),
    branches: &[Vec<(Id, Point)>],
) -> Result<Layout, LayoutError> {
    let (root, rect) = subject;
    checked(rect)?;
    let mut groups = vec![Group {
        id: root,
        cards: vec![Card {
            id: root,
            rect,
            opener: None,
            placed: false,
        }],
    }];
    for side in 0..2 {
        let rows: Vec<_> = branches
            .iter()
            .skip(side)
            .step_by(2)
            .filter(|b| !b.is_empty())
            .map(|b| (b, b.iter().map(|(_, size)| size.y).fold(0., f32::max)))
            .collect();
        let height = rows.iter().map(|(_, h)| h + AISLE).sum::<f32>() - AISLE;
        let mut y = rect.center().y - height / 2.;
        for (row, h) in rows {
            let mut x = if side == 0 {
                rect.end().x + AISLE
            } else {
                rect.origin.x - AISLE
            };
            let mut opener = Some(root);
            let mut cards = Vec::new();
            for &(id, size) in row {
                if side == 1 {
                    x -= size.x;
                }
                let origin = Point::new(x, y + (h - size.y) / 2.);
                cards.push(Card {
                    id,
                    opener,
                    rect: Rect { origin, size },
                    placed: false,
                });
                opener = Some(id);
                x += if side == 0 { size.x + GAP } else { -GAP };
            }
            groups.push(Group {
                id: row[0].0,
                cards,
            });
            y += h + AISLE;
        }
    }
    Layout::restore(groups)
}
