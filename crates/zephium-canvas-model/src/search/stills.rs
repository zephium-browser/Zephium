use crate::Rect;

/// Pictures of one thing stand closer than things that differ.
const TIGHT: f32 = 8.;
/// How high they are for the width they have.
const HIGH: f32 = 0.31;
const LEAST: f32 = 210.;
const MOST: f32 = 340.;
/// How much of itself a picture may lose so that all of them end together.
const LOSS: f32 = 1.18;
/// Whatever is smaller cannot be made out.
const SLIM: f32 = 84.;
/// Fewer than these beside the first show little of a thing.
const ENOUGH: usize = 5;
/// How much of the first one is seen at least.
const WHOLE: f32 = 0.97;
/// How far the others are narrowed for that.
const GIVES: f32 = 0.82;
/// The most columns after the first picture.
const COLUMNS: usize = 6;

/// How high the pictures of a thing stand in `width`. It is the same whatever
/// they are, so what is under them never waits for them.
pub fn stills_high(width: f32) -> f32 {
    (width * HIGH).clamp(LEAST, MOST).round()
}

/// One picture `high`, and after it the others alone or one over another, each
/// in its own shape. They are widened a little so that they end where the
/// sheet does. Where there are too few for that they end early. Those after
/// the first `large` ones are too small to be as high as the row.
pub fn stills(ratios: &[f32], large: usize, width: f32, high: f32) -> Vec<Rect> {
    let Some((first, rest)) = ratios.split_first() else {
        return Vec::new();
    };
    let first = first.clamp(0.6, 1.9) * high;
    let mut best = Best {
        cost: f32::MAX,
        columns: Vec::new(),
    };
    let mut columns = Vec::new();
    let small = ratios.len().saturating_sub(large.max(1));
    let row = Row {
        high,
        room: width - first,
        first,
        small,
    };
    row.try_columns(rest, &mut columns, &mut best);
    let taken: f32 = best.columns.iter().map(|c| c.wide).sum();
    let gaps = TIGHT * best.columns.len() as f32;
    let mut by = ((width - gaps) / (first + taken)).clamp(0.5, LOSS);
    let mut front = first * by;
    if by < WHOLE && taken > 0. {
        // The first one is often a poster with a name from edge to edge, so
        // the others give way for as long as they are still themselves.
        by = ((width - gaps - first * WHOLE) / taken).max(by.min(GIVES));
        front = width - gaps - taken * by;
    }
    let mut out = vec![Rect::new(0., 0., front, high)];
    let mut left = rest.iter();
    for column in &best.columns {
        let x = out.last().map_or(0., |r| r.end().x + TIGHT);
        let wide = column.wide * by;
        let one = *left.next().unwrap_or(&1.);
        let over = match column.two {
            false => high,
            true => (column.wide / shape(one)).round(),
        };
        out.push(Rect::new(x, 0., wide, over));
        if column.two {
            left.next();
            let y = over + TIGHT;
            out.push(Rect::new(x, y, wide, high - y));
        }
    }
    out
}

fn shape(ratio: f32) -> f32 {
    ratio.clamp(0.5, 2.4)
}

#[derive(Clone, Copy)]
struct Column {
    wide: f32,
    /// The shortest side in it.
    least: f32,
    two: bool,
}

struct Best {
    cost: f32,
    columns: Vec<Column>,
}

struct Row {
    high: f32,
    room: f32,
    first: f32,
    /// So many at the end do not stand alone.
    small: usize,
}

impl Row {
    /// Every way to stand them in columns that fits, for there are few.
    fn try_columns(&self, rest: &[f32], columns: &mut Vec<Column>, best: &mut Best) {
        let &Self {
            high,
            room,
            first,
            small,
        } = self;
        let taken: f32 = columns.iter().map(|c| c.wide).sum();
        let gaps = TIGHT * columns.len() as f32;
        let by = (room + first - gaps) / (first + taken);
        // One as high as the first takes the eye from it.
        let alone = columns.iter().filter(|c| !c.two).count() as f32;
        let slim = columns.iter().filter(|c| c.least * by.min(1.) < SLIM);
        let shown = columns
            .iter()
            .map(|c| 1 + usize::from(c.two))
            .sum::<usize>();
        let left = (rest.len() + shown).min(ENOUGH).saturating_sub(shown);
        let cost = 2. * by.max(1. / by).ln()
            + 0.08 * alone
            + 0.2 * slim.count() as f32
            + 0.04 * left as f32;
        if cost < best.cost {
            *best = Best {
                cost,
                columns: columns.clone(),
            };
        }
        if columns.len() == COLUMNS || by < 1. / LOSS {
            return;
        }
        let mut next = |wide: f32, least: f32, two: bool| {
            let least = wide.min(least);
            columns.push(Column { wide, least, two });
            let used = 1 + usize::from(two);
            self.try_columns(&rest[used..], columns, best);
            columns.pop();
        };
        if let [one, two, ..] = rest {
            let (one, two) = (shape(*one), shape(*two));
            let wide = (high - TIGHT) / (1. / one + 1. / two);
            next(wide, wide / one.max(two), true);
        }
        if let [one, ..] = rest
            && rest.len() > small
        {
            next(shape(*one) * high, high, false);
        }
    }
}

#[test]
fn pictures_of_a_thing_end_together_and_none_is_cut_much() {
    let film = [
        0.75, 1.67, 1.5, 1.54, 1.9, 1.78, 1.6, 0.68, 0.68, 0.67, 0.78,
    ];
    let person = [0.71, 2., 1.4, 1.59, 1.5, 0.74, 0.82, 0.56, 0.81];
    let place = [0.75, 0.75, 1.33];
    for ratios in [&film[..], &person, &place] {
        for width in [460., 664., 828., 1028.] {
            let high = stills_high(width);
            let rects = stills(ratios, ratios.len(), width, high);
            assert!(rects.len() >= 2 && rects.len() <= ratios.len());
            let end = rects.iter().map(|r| r.end().x).fold(0., f32::max);
            assert!(end <= width + 0.5, "{end} of {width}");
            if ratios.len() > 3 || width < 1000. {
                assert!(end > width - 1., "{end} of {width}: {rects:?}");
            }
            for (rect, ratio) in rects.iter().zip(ratios) {
                assert!(rect.size.y <= high && rect.end().y <= high + 0.5);
                let shown = rect.size.x / rect.size.y;
                let lost = (shown / ratio).max(ratio / shown);
                assert!(lost < 1.35, "{ratio} as {shown} in {width}");
            }
        }
    }
    // A row does not stop at two while there are more.
    let faces = [1.78, 1.5, 1.33, 0.63, 0.8, 0.7, 0.7, 0.67, 0.81];
    assert!(stills(&faces, 9, 1028., 319.).len() > 4);
    assert!(stills(&[], 0, 900., 279.).is_empty());
    // A single one keeps its shape.
    let one = stills(&[0.7], 1, 1028., 319.);
    assert_eq!(one.len(), 1);
    assert!(one[0].size.x < 300.);
    // Small ones never stand as high as the row.
    let place = [0.75, 1.44, 1.33, 0.75, 1., 0.91, 1., 0.78, 1., 0.8];
    for width in [460., 664., 1028.] {
        let high = stills_high(width);
        let rects = stills(&place, 1, width, high);
        assert!(rects.len() > 2 && rects[1..].iter().all(|r| r.size.y < high * 0.75));
        let end = rects.iter().map(|r| r.end().x).fold(0., f32::max);
        assert!(end > width - 1. && end <= width + 0.5, "{end} of {width}");
    }
}
