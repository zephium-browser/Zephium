use super::{items, text, Url, Value};
use crate::Still;
use regex::Regex;
use std::sync::LazyLock;
use zephium_core::search::SearchEngine;

/// Something the engine knows to be sold, with what it costs new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ware {
    pub name: String,
    pub price: String,
    pub rating: Option<String>,
    pub raters: Option<String>,
    pub picture: Option<Url>,
    /// The same, where the page itself holds it.
    pub still: Option<Still>,
    /// The engine's own page for its name.
    pub url: Url,
}

pub(super) fn read(row: &Value) -> Option<Vec<Ware>> {
    // What somebody else had costs less and says nothing of the price.
    static USED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)pre-owned|refurb|used|używan|odnowion|gebraucht|überholt|occasion|reconditionn|usad|reacondicionad|usat|ricondizionat|tweedehands|вживан")
            .expect("a pattern")
    });
    let mut out: Vec<Ware> = Vec::new();
    for ware in items(row, "all", 6, |one| {
        let told = text(one, "note", 96).unwrap_or_default();
        let name = text(one, "name", 256).filter(|_| !USED.is_match(&told))?;
        let price = crate::source::row::price(&text(one, "price", 48)?)?;
        let url = SearchEngine::Google.search(&name)?;
        let still = one.get("picture").and_then(Value::as_str);
        let still = still.filter(|raw| raw.len() <= 12 * 1024);
        let still = still.and_then(|raw| Still::new(&url, raw));
        let raters = text(one, "raters", 24);
        Some(Ware {
            name,
            price,
            rating: text(one, "rating", 8),
            raters: raters.map(|by| by.trim_matches(['(', ')']).to_owned()),
            picture: match &still {
                Some(still) => Some(still.url.clone()),
                None => super::pictures::kept(one, "picture"),
            },
            still,
            url,
        })
    }) {
        if !out.iter().any(|there| there.name == ware.name) {
            out.push(ware);
        }
    }
    (!out.is_empty()).then_some(out)
}
