//! Words that end where a person would end them. A line that is full never
//! breaks a word in two: prose ends with its last whole sentence where that
//! says enough, and anything else after its last whole word.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use gpui::{App, SharedString};

use super::shaped;
use crate::tokens::Step;

/// A sentence that fills less of the place than this leaves too much out.
const ENOUGH: f32 = 1. / 3.;
/// Zoomed out, letters stand a little wider than they were measured.
pub(super) const SPARE: f32 = 0.985;
const KEPT: usize = 512;

type Key = (u64, u32, u32, usize, bool);

thread_local! {
    static FITTED: RefCell<HashMap<Key, SharedString>> = RefCell::default();
}

/// `words` as far as they fit on `most` lines this wide.
pub fn fit(words: &SharedString, step: Step, wide: f32, most: usize, cx: &App) -> SharedString {
    fitted(words, step, wide, most, false, cx)
}

/// The same of prose, which may end with a sentence.
pub fn fit_told(
    words: &SharedString,
    step: Step,
    wide: f32,
    most: usize,
    cx: &App,
) -> SharedString {
    fitted(words, step, wide, most, true, cx)
}

/// What stands between two of the things told in one line.
const APART: &str = "  ·  ";

/// Several things told in one line, the first of them the most needed. One
/// that finds no room is left out whole.
pub fn fit_line(pieces: &[&str], step: Step, wide: f32, cx: &App) -> SharedString {
    let told: Vec<&str> = pieces.iter().copied().filter(|p| !p.is_empty()).collect();
    let line = |n: usize| told[..n].join(APART);
    let mut n = told.len();
    while n > 1 && !shaped(&line(n), step, wide * SPARE, cx).is_empty() {
        n -= 1;
    }
    fit(&line(n).into(), step, wide, 1, cx)
}

fn fitted(
    words: &SharedString,
    step: Step,
    wide: f32,
    most: usize,
    prose: bool,
    cx: &App,
) -> SharedString {
    if words.is_empty() || wide <= 0. || most == 0 {
        return words.clone();
    }
    let mut hasher = DefaultHasher::new();
    (words.as_ref(), step.weight.to_bits()).hash(&mut hasher);
    let size = f32::from(step.size).to_bits();
    let key = (hasher.finish(), size, wide.to_bits(), most, prose);
    if let Some(there) = FITTED.with_borrow(|all| all.get(&key).cloned()) {
        return there;
    }
    // Where the line after the last one would begin.
    let end = |text: &str| shaped(text, step, wide * SPARE, cx).get(most - 1).copied();
    let out: SharedString = match cut(words, end(words), prose) {
        None => words.clone(),
        Some(mut out) => {
            // What tells that it goes on needs room as well.
            while end(&out).is_some() && shorten(&mut out) {}
            out.into()
        }
    };
    // As it was measured, or a last word that just fits would be cut later.
    let out = broken(out, step, wide * SPARE, most, cx);
    FITTED.with_borrow_mut(|all| {
        if all.len() >= KEPT {
            all.clear();
        }
        all.insert(key, out.clone());
    });
    out
}

/// Its lines end where they do at the natural size. However near or far it is
/// seen from, and on the way there, no word changes its line. None is left
/// alone on the last one where the others can move up to it.
fn broken(words: SharedString, step: Step, wide: f32, most: usize, cx: &App) -> SharedString {
    if most == 1 {
        return words;
    }
    let begins = |wide: f32| shaped(&words, step, wide, cx);
    let alone = |begins: &Vec<usize>| {
        let last = begins.last().map(|at| words[*at..].trim());
        last.is_some_and(|line| !line.contains(' '))
    };
    let mut begins_at = begins(wide);
    if alone(&begins_at) {
        let narrower = (1..=6).map(|n| begins(wide * (1. - 0.05 * n as f32)));
        let mut narrower = narrower.take_while(|b| b.len() == begins_at.len());
        if let Some(better) = narrower.find(|b| !alone(b)) {
            begins_at = better;
        }
    }
    let begins = begins_at;
    let mut out = String::with_capacity(words.len() + begins.len());
    let mut from = 0;
    for at in begins {
        // A word longer than the line is broken inside.
        let line = &words[from..at];
        out.push_str(line.trim_end_matches([' ', '\n']));
        out.push('\n');
        from = at;
    }
    if from == 0 {
        return words;
    }
    out.push_str(&words[from..]);
    out.into()
}

const GOES_ON: char = '…';
const LOOSE: [char; 14] = [
    GOES_ON, ' ', ',', ';', ':', '-', '–', '—', '(', '·', '•', '&', '.', '|',
];

/// One word less. False when only one is left.
fn shorten(text: &mut String) -> bool {
    let kept = text.trim_end_matches(GOES_ON);
    let Some(at) = kept.rfind(char::is_whitespace) else {
        return false;
    };
    let kept = kept[..at].trim_end_matches(LOOSE).len();
    if kept == 0 {
        return false;
    }
    text.truncate(kept);
    text.push(GOES_ON);
    true
}

/// `text` as far as `end`, or all of it. `None` when it can stay as it is.
fn cut(text: &str, end: Option<usize>, prose: bool) -> Option<String> {
    // Prose that ends without a stop was cut before it came here.
    let open =
        text.ends_with("...") || !text.ends_with(['.', '!', '?', '"', '”', '»', '’', ')', ':']);
    if end.is_none() && !(open && prose) {
        return None;
    }
    let room = &text[..end.unwrap_or(text.len())];
    if prose
        && let Some(at) = sentence(text, room.len())
        && at as f32 >= room.len() as f32 * ENOUGH
    {
        return Some(text[..at].to_owned());
    }
    if end.is_none() {
        let mut out = text.trim_end_matches([GOES_ON, '.', ' ']).to_owned();
        out.push(GOES_ON);
        return leave_begun(&mut out).then_some(out);
    }
    let whole =
        text[room.len()..].starts_with(char::is_whitespace) || room.ends_with(char::is_whitespace);
    let mut out = room.trim_end_matches(LOOSE).to_owned();
    // So little inside brackets says nothing.
    let began = |at: &usize| *at > 0 && out.len() - at < 12 && !out[*at..].contains(')');
    if let Some(at) = out.rfind('(').filter(began) {
        out.truncate(out[..at].trim_end_matches(LOOSE).len());
        out.push(GOES_ON);
        return Some(out);
    }
    out.push(GOES_ON);
    if !whole {
        // A single word longer than the place is all there is to show.
        shorten(&mut out);
    }
    if prose {
        leave_begun(&mut out);
    }
    Some(out)
}

/// A clause that has only begun says nothing: "…, founded by". False when
/// there is none.
fn leave_begun(out: &mut String) -> bool {
    let begun = |at: &usize| out.len() - at < 28 && at * 4 >= out.len() * 3;
    let Some(at) = out.rfind(", ").filter(begun) else {
        return false;
    };
    out.truncate(at);
    out.push(GOES_ON);
    true
}

/// Where the last sentence that ends within `most` bytes ends.
fn sentence(text: &str, most: usize) -> Option<usize> {
    // "e.g.", "St.", "J. Doe": a short word before the stop is no end.
    let ends = |at: usize| {
        let word = text[..at].rsplit(char::is_whitespace).next()?;
        let letters = word.chars().filter(|c| c.is_alphanumeric()).count();
        (letters > 2 && !word.contains('.')).then_some(())
    };
    // Nothing ends inside brackets, and a question alone leaves out what
    // answers it.
    let within = |at: usize| {
        let count = |c: char| text[..at].matches(c).count();
        count('(') > count(')') && !text[at + 1..].starts_with(')')
    };
    let stops = text[..most].char_indices().rev();
    stops
        .filter(|(at, c)| match c {
            '.' => ends(*at).is_some(),
            '!' => true,
            _ => false,
        })
        .filter(|(at, _)| !within(*at))
        .map(|(at, _)| {
            // A closing quote or bracket belongs to it.
            let rest = &text[at + 1..];
            let close = rest.chars().take_while(|c| "\"”»’)".contains(*c));
            at + 1 + close.map(char::len_utf8).sum::<usize>()
        })
        .find(|end| {
            let rest = &text[*end..];
            let next = rest.trim_start().chars().next();
            *end <= most
                && rest.starts_with(char::is_whitespace)
                && next.is_some_and(|c| !(c.is_lowercase() || c.is_ascii_digit() || c == GOES_ON))
        })
}

/// `text` after its first sentence or line, both without what is between.
pub(super) fn first_sentence(text: &str) -> (&str, &str) {
    let line = text.find('\n').unwrap_or(text.len());
    let stops = text[..line].match_indices(['.', '!']);
    let ends = stops.map(|(at, _)| {
        let close = text[at + 1..].chars().take_while(|c| "\"”»’)".contains(*c));
        at + 1 + close.map(char::len_utf8).sum::<usize>()
    });
    let at = ends
        .into_iter()
        .find(|end| sentence(text, *end) == Some(*end));
    let (first, rest) = text.split_at(at.unwrap_or(line));
    (first.trim_end(), rest.trim_start())
}

#[test]
fn the_first_sentence_stands_by_itself() {
    let heat = "Heat a pan over approx. 180 degrees. Pour in the batter.";
    let want = (
        "Heat a pan over approx. 180 degrees.",
        "Pour in the batter.",
    );
    assert_eq!(first_sentence(heat), want);
    let lines = "Give it to the clerk there:\nby hand,\nby post.";
    assert_eq!(first_sentence(lines).0, "Give it to the clerk there:");
    assert_eq!(first_sentence("Pour it out"), ("Pour it out", ""));
}

#[test]
fn a_text_ends_with_a_sentence_or_a_whole_word() {
    let end = |text: &str, at: &str| text.find(at).map(|i| i + at.len());
    let two = "A thief steals secrets from dreams. He is given one last job to do.";
    let first = "A thief steals secrets from dreams.";
    assert_eq!(
        cut(two, end(two, "He is giv"), true).as_deref(),
        Some(first)
    );
    // A title has no sentences.
    let want = Some("A thief steals secrets from dreams. He is…");
    assert_eq!(cut(two, end(two, "He is giv"), false).as_deref(), want);
    assert_eq!(cut(two, None, true), None);
    // So little is not enough.
    let short = "Yes. The tower is open every day of the year, holidays too";
    let want = Some("Yes. The tower is open every day of…");
    assert_eq!(
        cut(short, end(short, "every day of"), true).as_deref(),
        want
    );
    // The engine stopped in the middle of the next one.
    let stopped = "The tower is open every day. Its last lift leaves at…";
    let want = Some("The tower is open every day.");
    assert_eq!(cut(stopped, None, true).as_deref(), want);
    let stopped = "The tower is open every day. Its last lift leaves at";
    assert_eq!(cut(stopped, None, true).as_deref(), want);
    let one = "Its last lift leaves at half past ten…";
    assert_eq!(cut(one, None, true), None);
    // A clause had only begun, whoever cut it.
    let begun = "It makes and sells furniture, lamps and food in many countries, founded by a boy";
    let want = Some("It makes and sells furniture, lamps and food in many countries…");
    assert_eq!(cut(begun, end(begun, "by a"), true).as_deref(), want);
    let stopped = "It makes and sells furniture, lamps and food in many countries, founded by...";
    assert_eq!(cut(stopped, None, true).as_deref(), want);
    // None of these ends anything.
    let names = "It was built by G. Eiffel for St. Denis, e.g. Paris, in two years and more";
    let want = Some("It was built by G. Eiffel for St. Denis, e.g. Paris…");
    assert_eq!(cut(names, end(names, "two ye"), true).as_deref(), want);
    let said = "He called it “the basis of all progress.” Later he went home again";
    let want = Some("He called it “the basis of all progress.”");
    assert_eq!(cut(said, end(said, "Later he"), true).as_deref(), want);
    // Nor does "approx." before its number.
    let about = "Between two charges: approx. 6 hours";
    assert_eq!(cut(about, None, true), None);
    let began = "William King-Noel, 1st Earl of Lovelace (m. 1835–1852)";
    let want = Some("William King-Noel, 1st Earl of Lovelace…");
    assert_eq!(cut(began, end(began, "(m. "), false).as_deref(), want);
    let inside = "The tower (from the Lat. Turris) is open every day of the year";
    let want = Some("The tower (from the Lat. Turris) is…");
    assert_eq!(
        cut(inside, end(inside, "Turris) is"), true).as_deref(),
        want
    );
    let asked = "How much do these cost? The maker asks for 400 dollars and more";
    let want = Some("How much do these cost? The maker asks…");
    assert_eq!(cut(asked, end(asked, "asks"), true).as_deref(), want);
    assert_eq!(
        cut("Donaudampfschiff", Some(5), true).as_deref(),
        Some("Donau…")
    );
}
