//! What to see in a town: the listings under "See" in Wikivoyage's English
//! guide (CC BY-SA), each with the first thing it says of them.

use serde::Deserialize;
use zephium_core::thing::{Credit, Fact};

use super::MAX_ROWS;
use crate::{
    net::{self, Failed, Net},
    places,
    say::Tongue,
    wiki::{clip, plain},
};

const API: &str = "https://en.wikivoyage.org/w/api.php";
const PAGE: &str = "https://en.wikivoyage.org/wiki";
const MAX_NAME: usize = 80;
const MAX_LINE: usize = 160;

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    parse: Option<Parsed>,
}

#[derive(Deserialize)]
struct Parsed {
    title: String,
    wikitext: String,
}

pub(super) async fn see(net: &Net, town: &str, tongue: Tongue) -> Result<Option<Fact>, Failed> {
    let Some(place) = places::place(town) else {
        return Ok(None);
    };
    let url = net::url(
        API,
        &[
            ("action", "parse"),
            ("format", "json"),
            ("formatversion", "2"),
            ("prop", "wikitext"),
            ("redirects", "1"),
            ("page", &place.name),
        ],
    )?;
    let reply: Reply = net.json(&url).await?.ok_or(Failed)?;
    let Some(page) = reply.parse else {
        return Ok(None);
    };
    let rows = listings(section(&page.wikitext));
    if rows.is_empty() {
        return Ok(None);
    }
    let title = clip(&page.title, MAX_NAME);
    let see = tongue.pick("What to see in", "Co zobaczyć:", "Sehenswertes in");
    let first: Vec<&str> = rows.iter().take(3).map(|(name, _)| name.as_str()).collect();
    let url = String::from(net::under(PAGE, &title.replace(' ', "_"))?);
    Ok(Some(Fact {
        name: format!("{see} {title}"),
        is: first.join(", "),
        rows,
        url: url.clone(),
        from: vec![Credit::new("Wikivoyage, CC BY-SA 4.0", url)],
        ..Fact::default()
    }))
}

/// The text under the "See" heading, its sub-headings included.
fn section(wikitext: &str) -> &str {
    let mut from = None;
    let mut at = 0;
    for line in wikitext.split_inclusive('\n') {
        let heading = line.trim();
        if heading.starts_with("==") && !heading.starts_with("===") {
            if let Some(from) = from {
                return &wikitext[from..at];
            }
            if heading.trim_matches('=').trim() == "See" {
                from = Some(at + line.len());
            }
        }
        at += line.len();
    }
    from.map_or("", |from| &wikitext[from..])
}

/// Where the braces opened at the start of `text` close, past them.
fn closing(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let (mut depth, mut at) = (0usize, 0);
    while at + 1 < bytes.len() {
        match &bytes[at..at + 2] {
            b"{{" => depth += 1,
            b"}}" => depth = depth.checked_sub(1)?,
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
        if depth == 0 {
            return Some(at);
        }
    }
    None
}

/// A template's `name=value` parts, split where no link or template is open.
fn parts(inside: &str) -> Vec<(&str, &str)> {
    let mut parts = Vec::new();
    let (mut depth, mut from) = (0usize, 0);
    for (at, c) in inside.char_indices() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => {
                parts.push(&inside[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&inside[from..]);
    parts
        .into_iter()
        .filter_map(|part| part.split_once('='))
        .map(|(name, value)| (name.trim(), value.trim()))
        .collect()
}

/// Wiki markup as the words it shows.
fn shown(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("{{") {
            rest = &rest[closing(rest).unwrap_or(rest.len())..];
        } else if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
        } else if let Some(link) = rest.strip_prefix("[[") {
            let Some(end) = link.find("]]") else { break };
            let words = &link[..end];
            out.push_str(words.rsplit('|').next().unwrap_or(words));
            rest = &link[end + 2..];
        } else if rest.starts_with("[http") {
            let Some(end) = rest.find(']') else { break };
            if let Some((_, words)) = rest[1..end].split_once(' ') {
                out.push_str(words);
            }
            rest = &rest[end + 1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    let out = out.replace("'''", "").replace("''", "");
    plain(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn first_sentence(text: &str) -> String {
    let mut end = text.len();
    for (at, _) in text.match_indices(". ") {
        // "St. Mary" goes on: a sentence does not end that short.
        let word = text[..at].rsplit(' ').next().unwrap_or_default();
        if word.chars().count() > 3 {
            end = at + 1;
            break;
        }
    }
    clip(&text[..end], MAX_LINE)
}

fn listings(section: &str) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while let Some(found) = section[at..].find("{{") {
        let start = at + found;
        let Some(long) = closing(&section[start..]) else {
            break;
        };
        at = start + long;
        let inside = &section[start + 2..at - 2];
        let kind = inside.split('|').next().unwrap_or_default().trim();
        let params = parts(inside);
        let of = |name: &str| params.iter().find(|p| p.0 == name).map_or("", |p| p.1);
        let marker = matches!(kind, "marker" | "listing") && of("type") == "see";
        if !(kind == "see" || marker) {
            continue;
        }
        let name = clip(&shown(of("name")), MAX_NAME);
        // A marker stands in a sentence: what follows it tells of the place.
        let said = if of("content").is_empty() && marker {
            section[at..].lines().next().unwrap_or_default()
        } else {
            of("content")
        };
        let line = first_sentence(&shown(said));
        let line = line
            .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '(')
            .to_owned();
        if !name.is_empty() && !rows.iter().any(|row| row.0 == name) {
            rows.push((name, line));
        }
        if rows.len() == MAX_ROWS {
            break;
        }
    }
    rows
}
