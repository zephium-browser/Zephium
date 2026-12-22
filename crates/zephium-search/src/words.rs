//! Names, sentences and dates as they are shown.

use crate::Mode;
use std::collections::HashMap;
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
    // Camera model prefixes occur in Latin, Greek and spelled-out form.
    let normalized;
    let text = if query
        .iter()
        .any(|q| q.starts_with('a') && q.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    {
        normalized = text
            .to_lowercase()
            .replace(['α', 'ɑ'], "a")
            .replace("alpha ", "a");
        &normalized
    } else {
        text
    };
    let words = tokens(text);
    let whole = joined(text);
    let long = |q: &String| q.chars().count() >= 4;
    query.iter().all(|q| {
        words.iter().any(|w| w == q || long(q) && w.contains(q.as_str()))
            // "1000XM6" is also written "1000 XM 6".
            || long(q) && q.contains(|c: char| c.is_numeric()) && whole.contains(q.as_str())
    })
}

/// The thing that is meant by the words of a search, without what the mode
/// already says, and the most it may cost.
pub fn asked(query: &str, mode: Mode) -> (String, Option<f32>) {
    let drop: &[&str] = match mode {
        Mode::Shopping => &[
            "price", "prices", "buy", "cheap", "cheapest", "deal", "deals", "sale", "cost", "best",
            "shop",
        ],
        Mode::Companies => &[
            "company",
            "funding",
            "headcount",
            "hiring",
            "careers",
            "jobs",
        ],
        Mode::People => &["who", "is", "was"],
        _ => &[],
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut most = None;
    let mut words = query.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let low = word.to_lowercase();
        let number = |w: &str| {
            let digits = w.trim_matches(['$', '€', '£']).replace(',', "");
            digits.parse::<f32>().ok().filter(|n| *n > 0.)
        };
        if mode == Mode::Shopping
            && matches!(low.as_str(), "under" | "below" | "max")
            && let Some(n) = words.peek().and_then(|w| number(w))
        {
            most = Some(n);
            words.next();
        } else if !drop.contains(&low.as_str()) {
            kept.push(word);
        }
    }
    if kept.is_empty() {
        (query.trim().to_owned(), most)
    } else {
        (kept.join(" "), most)
    }
}

/// `words` the way titles write them: "macbook air m5" is "MacBook Air M5".
pub fn spelled<'a>(words: &str, titles: impl Iterator<Item = &'a str>) -> String {
    let mut seen: HashMap<String, HashMap<&str, usize>> = HashMap::new();
    for title in titles {
        let mut counted = std::collections::HashSet::new();
        for word in title.split(|c: char| !(c.is_alphanumeric() || c == '-')) {
            let word = word.trim_matches('-');
            let key = word.to_lowercase();
            if word.is_empty() || !counted.insert(key.clone()) {
                continue;
            }
            let as_is = seen.entry(key).or_default();
            *as_is.entry(word).or_default() += 1;
        }
    }
    let one = |word: &str| {
        let forms = seen.get(&word.to_lowercase())?;
        let best = forms.iter().max_by_key(|(w, n)| (**n, **w))?;
        Some((*best.0).to_owned())
    };
    let words = words.split(' ').map(|w| one(w).unwrap_or(w.to_owned()));
    words.collect::<Vec<_>>().join(" ")
}

/// Whether the first sentence of `text` says what something is, and does not
/// only tell something about it.
pub fn defines(text: &str) -> bool {
    let text = tidy(text);
    let Some(first) = sentences(&text).into_iter().next() else {
        return false;
    };
    let words: Vec<&str> = first.split(' ').collect();
    let verb = |w: &str| matches!(w, "is" | "are" | "was" | "were");
    words
        .iter()
        .take(34)
        .position(|w| verb(w))
        .is_some_and(|at| {
            words.get(at + 1).is_some_and(|next| {
                matches!(*next, "a" | "an" | "the" | "one" | "any")
                    || next.starts_with(char::is_uppercase)
                        && (next.ends_with("'s") || next.ends_with("’s"))
            })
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

/// Shops that write their name otherwise than their address.
const SHOPS: [(&str, &str); 14] = [
    ("amazon", "Amazon"),
    ("walmart", "Walmart"),
    ("bestbuy", "Best Buy"),
    ("target", "Target"),
    ("ebay", "eBay"),
    ("newegg", "Newegg"),
    ("crutchfield", "Crutchfield"),
    ("bhphotovideo", "B&H"),
    ("costco", "Costco"),
    ("microcenter", "Micro Center"),
    ("etsy", "Etsy"),
    ("mediamarkt", "MediaMarkt"),
    ("homedepot", "Home Depot"),
    ("ikea", "IKEA"),
];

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
    if let Some((_, shop)) = SHOPS.iter().find(|(site, _)| *site == label(url)) {
        return Some((*shop).into());
    }
    said.map(str::trim)
        .filter(|s| (2..=24).contains(&s.chars().count()) && !s.contains("http"))
        .filter(|s| !s.contains('.') || !s.to_lowercase().starts_with("www"))
        .map(str::to_owned)
        .or_else(|| Some(host.to_owned()))
}

const BETWEEN: [&str; 7] = [" | ", " - ", " – ", " — ", " · ", " : ", " • "];

pub fn clipped(title: &str) -> bool {
    let title = title.trim_end();
    title.ends_with('…') || title.ends_with("...")
}

/// A title without the name of its site, which is shown beside it.
pub fn title(raw: &str, url: &Url, source: Option<&str>) -> String {
    let mut title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let site = joined(label(url));
    if host(url) == "github.com"
        && let Some((repo, description)) = title
            .strip_prefix("GitHub - ")
            .and_then(|s| s.split_once(": "))
        && repo.contains('/')
        && !description.trim().is_empty()
    {
        title = description.to_owned();
    }
    if host(url) == "github.com"
        && clipped(&title)
        && let Some(mut path) = url.path_segments()
        && let (Some(owner), Some(repo)) = (path.next(), path.next())
        && [owner, repo].iter().all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        })
    {
        return format!("{owner}/{repo}");
    }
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
    if clipped(&title) {
        format!("{}…", title.trim_end_matches(['…', '.', ' ']))
    } else {
        title.trim().to_owned()
    }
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

/// Whether a sentence speaks of `name` itself: "The WH-1000XM6 continues…",
/// not "GPUI Kit is…", which is called something longer.
pub fn opens_with(sentence: &str, name: &str) -> bool {
    let words: Vec<&str> = sentence.split(' ').take(5).collect();
    words
        .windows(2)
        .any(|pair| joined(pair[0]).ends_with(name) && pair[1].starts_with(char::is_lowercase))
}

/// What a thing is, as someone adds it after its name: "a fast launcher" of
/// "…with Raycast, a fast launcher."
pub fn introduced(text: &str, name: &str) -> Option<String> {
    text.match_indices(", ").find_map(|(at, _)| {
        let before = text[..at].rsplit(' ').next()?;
        if joined(before) != name {
            return None;
        }
        let rest = &text[at + 2..];
        let end = rest.find(['.', ',', ';', '(', '—'])?;
        let said = rest[..end].trim();
        let first = said.split(' ').next()?;
        let says = matches!(first, "a" | "an" | "the")
            || first.ends_with(['s', '’', '\'']) && first.contains(['’', '\'']);
        (says && (12..=110).contains(&said.chars().count())).then(|| {
            let mut letters = said.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).chain(['.']).collect()
        })
    })
}

/// The day in a line that also says a name and a place: "27 February 1967" of
/// "Jonathan Paul Ive 27 February 1967 (age 59) London".
pub fn day(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(['(', ')', ',', ';']))
        .collect();
    let number = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let month = |w: &str| {
        let w = w.to_lowercase();
        w.len() >= 3 && MONTHS.iter().any(|m| w.starts_with(m))
    };
    let year = words.iter().position(|w| w.len() == 4 && number(w))?;
    let from = year.saturating_sub(2);
    let start = (from..year).find(|i| number(words[*i]) || month(words[*i]))?;
    words[start..year]
        .iter()
        .any(|w| month(w))
        .then(|| words[start..=year].join(" "))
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
            // Another may follow it: "Kyoto (…), officially Kyoto City (…), is".
            unspoken(&format!("{}{}", &text[..open], &text[close + 1..]))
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

pub fn tidy(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.replace(" ,", ",").replace(" .", ".");
    // Marks that led to a note, and a space a link left behind.
    let text = text.replace("**", "").replace("*.", ".");
    text.replace(" 's ", "'s ").replace(" ’s ", "’s ")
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

/// The same in as few letters as a narrow column has room for: "5 h",
/// "4 wk", "Dec 18", or a year where only that is known.
pub fn when_short(when: &str) -> String {
    let words: Vec<&str> = when.split_whitespace().collect();
    if let [n, unit, "ago"] = words.as_slice() {
        let unit = match unit.trim_end_matches('s') {
            "second" | "minute" | "min" => "min",
            "hour" => "h",
            "day" => "d",
            "week" => "wk",
            "month" => "mo",
            "year" => "yr",
            other => other,
        };
        return format!("{n} {unit}");
    }
    match when.split_once(", ") {
        Some((day, _)) => day.to_owned(),
        None => when.to_owned(),
    }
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
