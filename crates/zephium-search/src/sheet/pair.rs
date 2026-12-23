//! Two answers held against each other: what both have, and where they differ.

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
}

/// One thing that is known of both.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub name: String,
    pub values: [Told; 2],
    /// How long each is drawn, where both are amounts of the same kind.
    pub share: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub value: String,
    /// The page it is from.
    pub of: Option<Url>,
    /// Whose page that is, where the row does not say it.
    pub whose: Option<String>,
}

/// More rows than this are a table, and nobody reads them.
const ROWS: usize = 9;

impl Pair {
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
            pair.rows.push(Held {
                name: name.clone(),
                share: shares(&one.value, &other.value).or_else(|| {
                    one.of
                        .as_ref()
                        .and_then(|_| rated(&one.value, &other.value))
                }),
                values: [one.clone(), other.clone()],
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
/// and then what it costs in each.
fn sold(sheet: &Sheet) -> Vec<(String, Told)> {
    let mut out = Vec::new();
    let mut push = |name: &str, value: String, page: &Page, whose: bool| {
        let told = Told {
            value,
            of: Some(page.url.clone()),
            whose: whose.then(|| page.site.clone()),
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
        push("Lowest price", price.to_owned(), page, true);
    }
    let rated = sheet.pages.iter().filter(|page| !page.is_story);
    let rated = rated.filter_map(|page| Some((page, page.rating.as_ref()?)));
    if let Some((page, (value, _))) = rated.max_by_key(|(_, (_, votes))| *votes) {
        push("Rating", format!("{value}/5"), page, true);
    }
    for (page, ..) in same {
        push(
            &page.site,
            page.price.clone().unwrap_or_default(),
            page,
            false,
        );
    }
    out
}

/// All that is known of one, the figures first. What is in its line stands
/// there with a name of its own.
fn told(sheet: &Sheet) -> Vec<(String, Told)> {
    let figure = |f: &Figure| {
        let told = Told {
            value: f.value.clone(),
            of: f.of.clone(),
            whose: None,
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

/// How the amounts of two values stand to each other. A year is no amount,
/// and two currencies cannot be held against each other.
fn shares(a: &str, b: &str) -> Option<[f32; 2]> {
    let ((a, of), (b, other)) = (amount(a)?, amount(b)?);
    if of != other {
        return None;
    }
    let whole = match &*of {
        "/10" => 10.,
        "/5" => 5.,
        "%" => 100.,
        _ => a.max(b),
    };
    (whole > 0.).then(|| [a, b].map(|part| (part / whole).clamp(0., 1.)))
}

/// Two ratings without what the most is. They are of five, or of ten.
fn rated(a: &str, b: &str) -> Option<[f32; 2]> {
    let both = [plain(a)?, plain(b)?];
    let most = both[0].max(both[1]);
    let whole = [5., 10.].into_iter().find(|whole| most <= *whole)?;
    Some(both.map(|part| part / whole))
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
    // A bare number may be a year or anything else.
    let is_known = (!unit.is_empty() || times > 1.) && unit.split_whitespace().count() <= 2;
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
    let is_fraction = |at: usize| text.len() - at != 4 || text.matches([',', '.']).count() > 1;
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
            open: None,
            is_story: false,
        }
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
        let long = 140. / 168.;
        assert_eq!(
            rows,
            [
                ("Critics", Some([0.88, 0.84])),
                ("Length", Some([long, 1.])),
                ("Cost", Some([1., 0.5])),
            ]
        );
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
            ("Fenn", "$200 to $400", "4.1", 90),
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
                ("Lowest price", "$200", "$400"),
                ("Rating", "4.6/5", "4.4/5"),
                ("Moor", "$250", "$400"),
            ]
        );
        assert_eq!(pair.rows[0].values[0].whose.as_deref(), Some("Fenn"));
        assert!(a.compares());
    }

    #[test]
    fn only_amounts_of_one_kind_have_a_length() {
        for (a, b, want) in [
            ("330 m", "165 m (with its mast)", Some([1., 0.5])),
            ("$1,600", "$800.00", Some([1., 0.5])),
            ("1 600,00 zł", "800 zł", Some([1., 0.5])),
            ("2.4 million", "600 thousand", Some([1., 0.25])),
            ("4.5/5", "4/5", Some([0.9, 0.8])),
            ("300 m, 330 m to tip", "150 m", Some([1., 0.5])),
            ("$200 to $399.99", "$100", Some([1., 0.5])),
            // A year, a day, another currency, words.
            ("1889", "2026", None),
            ("30 July 2010", "7 November 2014", None),
            ("$100", "100 €", None),
            ("Every day 09:00–23:00", "Sun closed", None),
        ] {
            assert_eq!(shares(a, b), want, "{a} and {b}");
        }
    }
}
