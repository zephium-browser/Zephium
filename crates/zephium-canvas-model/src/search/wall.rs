//! A wall of pictures or videos beside the thing they are of. It has no end of
//! its own: more of them only go on where the last ones stop.

use super::Rect;

/// Between two of them, across and down.
pub const GAP: f32 = 10.;
/// How high a row of pictures wants to be, and how much higher one may become
/// to fill its line.
const ROW: f32 = 178.;
const MOST: f32 = 1.35;
/// How wide a film wants to be at least, with the words under it.
const FILM: f32 = 230.;

/// Pictures in rows that all end at the same edge, each whole in its own
/// shape, by how wide they are for their height. The last row is not blown up.
pub fn pictures(shapes: &[f32], wide: f32) -> (Vec<Rect>, f32) {
    let mut out = Vec::with_capacity(shapes.len());
    let mut y = 0.;
    let mut rest = shapes;
    while !rest.is_empty() {
        let (mut n, mut all) = (0, 0.);
        while n < rest.len() && all * ROW + GAP * n.saturating_sub(1) as f32 <= wide {
            all += rest[n].clamp(0.4, 3.);
            n += 1;
        }
        let room = wide - GAP * (n - 1) as f32;
        let is_full = all * ROW >= room;
        let high = if is_full { room / all } else { ROW };
        let high = high.min(ROW * MOST);
        let mut x = 0.;
        for shape in &rest[..n] {
            let across = shape.clamp(0.4, 3.) * high;
            out.push(Rect::new(x, y, across, high));
            x += across + GAP;
        }
        y += high + GAP;
        rest = &rest[n..];
    }
    (out, (y - GAP).max(0.))
}

/// How many films stand beside each other, and how wide each is.
pub fn films(wide: f32, gap: f32) -> (usize, f32) {
    let across = (((wide + gap) / (FILM + gap)).floor() as usize).max(1);
    let each = (wide - gap * (across - 1) as f32) / across as f32;
    (across, each.floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_end_at_one_edge_and_stay_when_more_come() {
        let shapes: Vec<f32> = (0..40).map(|i| 0.5 + (i % 7) as f32 * 0.35).collect();
        let (all, high) = pictures(&shapes, 900.);
        assert_eq!(all.len(), 40);
        let ends = |y: f32| {
            let row = all.iter().filter(|r| r.origin.y == y);
            row.map(|r| r.end().x).fold(0., f32::max)
        };
        let mut tops: Vec<f32> = all.iter().map(|r| r.origin.y).collect();
        tops.dedup();
        for top in &tops[..tops.len() - 1] {
            assert!(
                (ends(*top) - 900.).abs() < 0.5,
                "{top} ends at {}",
                ends(*top)
            );
        }
        assert!(all.iter().all(|r| r.end().y <= high + 0.5));
        // Whole rows are where they were.
        let (few, _) = pictures(&shapes[..20], 900.);
        let last = few.last().unwrap().origin.y;
        for (a, b) in few.iter().zip(&all).filter(|(a, _)| a.origin.y < last) {
            assert_eq!(a, b);
        }
        assert_eq!(pictures(&[], 900.), (Vec::new(), 0.));
        assert_eq!(pictures(&[9.], 900.).0[0].size.y, ROW);
    }

    #[test]
    fn films_fill_the_width() {
        for wide in [240., 600., 900., 1400.] {
            let (across, each) = films(wide, 24.);
            assert!(across as f32 * each + 24. * (across as f32 - 1.) <= wide + 0.5);
            assert!(across == 1 || each >= 230.);
        }
    }
}
