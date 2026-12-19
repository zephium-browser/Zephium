//! Names, sentences and dates as they are shown.

use url::Url;

/// The words of a search, or of anything it is compared with.
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Letters and figures only, so "WH-1000XM6" and "WH 1000XM6" are the same.
pub fn joined(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `text` speaks of every word searched for.
pub fn names(text: &str, query: &[String]) -> bool {
    if query.is_empty() {
        return false;
    }
    let words = tokens(text);
    let whole = joined(text);
    let long = |q: &String| q.chars().count() >= 4;
    query.iter().all(|q| {
        words.iter().any(|w| w == q || long(q) && w.contains(q.as_str()))
            // "1000XM6" is also written "1000 XM 6".
            || long(q) && q.contains(|c: char| c.is_numeric()) && whole.contains(q.as_str())
    })
}

pub fn host(url: &Url) -> &str {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

/// The name of a site without its ending: "raycast" of "www.raycast.com".
pub fn label(url: &Url) -> &str {
    let host = host(url);
    let mut parts = host.rsplit('.');
    let _ending = parts.next();
    match (parts.next(), parts.next()) {
        // co.uk, com.au and the like.
        (Some(short), Some(name)) if short.len() <= 3 && short != "x" => name,
        (Some(name), _) => name,
        _ => host,
    }
}

/// An address that only forwards somewhere else, so its host says nothing.
pub fn forwards(url: &Url) -> bool {
    let host = host(url);
    (host.starts_with("google.") || host.ends_with(".google.com") || host == "bing.com")
        && matches!(url.path(), "/goto" | "/url" | "/ck/a")
}

/// Where a result comes from, as a person would say it.
pub fn source(url: &Url, said: Option<&str>) -> Option<String> {
    if forwards(url) {
        return None;
    }
    let host = host(url);
    if host.ends_with("reddit.com")
        && let Some(group) = url
            .path_segments()
            .and_then(|mut s| (s.next() == Some("r")).then(|| s.next()).flatten())
    {
        return Some(format!("r/{group}"));
    }
    if host.ends_with(".wikipedia.org") {
        return Some("Wikipedia".into());
    }
    said.map(str::trim)
        .filter(|s| (2..=24).contains(&s.chars().count()) && !s.contains("http"))
        .filter(|s| !s.contains('.') || !s.to_lowercase().starts_with("www"))
        .map(str::to_owned)
        .or_else(|| Some(host.to_owned()))
}

const BETWEEN: [&str; 7] = [" | ", " - ", " – ", " — ", " · ", " : ", " • "];

/// A title without the name of its site, which is shown beside it.
pub fn title(raw: &str, url: &Url, source: Option<&str>) -> String {
    let mut title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let site = label(url).to_lowercase();
    let source = source.map(joined).unwrap_or_default();
    while let Some((at, between)) = BETWEEN
        .iter()
        .filter_map(|b| title.rfind(b).map(|at| (at, *b)))
        .max()
    {
        let end = joined(&title[at + between.len()..]);
        let is_site = !end.is_empty()
            && (end.contains(&site) && site.len() > 2
                || end == source
                || !source.is_empty() && end.starts_with(&source)
                || matches!(
                    end.as_str(),
                    "wikipedia" | "youtube" | "github" | "linkedin" | "x"
                ));
        if !is_site || at < 3 {
            break;
        }
        title.truncate(at);
    }
    // "r/macapps - Raycast: The good" names the place first, "… : r/rust" last.
    if let Some(rest) = title.strip_prefix("r/").and_then(|t| t.split_once(" - ")) {
        title = rest.1.to_owned();
    }
    if let Some(at) = title.rfind(" : r/") {
        title.truncate(at);
    }
    title.trim_end_matches(['…', ' ']).trim().to_owned()
}

/// The name in front of a title: "gpui" of "gpui - crates.io: Registry".
pub fn head(title: &str) -> &str {
    let end = BETWEEN
        .iter()
        .chain(&[": ", " ("])
        .filter_map(|b| title.find(b))
        .min()
        .unwrap_or(title.len());
    title[..end].trim()
}

/// Whether `text` says what `name` is.
pub fn describes(text: &str, name: &str) -> bool {
    let start: String = text.chars().take(90).collect();
    joined(&start).contains(&joined(name))
        && [" is ", " are ", " was ", " were "]
            .iter()
            .any(|verb| text.contains(verb))
}

/// Leaves out how a name is spoken: "Lisbon (/ˈlɪzbən/; Lisboa) is the…".
pub fn unspoken(text: &str) -> String {
    let Some(open) = text.find(" (").filter(|at| *at < 60) else {
        return text.to_owned();
    };
    let mut depth = 0;
    let close = text[open..].char_indices().find_map(|(at, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (c == ')' && depth == 0).then_some(open + at)
    });
    match close {
        Some(close) if text[open..close].contains(['/', '[', ';', ':']) => {
            format!("{}{}", &text[..open], &text[close + 1..])
        }
        _ => text.to_owned(),
    }
}

/// The places where one sentence ends and another begins.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (at, c) in text.char_indices() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let next = at + c.len_utf8();
        let ends = next == text.len()
            || bytes[next] == b' '
                && text[next..]
                    .trim_start()
                    .starts_with(|c: char| c.is_uppercase() || c.is_numeric() || c == '"');
        // "U.S. " and "St. " do not end one.
        let word = text[start..at].rsplit(' ').next().unwrap_or_default();
        let short = c == '.' && (word.chars().count() <= 2 || word.contains('.'));
        if ends && !(short && next != text.len()) {
            out.push(text[start..next].trim());
            start = next;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn tidy(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.replace(" ,", ",").replace(" .", ".")
}

/// As many whole sentences as fit in `limit` letters, at least one.
pub fn brief(text: &str, limit: usize) -> String {
    let text = tidy(text);
    let mut out = String::new();
    for sentence in sentences(&text) {
        if !out.is_empty() && out.chars().count() + sentence.chars().count() + 1 > limit {
            break;
        }
        // Only the first may be a piece that was cut off.
        if !out.is_empty() && cut(sentence) {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(sentence);
    }
    shorten(&out, limit + limit / 4)
}

fn cut(sentence: &str) -> bool {
    !sentence.ends_with(['.', '!', '?', '"', '”', '’', ')'])
        || sentence.ends_with("...")
        || sentence.ends_with(" ..")
}

/// Cuts at a word, with one ellipsis.
pub fn shorten(text: &str, limit: usize) -> String {
    let text = text.trim();
    let bare = text.trim_end_matches(['.', '…', ' ', ',']);
    if text.chars().count() <= limit {
        // What trailed off ends in one mark; a whole sentence keeps its own.
        return if text.ends_with("..") || text.ends_with(['…', ',']) {
            format!("{bare}…")
        } else {
            text.to_owned()
        };
    }
    let end = bare
        .char_indices()
        .nth(limit)
        .map_or(bare.len(), |(at, _)| at);
    let end = bare[..end].rfind(' ').unwrap_or(end);
    format!("{}…", bare[..end].trim_end_matches([',', ' ', ';', ':']))
}

/// One sentence worth hearing: whole, not too short, not about the site.
pub fn remark(text: &str, query: &[String]) -> Option<String> {
    let text = tidy(text);
    let fits = |s: &&str| {
        let n = s.chars().count();
        (36..=190).contains(&n)
            && !cut(s)
            && !s.contains(" ; ")
            && s.starts_with(|c: char| c.is_alphabetic() || c == '"')
    };
    let all = sentences(&text);
    all.iter()
        .copied()
        .filter(fits)
        .find(|s| names(s, query))
        .or_else(|| all.iter().copied().find(fits))
        .map(str::to_owned)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A date as it is read: "2026-12-18" is "Dec 18, 2026", and what is already
/// in words stays.
pub fn when(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let mut numbers = raw.get(..10).unwrap_or(raw).split('-');
    if let (Some(y), Some(m)) = (numbers.next(), numbers.next())
        && y.len() == 4
        && let (Ok(y), Ok(m)) = (y.parse::<u16>(), m.parse::<usize>())
        && let Some(month) = MONTHS.get(m.wrapping_sub(1))
    {
        return Some(match numbers.next().and_then(|d| d.parse::<u8>().ok()) {
            Some(day) if (1..=31).contains(&day) => format!("{month} {day}, {y}"),
            _ => format!("{month} {y}"),
        });
    }
    (!raw.is_empty() && raw.chars().count() <= 24).then(|| raw.to_owned())
}

/// A title that was never written for a reader.
pub fn junk(title: &str) -> bool {
    let letters = title.chars().filter(|c| c.is_alphabetic()).count();
    let total = title.chars().count().max(1);
    let shouts = title.matches('!').count() >= 3 || title.contains('#');
    letters * 2 < total
        || letters < 8
        || shouts
        || title.starts_with("www.")
        || title.starts_with("http")
        || title.starts_with(|c: char| !c.is_alphanumeric() && !"\"'“‘$€£¿¡(".contains(c))
}
