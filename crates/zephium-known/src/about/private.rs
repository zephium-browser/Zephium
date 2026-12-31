//! What must never leave: a mail or web address, where somebody lives, and
//! long numbers, which are phones, cards and accounts.

/// Longer than any search that is one of these questions, or an error line.
pub(super) const MAX_ASKED: usize = 300;
const MAX_DIGITS: usize = 6;
const STREETS: [&str; 9] = [
    "ul.", "ulica", "al.", "aleja", "street", "avenue", "road", "strasse", "straße",
];

/// An error line as it may be sent: without what is of this one machine,
/// its folders, addresses and anything that reads as a key.
pub(super) fn scrub(text: &str) -> String {
    let ours = |word: &str| {
        let bare = word.trim_matches(|c: char| "\"'()[]{}<>,;:".contains(c));
        let folders = bare.matches(['/', '\\']).count();
        let path = bare.starts_with(['/', '~', '\\'])
            || folders > 1
            || bare.get(1..3) == Some(":\\")
            || bare.contains("/Users/")
            || bare.contains("\\Users\\")
            || bare.contains("/home/");
        let host = bare.split(':').next().unwrap_or_default();
        let ip = host.split('.').count() == 4 && host.split('.').all(|n| n.parse::<u8>().is_ok());
        let digits = bare.chars().any(|c| c.is_ascii_digit());
        let letters = bare.chars().any(|c| c.is_ascii_alphabetic());
        let solid = bare.len() >= 20
            && bare
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '=' | '+'));
        let key = solid && digits && letters
            || bare.len() > 60
            || ["sk-", "ghp_", "github_pat_", "xoxb-", "AKIA", "eyJ"]
                .iter()
                .any(|start| bare.starts_with(start));
        path || ip || key || bare.starts_with("0x")
    };
    text.split_whitespace()
        .filter(|word| !ours(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether words may be written into a request.
pub(crate) fn sendable(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("://") || lower.contains("www.") {
        return false;
    }
    let mail = |word: &str| {
        word.split_once('@').is_some_and(|(who, host)| {
            let end = host.rsplit_once('.').map_or("", |(_, end)| end);
            !who.is_empty() && end.len() > 1 && end.chars().all(char::is_alphabetic)
        })
    };
    if lower.split_whitespace().any(mail) {
        return false;
    }
    // Digits with only spaces and the signs of phone numbers between them are
    // one number.
    let mut digits = 0;
    for c in lower.chars() {
        match c {
            '0'..='9' => digits += 1,
            ' ' | '-' | '(' | ')' | '+' => continue,
            _ => digits = 0,
        }
        if digits > MAX_DIGITS {
            return false;
        }
    }
    let postcode = |word: &str| {
        let word = word.as_bytes();
        word.len() == 6
            && word[2] == b'-'
            && [0, 1, 3, 4, 5].iter().all(|&i| word[i].is_ascii_digit())
    };
    let words: Vec<&str> = lower.split_whitespace().collect();
    let numbered = words.iter().any(|w| {
        w.starts_with(|c: char| c.is_ascii_digit())
            && w.chars().filter(char::is_ascii_digit).count() < 4
    });
    let street = words
        .iter()
        .any(|w| STREETS.contains(&w.trim_end_matches(',')) || w.ends_with("straße"));
    !(words.iter().any(|w| postcode(w.trim_end_matches(','))) || street && numbered)
}
