//! A whole canvas on one page: every subject as one cover, line by line, each
//! line as wide as the page. They keep the order they have on the canvas.

use crate::{Point, Rect};

/// What the page is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub wide: f32,
    /// What is seen of it at once.
    pub high: f32,
    /// Between two covers of a line, and between two lines.
    pub gap: Point,
    /// The words under a picture.
    pub words: f32,
}

/// A picture is never higher than this.
const MOST: f32 = 430.;
/// The height they have where one scrolls through them.
const PLAIN: f32 = 200.;
/// And no page of them is seen at once that makes one lower. A name still has
/// room under it.
const LEAST: f32 = 110.;
const STEP: f32 = 10.;
/// A few of them do not go from side to side where they would be lower for it.
const WIDTHS: [f32; 6] = [1., 0.92, 0.84, 0.76, 0.68, 0.6];

/// The places of the pictures, in the order of `shapes`: how wide each wants
/// to be over how high. As large as they all fit, and otherwise as large as
/// one likes to look at them.
pub fn lay(shapes: &[f32], page: Page) -> Vec<Rect> {
    let steps = ((MOST - LEAST) / STEP) as usize;
    let sizes = (0..=steps).map(|n| MOST - n as f32 * STEP);
    let ways = sizes.flat_map(|high| WIDTHS.map(|part| (high, part)));
    let all = ways.map(|(high, part)| {
        let wide = page.wide * part;
        lines(shapes, Page { wide, ..page }, high)
    });
    let is_seen =
        |all: &Vec<Rect>| height(all, page) <= page.high && all.iter().all(|at| at.size.y >= LEAST);
    let large = |all: &Vec<Rect>| -> f32 { all.iter().map(|at| at.size.x * at.size.y).sum() };
    let whole = all.filter(is_seen);
    let whole = whole.max_by(|a, b| large(a).total_cmp(&large(b)));
    let mut out = whole.unwrap_or_else(|| lines(shapes, page, PLAIN));
    let wide = out.iter().map(|at| at.end().x).fold(0., f32::max);
    for at in &mut out {
        at.origin.x += (page.wide - wide).max(0.) / 2.;
    }
    out
}

/// So much wider something may be drawn for its line to end where all do.
const WIDER: f32 = 1.3;

/// One line of a few, as wide as the page unless that made them much wider
/// than they are. What would make them too low is left out.
pub fn line(shapes: &[f32], page: Page, (least, most): (f32, f32)) -> Vec<Rect> {
    let full = |n: usize| {
        let wide: f32 = shapes[..n].iter().sum();
        (page.wide - page.gap.x * n.saturating_sub(1) as f32) / wide.max(0.1)
    };
    let mut n = shapes.len();
    while n > 1 && full(n) < least {
        n -= 1;
    }
    let high = full(n).min(most);
    let wider = if full(n) < most * WIDER {
        full(n)
    } else {
        high
    };
    let mut left = 0.;
    let places = shapes[..n].iter().map(|shape| {
        let at = Rect::new(left, 0., shape * wider, high);
        left += at.size.x + page.gap.x;
        at
    });
    places.collect()
}

/// How high the page is with all of them.
pub fn height(all: &[Rect], page: Page) -> f32 {
    let end = all.iter().map(|at| at.end().y).fold(0., f32::max);
    if all.is_empty() {
        0.
    } else {
        end + page.words
    }
}

/// Breaks them into lines that are all full, so that the heights are as near
/// to `high` as they can be. The last one is no exception: nobody likes a page
/// that ends in one lost picture.
fn lines(shapes: &[f32], page: Page, high: f32) -> Vec<Rect> {
    let full = |from: usize, to: usize| {
        let wide: f32 = shapes[from..to].iter().sum();
        (page.wide - page.gap.x * (to - from - 1) as f32) / wide.max(0.1)
    };
    // For each count of them: how good the best way is, and where its last
    // line begins.
    let mut best: Vec<(f32, usize)> = vec![(0., 0)];
    for to in 1..=shapes.len() {
        let mut way = (f32::MAX, to - 1);
        for from in (0..to).rev() {
            let line = full(from, to);
            let off = (line.max(1.) / high).ln();
            let cost = best[from].0 + off * off;
            if cost < way.0 {
                way = (cost, from);
            }
            if line < high / 3. {
                break;
            }
        }
        best.push(way);
    }
    let mut ends = Vec::new();
    let mut end = shapes.len();
    while end > 0 {
        ends.push((best[end].1, end));
        end = best[end].1;
    }
    let mut out: Vec<Rect> = Vec::with_capacity(shapes.len());
    let mut top = 0.;
    for (from, to) in ends.into_iter().rev() {
        let line = full(from, to).min(MOST);
        let mut left = 0.;
        for shape in &shapes[from..to] {
            let wide = shape * line;
            out.push(Rect::new(left, top, wide, line));
            left += wide + page.gap.x;
        }
        top += line + page.words + page.gap.y;
    }
    out
}

/// The next one from `at` toward `to`, as the arrow keys go.
pub fn next(all: &[Rect], at: usize, to: Point) -> Option<usize> {
    let here = all.get(at)?;
    if to.x != 0. {
        let next = at.checked_add_signed(to.x.signum() as isize)?;
        return (next < all.len()).then_some(next);
    }
    let line = |r: &Rect| r.origin.y;
    let beyond = |r: &&Rect| (line(r) - line(here)) * to.y > 1.;
    let lines = all.iter().filter(beyond).map(line);
    let near = |a: f32, b: f32| (a - line(here)).abs() < (b - line(here)).abs();
    let there = lines.reduce(|a, b| if near(b, a) { b } else { a })?;
    let off = |r: &Rect| (r.center().x - here.center().x).abs();
    let of_line = all.iter().enumerate().filter(|(_, r)| line(r) == there);
    let nearest = of_line.min_by(|a, b| off(a.1).total_cmp(&off(b.1)));
    nearest.map(|(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Page = Page {
        wide: 1000.,
        high: 700.,
        gap: Point::new(20., 20.),
        words: 40.,
    };

    #[test]
    fn a_line_of_a_few_is_never_too_low_nor_too_high() {
        let one = line(&[1.5], PAGE, (150., 210.));
        assert_eq!((one.len(), one[0].size.y), (1, 210.));
        let four = line(&[2.1; 4], PAGE, (150., 210.));
        assert_eq!(four.len(), 3);
        assert!((four[2].end().x - PAGE.wide).abs() < 0.1 && four[0].size.y >= 150.);
        assert!(line(&[], PAGE, (150., 210.)).is_empty());
    }

    #[test]
    fn full_lines_are_as_wide_as_the_page_and_a_few_fill_it() {
        let many = lay(&[1.5; 40], PAGE);
        assert_eq!(many.len(), 40);
        let first: Vec<_> = many.iter().filter(|r| r.origin.y == 0.).collect();
        assert!((first.last().unwrap().end().x - PAGE.wide).abs() < 0.1);
        assert!(many
            .iter()
            .all(|r| (LEAST..PLAIN * 1.4).contains(&r.size.y)));
        assert!(height(&many, PAGE) > PAGE.high);
        // Few are as large as fits, and none is blown up.
        let few = lay(&[1.5, 1.5, 2.], PAGE);
        assert!(height(&few, PAGE) <= PAGE.high);
        assert!(few[0].size.y > PLAIN);
        let end = |r: &Rect| (r.end().x - PAGE.wide).abs() < 0.1;
        assert!(many.last().is_some_and(end));
        assert!(lay(&[1.5], PAGE)[0].size.y <= MOST);
        assert!(lay(&[], PAGE).is_empty());
    }

    #[test]
    fn a_workspace_of_fifteen_subjects_is_seen_in_one_look() {
        let all = lay(&[1.5; 15], PAGE);
        assert!(height(&all, PAGE) <= PAGE.high);
        assert!(all.iter().all(|r| r.size.y >= LEAST));
    }

    #[test]
    fn the_arrows_go_to_the_neighbours() {
        let all = lay(&[1.5; 9], PAGE);
        let line = all.iter().filter(|r| r.origin.y == 0.).count();
        assert_eq!(next(&all, 0, Point::new(1., 0.)), Some(1));
        assert_eq!(next(&all, 0, Point::new(-1., 0.)), None);
        assert_eq!(next(&all, 0, Point::new(0., 1.)), Some(line));
        assert_eq!(next(&all, line, Point::new(0., -1.)), Some(0));
        assert_eq!(next(&all, 0, Point::new(0., -1.)), None);
    }
}
