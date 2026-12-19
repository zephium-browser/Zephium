//! Things against what decides between them.

use super::*;

/// Words that only say nobody knows.
pub(in crate::shell::answer) fn empty(words: &str) -> bool {
    matches!(
        words.trim().to_lowercase().as_str(),
        "" | "-" | "–" | "—" | "n/a" | "not stated" | "not listed" | "not shown" | "unknown"
    )
}

/// A number or a price, rather than words with a number in them.
fn figure(words: &str) -> bool {
    let words = words.trim();
    words.chars().count() <= 16
        && words.chars().take(3).any(|c| c.is_ascii_digit())
        && words.chars().filter(|c| c.is_alphabetic()).count() <= 8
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
            let none = empty(words);
            look::GridCell {
                words: if none {
                    "—".into()
                } else {
                    capital(words).into()
                },
                source: match cell {
                    Cell::Observed(_, n) => Some(*n),
                    _ => None,
                },
                figure: figure(words),
                empty: none,
                new: self.fresh(id, r << 6 | c),
            }
        };
        let sum = |name: &str| {
            let name = name.trim().to_lowercase();
            name.starts_with("total") || name.starts_with("left") || name.ends_with("total")
        };
        // A pick that stayed while the words moved on is no pick any more.
        let was = self.first.as_ref().and_then(|f| f.picks.get(&id));
        let old = was == Some(pick) && doc.is_some_and(|d| self.outdated(d));
        let named = |row: &Vec<Cell>| row.first().map(|c| c.words().clone()).unwrap_or_default();
        let grid = look::Grid {
            id,
            heads: columns.clone(),
            pictures: Vec::new(),
            rows: rows
                .iter()
                .enumerate()
                .map(|(r, row)| {
                    let cells = row.iter().enumerate().skip(1);
                    (named(row), cells.map(|(c, one)| cell(r, c, one)).collect())
                })
                .collect(),
            sums: rows.iter().map(|row| sum(&named(row))).collect(),
            pick: pick.filter(|p| *p > 0 && *p < columns.len() && !old),
            from: self.pick_from(id),
            trace: self.trace(cx),
            scale: sight.scale,
        };
        let name = if title.is_empty() {
            "Side by side".into()
        } else {
            title.clone()
        };
        Some(Drawn::new(name, grid).from(sources.clone()))
    }
}
