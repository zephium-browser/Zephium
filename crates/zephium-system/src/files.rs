//! Files by their name, from the index the system keeps. Zephium has none.

use crate::system;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub name: String,
    pub folder: bool,
    /// When it was opened last, in days before now.
    pub used: Option<u32>,
}

/// The most words that are looked for.
const WORDS: usize = 6;

/// Files whose name has all of the words, the last opened first. It waits for
/// the system, for a tenth of a second or so. `within` is one folder, or
/// everything the person has. `many` are read, and fewer come when some are
/// what tools keep.
pub fn find(words: &str, within: Option<&str>, many: usize) -> Vec<File> {
    let words: Vec<String> = words
        .split_whitespace()
        .map(plain)
        .filter(|w| !w.is_empty())
        .take(WORDS)
        .collect();
    if words.is_empty() || words.iter().map(String::len).sum::<usize>() > 200 {
        return Vec::new();
    }
    let mut found = system::find(&words, within, many);
    found.retain(|file| wanted(&file.path));
    found.sort_by_key(|file| (file.used.unwrap_or(u32::MAX), file.path.len()));
    found
}

/// What the person typed is only ever a word to the index, never a part of
/// the question.
fn plain(word: &str) -> String {
    word.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '"' | '\'' | '\\' | '*' | '?' | '%' | '[' | ']')
        })
        .collect()
}

/// Not what tools keep for themselves.
fn wanted(path: &str) -> bool {
    path.split(['/', '\\']).all(|part| {
        !part.starts_with('.')
            && !matches!(
                part,
                "node_modules" | "target" | "DerivedData" | "Library" | "AppData" | "__pycache__"
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_never_become_a_question_of_their_own() {
        assert_eq!(plain("a\"||kMDItemFSName=\"*"), "a||kMDItemFSName=");
        assert_eq!(plain("x' OR 1=1"), "x OR 1=1");
        assert!(wanted("/Users/ana/Documents/Plan.pdf"));
        assert!(!wanted("/Users/ana/site/node_modules/a/index.js"));
        assert!(!wanted("/Users/ana/.ssh/known"));
    }
}
