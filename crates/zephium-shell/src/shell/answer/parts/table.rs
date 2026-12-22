//! Things against what decides between them.

use std::ops::Range;

use super::*;

/// Words that only say nobody knows.
pub(in crate::shell::answer) fn empty(words: &str) -> bool {
    let words = words.trim().to_lowercase();
    let says = ["not ", "unknown", "n/a", "no data"];
    let about = [
        "specified",
        "stated",
        "listed",
        "shown",
        "given",
        "known",
        "found",
        "available",
    ];
    words.chars().all(|c| !c.is_alphanumeric())
        || says.iter().any(|s| words.starts_with(s))
            && words.split(' ').count() <= 4
            && (!words.starts_with("not ") || about.iter().any(|a| words.contains(a)))
}

/// Where the number in these words is, with what it counts: "$249.00",
/// "30 hours" in "30 hours with ANC on". All of them, when they are little
/// more than that.
pub(in crate::shell::answer) fn figure(words: &str) -> Option<Range<usize>> {
    const COUNTS: [&str; 18] = [
        "h", "hour", "hours", "min", "minutes", "day", "days", "night", "nights", "km", "kwh",
        "wh/km", "kg", "g", "mm", "cm", "euros", "dollars",
    ];
    let number = |w: &str| {
        let bare = w.trim_start_matches(['$', '€', '£', '¥', '~', '−', '-', '(']);
        bare.starts_with(|c: char| c.is_ascii_digit())
    };
    let mut at = 0;
    let tokens = words.split(' ').map(|w| {
        let from = at;
        at += w.len() + 1;
        (from, w)
    });
    let tokens: Vec<(usize, &str)> = tokens.collect();
    // The 3 of a "Model 3" counts nothing.
    let (from, end) = tokens.iter().enumerate().find_map(|(i, (from, w))| {
        let end = from + w.len();
        let unit = tokens.get(i + 1).filter(|(_, unit)| {
            let name = unit.trim_end_matches([',', ';', '.', ')']).to_lowercase();
            COUNTS.contains(&name.as_str()) || matches!(*unit, "€" | "$" | "£")
        });
        let priced = w.contains(['$', '€', '£', '¥', '%']);
        (number(w) && (unit.is_some() || priced || *from == 0))
            .then(|| (*from, unit.map_or(end, |(next, u)| next + u.len())))
    })?;
    let little = words.chars().count() <= 16
        && from == 0
        && words.chars().filter(|c| c.is_alphabetic()).count() <= 8;
    Some(if little { 0..words.len() } else { from..end })
}

impl AnswerLayer {
    pub(super) fn table(
        &self,
        block: &Block,
        sight: &Sight,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let Part::Table {
            title,
            columns,
            rows,
            sources,
            pick,
        } = &block.part
        else {
            return None;
        };
        let id = block.id;
        let doc = self.doc.as_ref().map(|(d, _)| d);
        let cell = |r: usize, c: usize, cell: &Cell| {
            let words = cell.words();
            // What nobody knows is left blank.
            let item = rows
                .get(r)
                .and_then(|row| row.first())
                .and_then(|name| match name {
                    Cell::Observed(_, n) => Some(*n),
                    _ => None,
                });
            let words = if item.is_none() && empty(words) {
                String::new()
            } else {
                capital(words)
            };
            look::GridCell {
                figure: figure(&words),
                words: words.into(),
                source: match cell {
                    Cell::Observed(_, n) => Some(*n),
                    Cell::Label(_) => item,
                    _ => None,
                },
                new: self.fresh(id, r << 6 | c),
            }
        };
        let sum = |name: &str| {
            let name = name.trim().to_lowercase();
            name.starts_with("left")
                || name.ends_with("total")
                || [
                    "total",
                    "gesamt",
                    "razem",
                    "suma",
                    "łącznie",
                    "subtotal",
                    "sous-total",
                ]
                .iter()
                .any(|prefix| name.starts_with(prefix))
        };
        // A pick that stayed while the words moved on is no pick any more.
        let was = self.first.as_ref().and_then(|f| f.picks.get(&id));
        let old = was == Some(pick) && doc.is_some_and(|d| self.outdated(d));
        let named = |row: &Vec<Cell>| row.first().map(|c| c.words().clone()).unwrap_or_default();
        // A row that says nothing about half of them or more compares nothing.
        let rows: Vec<(usize, &Vec<Cell>)> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                if matches!(row.first(), Some(Cell::Observed(..))) {
                    return true;
                }
                let blank = row.iter().skip(1).filter(|c| empty(c.words())).count();
                let mut said = row.iter().skip(1).map(Cell::words);
                let first = said.next();
                // Nor does one that says the same about all of them.
                let same = pick.is_some() && row.len() > 2 && said.all(|w| Some(w) == first);
                !same && blank * 2 < row.len().saturating_sub(1).max(1)
            })
            .collect();
        if rows.is_empty() {
            return None;
        }
        let sums: Vec<bool> = rows.iter().map(|(_, row)| sum(&named(row))).collect();
        // Amounts beside what they rest on are added up, not chosen from.
        let chosen = !sums.contains(&true);
        let grid = look::Grid {
            id,
            heads: columns.clone(),
            pictures: Vec::new(),
            rows: rows
                .iter()
                .map(|&(r, row)| {
                    let cells = row.iter().enumerate().skip(1);
                    (named(row), cells.map(|(c, one)| cell(r, c, one)).collect())
                })
                .collect(),
            sums,
            pick: pick.filter(|p| *p > 0 && *p < columns.len() && !old && chosen),
            from: self.pick_from(id),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = if title.is_empty() {
            "Side by side".into()
        } else {
            title.clone()
        };
        Some(Drawn::new(name, look::Living::grid(grid)).from(sources.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::{capital, empty, figure};

    #[test]
    fn a_number_is_found_with_what_it_counts() {
        let of = |words: &'static str| figure(words).map(|at| &words[at]);
        assert_eq!(of("$249.00"), Some("$249.00"));
        assert_eq!(of("30 hours with ANC on, as measured"), Some("30 hours"));
        assert_eq!(of("Vehicle Consumption *: 153 Wh/km"), Some("153 Wh/km"));
        assert_eq!(of("Tesla Model 3 Performance"), None);
        assert_eq!(of("Reviewer prefers Q35 comfort over Q20"), None);
    }

    #[test]
    fn words_that_know_nothing_are_blank() {
        let blank = ["—", "", "Not specified here", "unknown", "n/a"];
        assert!(blank.into_iter().all(empty));
        let says = ["Not for running", "No steam wand", "0"];
        assert!(!says.into_iter().any(empty));
    }

    #[test]
    fn a_name_keeps_its_own_capitals() {
        let of = ["iOS (experimental)", "macOS or Linux", "draws it"].map(capital);
        assert_eq!(of, ["iOS (experimental)", "macOS or Linux", "Draws it"]);
    }
}
