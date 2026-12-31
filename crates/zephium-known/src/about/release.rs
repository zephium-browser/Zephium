//! The newest release of a program.

use super::{About, Asked};

const ASKING: [&str; 16] = [
    "latest version of",
    "latest version",
    "latest release of",
    "latest release",
    "newest version of",
    "newest version",
    "release notes",
    "changelog",
    "releases",
    "najnowsza wersja",
    "ostatnia wersja",
    "lista zmian",
    "neueste version von",
    "neueste version",
    "aktuelle version von",
    "aktuelle version",
];
const BESIDE: [&str; 7] = ["for", "of", "the", "what", "is", "github", "von"];
/// Things whose versions are not told by releases on GitHub.
pub(super) const ELSEWHERE: [&str; 36] = [
    "iphone",
    "ipad",
    "ios",
    "ipados",
    "watchos",
    "android",
    "windows",
    "macos",
    "mac",
    "linux",
    "ubuntu",
    "debian",
    "samsung",
    "galaxy",
    "playstation",
    "ps4",
    "ps5",
    "xbox",
    "switch",
    "tesla",
    "chrome",
    "safari",
    "edge",
    "firefox",
    "whatsapp",
    "instagram",
    "facebook",
    "youtube",
    "spotify",
    "netflix",
    "java",
    "python",
    "php",
    "office",
    "minecraft",
    "fortnite",
];

/// A name as a repository or its owner may be written.
pub(crate) fn part(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 100
        && word.starts_with(|c: char| c.is_ascii_alphanumeric())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub(super) fn release(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    let rest: Vec<&str> = asked.rest().map(|w| w.raw.as_str()).collect();
    let elsewhere = asked.rest().any(|w| ELSEWHERE.contains(&w.plain.as_str()));
    let repo_or_name = match &rest[..] {
        [one] => match one.split_once('/') {
            Some((owner, repo)) => (part(owner) && part(repo)).then(|| (*one).to_owned()),
            None => part(one).then(|| (*one).to_owned()),
        },
        [first, second] => (part(first) && part(second)).then(|| format!("{first}-{second}")),
        _ => None,
    };
    repo_or_name
        .filter(|_| !elsewhere)
        .map(|repo_or_name| About::Release { repo_or_name })
}
