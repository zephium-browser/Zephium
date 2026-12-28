//! Several things that are told and not measured: each with the one reason for
//! it and the one against it, and once what is true of all of them. It is a
//! table like any other underneath, so whatever one can do with a table of
//! things holds for these too.
use super::written::{cited, in_order, is_bold, line, names, spoken, unmarked, Pages, Stage};
use super::*;

const MOST: usize = 6;

/// `of` says in one line what they are, so that they can stand there before
/// anything is said of them.
pub(super) fn read(of: &str, body: &str, pages: &Pages) -> Option<Section> {
    let of = names(of);
    let mut rows: Vec<Row> = vec![];
    let mut all = vec![];
    for raw in body.lines().map(unmarked).filter(|l| !l.is_empty()) {
        let (key, rest) = raw.split_once(':').unwrap_or_default();
        let place = match key.trim().trim_matches('*').to_ascii_lowercase().as_str() {
            "for" => Some(1),
            "against" => Some(2),
            "all" => Some(0),
            _ => None,
        };
        match place {
            Some(0) => all = begun(line(rest.trim(), pages)),
            Some(at) => rows.last_mut()?.cells[at] = begun(line(rest.trim(), pages)),
            None if rows.len() == MOST => break,
            None => {
                let mut name = line(raw.trim_start_matches('#').trim_end_matches(':'), pages);
                let picked = is_bold(&name);
                let source = cited(&name).next().unwrap_or(0);
                name.retain(|s| s.page().is_none());
                let name = truncate(spoken(&name).trim(), 80).0;
                rows.push(Row {
                    cells: vec![vec![Span::Plain(name)], vec![], vec![]],
                    source,
                    picked,
                });
            }
        }
    }
    // Bold in all of them is a habit, not a choice.
    if rows.iter().filter(|r| r.picked).count() > 1 {
        rows.iter_mut().for_each(|r| r.picked = false);
    }
    let writes = pages.stage == Stage::Writes && !of.is_empty();
    let told = |r: &Row| !spoken(&r.cells[0]).is_empty() && (writes || !r.cells[1].is_empty());
    rows = in_order(rows, &of, 3, pages);
    (rows.len() > 1 && rows.iter().all(told)).then(|| Section::Grid {
        columns: ["", "For", "Against"].map(String::from).into(),
        rows,
        pick: None,
        heads: vec![],
        told: Some(all),
        named: !of.is_empty(),
        measures: vec![],
    })
}

/// A sentence as one begins, though it was written behind a colon.
pub(super) fn begun(mut words: Words) -> Words {
    if let Some(Span::Plain(text) | Span::Strong(text)) = words.first_mut() {
        let mut letters = text.chars();
        let word = text.split(char::is_whitespace).next().unwrap_or_default();
        if let Some(first) = letters
            .next()
            .filter(|_| !word.contains(|c: char| c.is_uppercase() || c == '.'))
        {
            *text = first.to_uppercase().chain(letters).collect();
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::super::written::tests::page;
    use super::*;

    #[test]
    fn things_are_told_with_what_speaks_for_and_against_each() {
        let sources = [
            page("https://a.example/a", "The beach is wide.", true),
            page("https://b.example/b", "The sea is 17 °C in May.", true),
        ];
        let pages = Pages::new(&sources, "a week by the sea");
        let words = "# Take Here\n\nIt is easiest.\n\n```each\n**Here** [1]\nfor: a wide beach at the end of the tram [1]\nagainst: the sea is cool\nThere [2]\nfor: the old town lies on the water\nagainst: the sea is only 17 °C [2]\nall: two hours by plane\n```\n";
        let parts = super::super::written::read(words, &pages);
        let found = parts.iter().find_map(|p| match p {
            Part::Written {
                section: Section::Grid { rows, told, .. },
            } => Some((rows, told)),
            _ => None,
        });
        let (rows, told) = found.expect("the things");
        assert_eq!((rows[0].picked, rows[0].source), (true, 1));
        assert!(rows.iter().all(|r| r.cells.iter().all(|c| !c.is_empty())));
        assert_eq!(
            told.as_deref().map(spoken).as_deref(),
            Some("Two hours by plane")
        );
        let blocks: Vec<Block> = (100..)
            .zip(parts)
            .map(|(id, part)| Block { id, part })
            .collect();
        let stands = layout::Layout::of(&blocks, &sources, "a week by the sea").stands;
        let layout::Stands::Choice {
            things, pick, each, ..
        } = stands
        else {
            panic!("a choice")
        };
        assert_eq!((things.len(), pick, each.is_some()), (2, Some(0), true));
        // A list of anything else stays what it was written as.
        assert!(read("", "for: nobody", &pages).is_none());
        assert!(read("", "Here\nThere\n", &pages).is_none());
    }
}
