//! It takes another one than they saw it take at first, because of a value
//! that came late. The head says so, and under it one sentence says why.
use super::written::{spoken, Section, Span, Words};
use super::*;
use std::borrow::Cow;

const SIGN: &str = "turned:";
/// No longer than one short sentence.
pub(super) const LONG: usize = 240;

/// The sentence of a line that says why.
pub(super) fn why(words: &Words) -> Option<Words> {
    let said = spoken(words);
    if !said.get(..SIGN.len())?.eq_ignore_ascii_case(SIGN) {
        return None;
    }
    let mut words = words.clone();
    let mut left = SIGN.len();
    for span in &mut words {
        if let Span::Plain(text) | Span::Strong(text) = span {
            let cut = left.min(text.len());
            *text = text.get(cut..)?.to_owned();
            left -= cut;
            if left == 0 && text.trim().is_empty() {
                continue;
            }
            *text = text.trim_start().to_owned();
        }
        break;
    }
    words.retain(|s| !matches!(s, Span::Plain(t) | Span::Strong(t) if t.trim().is_empty()));
    (!spoken(&words).is_empty()).then(|| each::begun(words))
}

fn is_sign(line: &str) -> bool {
    let line = line.trim_start().trim_start_matches('*');
    line.get(..SIGN.len())
        .is_some_and(|l| l.eq_ignore_ascii_case(SIGN))
}

/// Keeps that line apart from the paragraph after it.
pub(super) fn apart(words: &str) -> Cow<'_, str> {
    let mut from = 0;
    for line in words.split_inclusive('\n') {
        from += line.len();
        if is_sign(line) && !words[from..].starts_with(['\n', '\r']) {
            return format!("{}\n{}", &words[..from], &words[from..]).into();
        }
    }
    words.into()
}

/// The page with the reason the one before it gave, if it gives none itself.
pub(in crate::workspace) fn carried<'a>(words: &'a str, before: &str) -> Cow<'a, str> {
    let why = before.lines().find(|line| is_sign(line));
    match why.filter(|_| !words.lines().any(is_sign)) {
        Some(why) => {
            let why = why.trim_start().trim_start_matches('*');
            put(words, why[SIGN.len()..].trim_start_matches('*')).into()
        }
        None => words.into(),
    }
}

/// The page with this as its reason, in place of one it has.
pub(in crate::workspace) fn put(words: &str, why: &str) -> String {
    let mut lines: Vec<&str> = words.lines().filter(|l| !is_sign(l)).collect();
    let line = format!("{SIGN} {}\n", why.trim());
    let at = usize::from(lines.first().is_some_and(|l| l.starts_with('#')));
    lines.insert(at, &line);
    lines.join("\n")
}

/// The one these take, by its name.
pub(in crate::workspace) fn took<'a>(parts: impl IntoIterator<Item = &'a Part>) -> Option<String> {
    parts.into_iter().find_map(|part| match part {
        Part::Written {
            section:
                Section::Grid {
                    columns,
                    rows,
                    pick,
                    ..
                },
        } => match pick {
            Some(at) => columns.get(usize::from(*at)).cloned(),
            None => rows.iter().find(|r| r.picked).map(|r| spoken(&r.cells[0])),
        },
        _ => None,
    })
}

/// Whether two names mean the same thing: the words of the shorter one are all
/// in the other.
fn same(a: &str, b: &str) -> bool {
    let words = |name: &str| -> Vec<String> {
        let words = name.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|w| !w.is_empty()).map(str::to_lowercase);
        words.collect()
    };
    let (a, b) = (words(a), words(b));
    let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    !few.is_empty() && few.iter().all(|w| many.contains(w))
}

/// Whether they saw `before` taken and these take another one of theirs.
pub(in crate::workspace) fn another<'a>(
    parts: impl IntoIterator<Item = &'a Part> + Clone,
    before: Option<&str>,
) -> bool {
    let Some((before, now)) = before.zip(took(parts.clone())) else {
        return false;
    };
    !same(&now, before) && parts.into_iter().any(|part| names(part, before))
}

/// Whether `name` is one of the things its table compares.
fn names(part: &Part, name: &str) -> bool {
    match part {
        Part::Written {
            section: Section::Grid { columns, rows, .. },
        } => {
            let first = rows.iter().filter_map(|r| r.cells.first());
            columns.iter().any(|c| same(c, name))
                || first.into_iter().any(|c| same(&spoken(c), name))
        }
        _ => false,
    }
}

/// How many lines of the table of these are written. All its things may stand
/// there by name before the first of them is.
pub(in crate::workspace) fn lines<'a>(parts: impl IntoIterator<Item = &'a Part>) -> usize {
    let rows = |part: &Part| match part {
        Part::Written {
            section: Section::Grid { rows, .. },
        } => {
            let written = |r: &&Row| r.cells.iter().skip(1).any(|c| !c.is_empty());
            Some(rows.iter().filter(written).count())
        }
        _ => None,
    };
    parts.into_iter().find_map(rows).unwrap_or(0)
}

fn is(part: &Part) -> bool {
    matches!(
        part,
        Part::Written {
            section: Section::Turned { .. }
        }
    )
}

/// Whether these say that another one is taken now.
pub(in crate::workspace) fn told(parts: &[Part]) -> bool {
    parts.iter().any(is)
}

/// Lets the reason stand where they saw `before` taken and it is another one
/// now, and nowhere else.
pub(in crate::workspace) fn settle(parts: &mut Vec<Part>, before: Option<&str>) {
    // What it says itself stands, if they had seen anything taken at all.
    let turns = before.is_some_and(|b| took(&*parts).is_none_or(|now| !same(&now, b)));
    if !turns {
        parts.retain(|p| !is(p));
    }
    let Some(before) = before.filter(|b| !told(parts) && another(&*parts, Some(b))) else {
        return;
    };
    let title = matches!(
        parts.first(),
        Some(Part::Written {
            section: Section::Title { .. }
        })
    );
    let words = vec![Span::Plain(format!(
        "{before} was ahead until the rest was read."
    ))];
    let section = Section::Turned { words };
    parts.insert(usize::from(title), Part::Written { section });
}

#[cfg(test)]
mod tests {
    use super::super::written::{read, Pages};
    use super::*;

    const PAGE: &str = "# Take Two\nturned: Fold One was ahead until its price came in.\nIt is flat.\n\n| Fold One; Fold Two | Weight |\n|---|---|\n| Fold One | 8 kg |\n| **Fold Two** | 7 kg |\n";

    fn reason(parts: &[Part]) -> Option<String> {
        parts.iter().find_map(|p| match p {
            Part::Written {
                section: Section::Turned { words },
            } => Some(spoken(words)),
            _ => None,
        })
    }

    #[test]
    fn it_says_why_only_where_it_takes_another_one_now() {
        let asked = "8 kg or 7 kg";
        let of = |words: &str, before: Option<&str>| {
            let mut parts = read(words, &Pages::new(&[], asked));
            settle(&mut parts, before);
            parts
        };
        let parts = of(PAGE, Some("Fold One"));
        let why = "Fold One was ahead until its price came in.";
        assert_eq!(reason(&parts).as_deref(), Some(why));
        // The paragraph after it is still one.
        assert!(
            matches!(&parts[2], Part::Written { section: Section::Text { words } }
            if spoken(words) == "It is flat.")
        );
        assert_eq!(reason(&of(PAGE, Some("Fold Two"))), None);
        assert_eq!(reason(&of(PAGE, None)), None);
        // One is said even if it gave none.
        let silent = PAGE.replace("turned: Fold One was ahead until its price came in.\n", "");
        assert!(reason(&of(&silent, Some("Fold One"))).is_some());
        // A name they say shorter is still the same one.
        assert_eq!(reason(&of(&silent, Some("Two"))), None);
        assert!(reason(&of(&silent, Some("fold one (2026)"))).is_some());
        // Yes or no is none of the things.
        assert_eq!(reason(&of(&silent, Some("yes"))), None);
        // Written once more without it, the reason is still the one it gave.
        let again = carried(&silent, PAGE);
        assert_eq!(reason(&of(&again, Some("Fold One"))).as_deref(), Some(why));
        let told = put(PAGE, "It costs less.");
        let said = of(&told, Some("Fold One"));
        assert_eq!(reason(&said).as_deref(), Some("It costs less."));
    }
}
