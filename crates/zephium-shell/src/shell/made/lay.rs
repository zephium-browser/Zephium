//! Where the blocks of one piece of work stand: from the left to the right,
//! in the order they came, so that whatever leads to something stands before
//! it. A block goes beside the one before it where both are as wide as one may
//! be, and else under it while there is room for it there.
//! What stands is never moved by what comes after.

use zephium_canvas::model::{Point, Rect};

/// How high a column may become before the next one begins.
const TALL: f32 = 1040.;
/// A column this high is no longer waited for by what begins anew.
const BEGUN: f32 = 620.;
/// Two beside each other are no wider than the widest there is.
const WIDE: f32 = 1100.;
/// Between two columns, where the lines run.
pub(in crate::shell) const BESIDE: f32 = 88.;
/// Between two blocks over each other.
const UNDER: f32 = 48.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Wish {
    pub wide: f32,
    pub high: f32,
    /// It is small and stands beside others of its kind in one row, as
    /// controls do.
    pub small: bool,
    /// It has a line from something and begins where that can be seen.
    pub begins: bool,
    /// It begins a column of its own, no further left than here.
    pub apart: Option<f32>,
}

/// From the corner of the first column.
pub(super) fn lay(wishes: &[Wish]) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::with_capacity(wishes.len());
    let (mut left, mut right) = (0_f32, 0_f32);
    // The row the small ones of this column stand in, and how far it goes.
    let mut row: Option<(f32, f32, f32)> = None;
    // The same of the larger ones that stand beside each other.
    let mut large: Option<(f32, f32)> = None;
    let mut bottom = 0_f32;
    for wish in wishes {
        let wide = right - left;
        let first = bottom == 0.;
        if wish.small
            && let Some((top, end, high)) = row
            && end + UNDER + wish.wide <= left + wide.max(wish.wide * 2. + UNDER)
        {
            let at = Point::new(end + UNDER, top);
            out.push(Rect {
                origin: at,
                size: Point::new(wish.wide, wish.high),
            });
            row = Some((top, at.x + wish.wide, high.max(wish.high)));
            bottom = bottom.max(top + wish.high);
            right = right.max(at.x + wish.wide);
            continue;
        }
        let apart = if wish.begins { BESIDE } else { UNDER };
        if !wish.small
            && wish.apart.is_none()
            && let Some((top, end)) = large
            && end + apart + wish.wide <= left + WIDE
            && top + wish.high <= TALL
        {
            let origin = Point::new(end + apart, top);
            out.push(Rect {
                origin,
                size: Point::new(wish.wide, wish.high),
            });
            large = Some((top, origin.x + wish.wide));
            row = None;
            bottom = bottom.max(top + wish.high);
            right = right.max(origin.x + wish.wide);
            continue;
        }
        let fits = bottom + UNDER + wish.high <= TALL;
        if !first && (!fits || wish.apart.is_some() || (wish.begins && bottom > BEGUN)) {
            // The sentence stands over the first one, and nothing begins under
            // its end.
            left = right.max(super::CROWN);
            left = match wish.apart {
                // No line runs to it.
                Some(least) if !wish.begins => least.max(left + UNDER),
                _ => left + BESIDE,
            };
            right = left;
            bottom = 0.;
        }
        let top = if bottom == 0. { 0. } else { bottom + UNDER };
        let size = Point::new(wish.wide, wish.high);
        let origin = Point::new(left, top);
        out.push(Rect { origin, size });
        row = wish.small.then_some((top, left + wish.wide, wish.high));
        large = (!wish.small).then_some((top, left + wish.wide));
        bottom = top + wish.high;
        right = right.max(left + wish.wide);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_later_moves_nothing() {
        let wish = |wide, high, small, begins| Wish {
            wide,
            high,
            small,
            begins,
            apart: None,
        };
        let all = [
            wish(280., 80., true, false),
            wish(280., 80., true, false),
            wish(980., 640., false, false),
            wish(560., 400., false, true),
            wish(420., 300., false, false),
            wish(700., 700., false, false),
        ];
        let whole = lay(&all);
        for n in 0..all.len() {
            assert_eq!(lay(&all[..n]), whole[..n]);
        }
        for (i, a) in whole.iter().enumerate() {
            for b in &whole[i + 1..] {
                assert!(!a.overlaps(*b), "{a:?} {b:?}");
            }
        }
        // Nothing begins under the sentence that stands over a narrow one.
        let narrow = lay(&[
            wish(620., 900., false, false),
            wish(520., 400., false, true),
        ]);
        assert_eq!(narrow[1].origin.x, super::super::CROWN + BESIDE);
        // Two controls beside each other, and what hangs on them below.
        assert_eq!(whole[1].origin.y, 0.);
        assert_eq!(whole[2].origin, Point::new(0., 128.));
        assert_eq!(whole[3].origin.y, 0.);
        // Two that are narrow beside each other.
        assert_eq!(whole[4].origin, Point::new(whole[3].end().x + 48., 0.));
        assert!(whole[5].origin.x > whole[4].end().x);
    }
}
