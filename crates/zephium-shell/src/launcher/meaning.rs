//! What a word means, out of the dictionary the computer has itself. Where it
//! has none, the words are a search like any others.

use gpui::SharedString;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Meaning {
    pub word: SharedString,
    /// How it is said.
    pub sounds: SharedString,
    /// "noun", "verb".
    pub kind: SharedString,
    pub says: SharedString,
}

/// The most of it that is said. Who wants more looks the word up.
const LONG: usize = 160;

/// The word somebody asks the meaning of.
pub(super) fn asked(words: &str) -> Option<String> {
    let words = words.trim().trim_end_matches('?');
    let low = words.to_lowercase();
    let ways = [
        ("define ", ""),
        ("meaning of ", ""),
        ("definition of ", ""),
        ("what does ", " mean"),
    ];
    let word = ways.into_iter().find_map(|(before, after)| {
        let from = before.len();
        let rest = low.strip_prefix(before)?.strip_suffix(after)?;
        words.get(from..from + rest.len())
    })?;
    let word = word.trim();
    let one = word.split_whitespace().count() <= 3 && word.chars().count() <= 40;
    let letters = |c: char| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '’');
    (one && !word.is_empty() && word.chars().all(letters)).then(|| word.to_owned())
}

impl Meaning {
    pub fn coming(word: &str) -> Self {
        Self {
            word: word.to_owned().into(),
            sounds: SharedString::default(),
            kind: SharedString::default(),
            says: SharedString::default(),
        }
    }

    /// Out of what a dictionary writes of it: "word | sounds | noun 1 what it
    /// is: an example. 2 …".
    pub fn read(word: &str, text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, '|').map(str::trim);
        let (sounds, rest) = match (parts.next(), parts.next(), parts.next()) {
            (Some(_), Some(sounds), Some(rest)) => (sounds, rest),
            _ => ("", text.trim()),
        };
        let rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
        let (first, after) = rest.split_once(' ').unwrap_or(("", rest));
        let kinds = [
            "noun",
            "verb",
            "adjective",
            "adverb",
            "preposition",
            "conjunction",
            "pronoun",
            "exclamation",
            "determiner",
            "abbreviation",
        ];
        let (kind, mut says) = match kinds.contains(&first) {
            true => (first, after),
            false => ("", rest),
        };
        // Its other forms come before the first of its meanings.
        if let Some((_, first)) = says.split_once("1 ") {
            says = first;
        }
        while let Some(rest) = says
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .or_else(|| says.strip_prefix('(').and_then(|r| r.split_once(')')))
        {
            says = rest.1.trim_start();
        }
        let end = says.find([':', '•', ';', '.']).unwrap_or(says.len());
        // It stands as a sentence of its own.
        let says = says[..end].trim();
        let first = says.chars().next().map_or(0, char::len_utf8);
        let says = says[..first].to_uppercase() + &whole_words(&says[first..]);
        (!says.is_empty()).then(|| Self {
            word: word.to_owned().into(),
            sounds: sounds.to_owned().into(),
            kind: kind.to_owned().into(),
            says: says.into(),
        })
    }
}

fn whole_words(says: &str) -> String {
    match says.char_indices().nth(LONG) {
        Some((cut, _)) => {
            let end = says[..cut].rfind(' ').unwrap_or(cut);
            format!("{} …", &says[..end])
        }
        None => says.to_owned(),
    }
}

#[test]
fn a_word_is_told_from_a_search_and_its_first_meaning_is_said() {
    assert_eq!(asked("define mess"), Some("mess".into()));
    assert_eq!(asked("What does Umlaut mean?"), Some("Umlaut".into()));
    assert_eq!(asked("define"), None);
    assert_eq!(asked("define 12 * 4"), None);
    assert_eq!(asked("mess"), None);
    let text = "mess | mɛs | noun 1 [usually in singular] a dirty or untidy state: the \
                place was a mess. 2 a portion of food.";
    let meaning = Meaning::read("mess", text).unwrap();
    assert_eq!(meaning.sounds, "mɛs");
    assert_eq!(meaning.kind, "noun");
    assert_eq!(meaning.says, "A dirty or untidy state");
}
