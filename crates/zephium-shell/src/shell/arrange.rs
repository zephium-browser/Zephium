//! How cards sit when nobody has placed them by hand.
//!
//! A group lays its cards out in short rows, so it is as compact as its count
//! allows and its tray can follow them exactly. Groups then fill shelves in the
//! order they were made. The shelf width only changes at a few counts, so a new
//! card joins the end without the rest moving, and the canvas stays close to
//! the window's shape at 1, 3, 8, 20 or 60 cards.

use zephium_canvas::model::{Point, Rect};

/// Space between cards of one group.
pub const GAP: f32 = 20.;
/// Space between groups.
pub const AISLE: f32 = 112.;
/// The width one page card and its aisle take on a shelf.
const COLUMN: f32 = 480. + AISLE;

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub id: u64,
    pub group: u64,
    pub rect: Rect,
    /// Placed by a person: it stays, and its whole group with it.
    pub fixed: bool,
}

/// How many cards one row of a group holds.
fn columns(n: usize) -> usize {
    match n {
        0..=4 => n.max(1),
        5 | 6 => 3,
        7 | 8 => 4,
        9 => 3,
        10..=16 => 4,
        _ => ((n as f32 * 1.4).sqrt().ceil() as usize).max(4),
    }
}

/// Positions inside one group, from its top left, and the group's size.
fn pack(sizes: &[Point]) -> (Vec<Point>, Point) {
    let cols = columns(sizes.len());
    let mut at = Vec::with_capacity(sizes.len());
    let (mut y, mut width) = (0f32, 0f32);
    for row in sizes.chunks(cols) {
        let mut x = 0.;
        let mut tall = 0f32;
        for s in row {
            at.push(Point::new(x, y));
            x += s.x + GAP;
            tall = tall.max(s.y);
        }
        width = width.max(x - GAP);
        y += tall + GAP;
    }
    (at, Point::new(width, (y - GAP).max(0.)))
}

/// Where every card not placed by a person belongs. Groups in `items` order
/// of first appearance; cards within a group in `items` order.
pub fn arrange(items: &[Item]) -> Vec<(u64, Rect)> {
    let mut groups: Vec<(u64, Vec<&Item>)> = Vec::new();
    for item in items {
        match groups.iter_mut().find(|(g, _)| *g == item.group) {
            Some((_, list)) => list.push(item),
            None => groups.push((item.group, vec![item])),
        }
    }
    let fixed: Vec<Rect> = groups
        .iter()
        .filter(|(_, list)| list.iter().any(|i| i.fixed))
        .filter_map(|(_, list)| list.iter().map(|i| i.rect).reduce(crate::model::union))
        .map(|r| r.expand(Point::new(AISLE / 2., AISLE / 2.)))
        .collect();
    let packed: Vec<_> = groups
        .iter()
        .filter(|(_, list)| !list.iter().any(|i| i.fixed))
        .map(|(_, list)| {
            let sizes: Vec<Point> = list.iter().map(|i| i.rect.size).collect();
            let (at, size) = pack(&sizes);
            (list, at, size)
        })
        .collect();

    let area: f32 = packed
        .iter()
        .map(|(_, _, s)| (s.x + AISLE) * (s.y + AISLE))
        .sum();
    let widest = packed.iter().map(|(_, _, s)| s.x).fold(0., f32::max);
    let shelf = ((area * 1.7).sqrt() / COLUMN).ceil().max(1.) * COLUMN - AISLE;
    let shelf = shelf.max(widest);

    let mut out = Vec::new();
    let (mut x, mut y, mut tall) = (0f32, 0f32, 0f32);
    for (list, at, size) in packed {
        loop {
            if x > 0. && x + size.x > shelf {
                x = 0.;
                y += tall + AISLE;
                tall = 0.;
            }
            let spot = Rect::new(x, y, size.x, size.y);
            match fixed.iter().find(|f| f.overlaps(spot)) {
                Some(f) => x = f.end().x + AISLE / 2.,
                None => break,
            }
            if x > shelf * 4. {
                break;
            }
        }
        for (item, p) in list.iter().zip(at) {
            out.push((
                item.id,
                Rect::new(x + p.x, y + p.y, item.rect.size.x, item.rect.size.y),
            ));
        }
        x += size.x + AISLE;
        tall = tall.max(size.y);
    }
    out
}

/// A tray that follows a group's rows: one rounded band per row.
pub fn tray(cards: &[Rect], pad: f32) -> Vec<Rect> {
    let mut rows: Vec<Rect> = Vec::new();
    let mut sorted = cards.to_vec();
    sorted.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    for r in sorted {
        match rows
            .iter_mut()
            .find(|row| (row.origin.y - r.origin.y).abs() < r.size.y * 0.5)
        {
            Some(row) => *row = crate::model::union(*row, r),
            None => rows.push(r),
        }
    }
    rows.iter()
        .map(|r| r.expand(Point::new(pad, pad)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: u64, group: u64) -> Item {
        Item {
            id,
            group,
            rect: Rect::new(0., 0., 480., 394.),
            fixed: false,
        }
    }

    #[test]
    fn groups_stay_compact_and_a_new_card_moves_nothing_else() {
        let mut items: Vec<Item> = (1..=3).map(|i| page(i, 1)).collect();
        let three = arrange(&items);
        // Three cards of one group share one row: no hole in the tray.
        assert!(three.iter().all(|(_, r)| r.origin.y == 0.));
        items.push(page(9, 9));
        let four = arrange(&items);
        assert_eq!(&four[..3], &three[..]);
        // Nothing overlaps at sixty.
        let many: Vec<Item> = (1..=60).map(|i| page(i, i)).collect();
        let placed = arrange(&many);
        for (i, (_, a)) in placed.iter().enumerate() {
            for (_, b) in &placed[i + 1..] {
                assert!(!a.overlaps(*b));
            }
        }
    }
}
