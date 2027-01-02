use super::{items, text, Url, Value};
use crate::Still;
use regex::Regex;
use std::sync::LazyLock;
use zephium_core::search::SearchEngine;

/// Something the engine knows to be sold, with what it costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ware {
    pub name: String,
    pub price: String,
    pub rating: Option<String>,
    pub raters: Option<String>,
    pub picture: Option<Url>,
    /// The same, where the page itself holds it.
    pub still: Option<Still>,
    /// Where it lies when only the page may show it.
    pub there: Option<Url>,
    /// The engine's own page for its name.
    pub url: Url,
    /// Somebody had it before. It costs less, and says nothing of the price of
    /// a new one: it is only told where nobody sells it new.
    pub used: bool,
}

/// The engine keeps its shop pictures to its own page and asks others not to
/// read them. Without that page none of them is promised.
pub fn only_page_shows(picture: &Url) -> bool {
    picture.path().starts_with("/shopping")
        && picture
            .host_str()
            .is_some_and(|h| h.ends_with(".gstatic.com"))
}

/// Promises the pictures that only the page can show, and names them.
pub(crate) fn from_page(answers: &mut [super::Answer]) -> Vec<Url> {
    let wares = answers.iter_mut().filter_map(|answer| match answer {
        super::Answer::Wares(all) => Some(all),
        _ => None,
    });
    let bare = wares.flatten().filter(|ware| ware.picture.is_none());
    bare.filter_map(|ware| {
        ware.picture = ware.there.clone();
        ware.there.clone()
    })
    .collect()
}

pub(super) fn read(row: &Value) -> Option<Vec<Ware>> {
    static USED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)pre-owned|refurb|used|używan|odnowion|gebraucht|überholt|occasion|reconditionn|usad|reacondicionad|usat|ricondizionat|tweedehands|вживан")
            .expect("a pattern")
    });
    let mut out: Vec<Ware> = Vec::new();
    for ware in items(row, "all", 6, |one| {
        let told = text(one, "note", 96).unwrap_or_default();
        let name = text(one, "name", 256)?;
        let price = crate::source::row::price(&text(one, "price", 48)?)?;
        let url = SearchEngine::Google.search(&name)?;
        let still = one.get("picture").and_then(Value::as_str);
        let still = still.filter(|raw| raw.len() <= 16 * 1024);
        let still = still.and_then(|raw| Still::new(&url, raw));
        let raters = text(one, "raters", 24);
        let (there, free) = match super::pictures::kept(one, "picture") {
            Some(picture) if only_page_shows(&picture) => (Some(picture), None),
            picture => (None, picture),
        };
        Some(Ware {
            name,
            price,
            rating: text(one, "rating", 8),
            raters: raters.map(|by| by.trim_matches(['(', ')']).to_owned()),
            picture: match &still {
                Some(still) => Some(still.url.clone()),
                None => free,
            },
            still,
            there,
            url,
            used: USED.is_match(&told),
        })
    }) {
        if !out.iter().any(|there| there.name == ware.name) {
            out.push(ware);
        }
    }
    if out.iter().any(|ware| !ware.used) {
        out.retain(|ware| !ware.used);
    }
    (!out.is_empty()).then_some(out)
}

#[test]
fn a_picture_that_may_not_be_read_is_not_promised() {
    let ware = |picture: &str| {
        let row = serde_json::json!({"all": [{
            "name": "Coast 2", "price": "$199.00",
            "picture": format!("https://encrypted-tbn1.gstatic.com/{picture}?q=tbn:coast"),
        }]});
        super::Answer::Wares(read(&row).unwrap())
    };
    let picture = |answer: &super::Answer| match answer {
        super::Answer::Wares(all) => all[0].picture.clone(),
        _ => None,
    };
    assert!(picture(&ware("images")).is_some());
    let mut kept = [ware("shopping")];
    assert!(picture(&kept[0]).is_none());
    // Unless the page is there to show it.
    let asked = from_page(&mut kept);
    assert_eq!(asked, [picture(&kept[0]).unwrap()]);
}
