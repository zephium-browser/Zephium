//! What the answer took for granted because nobody said it. Each of it is a
//! part of its own, so that the person can change it where it stands.
use super::written::{spoken, Section, Words};
use super::*;
use std::borrow::Cow;

const SIGN: &str = "by:";
/// A part is a few words, and there are few of them.
const LONG: usize = 60;
const MOST: usize = 4;

/// The parts of a line that says so.
pub(super) fn read(words: &Words) -> Option<Vec<String>> {
    let said = spoken(words);
    if !said.get(..SIGN.len())?.eq_ignore_ascii_case(SIGN) {
        return None;
    }
    let parts = said[SIGN.len()..].split(';').filter_map(|part| {
        let part = part.trim().trim_end_matches('.');
        let mut letters = part.chars();
        let first = letters.next()?;
        // A name keeps the way it is written: iPhone, macOS.
        let plain = !letters
            .clone()
            .take_while(|c| c.is_alphabetic())
            .any(char::is_uppercase);
        let part = match plain {
            true => first.to_uppercase().chain(letters).collect(),
            false => part.to_owned(),
        };
        (part.chars().count() <= LONG).then_some(part)
    });
    Some(parts.take(MOST).collect())
}

pub(super) fn holds(parts: &[String]) -> bool {
    (1..=MOST).contains(&parts.len())
        && (parts.iter()).all(|p| super::safe(p, LONG * 4) && p.chars().count() <= LONG)
}

pub(super) fn is_sign(line: &str) -> bool {
    let line = line.trim_start().trim_start_matches('*');
    line.get(..SIGN.len())
        .is_some_and(|l| l.eq_ignore_ascii_case(SIGN))
}

/// Keeps that line apart from what stands around it, a table above all.
pub(super) fn apart(words: &str) -> Cow<'_, str> {
    if !words.lines().any(is_sign) {
        return words.into();
    }
    let mut out = String::with_capacity(words.len() + 4);
    for line in words.split_inclusive('\n') {
        match is_sign(line) {
            true => {
                out.push('\n');
                out.push_str(line);
                out.push('\n');
            }
            false => out.push_str(line),
        }
    }
    out.into()
}

/// It stands once, and last of what is said.
pub(super) fn once(parts: &mut Vec<Part>) {
    let is = |part: &Part| {
        matches!(
            part,
            Part::Written {
                section: Section::By { .. }
            }
        )
    };
    let Some(at) = parts.iter().rposition(is) else {
        return;
    };
    let by = parts.remove(at);
    parts.retain(|part| !is(part));
    if !parts.is_empty() {
        parts.push(by);
    }
}

#[cfg(test)]
mod tests {
    use super::super::written::{read, Pages};
    use super::*;

    #[test]
    fn what_it_went_by_stands_once_and_last() {
        let words = "# Take the train\nIt is faster.\n\n| Way | Hours |\n|---|---|\n| Train | 3 |\nby: two people; macOS and Windows; from Warsaw.\n\nIt also has a café.";
        let parts = read(words, &Pages::new(&[], "3"));
        let Some(Part::Written {
            section: Section::By { parts: by },
        }) = parts.last()
        else {
            panic!("a line of its own")
        };
        assert_eq!(by, &["Two people", "macOS and Windows", "From Warsaw"]);
        assert_eq!(parts.len(), 5);
        let alone = read("by: two people", &Pages::new(&[], ""));
        assert!(alone.is_empty());
    }
}
