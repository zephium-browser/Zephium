//! Two answers held against each other: what both have, and where they differ.

mod traits;

use super::{Figure, Page, Sheet};
use crate::words::joined;
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

/// What two answers say of the same thing, side by side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    /// What is the same for both.
    pub both: Vec<(String, String)>,
    pub rows: Vec<Held>,
    /// What each costs, where the two are in different currencies.
    pub prices: [Option<String>; 2],
}

/// One thing that is known of both.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub name: String,
    pub values: [Told; 2],
    /// Both are amounts, each in its own unit or currency.
    pub amounts: bool,
    /// How much of the most there can be each has. Only where more of it is
    /// better: a rating is that, a price or the length of a film is not.
    pub share: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub value: String,
    /// The page it is from.
    pub of: Option<Url>,
    /// Whose page that is, where the row does not say it.
    pub whose: Option<String>,
    /// The shops that have it, the cheapest first. `value` says the same in
    /// one line.
    pub shops: Vec<Shop>,
}

/// What one of them asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shop {
    pub name: String,
    pub price: String,
    pub of: Url,
}

const SHOPS: &str = "In shops";
/// So many shops of each are named.
const NAMED: usize = 3;
/// More rows than this are a table, and nobody reads them.
const ROWS: usize = 9;

impl Held {
    /// It is what they cost.
    pub fn is_price(&self) -> bool {
        self.name == Pair::LOWEST
    }
}

impl Pair {
    /// What the row of what they cost is called.
    pub const LOWEST: &str = "Lowest price";

    pub fn of(a: &Sheet, b: &Sheet) -> Self {
        let mut pair = Self::default();
        let known = [told(a), told(b)];
        for (name, one) in &known[0] {
            let Some((_, other)) = known[1].iter().find(|(there, _)| same(there, name)) else {
                continue;
            };
            if joined(&one.value) == joined(&other.value) && one.of.is_none() {
                pair.both.push((name.clone(), one.value.clone()));
                continue;
            }
            if in_two_currencies(&one.value, &other.value) {
                if name == Self::LOWEST {
                    pair.prices = [one, other].map(|told| Some(told.value.clone()));
                }
                continue;
            }
            if name == SHOPS && pair.prices[0].is_some() {
                continue;
            }
            let mut values = [one.clone(), other.clone()];
            if let Some(years) = elsewhere(&one.value, &other.value) {
                // One came out here and the other there, so no more than the
                // year can be held against the other. It is often said before.
                let said = |i: usize, of: &Sheet| {
                    let mut about = of.about.iter().flat_map(|about| about.split(" · "));
                    about.any(|part| part.trim() == years[i])
                };
                if said(0, a) && said(1, b) {
                    continue;
                }
                for (told, year) in values.iter_mut().zip(years) {
                    told.value = year.to_owned();
                }
            }
            let [one, other] = &values;
            let from_a_page = one.of.is_some() && other.of.is_some();
            let share = shares(&one.value, &other.value).filter(|_| from_a_page);
            pair.rows.push(Held {
                name: name.clone(),
                amounts: name != SHOPS && (share.is_some() || amounts(&one.value, &other.value)),
                share,
                values,
            });
        }
        pair.rows.truncate(ROWS);
        pair
    }

    pub fn is_empty(&self) -> bool {
        self.both.is_empty() && self.rows.is_empty()
    }
}

fn same(a: &str, b: &str) -> bool {
    joined(a) == joined(b)
}

impl Sheet {
    /// Enough is known of it to hold it against another.
    pub fn compares(&self) -> bool {
        let is_sold = !self.offers.is_empty() || in_shops(self).count() > 1;
        let is_thing = self.thing || is_sold || self.weather.is_some();
        is_thing && !self.is_word && !told(self).is_empty()
    }
}

/// The pages that sell what was looked for, each with its price.
fn in_shops(sheet: &Sheet) -> impl Iterator<Item = (&Page, f32, String)> {
    let pages = sheet.pages.iter().filter(|page| !page.is_story);
    pages.filter_map(|page| {
        let (price, currency) = amount(page.price.as_deref()?)?;
        Some((page, price, currency))
    })
}

/// What a thing costs and how it is rated, from all the shops that have it,
/// what they say makes it different from others, and what each asks for it.
fn sold(sheet: &Sheet) -> Vec<(String, Told)> {
    let mut out = Vec::new();
    let mut push = |name: &str, value: String, page: &Page, whose: bool| {
        let told = Told {
            value,
            of: Some(page.url.clone()),
            whose: whose.then(|| page.site.clone()),
            ..Told::default()
        };
        out.push((name.to_owned(), told));
    };
    let shops: Vec<_> = in_shops(sheet).collect();
    if shops.len() < 2 {
        return out;
    }
    // Two currencies are not held against each other.
    let common = |of: &str| shops.iter().filter(|(.., other)| other == of).count();
    let currency = shops
        .iter()
        .map(|(.., of)| &**of)
        .max_by_key(|of| common(of));
    let same = shops.iter().filter(|(.., of)| Some(&**of) == currency);
    let least = same.clone().min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((page, ..)) = least {
        let price = page.price.as_deref().unwrap_or_default();
        let price = price.split(" to ").next().unwrap_or_default();
        push(Pair::LOWEST, price.to_owned(), page, true);
    }
    let rated = sheet.pages.iter().filter(|page| !page.is_story);
    let rated = rated.filter_map(|page| Some((page, page.rating.as_ref()?)));
    if let Some((page, (value, _))) = rated.max_by_key(|(_, (_, votes))| *votes) {
        push("Rating", format!("{value}/5"), page, true);
    }
    for (name, value, page) in traits::of(sheet) {
        push(name, value, page, true);
    }
    // Each shop is named once, with the least it asks. The most one of them
    // asks is for something else that it also has.
    let mut least: Vec<_> = same.collect();
    least.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut shops: Vec<Shop> = Vec::new();
    for (page, ..) in least {
        if shops.len() < NAMED && shops.iter().all(|shop| shop.name != page.site) {
            shops.push(Shop {
                name: page.site.clone(),
                price: in_whole(page.price.as_deref().unwrap_or_default()),
                of: page.url.clone(),
            });
        }
    }
    let each = shops.iter().map(|shop| {
        let says = format!("{} {}", shop.price, shop.name);
        says.replace(' ', "\u{a0}")
    });
    let told = Told {
        value: each.collect::<Vec<_>>().join(", "),
        shops,
        ..Told::default()
    };
    out.push((SHOPS.to_owned(), told));
    out
}

/// The least of a price, without the small change that decides nothing.
fn in_whole(price: &str) -> String {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d(?:[\d\s,.\u{a0}\u{202f}]*\d)?").expect("a pattern"));
    /// Under this it does.
    const SMALL: f32 = 20.;
    let least = price.split(" to ").next().unwrap_or(price);
    let much = NUMBER.find(least).and_then(|n| plain(n.as_str()));
    let Some(much) = much.filter(|much| *much >= SMALL) else {
        return least.to_owned();
    };
    let digits = format!("{much:.0}");
    let mut whole = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            whole.push(',');
        }
        whole.push(digit);
    }
    NUMBER.replace(least, whole).into_owned()
}

/// All that is known of one, the figures first. What is in its line stands
/// there with a name of its own.
fn told(sheet: &Sheet) -> Vec<(String, Told)> {
    let figure = |f: &Figure| {
        let told = Told {
            value: f.value.clone(),
            of: f.of.clone(),
            ..Told::default()
        };
        (f.note.clone(), told)
    };
    let fact = |(name, value): &(String, String)| {
        let told = Told {
            value: value.clone(),
            ..Told::default()
        };
        (name.clone(), told)
    };
    let length = sheet.about.as_deref().and_then(length);
    let length = length.map(|value| ("Length".to_owned(), value.to_owned()));
    let price = sheet.offers.first().map(|offer| {
        let told = Told {
            value: offer.price.clone(),
            of: Some(offer.url.clone()),
            whose: Some(offer.shop.clone()),
            ..Told::default()
        };
        ("Price".to_owned(), told)
    });
    let figures = sheet.figures.iter().map(figure);
    let facts = length.iter().chain(&sheet.facts).chain(&sheet.more_facts);
    let mut out: Vec<(String, Told)> = Vec::new();
    let first = price.into_iter().chain(sold(sheet));
    for (name, told) in first.chain(figures).chain(facts.map(fact)) {
        if !out.iter().any(|(there, _)| same(there, &name)) {
            out.push((name, told));
        }
    }
    out
}

/// How long it goes on, among what is said of it in one line.
fn length(about: &str) -> Option<&str> {
    let mut parts = about.split(" · ").map(str::trim);
    parts.find(|part| minutes(part).is_some())
}

/// A line without the length in it, which stands with the other amounts.
pub fn without_length(about: &str) -> String {
    let parts = about.split(" · ").filter(|part| minutes(part).is_none());
    parts.collect::<Vec<_>>().join(" · ")
}

fn minutes(text: &str) -> Option<f32> {
    static LENGTH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(\d{1,2})\s*(?:h|hrs?|hours?|godz)\.?)?\s*(?:(\d{1,3})\s*(?:m|min|mins|minutes?)\.?)?$")
            .expect("a pattern")
    });
    let found = LENGTH.captures(text.trim())?;
    let part = |i: usize| found.get(i).and_then(|m| m.as_str().parse::<f32>().ok());
    let (hours, minutes) = (part(1), part(2));
    // "330 m" is how high it is.
    let is_time = hours.is_some() || minutes.is_some() && text.to_lowercase().contains("min");
    if !is_time {
        return None;
    }
    Some(hours.unwrap_or(0.) * 60. + minutes.unwrap_or(0.))
}

/// Neither says which of two is more: "$198" and "1 310 zł".
fn in_two_currencies(a: &str, b: &str) -> bool {
    matches!((money(a), money(b)), (Some((_, a)), Some((_, b))) if a != b)
}

/// The least of what it costs, in which money, and as it is written:
/// "5,644 zł to 6,229 zł" begins at the first.
pub(crate) fn cost(text: &str) -> Option<(f32, &'static str, String)> {
    let least = text.split(" to ").next()?.trim();
    let least = least.strip_prefix("from ").unwrap_or(least);
    let (much, kind) = money(least)?;
    Some((much, kind, least.to_owned()))
}

/// How much it is, and in which money.
pub(super) fn money(text: &str) -> Option<(f32, &'static str)> {
    let text = text.strip_prefix("from ").unwrap_or(text);
    let (much, unit) = amount(text)?;
    let kinds: [(&str, &[&str]); 9] = [
        ("USD", &["$", "US$", "USD"]),
        ("EUR", &["€", "EUR"]),
        ("GBP", &["£", "GBP"]),
        ("PLN", &["zł", "PLN"]),
        ("UAH", &["₴", "UAH", "грн"]),
        ("CZK", &["Kč", "CZK"]),
        ("JPY", &["¥", "JPY"]),
        ("INR", &["₹", "INR"]),
        ("SEK", &["kr", "SEK"]),
    ];
    let known = kinds.iter().find(|(_, signs)| signs.contains(&&*unit));
    known.map(|(kind, _)| (much, *kind))
}

/// A year is no amount.
fn amounts(a: &str, b: &str) -> bool {
    amount(a).is_some() && amount(b).is_some()
}

/// How two ratings stand to the best there can be. Without a word of what
/// that is, they are of five, or of ten.
fn shares(a: &str, b: &str) -> Option<[f32; 2]> {
    let (both, whole) = match (amount(a), amount(b)) {
        (Some((a, of)), Some((b, other))) if of == other => {
            let whole = match &*of {
                "/10" => 10.,
                "/5" => 5.,
                "%" | "/100" => 100.,
                _ => return None,
            };
            ([a, b], whole)
        }
        (None, None) => {
            let number = |text: &str| text.trim().parse::<f32>().ok();
            let both = [number(a)?, number(b)?];
            let most = both[0].max(both[1]);
            (both, [5., 10.].into_iter().find(|whole| most <= *whole)?)
        }
        _ => return None,
    };
    Some(both.map(|part| (part / whole).clamp(0., 1.)))
}

/// The years of two days that are each of another country, or where only one
/// says which.
fn elsewhere<'a>(a: &'a str, b: &'a str) -> Option<[&'a str; 2]> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:.*[^\d])?((?:1[89]|20)\d{2})(?:\s*\((\p{L}[^\d()]*)\))?$")
            .expect("a pattern")
    });
    let (a, b) = (DAY.captures(a.trim())?, DAY.captures(b.trim())?);
    let of = |day: &regex::Captures| day.get(2).map(|of| joined(of.as_str()));
    (of(&a) != of(&b)).then(|| [a, b].map(|day| day.get(1).map_or("", |year| year.as_str())))
}

/// A number and what it counts: "160 million USD", "8.8/10", "2h 28m".
fn amount(text: &str) -> Option<(f32, String)> {
    static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([^\d\s]{0,3}|[A-Z]{3})\s?(\d[\d\s,.\u{a0}\u{202f}]*)\s*(.*)$")
            .expect("a pattern")
    });
    if let Some(minutes) = minutes(text) {
        return Some((minutes, "min".to_owned()));
    }
    // What stands in brackets says when, or how much that is elsewhere. The
    // first of several is what it is by itself.
    let text = text.split(" (").next()?.split(", ").next()?;
    let text = text.split(" to ").next()?.trim();
    let found = AMOUNT.captures(text)?;
    let number = plain(found[2].trim())?;
    let (times, unit) = match found[3].split_once(' ') {
        Some((word, rest)) if thousands(word).is_some() => (thousands(word)?, rest.trim()),
        None if thousands(&found[3]).is_some() => (thousands(&found[3])?, ""),
        _ => (1., found[3].trim()),
    };
    let unit = format!("{}{unit}", found[1].trim());
    // A bare number may be a year or anything else, and "7 June 2014" is a day.
    let mut words = unit.split_whitespace().skip(1);
    let is_short = words.clone().count() < 2;
    let is_day = words.any(|word| word.starts_with(|c: char| c.is_ascii_digit()));
    let is_known = (!unit.is_empty() || times > 1.) && is_short && !is_day;
    is_known.then_some((number * times, unit))
}

fn thousands(word: &str) -> Option<f32> {
    let zeros = times(word.trim_end_matches('.'), false)?;
    Some(10_f32.powi(i32::try_from(zeros).ok()?))
}

/// How many zeros a word after a number stands for: 100K, 2.5 million. Some
/// letters only do right behind it.
pub fn times(word: &str, close: bool) -> Option<usize> {
    // "330 m" is how high it is.
    match word {
        "M" => return Some(6),
        "B" if close => return Some(9),
        _ => {}
    }
    Some(match &*word.to_lowercase() {
        "k" | "thousand" | "tausend" | "tsd" | "tys" | "mille" | "mil" => 3,
        "million" | "millions" | "millionen" | "mln" | "mio" => 6,
        "billion" | "bn" | "mld" | "mrd" | "milliarden" => 9,
        _ => return None,
    })
}

/// "1,599.00", "1 599,00" and "172.5" as numbers.
fn plain(text: &str) -> Option<f32> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let text = text.trim_end_matches([',', '.']);
    let last = text.rfind([',', '.']);
    // Three digits after a lone mark are thousands, unless nothing stands
    // before it.
    let is_fraction = |at: usize| {
        text.len() - at != 4 || text.matches([',', '.']).count() > 1 || text.starts_with('0')
    };
    let digits = |part: &str| -> String { part.chars().filter(char::is_ascii_digit).collect() };
    let number =
        match last.filter(|at| is_fraction(*at) && text.matches(&text[*at..=*at]).count() == 1) {
            Some(at) => format!("{}.{}", digits(&text[..at]), digits(&text[at + 1..])),
            None => digits(text),
        };
    number.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(about: &str, figures: &[(&str, &str)], facts: &[(&str, &str)]) -> Sheet {
        let of = Url::parse("https://ratings.example/").ok();
        Sheet {
            about: Some(about.into()),
            figures: figures
                .iter()
                .map(|(note, value)| Figure {
                    value: (*value).into(),
                    note: (*note).into(),
                    of: of.clone(),
                    ask: None,
                })
                .collect(),
            facts: facts
                .iter()
                .map(|(name, value)| ((*name).into(), (*value).into()))
                .collect(),
            ..Sheet::default()
        }
    }

    fn page(site: &str) -> Page {
        Page {
            door: None,
            id: site.into(),
            url: Url::parse(&format!("https://{site}.example/")).expect("an address"),
            at: None,
            title: site.into(),
            site: site.into(),
            by: None,
            icon: None,
            text: None,
            when: None,
            price: None,
            rating: None,
            offers: None,
            picture: None,
            good: Default::default(),
            hours: None,
            passing: None,
            open: None,
            ask: None,
            is_story: false,
        }
    }

    /// The engine tells of the rock, and the place found is the program's.
    #[test]
    fn a_program_is_not_told_in_the_words_of_its_namesake() {
        let rock = |home: Option<&str>| Sheet {
            name: "Obsidian".into(),
            panel: Some(crate::answers::PanelKind::Other),
            about: Some("Volcanic glass".into()),
            words: Some("It is an igneous rock.".into()),
            facts: vec![("Lustre".into(), "Glassy".into())],
            home: home.map(|at| Url::parse(at).unwrap()),
            pages: vec![Page {
                at: Url::parse("https://obsidian.md/").ok(),
                text: Some("Notes that are yours.".into()),
                ..page("Obsidian")
            }],
            ..Sheet::default()
        };
        let mut sheet = rock(None);
        sheet.lead_with_official("obsidian", None, false);
        assert!(sheet.official && sheet.words.is_none() && sheet.facts.is_empty());
        assert_ne!(sheet.about.as_deref(), Some("Volcanic glass"));
        // Where it is told with the place, it is the same thing.
        let mut sheet = rock(Some("https://obsidian.md/"));
        sheet.lead_with_official("obsidian", None, false);
        assert!(sheet.words.is_some() && sheet.facts.len() == 1);
    }

    #[test]
    fn a_thing_is_called_what_it_is_and_not_what_was_asked() {
        use super::super::thing_name;
        assert_eq!(thing_name("Kettle K2 price"), "Kettle K2");
        assert_eq!(thing_name("buy Kettle K2"), "Kettle K2");
        assert_eq!(thing_name("price"), "price");
    }

    #[test]
    fn what_both_have_is_said_once_and_the_rest_stands_side_by_side() {
        let a = sheet(
            "2010 · Heist · 2h 20m",
            &[("Critics", "8.8/10"), ("Viewers", "90%")],
            &[("Director", "Ada Moor"), ("Cost", "160 million USD")],
        );
        let b = sheet(
            "2014 · Voyage · 2h 48m",
            &[("Critics", "8.4/10")],
            &[
                ("Director", "Ada Moor"),
                ("Released", "7 November 2014"),
                ("Cost", "80 million USD"),
            ],
        );
        let pair = Pair::of(&a, &b);
        assert_eq!(pair.both, [("Director".into(), "Ada Moor".into())]);
        let rows: Vec<_> = pair
            .rows
            .iter()
            .map(|row| (&*row.name, row.share))
            .collect();
        // More is better only for what is rated.
        assert_eq!(
            rows,
            [
                ("Critics", Some([0.88, 0.84])),
                ("Length", None),
                ("Cost", None),
            ]
        );
        assert!(pair.rows.iter().all(|row| row.amounts));
        assert_eq!(without_length("2010 · Heist · 2h 20m"), "2010 · Heist");
    }

    #[test]
    fn what_shops_sell_is_held_against_by_its_price() {
        let shops = |rows: &[(&str, &str, &str, u64)]| Sheet {
            pages: rows
                .iter()
                .map(|(site, price, rating, votes)| Page {
                    price: Some((*price).into()),
                    rating: Some(((*rating).into(), *votes)),
                    ..page(site)
                })
                .collect(),
            ..Sheet::default()
        };
        let a = shops(&[
            ("Moor", "$250", "4.6", 7000),
            ("Fenn", "$1,200.49 to $2,400", "4.1", 90),
            ("Lund", "80 €", "4.9", 2),
        ]);
        let b = shops(&[("Moor", "$400", "4.3", 40), ("Ostra", "$500", "4.4", 965)]);
        let pair = Pair::of(&a, &b);
        let rows = pair.rows.iter().map(|row| {
            let [one, other] = &row.values;
            (&*row.name, &*one.value, &*other.value)
        });
        let rows: Vec<_> = rows.collect();
        assert_eq!(
            rows,
            [
                ("Lowest price", "$250", "$400"),
                ("Rating", "4.6/5", "4.4/5"),
                (
                    "In shops",
                    "$250\u{a0}Moor, $1,200\u{a0}Fenn",
                    "$400\u{a0}Moor, $500\u{a0}Ostra"
                ),
            ]
        );
        assert_eq!(pair.rows[0].values[0].whose.as_deref(), Some("Moor"));
        assert!(!pair.rows[2].amounts);
        let shops = pair.rows[2].values[0].shops.iter();
        let shops: Vec<_> = shops.map(|shop| (&*shop.name, &*shop.price)).collect();
        assert_eq!(shops, [("Moor", "$250"), ("Fenn", "$1,200")]);
        assert_eq!(in_whole("1,018.98 zł to 4,482.60 zł"), "1,019 zł");
        assert_eq!(in_whole("1 444,22 zł"), "1,444 zł");
        assert_eq!(in_whole("€8.50"), "€8.50");
        assert!(a.compares());
    }

    #[test]
    fn days_of_two_countries_are_only_two_years() {
        let film = |about: &str, day: &str| sheet(about, &[], &[("Release date", day)]);
        let rows = |a: &Sheet, b: &Sheet| -> Vec<[String; 2]> {
            let rows = Pair::of(a, b).rows.into_iter();
            rows.map(|row| row.values.map(|told| told.value)).collect()
        };
        let a = film("Heist", "13 July 2010 (USA)");
        for (day, want) in [
            ("7 November 2014 (Poland)", ["2010", "2014"]),
            ("2014 (Poland)", ["2010", "2014"]),
            ("7 November 2014", ["2010", "2014"]),
            (
                "7 November 2014 (USA)",
                ["13 July 2010 (USA)", "7 November 2014 (USA)"],
            ),
        ] {
            assert_eq!(rows(&a, &film("Voyage", day)), [want], "{day}");
        }
        // The years stand under their names already.
        let b = film("2014 · Voyage", "2014 (Poland)");
        assert!(rows(&film("2010 · Heist", "13 July 2010 (USA)"), &b).is_empty());
        // How high something is has no year in it.
        assert_eq!(elsewhere("1900 m (tip)", "1950 m (roof)"), None);
        assert_eq!(elsewhere("1889", "2026"), None);
    }

    #[test]
    fn amounts_are_told_from_the_rest() {
        for (a, b, want) in [
            ("330 m", "165 m (with its mast)", true),
            ("$1,600", "$800.00", true),
            ("1 600,00 zł", "800 zł", true),
            ("2.4 million", "600 thousand", true),
            ("300 m, 330 m to tip", "150 m", true),
            ("$200 to $399.99", "$100", true),
            ("$100", "100 €", true),
            // A year, a day, words.
            ("1889", "2026", false),
            ("30 July 2010", "7 November 2014", false),
            ("Every day 09:00–23:00", "Sun closed", false),
        ] {
            assert_eq!(amounts(a, b), want, "{a} and {b}");
            assert_eq!(shares(a, b), None, "{a} and {b}");
        }
        for (a, b, want) in [
            ("$198", "1 310,54 zł", true),
            ("€20 million", "$160 million", true),
            ("1 299 PLN", "1 310,54 zł", false),
            ("$1,600", "$800 to $900", false),
            ("330 m", "$100", false),
        ] {
            assert_eq!(in_two_currencies(a, b), want, "{a} and {b}");
        }
        assert_eq!(shares("4.5/5", "4/5"), Some([0.9, 0.8]));
        assert_eq!(shares("4.5", "4"), Some([0.9, 0.8]));
        assert_eq!(shares("90%", "73%"), Some([0.9, 0.73]));
    }
}
