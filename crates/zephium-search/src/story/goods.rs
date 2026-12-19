//! What can be bought: what it costs, what sets one apart from the next, and
//! what those who tried several would take.

use super::sort::{is_listing, is_shop, Sorted};
use super::words::{self, host, label, names, tokens};
use super::Entry;
use crate::{Hit, Item, Kind, Money, Named};
use std::collections::{HashMap, HashSet};
use url::Url;

/// One thing people choose by, and what there is of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Need {
    pub name: String,
    pub values: Vec<String>,
}

/// The most things to choose by, and the most of one.
const MAX_NEEDS: usize = 4;
const MAX_VALUES: usize = 6;

const SIZE: &str = "Size";
const COLOUR: &str = "Colour";
const STORAGE: &str = "Storage";
const MEMORY: &str = "Memory";
const CONDITION: &str = "Condition";
const ORDER: [&str; 5] = [SIZE, STORAGE, MEMORY, COLOUR, CONDITION];

/// Longer names first, so "sky blue" is not "blue".
const COLOURS: [&str; 32] = [
    "midnight blue",
    "platinum silver",
    "sandstone",
    "space black",
    "space gray",
    "space grey",
    "rose gold",
    "sand pink",
    "sky blue",
    "navy blue",
    "starlight",
    "midnight",
    "graphite",
    "titanium",
    "burgundy",
    "lavender",
    "orange",
    "purple",
    "yellow",
    "silver",
    "white",
    "black",
    "beige",
    "brown",
    "green",
    "cream",
    "blush",
    "gold",
    "blue",
    "gray",
    "grey",
    "pink",
];

/// Lower case words, with "512GB" and "13-inch" taken apart.
fn plain(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '"' || c == '″'))
    {
        let word = word.trim_matches('.');
        let end = word
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(word.len());
        let (number, unit) = word.split_at(end);
        out.extend(
            [number, unit]
                .iter()
                .filter(|w| !w.is_empty())
                .map(|w| (*w).to_owned()),
        );
    }
    out
}

/// What a name says about the thing besides its name.
pub(super) fn traits(title: &str, url: Option<&Url>) -> Vec<(String, String)> {
    let mut text = plain(title);
    // An address often spells out what the title leaves out.
    if let Some(url) = url.filter(|u| !u.path().contains('%')) {
        text.push("/".into());
        text.extend(plain(url.path()));
    }
    let mut found: HashMap<&str, String> = HashMap::new();
    let mut sizes: Vec<(f32, bool)> = Vec::new();
    for (i, word) in text.iter().enumerate() {
        let Ok(number) = word.parse::<f32>() else {
            continue;
        };
        let next = |n: usize| text.get(i + n).map(String::as_str).unwrap_or_default();
        match next(1) {
            "inch" | "inches" | "\"" | "″" if (4. ..=120.).contains(&number) => {
                found.entry(SIZE).or_insert_with(|| format!("{word}-inch"));
            }
            "tb" => sizes.push((number * 1000., false)),
            "gb" => sizes.push((number, matches!(next(2), "memory" | "ram" | "unified"))),
            _ => {}
        }
    }
    let said = |gb: f32| {
        if gb >= 1000. {
            format!("{} TB", gb / 1000.)
        } else {
            format!("{gb} GB")
        }
    };
    let most = sizes.iter().map(|s| s.0).fold(0., f32::max);
    for (gb, memory) in sizes {
        if memory || gb <= 64. && most >= 128. {
            found.entry(MEMORY).or_insert_with(|| said(gb));
        } else if gb >= 128. {
            found.entry(STORAGE).or_insert_with(|| said(gb));
        }
    }
    let line = format!(" {} ", text.join(" "));
    if let Some(colour) = COLOURS.iter().find(|c| line.contains(&format!(" {c} "))) {
        let mut letters = colour.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        found.insert(COLOUR, first.chain(letters).collect());
    }
    let any = |words: &[&str]| words.iter().any(|w| line.contains(&format!(" {w} ")));
    if any(&["refurbished", "renewed", "refurb"]) {
        found.insert(CONDITION, "Refurbished".into());
    } else if any(&["used", "pre owned", "open box"]) {
        found.insert(CONDITION, "Used".into());
    }
    ORDER
        .iter()
        .filter_map(|n| Some(((*n).to_owned(), found.remove(n)?)))
        .collect()
}

/// What people choose by among `entries`: only what differs, and only where
/// more than one of them says it.
pub(super) fn needs(entries: &[&Entry]) -> Vec<Need> {
    let mut all: Vec<(Need, usize)> = Vec::new();
    for (name, value) in entries.iter().flat_map(|e| &e.traits) {
        let at = all.iter().position(|(n, _)| n.name == *name);
        let (need, said) = match at {
            Some(i) => &mut all[i],
            None => {
                all.push((
                    Need {
                        name: name.clone(),
                        ..Default::default()
                    },
                    0,
                ));
                let last = all.len() - 1;
                &mut all[last]
            }
        };
        *said += 1;
        if !need.values.contains(value) {
            need.values.push(value.clone());
        }
    }
    let number = |v: &String| {
        let n: String = v
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let n = n.parse::<f32>().unwrap_or(f32::MAX);
        if v.ends_with("TB") {
            n * 1000.
        } else {
            n
        }
    };
    let rank = |n: &Need| {
        ORDER
            .iter()
            .position(|o| *o == n.name)
            .unwrap_or(ORDER.len())
    };
    let mut out: Vec<Need> = all
        .into_iter()
        .filter(|(n, said)| *said >= 2 && (2..=MAX_VALUES).contains(&n.values.len()))
        .map(|(mut need, _)| {
            need.values.sort_by(|a, b| number(a).total_cmp(&number(b)));
            need
        })
        .collect();
    out.sort_by_key(rank);
    out.truncate(MAX_NEEDS);
    out
}

/// Whether the page at `url` sells one thing.
pub(super) fn sells(url: &Url) -> bool {
    let path: Vec<&str> = url.path_segments().into_iter().flatten().collect();
    let one = path.iter().any(|s| {
        matches!(
            *s,
            "product" | "products" | "p" | "dp" | "buy" | "itm" | "ip" | "item" | "pdp"
        ) || s.starts_with("buy-")
            || s.starts_with("p_")
    });
    let talks = path
        .iter()
        .any(|s| matches!(*s, "reviews" | "blog" | "news" | "article"));
    // What only students and schools pay is not what it costs.
    let special = path
        .iter()
        .any(|s| s.ends_with("-edu") || *s == "education");
    one && !talks && !special && !is_listing(url)
}

/// What money a sign stands for at a shop with this address.
pub(crate) fn currency(sign: char, url: &Url) -> Option<&'static str> {
    let host = host(url);
    Some(match sign {
        '€' => "EUR",
        '£' => "GBP",
        // Others also write it, and then it is not known which is meant.
        '$' if [".com", ".us", ".net", ".org", ".coffee"]
            .iter()
            .any(|e| host.ends_with(e)) =>
        {
            "USD"
        }
        _ => return None,
    })
}

/// The first price in `text`, and where it stands.
pub(crate) fn amount(text: &str, url: &Url) -> Option<(usize, usize, Money)> {
    text.char_indices().find_map(|(at, c)| {
        let currency = currency(c, url)?;
        let rest = &text[at + c.len_utf8()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
            .unwrap_or(rest.len());
        let number = rest[..end].trim_end_matches(['.', ',']);
        let after = rest[number.len()..].trim_start().to_lowercase();
        // "$150 off" and "$157.37 a month" are not what it costs.
        let other = [
            "off",
            "/mo",
            "a month",
            "per month",
            "price cut",
            "budget",
            "discount",
        ];
        let amount = number.replace(',', "");
        let whole = amount.split('.').next()?;
        let said = !whole.is_empty()
            && whole.len() <= 7
            && amount.matches('.').count() <= 1
            && !other.iter().any(|w| after.starts_with(w))
            // "$100 to $300" is a range, not a price.
            && !["to $", "- $", "-$", "– $"].iter().any(|w| after.starts_with(w));
        said.then(|| {
            let money = Money {
                amount,
                currency: currency.to_owned(),
            };
            (at, at + c.len_utf8() + number.len(), money)
        })
    })
}

/// Words that show a line is a sentence about buying, not a name.
const NOT_NAMES: [&str; 33] = [
    "what", "how", "why", "expect", "used", "to", "or", "the", "is", "are", "was", "lists", "for",
    "you", "we", "our", "just", "price", "save", "deal", "starting", "best", "under", "picks",
    "starts", "costs", "shipping", "now", "than", "over", "between", "cheaper", "original",
];

/// A thing and its price, as guides and shops list them: "Best overall:
/// Breville Bambino ($299.95)", "Slim Espresso Machine $249.95 (26)".
pub(crate) fn named(line: &str, url: &Url) -> Option<(Option<String>, String, Money)> {
    let line = words::tidy(line);
    let (note, rest) = match line.split_once(": ") {
        Some((note, rest)) if amount(rest, url).is_some_and(|(at, ..)| at >= 5) => {
            (Some(note.trim()).filter(|n| n.chars().count() <= 40), rest)
        }
        _ => (None, line.as_str()),
    };
    let (at, _, money) = amount(rest, url)?;
    let mut name = rest[..at].trim();
    loop {
        let shorter = name.trim_end_matches(['(', ':', '-', '–', '—', ',', ' ', '~']);
        let shorter = ["around", "from", "about", "approx."]
            .iter()
            .find_map(|w| {
                let cut = shorter.len().checked_sub(w.len())?;
                let end = shorter.get(cut..)?;
                end.eq_ignore_ascii_case(w).then(|| &shorter[..cut])
            })
            .unwrap_or(shorter);
        if shorter.len() == name.len() {
            break;
        }
        name = shorter;
    }
    // "1. " in front of it.
    let name = name
        .split_once(". ")
        .filter(|(n, _)| n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(_, rest)| rest);
    let name = name
        .split(" (")
        .next()
        .unwrap_or(name)
        .trim()
        .replace(['™', '®'], "");
    let words = tokens(&name);
    let fits = (2..=10).contains(&words.len())
        && (5..=70).contains(&name.chars().count())
        && name.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && !name.contains(". ")
        && name
            .split(' ')
            .filter(|w| w.starts_with(char::is_uppercase))
            .count()
            >= 2
        && !words.iter().any(|w| NOT_NAMES.contains(&w.as_str()));
    fits.then(|| (note.map(str::to_owned), name, money))
}

impl Sorted<'_> {
    /// What is for sale, each with what sets it apart. The same thing shown
    /// twice by one shop is one.
    pub(super) fn goods(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let given = |h: &&Hit| matches!(h.first.item.kind, Kind::Product | Kind::Offer);
        let hits = self.subject.hits().iter();
        for hit in hits.filter(|h| h.first.item.kind == Kind::Image || given(h)) {
            let item = &hit.first.item;
            let listed = given(&hit);
            if !listed && !(sells(&item.url) && self.speaks_of(item)) {
                continue;
            }
            let mut entry = self.entry(hit);
            if !listed {
                entry.id = format!("page-{}", item.id);
                entry.text = None;
            }
            entry.traits = traits(&item.title, (!listed).then_some(&item.url));
            for fact in hit.records().flat_map(|r| &r.item.facts) {
                let crate::Value::Text(value) = &fact.value else {
                    continue;
                };
                let known = entry.traits.iter().any(|(n, _)| *n == fact.name);
                if !known && value.chars().count() <= 18 && fact.name.chars().count() <= 14 {
                    let unit = fact.unit.as_deref().unwrap_or_default();
                    let value = format!("{value} {unit}");
                    entry.traits.push((fact.name.clone(), value.trim().into()));
                }
            }
            let set: Vec<&str> = entry.traits.iter().map(|(_, v)| v.as_str()).collect();
            let same = if set.len() >= 2 && !listed {
                format!("{} {}", label(&item.url), set.join(" "))
            } else {
                format!("{}{}", host(&item.url), item.url.path())
            };
            if let Some(i) = at.get(&same) {
                let first: &mut Entry = &mut out[*i];
                first.pictures.append(&mut entry.pictures);
                first.price = first.price.take().or(entry.price);
                continue;
            }
            at.insert(same, out.len());
            // Where all are one thing, only what sets it apart is worth saying.
            if !set.is_empty() && names(&item.title, &self.query) && !listed {
                entry.short = Some(set.join(" · "));
            }
            out.push(entry);
        }
        // Where some are worn, the others are new.
        let worn = |e: &Entry| e.traits.iter().any(|(n, _)| n == CONDITION);
        if out.iter().any(worn) {
            for entry in out.iter_mut().filter(|e| !worn(e)) {
                entry.traits.push((CONDITION.to_owned(), "New".to_owned()));
            }
        }
        // A shop's own list of what it has.
        for hit in &self.pages {
            let item = &hit.first.item;
            let Some(detail) = self.details.get(&item.url) else {
                continue;
            };
            // A guide links to what it names too, but someone wrote it.
            if !sells_many(detail) {
                continue;
            }
            for (i, one) in detail.named.iter().enumerate() {
                let Some(url) = one.url.as_ref().filter(|u| sells(u)) else {
                    continue;
                };
                if !at.contains_key(url.path()) {
                    at.insert(url.path().to_owned(), out.len());
                    out.push(self.listed(item, i, one, url));
                }
            }
        }
        out
    }

    fn speaks_of(&self, item: &Item) -> bool {
        names(&format!("{} {}", item.title, item.url.path()), &self.query)
    }

    fn listed(&self, page: &Item, i: usize, one: &Named, url: &Url) -> Entry {
        Entry {
            id: format!("listed-{i}-{}", page.id),
            title: one.name.clone(),
            url: Some(url.clone()),
            source: self.source(page),
            pictures: one.picture.iter().cloned().collect(),
            price: Some(one.price.clone()),
            traits: traits(&one.name, None),
            ..Default::default()
        }
    }

    /// Each shop once, with the least it asks. The shops of `goods` are among
    /// them, and how many each has.
    pub(super) fn shops(&self, goods: &[Entry], pages: Vec<Entry>) -> Vec<Entry> {
        let mut out: Vec<(Entry, usize)> = Vec::new();
        // One shop has one name, whichever of its pages were read.
        let shop = |e: &Entry| e.url.as_ref().map(|u| label(u).to_owned());
        let dotted = |e: &Entry| e.source.as_ref().is_none_or(|s| s.contains('.'));
        for entry in pages.iter().chain(goods) {
            let Some(source) = shop(entry) else {
                continue;
            };
            let cost = |e: &Entry| e.price.as_ref().and_then(|p| p.amount.parse::<f64>().ok());
            match out
                .iter_mut()
                .find(|(e, _)| shop(e).as_ref() == Some(&source))
            {
                Some((known, n)) => {
                    *n += 1;
                    if dotted(known) && !dotted(entry) {
                        known.source.clone_from(&entry.source);
                    }
                    let less = cost(entry) < cost(known) || cost(known).is_none();
                    if cost(entry).is_some() && less {
                        let (id, source) = (known.id.clone(), known.source.clone());
                        *known = Entry {
                            id,
                            source,
                            ..entry.clone()
                        };
                    }
                }
                None => {
                    let id = format!("shop-{source}");
                    out.push((
                        Entry {
                            id,
                            ..entry.clone()
                        },
                        1,
                    ));
                }
            }
        }
        out.into_iter()
            .map(|(mut entry, n)| {
                entry.text = None;
                if n > 1 && entry.price.is_some() {
                    entry.title = format!("The lowest of {n}");
                    entry.short = None;
                }
                entry
            })
            .collect()
    }

    /// What those who tried several would take, the one most of them name
    /// first.
    pub(super) fn picks(&self) -> Vec<Entry> {
        struct Pick {
            entry: Entry,
            from: HashSet<String>,
            note: Option<String>,
        }
        let mut out: Vec<(Vec<String>, Pick)> = Vec::new();
        for hit in &self.pages {
            let item = &hit.first.item;
            if is_shop(&item.url) || item.kind != Kind::Web {
                continue;
            }
            let read = self.details.get(&item.url);
            let read = read
                .filter(|d| !sells_many(d))
                .into_iter()
                .flat_map(|d| &d.named);
            let mut told: Vec<(Option<String>, String, Money)> = read
                .map(|n| (n.note.clone(), n.name.clone(), n.price.clone()))
                .collect();
            if told.is_empty() {
                let text = item.text.as_deref().unwrap_or_default();
                told.extend(text.split(" · ").filter_map(|line| named(line, &item.url)));
            }
            let guide = self.source(item).unwrap_or_default();
            for (note, name, price) in told {
                // The kind of thing it is says nothing about which one it is.
                let mut which = tokens(&name);
                which.retain(|w| !self.query.iter().any(|q| stem(q) == stem(w)));
                if which.is_empty() {
                    continue;
                }
                if let Some((_, pick)) = out.iter_mut().find(|(w, _)| *w == which) {
                    pick.from.insert(guide.clone());
                    pick.note = pick.note.take().or(note);
                    continue;
                }
                let entry = Entry {
                    id: format!("pick-{}", which.concat()),
                    asks: Some(name.clone()),
                    title: name,
                    price: Some(price),
                    ..Default::default()
                };
                let from = HashSet::from([guide.clone()]);
                out.push((which, Pick { entry, from, note }));
            }
        }
        out.sort_by_key(|(_, p)| std::cmp::Reverse(p.from.len()));
        let said = |p: Pick| {
            let from = match p.from.len() {
                1 => p.from.into_iter().next().unwrap_or_default(),
                n => format!("{n} guides name it"),
            };
            Entry {
                text: Some(match p.note {
                    Some(note) => format!("{note} · {from}"),
                    None => from,
                }),
                ..p.entry
            }
        };
        out.into_iter().map(|(_, p)| said(p)).collect()
    }
}

/// Whether a page is a shop's own list: things with their own pages and
/// prices, and nobody who wrote it.
fn sells_many(page: &crate::Detail) -> bool {
    let sold = |n: &&Named| n.url.as_ref().is_some_and(sells);
    let many = page.named.iter().filter(sold).count() >= 3;
    many && page.author.is_none() && page.published.is_none()
}

fn stem(word: &str) -> &str {
    word.strip_suffix('s')
        .filter(|w| w.len() > 2)
        .unwrap_or(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_what_it_costs() {
        let shop = Url::parse("https://shop.example.com/a").unwrap();
        let other = Url::parse("https://shop.example.ca/a").unwrap();
        let said = |t: &str| amount(t, &shop).map(|(.., m)| m.amount);
        assert_eq!(
            said("Apple $1,209.00 or pay $157.37 a month"),
            Some("1209.00".into())
        );
        assert_eq!(said("$150 off, now $1,449."), Some("1449".into()));
        assert_eq!(said("only $35 a month"), None);
        assert!(amount("$20", &other).is_none());

        let line = |t: &str| named(t, &shop).map(|(_, name, m)| (name, m.amount));
        assert_eq!(
            line("Most features under $300: GEVI 20 Bar with OPV, ECMN0 ($285.99)"),
            Some(("GEVI 20 Bar with OPV, ECMN0".into(), "285.99".into()))
        );
        assert_eq!(line("Breville lists the Bambino at $299.95"), None);
    }

    #[test]
    fn what_sets_one_apart_is_read_from_its_name() {
        let of = |t: &str| -> Vec<String> { traits(t, None).into_iter().map(|t| t.1).collect() };
        assert_eq!(
            of("MacBook Air, 13-inch, M5 Chip, Sky Blue, 16GB memory, 1TB storage"),
            ["13-inch", "1 TB", "16 GB", "Sky blue"]
        );
        assert!(of("WH1000XM6/S").is_empty());
    }
}
