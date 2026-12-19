//! Companies and the people in them.

use super::words::joined;
use super::Entry;

/// Who leads it and as what, from "Ada Lee (CEO) Bo Roe (President)".
pub(super) fn leaders(table: &[(String, String)]) -> Vec<Entry> {
    let Some((_, said)) = table
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("key people"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut rest = said.as_str();
    while let Some((name, more)) = rest.split_once(" (") {
        let Some((role, after)) = more.split_once(')') else {
            break;
        };
        let name = name.trim().trim_matches([',', ';', '•']).trim();
        let words = name.split(' ').count();
        if (2..=5).contains(&words) && !role.is_empty() && role.chars().count() <= 60 {
            let mut letters = role.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            out.push(Entry {
                id: format!("leader-{}", joined(name)),
                title: name.to_owned(),
                text: Some(first.chain(letters).collect()),
                asks: Some(name.to_owned()),
                ..Default::default()
            });
        }
        rest = after;
    }
    out
}

/// Someone's own page at a place for working people: "Ada Lee - CEO - Lume".
pub(super) fn role(title: &str, name: &str) -> Option<String> {
    let rest = title
        .strip_prefix(name)?
        .trim_start_matches([' ', '-', '–', '|']);
    let role = rest.split(" | ").next()?.replace(" - ", ", ");
    (!role.is_empty()).then_some(role)
}

/// Whether a headline is about what a company is worth or who pays for it.
pub(super) fn money(title: &str) -> bool {
    const ABOUT: [&str; 26] = [
        "funding",
        "raises",
        "raised",
        "valuation",
        "valued",
        "ipo",
        "stock",
        "stocks",
        "shares",
        "revenue",
        "profit",
        "earnings",
        "investor",
        "investors",
        "invests",
        "investment",
        "acquires",
        "acquired",
        "acquisition",
        "billion",
        "trillion",
        "nasdaq",
        "nyse",
        "dividend",
        "quarter",
        "loss",
    ];
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| ABOUT.contains(&w))
}
