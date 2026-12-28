//! The words of a picture in the order one reads them. A reader only says
//! where each line is: two columns beside each other must not become one.

/// A line, and where it is, counted from the top left in any one measure.
#[derive(Clone, Debug)]
pub struct Line {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub words: String,
}

/// A line of a table has no longer words than this in one of its columns.
const SHORT: usize = 18;
/// So many lines are tried for where a column ends.
const MOST: usize = 400;

/// The lines, block by block. The cells of a table stay beside each other.
pub fn in_order(mut lines: Vec<Line>) -> String {
    lines.retain(|line| !line.words.trim().is_empty());
    let mut blocks = Vec::new();
    apart(lines, &mut blocks);
    blocks.join("\n\n")
}

/// How high a line usually is here.
fn height(lines: &[Line]) -> f32 {
    let mut all: Vec<f32> = lines.iter().map(|line| line.bottom - line.top).collect();
    all.sort_by(f32::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or_default()
}

/// The widest room between lines that are sorted by where they begin: how many
/// come before it, and how wide it is.
fn gap(lines: &[Line], from: fn(&Line) -> f32, to: fn(&Line) -> f32) -> Option<(usize, f32)> {
    let mut end = to(lines.first()?);
    let mut widest: Option<(usize, f32)> = None;
    for (n, line) in lines.iter().enumerate().skip(1) {
        let wide = from(line) - end;
        if widest.is_none_or(|(_, most)| wide > most) {
            widest = Some((n, wide));
        }
        end = end.max(to(line));
    }
    widest
}

/// The longest part, from the top, that has two columns with room between
/// them. What lies over both, a heading, is no part of it.
fn columns(lines: &[Line], high: f32) -> Option<std::ops::Range<usize>> {
    let mut longest: Option<std::ops::Range<usize>> = None;
    for edge in lines.iter().take(MOST).map(|line| line.right) {
        let (mut from, mut left, mut right) = (0, 0, 0);
        for (n, line) in lines.iter().enumerate() {
            if line.right <= edge {
                left += 1;
            } else if line.left >= edge + high {
                right += 1;
            } else {
                (from, left, right) = (n + 1, 0, 0);
            }
            let long = longest.as_ref().map_or(0, |part| part.len());
            if left > 1 && right > 1 && n + 1 - from > long {
                longest = Some(from..n + 1);
            }
        }
    }
    longest
}

/// Lines beside each other are one row, from left to right.
fn rows(mut lines: Vec<Line>) -> Vec<Vec<Line>> {
    lines.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        let middle = (line.top + line.bottom) / 2.;
        match rows.last_mut() {
            Some(row) if row[0].top < middle && middle < row[0].bottom => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
    }
    rows
}

fn written(rows: &[Vec<Line>], between: &str) -> String {
    let row = |row: &Vec<Line>| {
        let cells: Vec<_> = row.iter().map(|line| line.words.trim()).collect();
        cells.join(between)
    };
    rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

fn short(line: &Line) -> bool {
    line.words.chars().count() <= SHORT
}

/// Two parts beside each other that are one table: their rows are at the same
/// heights, and one of them has only short words.
fn table(left: &[Line], right: &[Line]) -> Option<String> {
    if !left.iter().all(short) && !right.iter().all(short) {
        return None;
    }
    let (many, more) = (rows(left.to_vec()).len(), rows(right.to_vec()).len());
    let all = rows([left, right].concat());
    let whole = many.min(more) > 1 && all.len() == many.max(more) && many.abs_diff(more) <= 1;
    whole.then(|| written(&all, "\t"))
}

fn apart(mut lines: Vec<Line>, blocks: &mut Vec<String>) {
    if lines.is_empty() {
        return;
    }
    let high = height(&lines);
    let row = rows(lines.clone());
    if row.len() == 1 && row[0].iter().all(short) {
        return blocks.push(written(&row, " "));
    }
    lines.sort_by(|a, b| a.left.total_cmp(&b.left));
    if let Some((at, wide)) = gap(&lines, |l| l.left, |l| l.right)
        && wide >= high
    {
        let right = lines.split_off(at);
        if let Some(table) = table(&lines, &right) {
            return blocks.push(table);
        }
        apart(lines, blocks);
        return apart(right, blocks);
    }
    lines.sort_by(|a, b| a.top.total_cmp(&b.top));
    let below = |much: f32| {
        let (at, wide) = gap(&lines, |l| l.top, |l| l.bottom)?;
        (wide > high * much).then_some(0..at)
    };
    let part = below(2.5)
        .or_else(|| columns(&lines, high))
        .or_else(|| below(1.4));
    if let Some(part) = part {
        let below = lines.split_off(part.end);
        let within = lines.split_off(part.start);
        for part in [lines, within, below] {
            apart(part, blocks);
        }
        return;
    }
    // What is left on one height is one line that something parts.
    blocks.push(written(&rows(lines), " "));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(left: f32, top: f32, wide: f32, words: &str) -> Line {
        Line {
            left,
            top,
            right: left + wide,
            bottom: top + 10.,
            words: words.to_owned(),
        }
    }

    #[test]
    fn two_columns_are_read_one_after_the_other() {
        let lines = vec![
            line(0., 0., 300., "A heading over both of them"),
            line(160., 13., 140., "The right one begins here"),
            line(0., 14., 140., "The left one begins here"),
            line(0., 26., 138., "and it goes on for a while"),
            line(160., 26., 120., "and has its own second line"),
            line(0., 38., 300., "Below them both stands this one"),
        ];
        let left = "The left one begins here\nand it goes on for a while";
        let right = "The right one begins here\nand has its own second line";
        assert_eq!(
            in_order(lines),
            format!("A heading over both of them\n\n{left}\n\n{right}\n\nBelow them both stands this one")
        );
    }

    #[test]
    fn a_table_keeps_its_rows_and_plain_lines_stay_lines() {
        let rows = [
            ("Walking boots with a stitched sole", "139.95"),
            ("Rain jacket", "119.00"),
        ];
        let cells = rows.iter().enumerate().flat_map(|(n, (name, price))| {
            let top = n as f32 * 14.;
            [line(200., top + 1., 40., price), line(0., top, 170., name)]
        });
        assert_eq!(
            in_order(cells.collect()),
            "Walking boots with a stitched sole\t139.95\nRain jacket\t119.00"
        );
        let plain = vec![line(0., 12., 90., "two"), line(0., 0., 100., "one")];
        assert_eq!(in_order(plain), "one\ntwo");
        assert_eq!(in_order(Vec::new()), "");
    }
}
