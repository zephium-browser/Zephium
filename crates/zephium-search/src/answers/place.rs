use std::collections::{HashMap, HashSet};

use super::{items, text, Url, Value};
use crate::hours::Passing;
use crate::Still;
use zephium_core::search::SearchEngine;

/// Somewhere near by that one can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub rating: Option<String>,
    pub raters: Option<String>,
    /// "Pizza", "Furniture shop".
    pub kind: Option<String>,
    /// What people pay there.
    pub costs: Option<String>,
    pub street: Option<String>,
    pub open: Option<Passing>,
    pub picture: Option<Url>,
    /// The same, where the page itself holds it.
    pub still: Option<Still>,
    /// What finds this one and no other of its name.
    pub words: String,
    /// The engine's own page for those words.
    pub url: Url,
}

/// "4,6/5", with how many said so after it or in the next part.
fn rated(part: &str) -> Option<(String, Option<String>)> {
    let (value, rest) = part.split_once('(').unwrap_or((part, ""));
    let value = value.trim().trim_end_matches("/5");
    let is_one = value.len() == 3
        && value.starts_with(|c: char| ('1'..='5').contains(&c))
        && matches!(value.as_bytes()[1], b',' | b'.')
        && value.ends_with(|c: char| c.is_ascii_digit());
    let by = Some(rest.trim_end_matches(')').trim()).filter(|by| !by.is_empty());
    is_one.then(|| (value.to_owned(), by.map(str::to_owned)))
}

/// "40–60 zł" or "$$".
fn costs(part: &str) -> bool {
    let sign = |c: char| "$€£¥₹₴".contains(c);
    let digits = part.contains(|c: char| c.is_ascii_digit());
    let unit = part.contains(sign) || part.contains("zł") || part.ends_with("PLN");
    unit && (digits || part.chars().all(sign))
}

pub(super) fn read(row: &Value) -> Option<Vec<Place>> {
    let now = jiff::Zoned::now();
    // What stands with two of them is a sign they have in common.
    let mut seen: HashMap<&str, HashSet<&str>> = HashMap::new();
    for one in row.get("all")?.as_array()?.iter().take(6) {
        let raw = |key: &str| one.get(key).and_then(Value::as_str);
        if let (Some(name), Some(picture)) = (raw("name"), raw("picture")) {
            seen.entry(picture).or_default().insert(name);
        }
    }
    let is_own = |raw: &str| seen.get(raw).is_none_or(|names| names.len() < 2);
    let mut out: Vec<Place> = Vec::new();
    for place in items(row, "all", 6, |one| {
        let mut place = Place {
            name: text(one, "name", 160)?,
            rating: None,
            raters: None,
            kind: None,
            costs: None,
            street: None,
            open: None,
            picture: None,
            still: None,
            words: String::new(),
            url: SearchEngine::Google.search("q")?,
        };
        let lines = one.get("said")?.as_array()?.iter().take(4);
        for (i, line) in lines.filter_map(Value::as_str).enumerate() {
            let line = zephium_map::shown(line, 256).unwrap_or_default();
            let parts: Vec<&str> = line.split(" · ").map(str::trim).collect();
            // From there on it only says when it is open.
            let at = (0..parts.len()).find(|at| Passing::told(&parts[*at..], &now).is_some());
            if let Some(at) = at.filter(|_| place.open.is_none()) {
                place.open = Passing::told(&parts[at..], &now);
            }
            for part in &parts[..at.unwrap_or(parts.len())] {
                if let Some((value, by)) = rated(part).filter(|_| place.rating.is_none()) {
                    (place.rating, place.raters) = (Some(value), by);
                } else if let Some(by) = part.strip_prefix('(').and_then(|p| p.strip_suffix(')')) {
                    place.raters.get_or_insert_with(|| by.to_owned());
                } else if costs(part) {
                    place.costs.get_or_insert_with(|| (*part).to_owned());
                } else if i == 0 && !part.contains(|c: char| c.is_ascii_digit()) {
                    place.kind.get_or_insert_with(|| (*part).to_owned());
                } else if i == 1 && !part.is_empty() {
                    // "Bridge Street 20, , Harbour City".
                    let own = part.split(',').map(str::trim).filter(|p| !p.is_empty());
                    let street = own.collect::<Vec<_>>().join(", ");
                    place.street.get_or_insert(street);
                }
            }
        }
        let picture = one.get("picture").and_then(Value::as_str);
        let picture = picture.filter(|raw| is_own(raw));
        let still = picture.filter(|raw| raw.len() <= 12 * 1024);
        let street = place.street.as_deref().unwrap_or_default();
        let street = street.split(',').next().unwrap_or_default();
        place.words = format!("{} {street}", place.name).trim_end().to_owned();
        place.url = SearchEngine::Google.search(&place.words)?;
        place.still = still.and_then(|raw| Still::new(&place.url, raw));
        place.picture = match &place.still {
            Some(still) => Some(still.url.clone()),
            None => picture.and_then(|_| super::pictures::kept(one, "picture")),
        };
        // A thing in a shop is rated too, and nobody says where it is.
        let is_known = place.kind.is_some() || place.street.is_some();
        (is_known && (place.rating.is_some() || place.open.is_some())).then_some(place)
    }) {
        // A place can stand there twice, each time with something else.
        match out.iter_mut().find(|there| there.words == place.words) {
            Some(there) => {
                if there.rating.is_none() {
                    (there.rating, there.raters) = (place.rating, place.raters);
                }
                there.kind = there.kind.take().or(place.kind);
                there.costs = there.costs.take().or(place.costs);
                there.open = there.open.take().or(place.open);
                if there.picture.is_none() {
                    (there.picture, there.still) = (place.picture, place.still);
                }
            }
            None => out.push(place),
        }
    }
    (!out.is_empty()).then_some(out)
}

#[test]
fn a_sign_that_two_places_share_is_no_picture_of_either() {
    let at = |id: &str| format!("https://lh3.googleusercontent.com/{id}");
    let place = |name: &str, picture: &str| serde_json::json!({"name": name, "said": ["4,6/5(306) · Boat shop", "Pier 9"], "picture": at(picture)});
    let all = [
        place("Shore Shop Pier", "sign"),
        place("Shore Shop Dune", "sign"),
        place("Shore Shop Pier", "pier"),
    ];
    let read = read(&serde_json::json!({ "all": all })).unwrap();
    let shown: Vec<_> = read.iter().map(|place| place.picture.as_ref()).collect();
    assert_eq!(shown[0].map(|url| url.path()), Some("/pier"));
    assert_eq!(shown.len(), 2);
    assert!(shown[1].is_none());
}
