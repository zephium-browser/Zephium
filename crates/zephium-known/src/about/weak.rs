//! Whether one version of a package has known holes.

use super::{release::ELSEWHERE, About, Asked};

const ASKING: [&str; 16] = [
    "security vulnerabilities",
    "security vulnerability",
    "known vulnerabilities",
    "security advisory",
    "security issues",
    "vulnerabilities",
    "vulnerability",
    "vulnerable",
    "cve",
    "luki bezpieczenstwa",
    "podatnosci",
    "podatnosc",
    "sicherheitslucken",
    "sicherheitslucke",
    "schwachstellen",
    "schwachstelle",
];
const BESIDE: [&str; 14] = [
    "is", "in", "the", "of", "for", "are", "any", "w", "czy", "ma", "von", "hat", "version",
    "wersja",
];
/// The package stores that are asked, and the words that name each.
const STORES: [(&str, &[&str]); 3] = [
    ("npm", &["npm", "node", "nodejs"]),
    ("PyPI", &["pypi", "pip", "python"]),
    ("crates.io", &["crates.io", "crates", "crate", "cargo"]),
];

fn version(word: &str) -> bool {
    let word = word.strip_prefix('v').unwrap_or(word);
    word.len() <= 40
        && word.contains('.')
        && word.starts_with(|c: char| c.is_ascii_digit())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

fn package(word: &str) -> bool {
    word.len() <= 100
        && word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@')
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'@' | b'/'))
}

pub(super) fn weak(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    let mut ecosystem = String::new();
    for (store, named) in STORES {
        if asked.take(named) {
            ecosystem = store.to_owned();
        }
    }
    let rest: Vec<&str> = asked.rest().map(|w| w.raw.as_str()).collect();
    let (name, at) = match &rest[..] {
        [one] => one.rsplit_once('@')?,
        [name, at] => (*name, *at),
        _ => return None,
    };
    let elsewhere = ELSEWHERE.contains(&name.to_lowercase().as_str());
    (package(name) && version(at) && !elsewhere).then(|| About::Weak {
        package: name.to_owned(),
        version: at.strip_prefix('v').unwrap_or(at).to_owned(),
        ecosystem,
    })
}
