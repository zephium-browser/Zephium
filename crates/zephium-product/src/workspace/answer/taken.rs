//! What an answer took from each of its pages, short enough to be read at the
//! page itself.
use super::written::{spoken, Section, Span, Words};
use super::*;

/// As much as is read at a glance.
const SHORT: usize = 72;
/// A value has no more words than these.
const VALUE: usize = 6;
/// Fewer words than these say nothing alone.
const SAYS: usize = 3;

#[derive(Default)]
struct Taken {
    /// The page's own words.
    quotes: Vec<String>,
    /// What the answer says from it.
    said: Vec<String>,
    /// Values with their names.
    values: Vec<String>,
}

/// One line for each page these pieces rest on.
pub fn taken<'a>(sections: impl IntoIterator<Item = &'a Section>) -> BTreeMap<Citation, String> {
    let mut all: BTreeMap<Citation, Taken> = BTreeMap::new();
    for section in sections {
        match section {
            Section::Text { words } => lines(words, &mut all),
            Section::List { items, .. } => items.iter().for_each(|words| lines(words, &mut all)),
            Section::Facts { items } => {
                for fact in items {
                    value(&fact.label, &fact.value, &mut all);
                }
            }
            Section::Grid {
                columns,
                rows,
                pick,
                heads,
                ..
            } => {
                let across = pick.is_some() || !heads.is_empty();
                for row in rows {
                    for (cell, column) in row.cells.iter().zip(columns).skip(1) {
                        let label = match across {
                            true => row.cells.first().map(|c| spoken(c)).unwrap_or_default(),
                            false => column.clone(),
                        };
                        value(&label, cell, &mut all);
                    }
                }
            }
            Section::Items { items } => {
                for item in items {
                    lines(&item.detail, &mut all);
                }
            }
            _ => {}
        }
    }
    // Two pages behind the same words did not give the same.
    let mut told = vec![];
    all.into_iter()
        .filter_map(|(page, taken)| {
            let mut lines = taken.lines().into_iter().filter(|l| !told.contains(l));
            let line = lines.next()?;
            told.push(line.clone());
            Some((page, line))
        })
        .collect()
}

impl Taken {
    /// The best first: whole and in the page's own words, whole in ours, its
    /// values, and only then what has to be cut.
    fn lines(self) -> Vec<String> {
        let short = |words: &&String| words.chars().count() <= SHORT;
        let quotes = self.quotes.iter();
        let mut out: Vec<String> = quotes
            .clone()
            .filter(short)
            .map(|q| format!("“{}”", cut(q)))
            .collect();
        out.extend(self.said.iter().filter(short).map(|s| cut(s)));
        let mut values = self.values.into_iter();
        if let Some(mut line) = values.next() {
            for next in values {
                if line.chars().count() + next.chars().count() + 2 > SHORT {
                    break;
                }
                line = format!("{line}, {next}");
            }
            out.push(cut(&line));
        }
        out.extend(quotes.map(|q| format!("“{}”", cut(q))));
        out.extend(self.said.iter().map(|s| cut(s)));
        out
    }
}

/// Whole words, as many as are read at a glance.
fn cut(words: &str) -> String {
    let words = words.trim().trim_matches(['"', '“', '”', '„']);
    if words.chars().count() <= SHORT {
        return words.to_owned();
    }
    let mut out = truncate(words, SHORT).0;
    if let Some((whole, _)) = out.rsplit_once(' ') {
        out.truncate(whole.len());
    }
    format!("{}…", out.trim_end_matches([',', ';', ':', '…', ' ']))
}

/// With a capital letter, as a sentence of its own.
fn initial(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn quoted(span: &Span, all: &mut BTreeMap<Citation, Taken>) {
    if let Span::Says { page, words } = span
        && words.split_whitespace().count() >= SAYS
    {
        all.entry(*page).or_default().quotes.push(words.clone());
    }
}

/// Every page of a line is where the sentence before its mark is from.
fn lines(words: &Words, all: &mut BTreeMap<Citation, Taken>) {
    for (at, span) in words.iter().enumerate() {
        let Some(page) = span.page() else { continue };
        let before = spoken(&words[..at]);
        quoted(span, all);
        let whole = before.trim_end().trim_end_matches(['.', '!', '?']);
        // Not within 4.6 or example.com.
        let ends = |(at, c): &(usize, char)| {
            matches!(c, '.' | '!' | '?') && whole[at + 1..].starts_with(char::is_whitespace)
        };
        let from = whole.char_indices().rev().find(ends);
        let sentence = whole[from.map_or(0, |(at, _)| at + 1)..].trim();
        if let Some(said) = told(sentence) {
            all.entry(page).or_default().said.push(said);
        }
    }
}

/// What a sentence says, and where it has a colon what stands behind that.
fn told(sentence: &str) -> Option<String> {
    let last = sentence.rsplit([':', ';']).next().unwrap_or_default();
    let says = |s: &&str| s.split_whitespace().count() >= SAYS;
    let said = [last.trim(), sentence].into_iter().find(says)?;
    Some(initial(said))
}

fn value(label: &str, words: &Words, all: &mut BTreeMap<Citation, Taken>) {
    let said = spoken(words);
    let label = label.trim().trim_end_matches('*');
    for span in words {
        quoted(span, all);
        if let Some(page) = span.page()
            && !said.is_empty()
        {
            // So many words are a sentence and need no label.
            if said.split_whitespace().count() > VALUE
                && let Some(said) = told(said.trim_end_matches('.'))
            {
                all.entry(page).or_default().said.push(said);
                continue;
            }
            let line = match label.is_empty() {
                true => said.clone(),
                false => format!("{label}: {said}"),
            };
            let values = &mut all.entry(page).or_default().values;
            if !values.contains(&line) {
                values.push(line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::{read, tests::page, Pages};
    use super::*;

    #[test]
    fn a_page_says_what_was_taken_from_it() {
        let sources = [
            page(
                "https://a.example/price",
                "Hobby $0. Up to 100K events.",
                false,
            ),
            page(
                "https://b.example/faq",
                "It does not use cookies at all.",
                false,
            ),
            page("https://c.example/test", "In 4.6 seconds it opens.", false),
        ];
        let words = "Take A. It opens in 4.6 seconds [3], they say.\n\n| | **A** [1] | B [2] |\n|---|---|---|\n| Costs* | $0 [1] | $0 |\n| Counts | 100K [1] | |\n| Cookies | None [2 \"does not use cookies\"] | |";
        let parts = read(words, &Pages::new(&sources, ""));
        let sections = parts.iter().filter_map(|p| match p {
            Part::Written { section } => Some(section),
            _ => None,
        });
        let taken = taken(sections);
        assert_eq!(taken[&1], "Costs: $0, Counts: 100K");
        assert_eq!(taken[&2], "“It does not use cookies at all.”");
        assert_eq!(taken[&3], "It opens in 4.6 seconds");
    }
}
