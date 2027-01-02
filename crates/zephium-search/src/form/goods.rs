//! What is bought: which pages sell it, what it costs there, whether its name
//! is one model or a family of them, and whose picture shows it best.

use super::{At, Large};
use crate::sheet::{is_posts, Page, Sheet};
use crate::words::{joined, label, tokens};

/// Shops, by the name in their address, so that one of them stands for all
/// its countries.
const SHOPS: [&str; 62] = [
    "alternate",
    "alza",
    "apollo",
    "argos",
    "backmarket",
    "bestbuy",
    "bhphotovideo",
    "bol",
    "boulanger",
    "cdiscount",
    "coolblue",
    "costco",
    "currys",
    "cyberport",
    "darty",
    "digitec",
    "ebmia",
    "elcorteingles",
    "elgiganten",
    "elkjop",
    "empik",
    "etsy",
    "euro",
    "fnac",
    "galaxus",
    "gigantti",
    "homedepot",
    "ikea",
    "jbhifi",
    "johnlewis",
    "komputronik",
    "ldlc",
    "lowes",
    "lozyska24",
    "mediaexpert",
    "mediamarkt",
    "mediaworld",
    "microcenter",
    "mindfactory",
    "morele",
    "netonnet",
    "neonet",
    "newegg",
    "notebooksbilliger",
    "officedepot",
    "otto",
    "overclockers",
    "pccomponentes",
    "power",
    "proline",
    "proshop",
    "refurbed",
    "saturn",
    "scan",
    "target",
    "thomann",
    "unieuro",
    "walmart",
    "worten",
    "xkom",
    "zalando",
    "zooplus",
];
/// Where many sell. Such a page shows its own mark as often as the thing.
const MARKETS: [&str; 23] = [
    "aliexpress",
    "allegro",
    "amazon",
    "bazos",
    "ceneo",
    "ebay",
    "flipkart",
    "geizhals",
    "google",
    "heureka",
    "idealo",
    "kleinanzeigen",
    "leboncoin",
    "marktplaats",
    "olx",
    "pricerunner",
    "pricespy",
    "prisjakt",
    "rakuten",
    "rozetka",
    "skapiec",
    "temu",
    "vinted",
];

fn is_on(page: &Page, all: &[&str]) -> bool {
    let at = page.at.as_ref().map(label).map(joined).unwrap_or_default();
    all.contains(&at.as_str())
}

fn is_market(page: &Page) -> bool {
    is_on(page, &MARKETS)
}

pub(crate) fn sells(page: &Page) -> bool {
    page.price.is_some() || page.offers.is_some() || is_on(page, &SHOPS) || is_market(page)
}

/// A shop that has the thing itself on that page.
pub(super) fn is_shop(sheet: &Sheet, page: &Page) -> bool {
    is_on(page, &SHOPS) && is_same(&sheet.name, &page.title)
}

/// A word that tells one model of a family from the others: "7800x3d",
/// "4090", "6205". A year, a size and a long number of an order do not.
fn is_model(word: &str) -> bool {
    const UNITS: [&str; 17] = [
        "gb", "tb", "mb", "mah", "hz", "ghz", "mhz", "w", "mm", "cm", "ml", "g", "kg", "v", "rpm",
        "dpi", "m",
    ];
    let figures = word.chars().filter(char::is_ascii_digit).count();
    let is_year = word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    let unit = word.trim_start_matches(|c: char| c.is_ascii_digit());
    let is_size = UNITS.contains(&unit) || {
        let mut sides = word.split('x');
        sides.clone().count() > 1
            && sides.all(|side| !side.is_empty() && side.bytes().all(|b| b.is_ascii_digit()))
    };
    (3..=5).contains(&figures) && !(is_year && unit.is_empty()) && !is_size
}

fn has_model(name: &[String]) -> bool {
    name.iter().any(|word| is_model(word))
}

/// "WH1000XM5" is the WH-1000XM5.
fn holds(title: &[String], name: &[String]) -> bool {
    let is_whole = || title.concat().contains(&name.concat());
    !name.is_empty() && (name.iter().all(|word| title.contains(word)) || is_whole())
}

/// Whether something is sold under the name of the thing itself. A larger or
/// a smaller one of the kind is another, and so is one model of a family.
pub fn is_same(name: &str, title: &str) -> bool {
    const OTHER: [&str; 11] = [
        "max", "plus", "mini", "ultra", "lite", "se", "fe", "pro", "air", "case", "ti",
    ];
    let (name, title) = (tokens(name), tokens(title));
    let is_other = |word: &String| OTHER.contains(&word.as_str()) && !name.contains(word);
    let is_one_of_it = !has_model(&name) && has_model(&title);
    holds(&title, &name) && !title.iter().any(is_other) && !is_one_of_it
}

/// A name without the words that all of them begin with. Something of it is
/// always left.
pub fn apart<'a>(name: &'a str, all: &[&str]) -> &'a str {
    let words = |name: &'a str| name.split(' ');
    let is_shared = |(i, word): &(usize, &str)| {
        let same = |other: &&str| other.split(' ').nth(*i) == Some(word);
        all.iter().all(same) && all.iter().all(|other| other.split(' ').count() > i + 1)
    };
    let shared = words(name).enumerate().take_while(is_shared);
    let long: usize = shared.map(|(_, word)| word.len() + 1).sum();
    name.get(long..).unwrap_or(name)
}

/// Whether the name is that of a family, of which one buys a model: "Intel
/// i7", where the shops have an i7-12700KF and an i7-14700K.
pub(super) fn is_family(sheet: &Sheet) -> bool {
    let name = tokens(&sheet.name);
    if has_model(&name) {
        return false;
    }
    let titles = sheet.wares.iter().map(|ware| tokens(&ware.title));
    let titles = titles.filter(|title| holds(title, &name));
    let mut models: Vec<String> = titles
        .filter_map(|title| title.into_iter().find(|word| is_model(word)))
        .collect();
    models.sort();
    models.dedup();
    models.len() > 1
}

/// Whether a name with a figure in it is one that shops sell things under.
pub(super) fn is_sold(sheet: &Sheet) -> bool {
    let name = tokens(&sheet.name);
    let has_figure = name.iter().any(|w| w.bytes().any(|b| b.is_ascii_digit()));
    let named = sheet.pages.iter().take(10);
    let named = named.filter(|page| sells(page) && holds(&tokens(&page.title), &name));
    has_figure && name.len() < 6 && named.count() > 1
}

/// Nobody sells it new any more.
pub(super) fn is_used(sheet: &Sheet) -> bool {
    let used = |ware: &Page| ware.offers.as_deref() == Some(super::USED);
    !sheet.wares.is_empty() && sheet.wares.iter().all(used)
}

/// The pages whose own picture shows the thing, the likeliest first: a shop
/// has it alone on white, who makes it has it in a picture of its own.
pub(super) fn faces(sheet: &Sheet) -> Vec<usize> {
    const MOST: usize = 4;
    let name = tokens(&sheet.name);
    let is_maker = |page: &Page| {
        let label = page.at.as_ref().map(label).map(joined).unwrap_or_default();
        name.contains(&label)
    };
    let rank = |page: &Page| match () {
        () if is_market(page) => 4,
        () if page.price.is_some() => 0,
        () if is_maker(page) => 1,
        () if sells(page) => 3,
        () => 2,
    };
    let is_of_it = |page: &Page| {
        page.door.is_some()
            && !page.is_story
            && !is_posts(&page.site)
            && holds(&tokens(&page.title), &name)
    };
    let pages = sheet.pages.iter().enumerate();
    let mut all: Vec<_> = pages
        .filter(|(_, page)| is_of_it(page))
        .map(|(i, page)| (rank(page), i))
        .collect();
    all.sort_unstable();
    all.truncate(MOST);
    all.into_iter().map(|(_, i)| i).collect()
}

/// The picture a search has of it itself.
pub(super) fn instead(sheet: &Sheet) -> Option<Large> {
    if !sheet.shots.is_empty() {
        return Some(Large::Shot(0));
    }
    let is_family = is_family(sheet);
    let name = tokens(&sheet.name);
    let shows = |page: &Page| {
        let title = tokens(&page.title);
        let is_it = is_same(&sheet.name, &page.title) || is_family && holds(&title, &name);
        page.picture.is_some() && is_it
    };
    sheet.wares.iter().position(shows).map(Large::Ware)
}

/// The thing itself among what is sold, once of every shop that is not there
/// yet.
pub(super) fn sold(sheet: &Sheet, there: &[At]) -> Vec<At> {
    let shop = |at: &At| match at {
        At::Page(i) => Some(joined(&sheet.pages[*i].site)),
        At::Offer(i) => Some(joined(&sheet.offers[*i].shop)),
        _ => None,
    };
    let mut shops: Vec<String> = there.iter().filter_map(shop).collect();
    let mut out = Vec::new();
    for (i, ware) in sheet.wares.iter().enumerate() {
        let shop = joined(&ware.site);
        let is_new = !shop.is_empty() && !shops.contains(&shop);
        if is_new && ware.price.is_some() && is_same(&sheet.name, &ware.title) {
            shops.push(shop);
            out.push(At::Ware(i));
        }
    }
    out
}

struct Cost {
    at: At,
    much: f32,
    money: &'static str,
    said: String,
}

fn costs(sheet: &Sheet, shops: &[At]) -> Vec<Cost> {
    let cost = |at: &At| {
        let price = match at {
            At::Page(i) => sheet.pages[*i].price.as_deref(),
            At::Offer(i) => Some(sheet.offers[*i].price.as_str()),
            At::Ware(i) => sheet.wares[*i].price.as_deref(),
            _ => None,
        };
        let (much, money, said) = crate::sheet::cost(price?)?;
        Some(Cost {
            at: *at,
            much,
            money,
            said,
        })
    };
    shops.iter().filter_map(cost).collect()
}

/// The money most of them take, and the first of them where as many take
/// another.
fn money(all: &[Cost]) -> Option<&'static str> {
    let count = |money: &str| all.iter().filter(|cost| cost.money == money).count();
    let best = all.iter().rev().max_by_key(|cost| count(cost.money))?;
    Some(best.money)
}

/// The cheapest stands first, and those in another money stand after them.
/// One far below all others sells a part of it, and is no place to buy it.
pub(super) fn cheapest_first(sheet: &Sheet, shops: &mut Vec<At>) {
    const FAR: f32 = 0.35;
    let all = costs(sheet, shops);
    let Some(own) = money(&all) else { return };
    let mut much: Vec<f32> = all
        .iter()
        .filter(|cost| cost.money == own)
        .map(|cost| cost.much)
        .collect();
    much.sort_by(f32::total_cmp);
    let least = match much.len() {
        0..=2 => 0.,
        n => much[n / 2] * FAR,
    };
    let of = |at: &At| all.iter().find(|cost| cost.at == *at);
    shops.retain(|at| of(at).is_none_or(|cost| cost.money != own || cost.much >= least));
    shops.sort_by(|a, b| {
        let rank = |at: &At| match of(at) {
            Some(cost) if cost.money == own => (0, cost.much),
            Some(_) => (1, 0.),
            None => (2, 0.),
        };
        let (a, b) = (rank(a), rank(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
}

/// The least it is sold for by those who stand there, and by how many. What
/// is in another money can not be held against it, and is said apart.
pub(super) fn from(sheet: &Sheet, shops: &[At], wares: bool) -> Option<String> {
    let all = costs(sheet, shops);
    let own = money(&all)?;
    let least = all.iter().filter(|cost| cost.money == own);
    let least = least.min_by(|a, b| a.much.total_cmp(&b.much))?;
    let count = all.iter().filter(|cost| cost.money == own).count();
    let said = &least.said;
    let mut line = match count {
        _ if wares && is_used(sheet) => format!("Used from {said}"),
        _ if wares => format!("From {said}"),
        1 => said.clone(),
        n => format!("From {said} in {n} shops"),
    };
    let mut others: Vec<&str> = all.iter().map(|cost| cost.money).collect();
    others.retain(|money| *money != own);
    let first = others.first().copied();
    if let Some(other) = first.filter(|other| !wares && others.iter().all(|o| o == other)) {
        line.push_str(&format!(", {} in {other}", others.len()));
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_of_a_family_is_not_the_family() {
        assert!(is_same(
            "RTX 4090",
            "Gigabyte GeForce RTX 4090 GAMING OC 24GB"
        ));
        assert!(is_same("Sony WH-1000XM5", "Słuchawki Sony WH1000XM5"));
        assert!(!is_same("Sony WH-1000XM5", "Sony WF-1000XM5"));
        assert!(!is_same("Intel i7", "Intel Core i7-12700KF Processor"));
        assert!(is_same("6205 bearing", "Bearing 6205 25x52x15 mm"));
        assert!(!is_same("iPhone 17", "Apple iPhone 17 Pro"));
        for (word, is) in [
            ("7800x3d", true),
            ("12700kf", true),
            ("25x52x15", false),
            ("2026", false),
            ("256gb", false),
            ("100000910wof", false),
        ] {
            assert_eq!(is_model(word), is, "{word}");
        }
    }
}
